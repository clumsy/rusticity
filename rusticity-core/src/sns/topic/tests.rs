use super::*;
use crate::config::AwsConfig;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const TOPIC: &str = "arn:aws:sns:us-east-1:123456789012:alarms";

const ATTRIBUTES: &str = r#"<GetTopicAttributesResponse xmlns="http://sns.amazonaws.com/doc/2010-03-31/">
<GetTopicAttributesResult><Attributes>
<entry><key>DisplayName</key><value>Alarms to Slack</value></entry>
<entry><key>Owner</key><value>123456789012</value></entry>
<entry><key>KmsMasterKeyId</key><value>alias/aws/sns</value></entry>
<entry><key>Policy</key><value>{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sns:Publish"}]}</value></entry>
<entry><key>TopicArn</key><value>arn:aws:sns:us-east-1:123456789012:alarms</value></entry>
<entry><key>DeliveryPolicy</key><value>{"http":{"disableSubscriptionOverrides":true}}</value></entry>
<entry><key>LambdaSuccessFeedbackRoleArn</key><value>arn:aws:iam::123456789012:role/ok</value></entry>
<entry><key>LambdaSuccessFeedbackSampleRate</key><value>25</value></entry>
</Attributes></GetTopicAttributesResult>
<ResponseMetadata><RequestId>req-id</RequestId></ResponseMetadata></GetTopicAttributesResponse>"#;

const FIFO_ATTRIBUTES: &str = r#"<GetTopicAttributesResponse xmlns="http://sns.amazonaws.com/doc/2010-03-31/">
<GetTopicAttributesResult><Attributes>
<entry><key>Owner</key><value>123456789012</value></entry>
<entry><key>FifoTopic</key><value>true</value></entry>
<entry><key>ContentBasedDeduplication</key><value>false</value></entry>
<entry><key>Policy</key><value>not json</value></entry>
</Attributes></GetTopicAttributesResult>
<ResponseMetadata><RequestId>req-id</RequestId></ResponseMetadata></GetTopicAttributesResponse>"#;

const TAGS: &str = r#"<ListTagsForResourceResponse xmlns="http://sns.amazonaws.com/doc/2010-03-31/">
<ListTagsForResourceResult><Tags>
<member><Key>team</Key><Value>ops</Value></member>
<member><Key>stage</Key><Value>beta</Value></member>
</Tags></ListTagsForResourceResult>
<ResponseMetadata><RequestId>req-id</RequestId></ResponseMetadata></ListTagsForResourceResponse>"#;

const PROTECTION: &str = r#"<GetDataProtectionPolicyResponse xmlns="http://sns.amazonaws.com/doc/2010-03-31/">
<GetDataProtectionPolicyResult><DataProtectionPolicy>{"Name":"pii"}</DataProtectionPolicy></GetDataProtectionPolicyResult>
<ResponseMetadata><RequestId>req-id</RequestId></ResponseMetadata></GetDataProtectionPolicyResponse>"#;

const DENIED: &str = r#"<ErrorResponse xmlns="http://sns.amazonaws.com/doc/2010-03-31/">
<Error><Type>Sender</Type><Code>AuthorizationError</Code><Message>User is not authorized to perform: SNS:ListTagsForResource</Message></Error>
<RequestId>req-id</RequestId></ErrorResponse>"#;

type Respond = fn(&str) -> (u16, &'static str);

/// A client in us-east-1 that answers each SNS request by its Action; it
/// records each method and body.
fn client(respond: Respond) -> (SnsClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        let action = body
            .split('&')
            .find_map(|pair| pair.strip_prefix("Action="))
            .unwrap_or_default()
            .to_string();
        log.lock()
            .unwrap()
            .push(format!("{} {action} {body}", request.method()));
        let (status, answer) = respond(&action);
        http::Response::builder()
            .status(status)
            .header("content-type", "text/xml")
            .body(answer)
            .unwrap()
    });
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_sns::config::SharedCredentialsProvider::new(
            aws_sdk_sns::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    let client = SnsClient::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-1",
        "123456789012",
    ));
    (client, seen)
}

fn answer(action: &str) -> (u16, &'static str) {
    match action {
        "GetTopicAttributes" => (200, ATTRIBUTES),
        "ListTagsForResource" => (200, TAGS),
        "GetDataProtectionPolicy" => (200, PROTECTION),
        _ => (400, DENIED),
    }
}

#[tokio::test]
async fn a_topic_page_reads_its_attributes_tags_and_data_protection_at_once() {
    let (sns, seen) = client(answer);
    let detail = sns.topic_details(TOPIC).await.unwrap();
    let attributes = detail.attributes.unwrap();
    // Indented JSON of the same document; key order is serde_json's.
    assert!(
        attributes.policy.contains("\n  \""),
        "{}",
        attributes.policy
    );
    let policy: serde_json::Value = serde_json::from_str(&attributes.policy).unwrap();
    assert_eq!(
        policy,
        serde_json::json!({"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sns:Publish"}]})
    );
    assert_eq!(
        attributes,
        TopicAttributes {
            display_name: "Alarms to Slack".into(),
            owner: "123456789012".into(),
            policy: attributes.policy.clone(),
            kms_key: "alias/aws/sns".into(),
            content_based_deduplication: None,
            delivery_policy: "{\n  \"http\": {\n    \"disableSubscriptionOverrides\": true\n  }\n}"
                .into(),
            delivery_logging: vec![DeliveryLogging {
                protocol: "AWS Lambda",
                success_role: "arn:aws:iam::123456789012:role/ok".into(),
                success_sample_rate: "25".into(),
                failure_role: String::new(),
            }],
        },
        "a Standard topic has no deduplication setting"
    );
    assert_eq!(detail.data_protection.unwrap(), "{\n  \"Name\": \"pii\"\n}");
    assert_eq!(
        detail.tags.unwrap(),
        [
            ("team".to_string(), "ops".to_string()),
            ("stage".to_string(), "beta".to_string())
        ]
    );
    let seen = seen.lock().unwrap().clone();
    let mut actions: Vec<&str> = seen
        .iter()
        .map(|r| r.split(' ').nth(1).unwrap_or_default())
        .collect();
    actions.sort();
    assert_eq!(
        actions,
        [
            "GetDataProtectionPolicy",
            "GetTopicAttributes",
            "ListTagsForResource"
        ]
    );
    assert!(seen.iter().all(|r| r.starts_with("POST ")));
    assert!(
        seen.iter().all(|r| r.contains("alarms")),
        "both read the topic: {seen:?}"
    );
}

#[tokio::test]
async fn a_fifo_topic_reads_its_deduplication_and_a_policy_that_is_not_json_stays() {
    let (sns, _) = client(|action| match action {
        "GetTopicAttributes" => (200, FIFO_ATTRIBUTES),
        other => answer(other),
    });
    let attributes = sns.topic_details(TOPIC).await.unwrap().attributes.unwrap();
    assert_eq!(attributes.content_based_deduplication, Some(false));
    assert_eq!(attributes.policy, "not json");
    assert_eq!(attributes.kms_key, "", "not encrypted");
    assert_eq!(attributes.display_name, "");
}

#[tokio::test]
async fn a_denied_part_fails_alone_and_a_foreign_topic_is_never_read() {
    let (sns, _) = client(|action| match action {
        "ListTagsForResource" => (400, DENIED),
        other => answer(other),
    });
    let detail = sns.topic_details(TOPIC).await.unwrap();
    let error = detail.tags.unwrap_err();
    assert!(
        error.contains("SNS ListTagsForResource") && error.contains("not authorized"),
        "{error}"
    );
    assert!(detail.attributes.is_ok(), "the attributes are read");

    let (sns, seen) = client(answer);
    let error = sns
        .topic_details("arn:aws:sns:eu-west-1:123456789012:alarms")
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("does not match the active Region"),
        "{error}"
    );
    assert!(seen.lock().unwrap().is_empty(), "no request");
}
