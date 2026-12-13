//! Related resources of a Firehose stream: its KMS key, its source and each
//! destination's role and bucket.
use super::*;

const STREAM: &str = "arn:aws:firehose:us-east-1:123456789012:deliverystream/orders-to-s3";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";

async fn discover_with(respond: fn(&str) -> (u16, String)) -> (Vec<Resource>, Vec<String>) {
    let config = test_config(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let (status, answer) = respond(&target);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(STREAM).unwrap();
    assert_eq!(source.kind, ResourceKind::DeliveryStream);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    (resources, warnings)
}

fn stream(_: &str) -> (u16, String) {
    (
        200,
        format!(
            r#"{{"DeliveryStreamDescription":{{"DeliveryStreamName":"orders-to-s3","DeliveryStreamARN":"{STREAM}",
"DeliveryStreamStatus":"ACTIVE","DeliveryStreamType":"KinesisStreamAsSource","VersionId":"1",
"DeliveryStreamEncryptionConfiguration":{{"KeyType":"CUSTOMER_MANAGED_CMK","KeyARN":"{KEY}","Status":"ENABLED"}},
"Source":{{"KinesisStreamSourceDescription":{{"KinesisStreamARN":"arn:aws:kinesis:us-east-1:123456789012:stream/orders"}}}},
"Destinations":[
 {{"DestinationId":"d1","ExtendedS3DestinationDescription":{{"RoleARN":"arn:aws:iam::123456789012:role/write","BucketARN":"arn:aws:s3:::orders-archive",
   "BufferingHints":{{"SizeInMBs":5,"IntervalInSeconds":300}},"CompressionFormat":"GZIP","EncryptionConfiguration":{{"NoEncryptionConfig":"NoEncryption"}}}}}},
 {{"DestinationId":"d2","SplunkDestinationDescription":{{"HECEndpoint":"https://splunk.example.com:8088","HECToken":"hunter2"}}}},
 {{"DestinationId":"d3","ExtendedS3DestinationDescription":{{"RoleARN":"arn:aws:iam::123456789012:role/write","BucketARN":"arn:aws:s3:::orders-copy",
   "BufferingHints":{{"SizeInMBs":5,"IntervalInSeconds":300}},"CompressionFormat":"GZIP","EncryptionConfiguration":{{"NoEncryptionConfig":"NoEncryption"}}}}}}
],"HasMoreDestinations":false}}}}"#
        ),
    )
}

#[test]
fn firehose_streams_have_related_resources() {
    assert!(supported(ResourceKind::DeliveryStream));
}

#[tokio::test]
async fn a_stream_names_its_key_source_roles_and_buckets_once_each() {
    let (resources, warnings) = discover_with(stream).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
            (ResourceKind::DataStream, "orders"),
            (ResourceKind::Role, "write"),
            (ResourceKind::Bucket, "orders-archive"),
            (ResourceKind::Bucket, "orders-copy"),
        ],
        "the one role once; Splunk is no AWS resource"
    );
    assert!(
        !format!("{resources:?}").contains("hunter2"),
        "never a token"
    );
}

#[tokio::test]
async fn a_stream_that_is_gone_warns() {
    let (resources, warnings) = discover_with(|_| {
        (
            400,
            r#"{"__type":"ResourceNotFoundException","message":"not found"}"#.into(),
        )
    })
    .await;
    assert!(resources.is_empty());
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("DescribeDeliveryStream")),
        "{warnings:?}"
    );
}
