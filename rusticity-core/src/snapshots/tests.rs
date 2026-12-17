use crate::config::AwsConfig;
use crate::snapshots::SnapshotClient;
use aws_smithy_http_client::test_util::infallible_client_fn;

const NS: &str = r#"xmlns="http://ec2.amazonaws.com/doc/2016-11-15/""#;
const DENIED: &str = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>You are not authorized to perform this operation.</Message></Error></Errors><RequestID>1</RequestID></Response>";

fn snapshots(body: &str) -> String {
    let data = "<item><snapshotId>snap-0data</snapshotId><volumeId>vol-0data</volumeId><status>completed</status>\
<startTime>2023-11-14T22:13:20.000Z</startTime><progress>100%</progress><ownerId>123456789012</ownerId>\
<volumeSize>100</volumeSize><description>nightly</description><encrypted>true</encrypted>\
<kmsKeyId>arn:aws:kms:us-east-2:123456789012:key/k1</kmsKeyId><storageTier>standard</storageTier>\
<fullSnapshotSizeInBytes>5368709120</fullSnapshotSizeInBytes>\
<tagSet><item><key>Name</key><value>data</value></item></tagSet></item>";
    let bare = "<item><snapshotId>snap-0bare</snapshotId><status>pending</status></item>";
    if body.contains("NextToken=s2") {
        format!("<DescribeSnapshotsResponse {NS}><snapshotSet>{bare}</snapshotSet></DescribeSnapshotsResponse>")
    } else if body.contains("SnapshotId.1=snap-0data") {
        format!("<DescribeSnapshotsResponse {NS}><snapshotSet>{data}</snapshotSet></DescribeSnapshotsResponse>")
    } else {
        format!("<DescribeSnapshotsResponse {NS}><snapshotSet>{data}</snapshotSet><nextToken>s2</nextToken></DescribeSnapshotsResponse>")
    }
}

const PERMISSIONS: &str = "<DescribeSnapshotAttributeResponse xmlns=\"http://ec2.amazonaws.com/doc/2016-11-15/\"><snapshotId>snap-0data</snapshotId>\
<createVolumePermission><item><userId>210987654321</userId></item><item><group>all</group></item></createVolumePermission></DescribeSnapshotAttributeResponse>";

fn action(body: &str) -> &str {
    body.split('&')
        .find_map(|p| p.strip_prefix("Action="))
        .unwrap_or_default()
}

fn client(respond: fn(&str) -> (u16, String)) -> SnapshotClient {
    let http = infallible_client_fn(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        let (status, answer) = respond(&body);
        http::Response::builder()
            .status(status)
            .header("content-type", "text/xml")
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
    SnapshotClient::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-2",
        "123456789012",
    ))
}

fn answer(body: &str) -> (u16, String) {
    match action(body) {
        "DescribeSnapshots" => (200, snapshots(body)),
        "DescribeSnapshotAttribute" => (200, PERMISSIONS.into()),
        _ => (403, DENIED.into()),
    }
}

fn permissions_denied(body: &str) -> (u16, String) {
    match action(body) {
        "DescribeSnapshots" => (200, snapshots(body)),
        _ => (403, DENIED.into()),
    }
}

#[tokio::test]
async fn the_list_reads_every_page_of_the_snapshots_the_account_owns() {
    let list = Box::pin(client(answer).list_snapshots()).await.unwrap();
    let ids: Vec<&str> = list.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["snap-0bare", "snap-0data"]);
    let data = &list[1];
    assert_eq!(data.name, "data");
    assert_eq!(data.arn, "arn:aws:ec2:us-east-2::snapshot/snap-0data");
    assert_eq!(data.full_size, Some(5_368_709_120));
    assert_eq!(data.volume_size, Some(100));
    assert_eq!(data.tier, "standard");
    assert_eq!(data.state, "completed");
    assert_eq!(data.started, "2023-11-14 22:13:20 (UTC)");
    assert_eq!(data.progress, "100%");
    assert_eq!(data.encrypted, Some(true));
    assert_eq!(data.volume, "vol-0data");
    assert_eq!(list[0].full_size, None);
}

#[tokio::test]
async fn the_page_reads_the_snapshot_and_its_tab_who_may_create_a_volume_from_it() {
    let snapshots = client(answer);
    let detail = Box::pin(snapshots.snapshot_details("snap-0data"))
        .await
        .unwrap();
    assert_eq!(detail.snapshot.id, "snap-0data");
    assert_eq!(detail.permissions, None, "read by its tab");
    let rows: Vec<(String, String)> = Box::pin(snapshots.permissions("snap-0data"))
        .await
        .unwrap()
        .into_iter()
        .map(|p| (p.kind, p.value))
        .collect();
    assert_eq!(
        rows,
        [
            ("Account ID".to_string(), "210987654321".to_string()),
            ("Group".to_string(), "all".to_string())
        ]
    );
}

#[tokio::test]
async fn a_failed_permissions_read_leaves_the_snapshot_and_says_why() {
    let snapshots = client(permissions_denied);
    let detail = Box::pin(snapshots.snapshot_details("snap-0data"))
        .await
        .unwrap();
    assert_eq!(detail.snapshot.id, "snap-0data");
    let error = Box::pin(snapshots.permissions("snap-0data"))
        .await
        .unwrap_err();
    assert!(error.contains("EC2 DescribeSnapshotAttribute"), "{error}");
}
