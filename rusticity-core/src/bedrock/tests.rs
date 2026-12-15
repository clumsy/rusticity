use crate::config::AwsConfig;
use crate::BedrockClient;
use aws_smithy_http_client::test_util::infallible_client_fn;

const DENIED: &str =
    r#"{"message":"User is not authorized to perform: bedrock:GetFoundationModelAvailability"}"#;

const MODELS: &str = r#"{"modelSummaries":[
 {"modelArn":"arn:aws:bedrock:us-east-1::foundation-model/b.text-v1","modelId":"b.text-v1",
  "modelName":"Text One","providerName":"Bee","inputModalities":["TEXT","IMAGE"],"outputModalities":["TEXT"],
  "responseStreamingSupported":true,"customizationsSupported":["FINE_TUNING"],
  "inferenceTypesSupported":["ON_DEMAND","PROVISIONED"],"modelLifecycle":{"status":"ACTIVE"}},
 {"modelArn":"arn:aws:bedrock:us-east-1::foundation-model/a.embed-v1","modelId":"a.embed-v1",
  "modelName":"Embed","providerName":"Ay","inputModalities":["TEXT"],"outputModalities":["EMBEDDING"],
  "customizationsSupported":[],"inferenceTypesSupported":["ON_DEMAND"],
  "modelLifecycle":{"status":"LEGACY","startOfLifeTime":"2025-01-01T00:00:00Z","publicExtendedAccessTime":"2026-09-01T00:00:00Z","legacyTime":"2026-06-01T00:00:00Z","endOfLifeTime":"2027-01-15T00:00:00Z"}}
]}"#;

const ONE_MODEL: &str = r#"{"modelDetails":
 {"modelArn":"arn:aws:bedrock:us-east-1::foundation-model/b.text-v1","modelId":"b.text-v1",
  "modelName":"Text One","providerName":"Bee","inputModalities":["TEXT"],"outputModalities":["TEXT"],
  "responseStreamingSupported":false,"customizationsSupported":[],"inferenceTypesSupported":["ON_DEMAND"],
  "modelLifecycle":{"status":"ACTIVE"}}}"#;

const ACCESS: &str = r#"{"modelId":"b.text-v1","agreementAvailability":{"status":"ERROR","errorMessage":"Offer expired"},
 "authorizationStatus":"AUTHORIZED","entitlementAvailability":"AVAILABLE","regionAvailability":"AVAILABLE"}"#;

const OFFERS: &str = r#"{"modelId":"b.text-v1","offers":[{"offerId":"o-1","offerToken":"t-1",
 "termDetails":{"usageBasedPricingTerm":{"rateCard":[
  {"dimension":"input","price":"0.80","description":"Input tokens","unit":"1M tokens"},
  {"dimension":"output","price":"4.00","description":"Output tokens","unit":"1M tokens"}]},
 "legalTerm":{"url":"https://example.com/eula"},"supportTerm":{},"validityTerm":{}}}]}"#;

/// A client in us-east-1 that answers each Bedrock request with
/// `respond(path)`, a status and a JSON body.
fn client(respond: fn(&str) -> (u16, &'static str)) -> BedrockClient {
    let http = infallible_client_fn(move |request| {
        let (status, body) = respond(request.uri().to_string().as_str());
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(body)
            .unwrap()
    });
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    BedrockClient::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-1",
        "123456789012",
    ))
}

#[tokio::test]
async fn the_list_keeps_api_names_and_lifecycle_dates_sorted_by_id() {
    let rows = client(|uri| {
        assert!(uri.ends_with("/foundation-models"), "{uri}");
        (200, MODELS)
    })
    .list_foundation_models()
    .await
    .unwrap();
    let ids: Vec<_> = rows.iter().map(|r| r.model_id.as_str()).collect();
    assert_eq!(ids, ["a.embed-v1", "b.text-v1"]);

    let embed = &rows[0];
    assert_eq!(embed.provider, "Ay");
    assert_eq!(embed.output_modalities, ["EMBEDDING"]);
    assert_eq!(embed.streaming, None, "not returned, not assumed");
    assert!(embed.customizations.is_empty());
    assert_eq!(embed.lifecycle, "LEGACY");
    assert_eq!(embed.legacy_time, "2026-06-01 00:00:00 (UTC)");
    assert_eq!(embed.start_of_life_time, "2025-01-01 00:00:00 (UTC)");
    assert_eq!(
        embed.public_extended_access_time,
        "2026-09-01 00:00:00 (UTC)"
    );
    assert_eq!(embed.end_of_life_time, "2027-01-15 00:00:00 (UTC)");

    let text = &rows[1];
    assert_eq!(text.model_name, "Text One");
    assert_eq!(text.input_modalities, ["TEXT", "IMAGE"]);
    assert_eq!(text.streaming, Some(true));
    assert_eq!(text.inference_types, ["ON_DEMAND", "PROVISIONED"]);
    assert_eq!(text.customizations, ["FINE_TUNING"]);
    assert!(text.legacy_time.is_empty());
    assert_eq!(
        text.arn,
        "arn:aws:bedrock:us-east-1::foundation-model/b.text-v1"
    );
}

#[tokio::test]
async fn a_model_page_reads_the_model_and_its_access() {
    let detail = client(|uri| {
        if uri.contains("/foundation-model-availability/") {
            assert!(
                uri.ends_with("/foundation-model-availability/b.text-v1"),
                "{uri}"
            );
            (200, ACCESS)
        } else if uri.contains("/list-foundation-model-agreement-offers/") {
            assert!(
                uri.contains("/list-foundation-model-agreement-offers/b.text-v1?"),
                "{uri}"
            );
            assert!(uri.contains("offerType=PUBLIC"), "{uri}");
            (200, OFFERS)
        } else {
            assert!(uri.ends_with("/foundation-models/b.text-v1"), "{uri}");
            (200, ONE_MODEL)
        }
    })
    .foundation_model_details("b.text-v1")
    .await
    .unwrap();
    assert_eq!(detail.model.model_name, "Text One");
    assert_eq!(detail.model.streaming, Some(false));
    let access = detail.access.unwrap();
    assert_eq!(access.authorization, "AUTHORIZED");
    assert_eq!(access.entitlement, "AVAILABLE");
    assert_eq!(access.region, "AVAILABLE");
    assert_eq!(access.agreement, "ERROR");
    assert_eq!(access.agreement_error, "Offer expired");
    let pricing = detail.pricing.unwrap();
    assert_eq!(pricing.len(), 2);
    assert_eq!(
        (
            pricing[1].description.as_str(),
            pricing[1].price.as_str(),
            pricing[1].unit.as_str()
        ),
        ("Output tokens", "4.00", "1M tokens")
    );
}

#[tokio::test]
async fn a_denied_offers_read_marks_only_the_pricing() {
    let detail = client(|uri| {
        if uri.contains("/list-foundation-model-agreement-offers/") {
            (403, DENIED)
        } else if uri.contains("/foundation-model-availability/") {
            (200, ACCESS)
        } else {
            (200, ONE_MODEL)
        }
    })
    .foundation_model_details("b.text-v1")
    .await
    .unwrap();
    assert!(detail.pricing.is_err());
    assert!(detail.access.is_ok());
    assert_eq!(detail.model.model_id, "b.text-v1");
}

#[tokio::test]
async fn a_denied_access_read_marks_only_the_access() {
    let detail = client(|uri| {
        if uri.contains("/foundation-model-availability/") {
            (403, DENIED)
        } else if uri.contains("/list-foundation-model-agreement-offers/") {
            (200, OFFERS)
        } else {
            (200, ONE_MODEL)
        }
    })
    .foundation_model_details("b.text-v1")
    .await
    .unwrap();
    assert_eq!(detail.model.model_id, "b.text-v1");
    assert!(detail.access.is_err());
}

#[tokio::test]
async fn a_denied_list_or_model_read_is_an_error() {
    let denied = client(|_| (403, DENIED));
    assert!(denied.list_foundation_models().await.is_err());
    assert!(denied.foundation_model_details("b.text-v1").await.is_err());
}
