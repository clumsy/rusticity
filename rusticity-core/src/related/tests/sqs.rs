//! Related resources of an SQS queue whose KMS key is named by alias, as
//! `alias/aws/sqs` for the AWS managed key: KMS DescribeKey names the key.
use super::*;

const KEY_ARN: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";
const DLQ: &str = "arn:aws:sqs:us-east-1:123456789012:my-dlq";

/// Discover what `my-queue` names, its key given as `key` and DescribeKey
/// answered with `describe_key`; every operation called, in order.
async fn discover_with(
    key: &'static str,
    describe_key: (u16, &'static str),
) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let config = test_config(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap())
            .unwrap()
            .to_string();
        seen.lock().unwrap().push(if target.is_empty() {
            request.uri().path().to_string()
        } else {
            target.clone()
        });
        let (status, answer) = match target.as_str() {
            "AmazonSQS.GetQueueUrl" => (
                200,
                r#"{"QueueUrl":"https://sqs.us-east-1.amazonaws.com/123456789012/my-queue"}"#
                    .to_string(),
            ),
            "AmazonSQS.GetQueueAttributes" => (
                200,
                format!(
                    r#"{{"Attributes":{{"QueueArn":"arn:aws:sqs:us-east-1:123456789012:my-queue","RedrivePolicy":"{{\"deadLetterTargetArn\":\"{DLQ}\",\"maxReceiveCount\":\"3\"}}","KmsMasterKeyId":"{key}"}}}}"#
                ),
            ),
            "TrentService.DescribeKey" => (describe_key.0, describe_key.1.to_string()),
            // Lambda event source mappings: none.
            _ if body.is_empty() => (200, r#"{"EventSourceMappings":[]}"#.to_string()),
            _ => (400, r#"{"__type":"UnexpectedCall"}"#.to_string()),
        };
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn("arn:aws:sqs:us-east-1:123456789012:my-queue").unwrap();
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let calls = calls.lock().unwrap().clone();
    (resources, warnings, calls)
}

#[tokio::test]
async fn a_queue_key_named_by_alias_opens_that_key() {
    let (resources, warnings, calls) = discover_with(
        "alias/aws/sqs",
        (
            200,
            r#"{"KeyMetadata":{"KeyId":"1234abcd-12ab-34cd-56ef-1234567890ab","Arn":"arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab"}}"#,
        ),
    )
    .await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let key = resources
        .iter()
        .find(|r| r.kind == ResourceKind::Key)
        .expect("the key");
    assert_eq!(key.arn, KEY_ARN);
    assert_eq!(key.name, "alias/aws/sqs");
    assert!(resources
        .iter()
        .any(|r| r.kind == ResourceKind::Queue && r.id == "my-dlq"));
    assert!(
        calls.iter().any(|c| c == "TrentService.DescribeKey"),
        "{calls:?}"
    );
}

#[tokio::test]
async fn a_key_arn_needs_no_kms_call() {
    let (resources, _, calls) = discover_with(KEY_ARN, (400, r#"{"__type":"Unexpected"}"#)).await;
    assert!(resources
        .iter()
        .any(|r| r.kind == ResourceKind::Key && r.arn == KEY_ARN));
    assert!(
        !calls.iter().any(|c| c == "TrentService.DescribeKey"),
        "{calls:?}"
    );
}

#[tokio::test]
async fn a_key_that_cannot_be_read_leaves_the_other_resources() {
    let (resources, warnings, _) = discover_with(
        "alias/team",
        (
            400,
            r#"{"__type":"AccessDeniedException","message":"User is not authorized to perform: kms:DescribeKey"}"#,
        ),
    )
    .await;
    assert!(!resources.iter().any(|r| r.kind == ResourceKind::Key));
    assert!(
        resources
            .iter()
            .any(|r| r.kind == ResourceKind::Queue && r.id == "my-dlq"),
        "the dead-letter queue stays"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("DescribeKey") && w.contains("not authorized")),
        "{warnings:?}"
    );
}
