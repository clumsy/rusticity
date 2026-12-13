//! Related resources of a data stream: its KMS key and the Lambda functions
//! that read it. Never a record.
use super::*;

const STREAM: &str = "arn:aws:kinesis:us-east-1:123456789012:stream/orders";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";
const WORKER: &str = "arn:aws:lambda:us-east-1:123456789012:function:orders-worker";
const AUDIT: &str = "arn:aws:lambda:us-east-1:123456789012:function:orders-audit";

/// `respond(target or path, body)`; every call as `target-or-path body`.
async fn discover_with(
    arn: &str,
    respond: fn(&str, &str) -> (u16, String),
) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let config = test_config(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .map(str::to_string)
            .unwrap_or_else(|| request.uri().to_string());
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap()
            .to_string();
        seen.lock().unwrap().push(format!("{target} {body}"));
        let (status, answer) = respond(&target, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(arn).unwrap();
    assert_eq!(source.kind, ResourceKind::DataStream);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let calls = calls.lock().unwrap().clone();
    (resources, warnings, calls)
}

fn answer(target: &str, _body: &str) -> (u16, String) {
    match target {
        "Kinesis_20131202.DescribeStreamSummary" => (
            200,
            format!(
                r#"{{"StreamDescriptionSummary":{{"StreamName":"orders","StreamARN":"{STREAM}","StreamStatus":"ACTIVE",
"RetentionPeriodHours":24,"StreamCreationTimestamp":1700000000,"EnhancedMonitoring":[],"OpenShardCount":1,
"EncryptionType":"KMS","KeyId":"{KEY}"}}}}"#
            ),
        ),
        path if path.contains("/event-source-mappings") => (
            200,
            format!(
                r#"{{"EventSourceMappings":[{{"UUID":"1","EventSourceArn":"{STREAM}","FunctionArn":"{WORKER}"}},
{{"UUID":"2","EventSourceArn":"{STREAM}","FunctionArn":"{AUDIT}"}},{{"UUID":"3","EventSourceArn":"{STREAM}","FunctionArn":"{WORKER}"}}]}}"#
            ),
        ),
        other => (
            400,
            format!(r#"{{"__type":"AccessDeniedException","message":"not authorized: {other}"}}"#),
        ),
    }
}

#[test]
fn data_streams_have_related_resources() {
    assert!(supported(ResourceKind::DataStream));
}

#[tokio::test]
async fn a_stream_names_its_key_and_each_function_that_reads_it_once() {
    let (resources, warnings, calls) = discover_with(STREAM, answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> =
        resources.iter().map(|r| (r.kind, r.arn.as_str())).collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Key, KEY),
            (ResourceKind::Function, WORKER),
            (ResourceKind::Function, AUDIT),
        ]
    );
    let lambda = calls
        .iter()
        .find(|c| c.contains("event-source-mappings"))
        .unwrap();
    assert!(
        lambda.contains("EventSourceArn=arn%3Aaws%3Akinesis"),
        "{lambda}"
    );
    assert!(
        calls
            .iter()
            .all(|c| !c.contains("GetRecords") && !c.contains("GetShardIterator")),
        "never a record: {calls:?}"
    );
}

#[tokio::test]
async fn a_consumer_arn_reads_its_stream() {
    let consumer = format!("{STREAM}/consumer/analytics:1700000000");
    let (resources, _, calls) = discover_with(&consumer, answer).await;
    assert_eq!(resources.len(), 3, "{resources:?}");
    let describe = calls
        .iter()
        .find(|c| c.contains("DescribeStreamSummary"))
        .unwrap();
    assert!(
        describe.contains(&format!(r#""StreamARN":"{STREAM}""#)),
        "{describe}"
    );
}

#[tokio::test]
async fn a_denied_read_warns() {
    let (resources, warnings, _) = discover_with(STREAM, |target, body| match target {
        "Kinesis_20131202.DescribeStreamSummary" => (
            400,
            r#"{"__type":"AccessDeniedException","message":"not authorized: kinesis:DescribeStreamSummary"}"#.into(),
        ),
        other => answer(other, body),
    })
    .await;
    assert!(resources.is_empty());
    assert!(
        warnings.iter().any(|w| w.contains("DescribeStreamSummary")),
        "{warnings:?}"
    );
}
