use super::*;
use aws_smithy_http_client::test_util::infallible_client_fn;

const DENIED: &str = r#"<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>no</Message></Error></Errors><RequestID>r</RequestID></Response>"#;

const INSTANCES: &str = r#"<DescribeInstancesResponse xmlns="http://ec2.amazonaws.com/doc/2016-11-15/">
<requestId>r</requestId><reservationSet><item>
<reservationId>r-1</reservationId><ownerId>123456789012</ownerId>
<instancesSet>
<item><instanceId>i-1</instanceId><imageId>ami-1</imageId>
<instanceState><code>16</code><name>running</name></instanceState>
<instanceType>m5.large</instanceType><rootDeviceName>/dev/xvda</rootDeviceName>
<rootDeviceType>ebs</rootDeviceType><architecture>x86_64</architecture>
<ebsOptimized>true</ebsOptimized><vpcId>vpc-1</vpcId><subnetId>sub-1</subnetId>
<groupSet><item><groupId>sg-1</groupId><groupName>web</groupName></item></groupSet>
<blockDeviceMapping>
<item><deviceName>/dev/sdb</deviceName><ebs><volumeId>vol-data</volumeId></ebs></item>
<item><deviceName>/dev/xvda</deviceName><ebs><volumeId>vol-root</volumeId></ebs></item>
</blockDeviceMapping>
<placement><availabilityZone>us-east-2a</availabilityZone><tenancy>default</tenancy><partitionNumber>2</partitionNumber></placement>
<metadataOptions><httpTokens>required</httpTokens></metadataOptions>
<maintenanceOptions><autoRecovery>default</autoRecovery></maintenanceOptions>
<bootMode>uefi</bootMode>
<hibernationOptions><configured>false</configured></hibernationOptions>
<networkInterfaceSet><item><subnetId>sub-1</subnetId><privateIpAddressesSet>
<item><privateIpAddress>10.0.0.4</privateIpAddress><association><publicIp>3.3.3.3</publicIp><ipOwnerId>amazon</ipOwnerId></association></item>
<item><privateIpAddress>10.0.0.5</privateIpAddress><association><publicIp>52.0.0.1</publicIp><ipOwnerId>123456789012</ipOwnerId></association></item>
</privateIpAddressesSet></item></networkInterfaceSet>
<stateReason><code>Client.UserInitiatedShutdown</code><message>User initiated</message></stateReason>
<productCodes><item><productCode>pc-1</productCode><type>marketplace</type></item></productCodes>
</item>
<item><instanceId>i-2</instanceId><instanceState><code>80</code><name>stopped</name></instanceState></item>
</instancesSet></item></reservationSet></DescribeInstancesResponse>"#;

const STATUS: &str = r#"<DescribeInstanceStatusResponse xmlns="http://ec2.amazonaws.com/doc/2016-11-15/">
<requestId>r</requestId><instanceStatusSet>
<item><instanceId>i-1</instanceId>
<systemStatus><status>ok</status></systemStatus>
<instanceStatus><status>impaired</status></instanceStatus></item>
<item><instanceId>i-2</instanceId>
<systemStatus><status>not-applicable</status></systemStatus>
<instanceStatus><status>not-applicable</status></instanceStatus></item>
</instanceStatusSet></DescribeInstanceStatusResponse>"#;

fn client(status_ok: bool) -> Ec2Client {
    let http = infallible_client_fn(move |request| {
        let body = String::from_utf8_lossy(request.body().bytes().unwrap_or_default());
        let (code, xml) = if body.contains("Action=DescribeInstances&") {
            (200, INSTANCES)
        } else if body.contains("Action=DescribeInstanceStatus&") && status_ok {
            (200, STATUS)
        } else {
            (403, DENIED)
        };
        http::Response::builder()
            .status(code)
            .header("content-type", "text/xml")
            .body(xml.to_string())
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
    Ec2Client::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-2",
        "123456789012",
    ))
}

#[tokio::test]
async fn the_list_fills_every_column_the_response_carries() {
    let rows = client(true).list_instances().await.unwrap();
    let i = &rows[0];
    assert_eq!(i.status_checks, "1/2 checks passed");
    assert_eq!(i.owner_id, "123456789012");
    assert_eq!(i.reservation_id, "r-1");
    assert_eq!(i.security_group_ids, "sg-1");
    assert_eq!(i.volume_id, "vol-root", "the root device's volume");
    assert_eq!(i.root_device_type, "ebs");
    assert_eq!(i.ebs_optimized, "Yes");
    assert_eq!(i.architecture, "x86_64");
    assert_eq!(i.subnet_ids, "sub-1");
    assert_eq!(i.elastic_ip, "52.0.0.1", "not the Amazon-owned address");
    assert_eq!(i.partition_number, "2");
    assert_eq!(i.imdsv2, "Required");
    assert_eq!(i.auto_recovery, "Default");
    assert_eq!(i.boot_mode, "uefi");
    assert_eq!(i.stop_hibernation_behavior, "Disabled");
    assert_eq!(
        i.state_transition_reason_code,
        "Client.UserInitiatedShutdown"
    );
    assert_eq!(i.state_transition_reason_message, "User initiated");
    assert_eq!(i.product_codes, "pc-1");
    assert_eq!(
        rows[1].status_checks, "",
        "a stopped instance has no checks"
    );
}

#[tokio::test]
async fn a_failed_status_read_only_empties_the_status_check_column() {
    let rows = client(false).list_instances().await.unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|i| i.status_checks.is_empty()));
    assert_eq!(rows[0].image_id, "ami-1");
}
