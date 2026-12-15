use crate::config::AwsConfig;
use crate::ebs::{Volume, VolumeAction, VolumeAttachment, VolumeEvent, VolumeHealth};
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
<status>attached</status><attachTime>2023-11-14T23:13:20.000Z</attachTime><deleteOnTermination>false</deleteOnTermination><associatedResource>arn:aws:ecs:x</associatedResource>\
<instanceOwningService>ecs.amazonaws.com</instanceOwningService><ebsCardIndex>1</ebsCardIndex><trimState>trimmed</trimState></item></attachmentSet>\
<tagSet><item><key>team</key><value>web</value></item><item><key>Name</key><value>data</value></item></tagSet>\
<volumeType>gp3</volumeType><iops>3000</iops><throughput>125</throughput><encrypted>true</encrypted>\
<kmsKeyId>arn:aws:kms:us-east-2:123456789012:key/k1</kmsKeyId><multiAttachEnabled>false</multiAttachEnabled>\
<ownerId>123456789012</ownerId><sourceVolumeId>vol-0orig</sourceVolumeId><fastRestored>true</fastRestored>\
<multiAvailabilityZoneConfiguration><configurationType>multi-az-1</configurationType><standbyAvailabilityZoneSet>\
<item><availabilityZone>us-east-2c</availabilityZone></item></standbyAvailabilityZoneSet></multiAvailabilityZoneConfiguration>\
<trimOnAttach>enabled</trimOnAttach><volumeInitializationRate>200</volumeInitializationRate><operator><managed>true</managed><principal>eks.amazonaws.com</principal></operator></item>";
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
</details></volumeStatus><eventsSet><item><eventType>potential-data-inconsistency</eventType><eventId>evol-1</eventId>\
<description>Check the data</description><notBefore>2023-11-14T22:13:20.000Z</notBefore><notAfter>2023-11-15T22:13:20.000Z</notAfter></item></eventsSet>\
<actionsSet><item><code>enable-volume-io</code><description>Enable I/O</description><eventType>io-enabled</eventType><eventId>evol-1</eventId></item></actionsSet>\
<initializationStatusDetails><initializationType>default</initializationType><progress>45</progress>\
</initializationStatusDetails><multiAvailabilityZoneStatusDetails><replicationDataState>in-sync</replicationDataState>\
<failoverReadiness>ready</failoverReadiness></multiAvailabilityZoneStatusDetails></item></volumeStatusSet></DescribeVolumeStatusResponse>"
    )
}

/// The aliases of the Region's keys: `k1` has two, the first `ebs-data`.
const ALIASES: &str = r#"{"Aliases":[{"AliasName":"alias/aws/ebs","TargetKeyId":"k0"},
{"AliasName":"alias/ebs-data","TargetKeyId":"k1"},{"AliasName":"alias/old","TargetKeyId":"k1"},{"AliasName":"alias/unused"}]}"#;

fn action(body: &str) -> &str {
    body.split('&')
        .find_map(|p| p.strip_prefix("Action="))
        .unwrap_or_default()
}

fn answer(body: &str) -> (u16, String) {
    match action(body) {
        "DescribeVolumes" => (200, volumes(body)),
        "DescribeVolumeStatus" => (200, status()),
        "ListAliases" => (200, ALIASES.into()),
        _ => (403, DENIED.into()),
    }
}

/// A client in us-east-2 that answers each request body with `respond`; it
/// records each body. A KMS call (JSON) comes as the body `Action=<call>`.
fn client(respond: fn(&str) -> (u16, String)) -> (EbsClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("TrentService."))
            .map(str::to_string);
        let body = match &target {
            Some(call) => format!("Action={call}"),
            None => std::str::from_utf8(request.body().bytes().unwrap_or_default())
                .unwrap_or_default()
                .to_string(),
        };
        log.lock().unwrap().push(body.clone());
        let (status, answer) = respond(&body);
        let kind = match target {
            Some(_) => "application/x-amz-json-1.1",
            None => "text/xml",
        };
        http::Response::builder()
            .status(status)
            .header("content-type", kind)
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
            associated_resource: "arn:aws:ecs:x".into(),
            owning_service: "ecs.amazonaws.com".into(),
            ebs_card_index: Some(1),
            trim_state: "trimmed".into(),
        }],
        tags: vec![
            ("Name".into(), "data".into()),
            ("team".into(), "web".into()),
        ],
        owner: "123456789012".into(),
        source_volume: "vol-0orig".into(),
        configuration: "multi-az-1".into(),
        standby_zones: vec!["us-east-2c".into()],
        trim_on_attach: "enabled".into(),
        fast_restored: Some(true),
        managed: Some(true),
        operator: "eks.amazonaws.com".into(),
        initialization_rate: Some(200),
        ..Default::default()
    }
}

/// `expected_data` as the list shows it, with its status and key alias.
fn listed_data() -> Volume {
    Volume {
        status: "ok".into(),
        initialized: Some(45),
        replication: "in-sync".into(),
        failover: "ready".into(),
        kms_alias: "ebs-data".into(),
        ..expected_data()
    }
}

#[tokio::test]
async fn volumes_are_every_page_by_name_then_id() {
    let (ebs, seen) = client(answer);
    let volumes = ebs.list_volumes().await.unwrap();
    let ids: Vec<&str> = volumes.iter().map(|v| v.id.as_str()).collect();
    assert_eq!(ids, ["vol-0spare", "vol-0data"], "the unnamed first");
    assert_eq!(volumes[1], listed_data());
    assert_eq!(volumes[0].attachments, [], "not attached");
    assert_eq!(volumes[0].throughput, None, "not returned");
    assert_eq!(volumes[0].status, "", "no status read for it");
    assert_eq!(volumes[0].kms_alias, "", "no key");
    let seen = seen.lock().unwrap().clone();
    let reads = |action: &str| seen.iter().filter(|b| b.contains(action)).count();
    assert_eq!(reads("Action=DescribeVolumes&"), 2, "{seen:?}");
    assert_eq!(
        reads("Action=DescribeVolumeStatus"),
        1,
        "once for the Region"
    );
    assert_eq!(reads("Action=ListAliases"), 1, "once for the Region");
    assert!(
        seen.iter()
            .filter(|b| b.contains("Action=DescribeVolumes&"))
            .all(|b| b.contains("MaxResults=500")),
        "{seen:?}"
    );
}

#[tokio::test]
async fn a_failed_status_or_alias_read_leaves_only_its_columns_empty() {
    let (ebs, _) = client(|body| match action(body) {
        "DescribeVolumes" => (200, volumes(body)),
        _ => (403, DENIED.into()),
    });
    let volumes = ebs.list_volumes().await.unwrap();
    assert_eq!(volumes[1], expected_data(), "the rest stays");
}

#[tokio::test]
async fn a_volume_page_reads_the_volume_again_and_its_health() {
    let (ebs, seen) = client(answer);
    let detail = ebs.volume_details("vol-0data").await.unwrap();
    let page = Volume {
        kms_alias: "ebs-data".into(),
        ..expected_data()
    };
    assert_eq!(detail.volume, page, "with its key alias");
    assert_eq!(
        detail.health,
        Ok(VolumeHealth {
            status: "ok".into(),
            checks: vec![
                ("io-enabled".into(), "passed".into()),
                ("io-performance".into(), "not-applicable".into()),
            ],
            initialized: Some(45),
            replication: "in-sync".into(),
            failover: "ready".into(),
            events: vec![VolumeEvent {
                kind: "potential-data-inconsistency".into(),
                id: "evol-1".into(),
                description: "Check the data".into(),
                not_before: "2023-11-14 22:13:20 (UTC)".into(),
                not_after: "2023-11-15 22:13:20 (UTC)".into(),
            }],
            actions: vec![VolumeAction {
                code: "enable-volume-io".into(),
                description: "Enable I/O".into(),
                event_type: "io-enabled".into(),
                event_id: "evol-1".into(),
            }],
        })
    );
    let seen = seen.lock().unwrap().clone();
    let mut actions: Vec<&str> = seen.iter().map(|b| action(b)).collect();
    actions.sort();
    assert_eq!(
        actions,
        ["DescribeVolumeStatus", "DescribeVolumes", "ListAliases"],
        "read-only"
    );
    assert!(
        seen.iter()
            .filter(|b| !b.starts_with("Action=ListAliases"))
            .all(|b| b.contains("VolumeId.1=vol-0data")),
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
