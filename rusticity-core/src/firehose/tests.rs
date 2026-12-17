use crate::config::AwsConfig;
use crate::firehose::{Destination, FirehoseStream};
use crate::FirehoseClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const ORDERS: &str = "arn:aws:firehose:us-east-2:123456789012:deliverystream/orders-to-s3";
const SOURCE: &str = "arn:aws:kinesis:us-east-2:123456789012:stream/orders";

fn description(name: &str) -> String {
    match name {
        "orders-to-s3" => format!(
            r#"{{"DeliveryStreamDescription":{{"DeliveryStreamName":"orders-to-s3","DeliveryStreamARN":"{ORDERS}",
"DeliveryStreamStatus":"ACTIVE","DeliveryStreamType":"KinesisStreamAsSource","VersionId":"3",
"CreateTimestamp":1700000000,"LastUpdateTimestamp":1700003600,
"DeliveryStreamEncryptionConfiguration":{{"KeyType":"CUSTOMER_MANAGED_CMK","KeyARN":"arn:aws:kms:us-east-2:123456789012:key/k1","Status":"ENABLED"}},
"Source":{{"KinesisStreamSourceDescription":{{"KinesisStreamARN":"{SOURCE}","RoleARN":"arn:aws:iam::123456789012:role/read"}}}},
"Destinations":[{{"DestinationId":"destinationId-000000000001","ExtendedS3DestinationDescription":{{
"RoleARN":"arn:aws:iam::123456789012:role/write","BucketARN":"arn:aws:s3:::orders-archive",
"BufferingHints":{{"SizeInMBs":5,"IntervalInSeconds":300}},"CompressionFormat":"GZIP",
"EncryptionConfiguration":{{"NoEncryptionConfig":"NoEncryption"}},"Prefix":"orders/","ErrorOutputPrefix":"errors/",
"DynamicPartitioningConfiguration":{{"Enabled":false}},"S3BackupMode":"Disabled",
"ProcessingConfiguration":{{"Enabled":true,"Processors":[{{"Type":"Lambda","Parameters":[{{"ParameterName":"LambdaArn","ParameterValue":"arn:aws:lambda:us-east-2:123456789012:function:enrich"}}]}}]}},
"CloudWatchLoggingOptions":{{"Enabled":true}}}}}}],"HasMoreDestinations":false}}}}"#
        ),
        "clicks-to-http" => r#"{"DeliveryStreamDescription":{"DeliveryStreamName":"clicks-to-http",
"DeliveryStreamARN":"arn:aws:firehose:us-east-2:123456789012:deliverystream/clicks-to-http",
"DeliveryStreamStatus":"CREATING_FAILED","DeliveryStreamType":"DirectPut","VersionId":"1",
"CreateTimestamp":1700007200,"FailureDescription":{"Type":"UNKNOWN_ERROR","Details":"Endpoint unreachable"},
"Destinations":[{"DestinationId":"destinationId-000000000001","HttpEndpointDestinationDescription":{
"EndpointConfiguration":{"Url":"https://hooks.example.com/ingest?key=secret"},
"RoleARN":"arn:aws:iam::123456789012:role/http"}},
{"DestinationId":"destinationId-000000000002","SplunkDestinationDescription":{
"HECEndpoint":"https://splunk.example.com:8088","HECToken":"hunter2"}}],"HasMoreDestinations":false}}"#
            .into(),
        _ => r#"{"__type":"ResourceNotFoundException","message":"Firehose gone not found"}"#.into(),
    }
}

/// `orders-to-s3`, then `clicks-to-http` on the second page.
fn names(body: &str) -> String {
    if body.contains("ExclusiveStartDeliveryStreamName") {
        r#"{"DeliveryStreamNames":["clicks-to-http"],"HasMoreDeliveryStreams":false}"#.into()
    } else {
        r#"{"DeliveryStreamNames":["orders-to-s3"],"HasMoreDeliveryStreams":true}"#.into()
    }
}

fn denied(operation: &str) -> (u16, String) {
    (
        400,
        format!(
            r#"{{"__type":"AccessDeniedException","message":"User is not authorized to perform: firehose:{operation}"}}"#
        ),
    )
}

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "ListDeliveryStreams" => (200, names(body)),
        "DescribeDeliveryStream" if body.contains("gone") => (400, description("gone")),
        "DescribeDeliveryStream" => {
            let name = if body.contains("orders-to-s3") { "orders-to-s3" } else { "clicks-to-http" };
            (200, description(name))
        }
        "ListTagsForDeliveryStream" => (
            200,
            r#"{"Tags":[{"Key":"team","Value":"data"},{"Key":"app","Value":"shop"}],"HasMoreTags":false}"#.into(),
        ),
        other => denied(other),
    }
}

/// A client in us-east-2 that answers each operation and body with
/// `respond`; it records each call as `operation body`.
fn client(respond: fn(&str, &str) -> (u16, String)) -> (FirehoseClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("Firehose_20150804."))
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
    (FirehoseClient::new(config), seen)
}

fn expected_orders() -> FirehoseStream {
    FirehoseStream {
        name: "orders-to-s3".into(),
        arn: ORDERS.into(),
        status: "ACTIVE".into(),
        stream_type: "KinesisStreamAsSource".into(),
        source: SOURCE.into(),
        destinations: vec![Destination {
            id: "destinationId-000000000001".into(),
            kind: "Amazon S3".into(),
            target: "arn:aws:s3:::orders-archive".into(),
            role_arn: "arn:aws:iam::123456789012:role/write".into(),
            prefix: "orders/".into(),
            error_output_prefix: "errors/".into(),
            buffer_size_mib: Some(5),
            buffer_interval_seconds: Some(300),
            compression: "GZIP".into(),
            s3_encryption: "-".into(),
            dynamic_partitioning: Some(false),
            backup_mode: "Disabled".into(),
            error_logging: Some(true),
            transformation: Some(true),
            lambda_function: "arn:aws:lambda:us-east-2:123456789012:function:enrich".into(),
            ..Default::default()
        }],
        encryption: "CUSTOMER_MANAGED_CMK".into(),
        kms_key: "arn:aws:kms:us-east-2:123456789012:key/k1".into(),
        created: "2023-11-14 22:13:20 (UTC)".into(),
        updated: "2023-11-14 23:13:20 (UTC)".into(),
        failure: String::new(),
    }
}

#[tokio::test]
async fn streams_are_every_page_each_described_by_name() {
    let (firehose, seen) = client(answer);
    let streams = firehose.list_streams().await.unwrap();
    let names: Vec<&str> = streams.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["clicks-to-http", "orders-to-s3"]);
    assert_eq!(streams[1], expected_orders());
    let clicks = &streams[0];
    assert_eq!(clicks.source, "", "Direct PUT");
    assert_eq!(clicks.failure, "Endpoint unreachable");
    assert_eq!(clicks.encryption, "", "off");
    assert_eq!(
        clicks.destinations,
        [
            Destination {
                id: "destinationId-000000000001".into(),
                kind: "HTTP endpoint".into(),
                target: "https://hooks.example.com/ingest".into(),
                role_arn: "arn:aws:iam::123456789012:role/http".into(),
                ..Default::default()
            },
            Destination {
                id: "destinationId-000000000002".into(),
                kind: "Splunk".into(),
                target: "https://splunk.example.com:8088".into(),
                role_arn: String::new(),
                ..Default::default()
            },
        ]
    );
    let shown = format!("{streams:?}");
    assert!(
        !shown.contains("secret") && !shown.contains("hunter2"),
        "never a key or token"
    );
    let seen = seen.lock().unwrap().clone();
    let pages: Vec<&String> = seen
        .iter()
        .filter(|c| c.starts_with("ListDeliveryStreams"))
        .collect();
    assert_eq!(pages.len(), 2, "{seen:?}");
    assert!(
        pages[1].contains(r#""ExclusiveStartDeliveryStreamName":"orders-to-s3""#),
        "the next page after the last name: {pages:?}"
    );
}

#[tokio::test]
async fn a_stream_page_reads_the_stream_again_and_its_tab_its_tags() {
    let (firehose, seen) = client(answer);
    let detail = firehose.stream_details("orders-to-s3").await.unwrap();
    assert_eq!(detail.stream, expected_orders());
    assert_eq!(detail.tags, None, "read by its tab");
    let tags = vec![
        ("app".into(), "shop".into()),
        ("team".into(), "data".into()),
    ];
    assert_eq!(firehose.tags("orders-to-s3").await, Ok(tags), "by key");
    let seen = seen.lock().unwrap().clone();
    let mut operations: Vec<&str> = seen.iter().map(|c| c.split(' ').next().unwrap()).collect();
    operations.sort();
    assert_eq!(
        operations,
        ["DescribeDeliveryStream", "ListTagsForDeliveryStream"],
        "never a record"
    );
}

#[tokio::test]
async fn failed_tags_keep_the_page_and_a_missing_or_denied_stream_fails() {
    let (firehose, _) = client(|operation, body| match operation {
        "ListTagsForDeliveryStream" => denied(operation),
        _ => answer(operation, body),
    });
    let detail = firehose.stream_details("orders-to-s3").await.unwrap();
    assert_eq!(detail.stream.name, "orders-to-s3", "the rest stays");
    let error = firehose.tags("orders-to-s3").await.unwrap_err();
    assert!(
        error.starts_with("Firehose ListTagsForDeliveryStream"),
        "{error}"
    );

    let (firehose, _) = client(answer);
    let error = firehose
        .stream_details("gone")
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("Firehose DescribeDeliveryStream"),
        "{error}"
    );

    let (firehose, _) = client(|operation, _| denied(operation));
    let error = firehose.list_streams().await.unwrap_err().to_string();
    assert!(error.starts_with("Firehose ListDeliveryStreams"), "{error}");
    assert!(error.contains("not authorized"), "{error}");
}
