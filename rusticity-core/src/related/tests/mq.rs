//! Related resources of an Amazon MQ broker: its network, KMS key and the
//! log groups it writes to, from DescribeBroker only.
use super::*;

const BROKER: &str = "arn:aws:mq:us-east-1:123456789012:broker:orders:b-1234";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/k-1";

async fn discover_with(status: u16, answer: String) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        log.lock()
            .unwrap()
            .push(format!("{} {}", request.method(), request.uri().path()));
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .header("x-amzn-errortype", "ForbiddenException")
            .body(answer.clone().into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(BROKER).unwrap();
    assert_eq!(source.kind, ResourceKind::MqBroker);
    assert_eq!(source.id, "b-1234");
    let (tx, mut rx) = mpsc::channel(32);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

#[test]
fn brokers_have_related_resources() {
    assert!(supported(ResourceKind::MqBroker));
}

#[tokio::test]
async fn a_broker_names_its_network_key_and_log_groups_and_only_describes() {
    let answer = format!(
        r#"{{"brokerId":"b-1234","brokerName":"orders","brokerArn":"{BROKER}",
"subnetIds":["subnet-1"],"securityGroups":["sg-1"],
"encryptionOptions":{{"kmsKeyId":"{KEY}","useAwsOwnedKey":false}},
"logs":{{"general":true,"generalLogGroup":"/aws/amazonmq/broker/b-1234/general","audit":false}}}}"#
    );
    let (resources, warnings, seen) = discover_with(200, answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let mut found: Vec<(ResourceKind, String)> =
        resources.iter().map(|r| (r.kind, r.arn.clone())).collect();
    found.sort();
    let mut expected = vec![
        (
            ResourceKind::Subnet,
            "arn:aws:ec2:us-east-1:123456789012:subnet/subnet-1".to_string(),
        ),
        (
            ResourceKind::SecurityGroup,
            "arn:aws:ec2:us-east-1:123456789012:security-group/sg-1".to_string(),
        ),
        (ResourceKind::Key, KEY.to_string()),
        (
            ResourceKind::LogGroup,
            "arn:aws:logs:us-east-1:123456789012:log-group:/aws/amazonmq/broker/b-1234/general"
                .to_string(),
        ),
    ];
    expected.sort();
    assert_eq!(found, expected, "no audit log group: audit logs are off");
    assert_eq!(seen, ["GET /v1/brokers/b-1234"], "read-only");
}

#[tokio::test]
async fn a_denied_describe_is_a_warning_not_a_result() {
    let (resources, warnings, _) = discover_with(
        403,
        r#"{"__type":"ForbiddenException","message":"not authorized"}"#.into(),
    )
    .await;
    assert!(
        resources.is_empty() && !warnings.is_empty(),
        "{resources:?}"
    );
}
