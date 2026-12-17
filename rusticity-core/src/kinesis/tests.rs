use crate::config::AwsConfig;
use crate::kinesis::{DataStream, StreamConsumer, StreamDetail, StreamShard};
use crate::policy::Statement;
use crate::KinesisClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const ORDERS: &str = "arn:aws:kinesis:us-east-2:123456789012:stream/orders";
const CLICKS: &str = "arn:aws:kinesis:us-east-2:123456789012:stream/clicks";

/// `orders` and `clicks`, over two pages.
fn streams(body: &str) -> String {
    if body.contains(r#""NextToken":"s2""#) {
        format!(
            r#"{{"StreamNames":["clicks"],"HasMoreStreams":false,"StreamSummaries":[{{"StreamName":"clicks","StreamARN":"{CLICKS}","StreamStatus":"CREATING","StreamModeDetails":{{"StreamMode":"ON_DEMAND"}},"StreamCreationTimestamp":1700003600}}]}}"#
        )
    } else {
        format!(
            r#"{{"StreamNames":["orders"],"HasMoreStreams":true,"NextToken":"s2","StreamSummaries":[{{"StreamName":"orders","StreamARN":"{ORDERS}","StreamStatus":"ACTIVE","StreamModeDetails":{{"StreamMode":"PROVISIONED"}},"StreamCreationTimestamp":1700000000}}]}}"#
        )
    }
}

fn summary() -> String {
    format!(
        r#"{{"StreamDescriptionSummary":{{"StreamName":"orders","StreamARN":"{ORDERS}","StreamStatus":"ACTIVE",
"StreamModeDetails":{{"StreamMode":"PROVISIONED"}},"RetentionPeriodHours":168,"StreamCreationTimestamp":1700000000,
"EnhancedMonitoring":[{{"ShardLevelMetrics":["IncomingBytes","OutgoingRecords"]}}],"EncryptionType":"KMS",
"KeyId":"alias/aws/kinesis","OpenShardCount":2,"ConsumerCount":1,"MaxRecordSizeInKiB":1024,"StreamId":"abc-123",
"WarmThroughput":{{"CurrentMiBps":10,"TargetMiBps":20}}}}}}"#
    )
}

fn shard(id: &str, parent: &str, end: &str) -> String {
    let parent = if parent.is_empty() {
        String::new()
    } else {
        format!(r#""ParentShardId":"{parent}","#)
    };
    let end = if end.is_empty() {
        String::new()
    } else {
        format!(r#","EndingSequenceNumber":"{end}""#)
    };
    format!(
        r#"{{"ShardId":"{id}",{parent}"HashKeyRange":{{"StartingHashKey":"0","EndingHashKey":"170141183460469231731687303715884105727"}},"SequenceNumberRange":{{"StartingSequenceNumber":"4959"{end}}}}}"#
    )
}

/// Three shards over two pages: a closed parent and two open children.
fn shards(body: &str) -> String {
    if body.contains(r#""NextToken":"h2""#) {
        format!(
            r#"{{"Shards":[{}]}}"#,
            shard("shardId-000000000002", "shardId-000000000000", "")
        )
    } else {
        format!(
            r#"{{"Shards":[{},{}],"NextToken":"h2"}}"#,
            shard("shardId-000000000001", "shardId-000000000000", ""),
            shard("shardId-000000000000", "", "4960")
        )
    }
}

fn consumers() -> String {
    format!(
        r#"{{"Consumers":[{{"ConsumerName":"analytics","ConsumerARN":"{ORDERS}/consumer/analytics:1700000000","ConsumerStatus":"ACTIVE","ConsumerCreationTimestamp":1700000000}}]}}"#
    )
}

fn tags() -> String {
    r#"{"Tags":[{"Key":"team","Value":"orders"},{"Key":"app","Value":"shop"}]}"#.into()
}

fn policy() -> String {
    let document = r#"{"Version":"2012-10-17","Statement":[{"Sid":"share","Effect":"Allow","Principal":{"AWS":["arn:aws:iam::210987654321:root"]},"Action":["kinesis:GetRecords","kinesis:ListShards"],"Resource":"*"}]}"#;
    serde_json::json!({ "Policy": document }).to_string()
}

fn denied(operation: &str) -> String {
    format!(
        r#"{{"__type":"AccessDeniedException","message":"User is not authorized to perform: kinesis:{operation}"}}"#
    )
}

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "ListStreams" => (200, streams(body)),
        "DescribeStreamSummary" => (200, summary()),
        "ListShards" => (200, shards(body)),
        "ListStreamConsumers" => (200, consumers()),
        "ListTagsForResource" => (200, tags()),
        "GetResourcePolicy" => (200, policy()),
        other => (400, denied(other)),
    }
}

/// A client in us-east-2 that answers each operation and body with
/// `respond`; it records each call as `operation body`.
fn client(respond: fn(&str, &str) -> (u16, String)) -> (KinesisClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("Kinesis_20131202."))
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(format!("{operation} {body}"));
        let (status, answer) = respond(&operation, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer)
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "123456789012");
    (KinesisClient::new(config), seen)
}

fn operations(seen: &[String]) -> Vec<&str> {
    let mut operations: Vec<&str> = seen
        .iter()
        .map(|c| c.split(' ').next().unwrap_or_default())
        .collect();
    operations.sort();
    operations
}

#[tokio::test]
async fn streams_are_every_page_by_name() {
    let (kinesis, seen) = client(answer);
    let streams = kinesis.list_streams().await.unwrap();
    assert_eq!(
        streams,
        [
            DataStream {
                name: "clicks".into(),
                arn: CLICKS.into(),
                status: "CREATING".into(),
                mode: "ON_DEMAND".into(),
                created: "2023-11-14 23:13:20 (UTC)".into(),
            },
            DataStream {
                name: "orders".into(),
                arn: ORDERS.into(),
                status: "ACTIVE".into(),
                mode: "PROVISIONED".into(),
                created: "2023-11-14 22:13:20 (UTC)".into(),
            },
        ]
    );
    let seen = seen.lock().unwrap().clone();
    assert_eq!(operations(&seen), ["ListStreams", "ListStreams"]);
    assert!(seen[0].contains(r#""Limit":100"#), "{seen:?}");
}

/// The page of the stream `arn`, then the own read of each of its tabs.
async fn with_tabs(kinesis: &KinesisClient, arn: &str) -> StreamDetail {
    let mut detail = kinesis.stream_details(arn).await.unwrap();
    detail.shards = Some(kinesis.shards(arn).await);
    detail.consumers = Some(kinesis.consumers(arn).await);
    detail.sharing = Some(kinesis.sharing(arn).await);
    detail.tags = Some(kinesis.tags(arn).await);
    detail
}

#[tokio::test]
async fn a_stream_page_reads_the_summary_and_each_tab_its_shards_consumers_and_tags() {
    let (kinesis, seen) = client(answer);
    let detail = kinesis.stream_details(ORDERS).await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the summary alone");
    assert_eq!((&detail.shards, &detail.tags), (&None, &None));
    let detail = with_tabs(&kinesis, ORDERS).await;
    assert_eq!(detail.stream.name, "orders");
    assert_eq!(detail.stream.mode, "PROVISIONED");
    assert_eq!(detail.retention_hours, 168);
    assert_eq!(detail.open_shards, 2);
    assert_eq!(detail.consumer_count, Some(1));
    assert_eq!(detail.encryption, "KMS");
    assert_eq!(detail.kms_key, "alias/aws/kinesis");
    assert_eq!(detail.shard_metrics, ["IncomingBytes", "OutgoingRecords"]);
    assert_eq!(detail.max_record_size_kib, Some(1024));
    assert_eq!(detail.stream_id, "abc-123");
    assert_eq!(detail.warm_throughput, Some((Some(10), Some(20))));
    assert_eq!(
        detail.sharing,
        Some(Ok(vec![Statement {
            sid: "share".into(),
            effect: "Allow".into(),
            principal: "AWS: arn:aws:iam::210987654321:root".into(),
            action: "kinesis:GetRecords, kinesis:ListShards".into(),
            resource: "*".into(),
            condition: String::new(),
        }]))
    );
    let shards = detail.shards.unwrap().unwrap();
    let ids: Vec<&str> = shards.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "shardId-000000000000",
            "shardId-000000000001",
            "shardId-000000000002"
        ],
        "every page, by ID"
    );
    assert_eq!(
        shards[0],
        StreamShard {
            id: "shardId-000000000000".into(),
            starting_hash_key: "0".into(),
            ending_hash_key: "170141183460469231731687303715884105727".into(),
            starting_sequence: "4959".into(),
            ending_sequence: "4960".into(),
            ..Default::default()
        }
    );
    assert_eq!(shards[2].parent, "shardId-000000000000");
    assert_eq!(
        detail.consumers,
        Some(Ok(vec![StreamConsumer {
            name: "analytics".into(),
            arn: format!("{ORDERS}/consumer/analytics:1700000000"),
            status: "ACTIVE".into(),
            created: "2023-11-14 22:13:20 (UTC)".into(),
        }]))
    );
    let tags = vec![
        ("app".into(), "shop".into()),
        ("team".into(), "orders".into()),
    ];
    assert_eq!(detail.tags, Some(Ok(tags)), "by key");

    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        operations(&seen),
        [
            "DescribeStreamSummary",
            "DescribeStreamSummary",
            "GetResourcePolicy",
            "ListShards",
            "ListShards",
            "ListStreamConsumers",
            "ListTagsForResource"
        ],
        "never a record"
    );
    let shard_calls: Vec<&String> = seen
        .iter()
        .filter(|c| c.starts_with("ListShards"))
        .collect();
    assert!(shard_calls[0].contains(ORDERS) && shard_calls[0].contains(r#""MaxResults":1000"#));
    assert!(
        !shard_calls[1].contains("StreamARN"),
        "a later page goes by its token alone: {shard_calls:?}"
    );
}

#[tokio::test]
async fn a_failed_section_keeps_the_rest_of_the_page() {
    let (kinesis, _) = client(|operation, body| match operation {
        "ListShards" | "ListStreamConsumers" | "ListTagsForResource" | "GetResourcePolicy" => {
            (400, denied(operation))
        }
        _ => answer(operation, body),
    });
    let detail = with_tabs(&kinesis, ORDERS).await;
    assert_eq!(detail.open_shards, 2, "the details stay");
    for (error, call) in [
        (detail.shards.unwrap().unwrap_err(), "ListShards"),
        (
            detail.consumers.unwrap().unwrap_err(),
            "ListStreamConsumers",
        ),
        (detail.tags.unwrap().unwrap_err(), "ListTagsForResource"),
        (detail.sharing.unwrap().unwrap_err(), "GetResourcePolicy"),
    ] {
        assert!(error.starts_with(&format!("Kinesis {call}")), "{error}");
    }
}

#[tokio::test]
async fn a_repeated_shard_token_stops_the_shards_read() {
    let (kinesis, seen) = client(|operation, body| match operation {
        "ListShards" => (
            200,
            format!(
                r#"{{"Shards":[{}],"NextToken":"same"}}"#,
                shard("shardId-000000000000", "", "")
            ),
        ),
        _ => answer(operation, body),
    });
    let error = kinesis.shards(ORDERS).await.unwrap_err();
    assert!(error.contains("repeated pagination token"), "{error}");
    let calls = seen.lock().unwrap().clone();
    let pages = calls.iter().filter(|c| c.starts_with("ListShards")).count();
    assert_eq!(pages, 2, "{calls:?}");
}

#[tokio::test]
async fn a_denied_or_missing_read_fails_and_says_why() {
    let (kinesis, _) = client(|operation, _| (400, denied(operation)));
    let error = kinesis.list_streams().await.unwrap_err().to_string();
    let named = error.starts_with("Kinesis ListStreams");
    assert!(named && error.contains("not authorized"), "{error}");
    let error = kinesis.stream_details(ORDERS).await.unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("Kinesis DescribeStreamSummary"),
        "{error}"
    );

    let (kinesis, _) = client(|operation, body| match operation {
        "DescribeStreamSummary" => (200, "{}".into()),
        _ => answer(operation, body),
    });
    let error = kinesis.stream_details(ORDERS).await.unwrap_err();
    let gone = format!("Kinesis data stream not found or not accessible: {ORDERS}");
    assert_eq!(error.to_string(), gone);
}
