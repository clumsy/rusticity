use crate::config::AwsConfig;
use crate::ebs::{Volume, VolumeAttachment, VolumeHealth};
use crate::EbsClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const NS: &str = r#"xmlns="http://ec2.amazonaws.com/doc/2016-11-15/""#;
const DENIED: &str = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>You are not authorized to perform this operation.</Message></Error></Errors><RequestID>1</RequestID></Response>";

/// `vol-0data`, attached and named `data`, then `vol-0spare` on the second
/// page, unattached and unnamed.
fn volumes(body: &str) -> String {
    let data = "<item><volumeId>vol-0data</volumeId><size>100</size><snapshotId>snap-0base</snapshotId>\
<availabilityZone>us-east-2a</availabilityZone><status>in-use</status><createTime>2023-11-14T22:13:20.000Z</createTime>\
<attachmentSet><item><volumeId>vol-0data</volumeId><instanceId>i-0web</instanceId><device>/dev/xvdf</device>\
<status>attached</status><attachTime>2023-11-14T23:13:20.000Z</attachTime><deleteOnTermination>false</deleteOnTermination></item></attachmentSet>\
<tagSet><item><key>team</key><value>web</value></item><item><key>Name</key><value>data</value></item></tagSet>\
<volumeType>gp3</volumeType><iops>3000</iops><throughput>125</throughput><encrypted>true</encrypted>\
<kmsKeyId>arn:aws:kms:us-east-2:123456789012:key/k1</kmsKeyId><multiAttachEnabled>false</multiAttachEnabled></item>";
    let spare = "<item><volumeId>vol-0spare</volumeId><size>8</size><availabilityZone>us-east-2b</availabilityZone>\
<status>available</status><createTime>2023-11-15T22:13:20.000Z</createTime><attachmentSet/>\
<volumeType>gp2</volumeType><iops>100</iops><encrypted>false</encrypted></item>";
    if body.contains("NextToken=v2") {
        format!("<DescribeVolumesResponse {NS}><volumeSet>{spare}</volumeSet></DescribeVolumesResponse>")
    } else if body.contains("VolumeId.1=vol-0data") {
        format!(
            "<DescribeVolumesResponse {NS}><volumeSet>{data}</volumeSet></DescribeVolumesResponse>"
        )
    } else {
        format!("<DescribeVolumesResponse {NS}><volumeSet>{data}</volumeSet><nextToken>v2</nextToken></DescribeVolumesResponse>")
    }
}

fn status() -> String {
    format!(
        "<DescribeVolumeStatusResponse {NS}><volumeStatusSet><item><volumeId>vol-0data</volumeId>\
<availabilityZone>us-east-2a</availabilityZone><volumeStatus><status>ok</status><details>\
<item><name>io-enabled</name><status>passed</status></item><item><name>io-performance</name><status>not-applicable</status></item>\
</details></volumeStatus></item></volumeStatusSet></DescribeVolumeStatusResponse>"
    )
}

fn action(body: &str) -> &str {
    body.split('&')
        .find_map(|p| p.strip_prefix("Action="))
        .unwrap_or_default()
}

fn answer(body: &str) -> (u16, String) {
    match action(body) {
        "DescribeVolumes" => (200, volumes(body)),
        "DescribeVolumeStatus" => (200, status()),
        _ => (403, DENIED.into()),
    }
}

/// A client in us-east-2 that answers each request body with `respond`; it
/// records each body.
fn client(respond: fn(&str) -> (u16, String)) -> (EbsClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(body.clone());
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "123456789012");
    (EbsClient::new(config), seen)
}

fn expected_data() -> Volume {
    Volume {
        id: "vol-0data".into(),
        name: "data".into(),
        arn: "arn:aws:ec2:us-east-2:123456789012:volume/vol-0data".into(),
        volume_type: "gp3".into(),
        size: Some(100),
        iops: Some(3000),
        throughput: Some(125),
        state: "in-use".into(),
        zone: "us-east-2a".into(),
        created: "2023-11-14 22:13:20 (UTC)".into(),
        encrypted: Some(true),
        kms_key: "arn:aws:kms:us-east-2:123456789012:key/k1".into(),
        snapshot: "snap-0base".into(),
        multi_attach: Some(false),
        attachments: vec![VolumeAttachment {
            instance: "i-0web".into(),
            device: "/dev/xvdf".into(),
            state: "attached".into(),
            attached: "2023-11-14 23:13:20 (UTC)".into(),
            delete_on_termination: Some(false),
        }],
        tags: vec![
            ("Name".into(), "data".into()),
            ("team".into(), "web".into()),
        ],
    }
}

#[tokio::test]
async fn volumes_are_every_page_by_name_then_id() {
    let (ebs, seen) = client(answer);
    let volumes = ebs.list_volumes().await.unwrap();
    let ids: Vec<&str> = volumes.iter().map(|v| v.id.as_str()).collect();
    assert_eq!(ids, ["vol-0spare", "vol-0data"], "the unnamed first");
    assert_eq!(volumes[1], expected_data());
    assert_eq!(volumes[0].attachments, [], "not attached");
    assert_eq!(volumes[0].throughput, None, "not returned");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(
        seen.iter().all(|b| b.contains("MaxResults=500")),
        "{seen:?}"
    );
}

#[tokio::test]
async fn a_volume_page_reads_the_volume_again_and_its_health() {
    let (ebs, seen) = client(answer);
    let detail = ebs.volume_details("vol-0data").await.unwrap();
    assert_eq!(detail.volume, expected_data());
    assert_eq!(
        detail.health,
        Ok(VolumeHealth {
            status: "ok".into(),
            checks: vec![
                ("io-enabled".into(), "passed".into()),
                ("io-performance".into(), "not-applicable".into()),
            ],
        })
    );
    let seen = seen.lock().unwrap().clone();
    let mut actions: Vec<&str> = seen.iter().map(|b| action(b)).collect();
    actions.sort();
    assert_eq!(
        actions,
        ["DescribeVolumeStatus", "DescribeVolumes"],
        "read-only"
    );
    assert!(
        seen.iter().all(|b| b.contains("VolumeId.1=vol-0data")),
        "{seen:?}"
    );
}

#[tokio::test]
async fn a_failed_status_keeps_the_page_and_a_missing_volume_fails_it() {
    let (ebs, _) = client(|body| match action(body) {
        "DescribeVolumeStatus" => (403, DENIED.into()),
        _ => answer(body),
    });
    let detail = ebs.volume_details("vol-0data").await.unwrap();
    assert_eq!(detail.volume.name, "data", "the rest stays");
    let error = detail.health.unwrap_err();
    assert!(error.starts_with("EC2 DescribeVolumeStatus"), "{error}");
    assert!(error.contains("not authorized"), "{error}");

    let (ebs, _) = client(|body| match action(body) {
        "DescribeVolumes" => (
            200,
            format!("<DescribeVolumesResponse {NS}><volumeSet/></DescribeVolumesResponse>"),
        ),
        _ => answer(body),
    });
    let error = ebs.volume_details("vol-0gone").await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "EBS volume not found or not accessible: vol-0gone"
    );

    let (ebs, _) = client(|_| (403, DENIED.into()));
    let error = ebs.list_volumes().await.unwrap_err().to_string();
    assert!(error.starts_with("EC2 DescribeVolumes"), "{error}");
}
