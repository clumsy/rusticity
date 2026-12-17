//! Lambda layer reads against a canned Lambda (REST-JSON).
use super::{layer_arn, Layer, VersionContent};
use crate::config::AwsConfig;
use crate::LambdaClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const BASE: &str = "arn:aws:lambda:us-east-2:999999999999:layer:";

fn version(name: &str, number: i64, extra: &str) -> String {
    format!(
        r#"{{"LayerVersionArn":"{BASE}{name}:{number}","Version":{number},"Description":"v{number}",
"CreatedDate":"2023-11-14T22:13:20.000+0000","CompatibleRuntimes":["python3.12","nodejs20.x"],
"CompatibleArchitectures":["arm64"],"LicenseInfo":"MIT"{extra}}}"#
    )
}

fn answer(method: &str, path: &str, query: &str) -> (u16, String) {
    let found = |body: String| (200, body);
    match (method, path) {
        ("GET", "/2018-10-31/layers") if query.contains("m2") => found(format!(
            r#"{{"Layers":[{{"LayerName":"alpha","LayerArn":"{BASE}alpha","LatestMatchingVersion":{}}}]}}"#,
            version("alpha", 1, "")
        )),
        ("GET", "/2018-10-31/layers") => found(format!(
            r#"{{"Layers":[{{"LayerName":"web","LayerArn":"{BASE}web","LatestMatchingVersion":{}}},
{{"LayerName":"bare","LayerArn":"{BASE}bare"}}],"NextMarker":"m2"}}"#,
            version("web", 3, "")
        )),
        ("GET", "/2018-10-31/layers/web/versions") => found(format!(
            r#"{{"LayerVersions":[{},{}]}}"#,
            version("web", 2, ""),
            version("web", 3, "")
        )),
        ("GET", "/2018-10-31/layers/web/versions/3") => found(format!(
            r#"{{"LayerArn":"{BASE}web","Version":3,"Content":{{"Location":"https://example.invalid/secret?sig=1",
"CodeSha256":"abc=","CodeSize":2048,"SigningProfileVersionArn":"arn:aws:signer:us-east-2:999999999999:/signing-profiles/p/v1",
"SigningJobArn":"arn:aws:signer:us-east-2:999999999999:/signing-jobs/j1"}}}}"#
        )),
        ("GET", "/2018-10-31/layers/web/versions/3/policy") => found(
            r#"{"Policy":"{\"Version\":\"2012-10-17\",\"Statement\":[{\"Sid\":\"share\",\"Effect\":\"Allow\",\"Principal\":\"*\",\"Action\":\"lambda:GetLayerVersion\",\"Resource\":\"*\"}]}","RevisionId":"r1"}"#
                .into(),
        ),
        ("GET", "/2018-10-31/layers/solo/versions") => found(format!(
            r#"{{"LayerVersions":[{}]}}"#,
            version("solo", 1, "")
        )),
        ("GET", "/2018-10-31/layers/solo/versions/1") => found(r#"{"Version":1}"#.into()),
        ("GET", "/2018-10-31/layers/solo/versions/1/policy") => (
            404,
            r#"{"Type":"User","Message":"no policy"}"#.into(),
        ),
        ("GET", "/2018-10-31/layers/empty/versions") => found(r#"{"LayerVersions":[]}"#.into()),
        _ => (403, r#"{"Message":"not allowed"}"#.into()),
    }
}

fn client(
    respond: fn(&str, &str, &str) -> (u16, String),
) -> (LambdaClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let uri = request.uri().clone();
        let method = request.method().to_string();
        let path = uri.path().to_string();
        let query = uri.query().unwrap_or_default().to_string();
        log.lock().unwrap().push(format!("{method} {path}?{query}"));
        let (status, body) = respond(&method, &path, &query);
        let error = if status == 404 {
            "ResourceNotFoundException"
        } else {
            "AccessDeniedException"
        };
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .header("x-amzn-errortype", error)
            .body(body)
            .unwrap()
    });
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-2"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "999999999999");
    (LambdaClient::new(config), seen)
}

#[test]
fn a_layer_arn_drops_its_version() {
    assert_eq!(layer_arn(&format!("{BASE}web:3")), format!("{BASE}web"));
    assert_eq!(layer_arn(&format!("{BASE}web")), format!("{BASE}web"));
}

#[tokio::test]
async fn the_list_reads_every_page_by_name_with_the_newest_version() {
    let (lambda, seen) = client(answer);
    let layers = lambda.list_layers().await.unwrap();
    let names: Vec<&str> = layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["alpha", "bare", "web"]);
    assert_eq!(seen.lock().unwrap().len(), 2);
    assert_eq!(
        layers[2],
        Layer {
            name: "web".into(),
            arn: format!("{BASE}web"),
            latest_version: Some(3),
            version_arn: format!("{BASE}web:3"),
            runtimes: vec!["python3.12".into(), "nodejs20.x".into()],
            architectures: vec!["arm64".into()],
            description: "v3".into(),
            created: "2023-11-14 22:13:20 (UTC)".into(),
        }
    );
    assert_eq!(layers[1].latest_version, None, "no version returned");
}

#[tokio::test]
async fn a_failed_list_fails() {
    let (lambda, _) = client(|_, _, _| (403, "{}".into()));
    let error = lambda.list_layers().await.unwrap_err().to_string();
    assert!(error.starts_with("Lambda ListLayers"), "{error}");
}

#[tokio::test]
async fn a_page_reads_the_versions_and_the_newest_one_content_and_its_tab_the_policy() {
    let (lambda, _) = client(answer);
    let d = lambda.layer_details("web").await.unwrap();
    assert_eq!(d.layer.name, "web");
    assert_eq!(d.layer.arn, format!("{BASE}web"));
    assert_eq!(d.layer.latest_version, Some(3));
    assert_eq!(d.license, "MIT");
    let numbers: Vec<i64> = d.versions.iter().map(|v| v.version).collect();
    assert_eq!(numbers, [3, 2], "newest first");
    assert_eq!(
        d.content,
        Ok(VersionContent {
            code_size: Some(2048),
            code_sha256: "abc=".into(),
            signing_profile_version_arn:
                "arn:aws:signer:us-east-2:999999999999:/signing-profiles/p/v1".into(),
            signing_job_arn: "arn:aws:signer:us-east-2:999999999999:/signing-jobs/j1".into(),
        })
    );
    assert_eq!(d.policy, None, "read by its tab");
    let statements = lambda.policy("web", 3).await.unwrap();
    assert_eq!(statements.len(), 1);
    assert_eq!(statements[0].sid, "share");
}

#[tokio::test]
async fn a_layer_without_a_policy_has_none_and_a_failed_part_fails_alone() {
    let (lambda, _) = client(answer);
    let d = lambda.layer_details("solo").await.unwrap();
    assert_eq!(
        lambda.policy("solo", d.versions[0].version).await,
        Ok(Vec::new())
    );
    let content = d.content.unwrap();
    assert_eq!(content.code_size, None, "no content returned");

    let (lambda, _) = client(|m, p, q| {
        if p.ends_with("/policy") || p.ends_with("/versions/3") {
            (403, "{}".into())
        } else {
            answer(m, p, q)
        }
    });
    let d = lambda.layer_details("web").await.unwrap();
    assert!(d.content.unwrap_err().starts_with("Lambda GetLayerVersion"));
    assert!(lambda
        .policy("web", 3)
        .await
        .unwrap_err()
        .starts_with("Lambda GetLayerVersionPolicy"));
    assert_eq!(d.versions.len(), 2);
}

#[tokio::test]
async fn a_layer_without_versions_is_not_found() {
    let (lambda, _) = client(answer);
    let error = lambda.layer_details("empty").await.unwrap_err().to_string();
    assert!(error.contains("not found"), "{error}");
    let error = lambda.layer_details("nope").await.unwrap_err().to_string();
    assert!(error.starts_with("Lambda ListLayerVersions"), "{error}");
}
