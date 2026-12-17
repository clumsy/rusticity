use crate::config::AwsConfig;
use crate::VpcClient;
use aws_smithy_http_client::test_util::infallible_client_fn;

const DENIED: &str = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>";

/// The first page: an interface endpoint waiting for acceptance, then a
/// token for the second page.
const PAGE_1: &str = "<DescribeVpcEndpointsResponse><vpcEndpointSet><item>\
<vpcEndpointId>vpce-b</vpcEndpointId><vpcEndpointType>Interface</vpcEndpointType><vpcId>vpc-a</vpcId>\
<serviceName>com.amazonaws.vpce.us-east-1.vpce-svc-1</serviceName><state>PendingAcceptance</state>\
<creationTimestamp>2026-11-30T10:00:00.000Z</creationTimestamp><ownerId>123456789012</ownerId>\
<tagSet><item><key>Name</key><value>partner-api</value></item></tagSet>\
</item></vpcEndpointSet><nextToken>page2</nextToken></DescribeVpcEndpointsResponse>";

/// The second page: a gateway endpoint for S3.
const PAGE_2: &str = "<DescribeVpcEndpointsResponse><vpcEndpointSet><item>\
<vpcEndpointId>vpce-a</vpcEndpointId><vpcEndpointType>Gateway</vpcEndpointType><vpcId>vpc-a</vpcId>\
<serviceName>com.amazonaws.us-east-1.s3</serviceName><state>Available</state>\
<creationTimestamp>2026-01-02T03:04:05.000Z</creationTimestamp><ownerId>123456789012</ownerId>\
</item></vpcEndpointSet></DescribeVpcEndpointsResponse>";

/// A client in us-east-1 for account 123456789012 that answers each EC2
/// request with `respond(body)`, a status and an XML body.
fn client(respond: fn(&str) -> (u16, &'static str)) -> VpcClient {
    let http = infallible_client_fn(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap())
            .unwrap()
            .to_string();
        let (status, response) = respond(&body);
        http::Response::builder()
            .status(status)
            .body(response)
            .unwrap()
    });
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    VpcClient::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-1",
        "123456789012",
    ))
}

#[tokio::test]
async fn endpoints_read_every_page_sorted_by_id() {
    let rows = client(|body| {
        assert!(body.contains("Action=DescribeVpcEndpoints&"), "{body}");
        if body.contains("NextToken=page2") {
            (200, PAGE_2)
        } else {
            (200, PAGE_1)
        }
    })
    .list_vpc_endpoints()
    .await
    .unwrap();
    let ids: Vec<_> = rows.iter().map(|r| r.vpc_endpoint_id.as_str()).collect();
    assert_eq!(ids, ["vpce-a", "vpce-b"]);

    let s3 = &rows[0];
    assert_eq!(s3.endpoint_type, "Gateway");
    assert_eq!(s3.service_name, "com.amazonaws.us-east-1.s3");
    assert_eq!(s3.state, "Available");
    assert_eq!(s3.vpc_id, "vpc-a");
    assert_eq!(s3.created, "2026-01-02 03:04:05 (UTC)");
    assert!(s3.name.is_empty());
    assert_eq!(
        s3.arn,
        "arn:aws:ec2:us-east-1:123456789012:vpc-endpoint/vpce-a"
    );

    let partner = &rows[1];
    assert_eq!(partner.name, "partner-api");
    assert_eq!(partner.endpoint_type, "Interface");
    assert_eq!(partner.state, "PendingAcceptance");
}

#[tokio::test]
async fn a_denied_read_fails_the_list() {
    let vpc = client(|_| (403, DENIED));
    assert!(vpc.list_vpc_endpoints().await.is_err());
}

/// An interface endpoint with two interfaces, its DNS and its policy.
const INTERFACE: &str = "<DescribeVpcEndpointsResponse><vpcEndpointSet><item>\
<vpcEndpointId>vpce-i</vpcEndpointId><vpcEndpointType>Interface</vpcEndpointType><vpcId>vpc-a</vpcId>\
<serviceName>com.amazonaws.us-east-1.ssm</serviceName><state>Failed</state>\
<lastError><code>Denied</code><message>quota exceeded</message></lastError>\
<privateDnsEnabled>true</privateDnsEnabled><ipAddressType>dualstack</ipAddressType>\
<dnsOptions><dnsRecordIpType>ipv4</dnsRecordIpType><privateDnsOnlyForInboundResolverEndpoint>false</privateDnsOnlyForInboundResolverEndpoint></dnsOptions>\
<dnsEntrySet><item><dnsName>vpce-i.ssm.us-east-1.vpce.amazonaws.com</dnsName><hostedZoneId>Z1</hostedZoneId></item></dnsEntrySet>\
<subnetIdSet><item>subnet-2</item><item>subnet-1</item></subnetIdSet>\
<networkInterfaceIdSet><item>eni-2</item><item>eni-1</item></networkInterfaceIdSet>\
<groupSet><item><groupId>sg-1</groupId><groupName>endpoints</groupName></item></groupSet>\
<policyDocument>{\"Statement\":[]}</policyDocument>\
<tagSet><item><key>Name</key><value>ssm</value></item></tagSet>\
</item></vpcEndpointSet></DescribeVpcEndpointsResponse>";

const INTERFACES: &str = "<DescribeNetworkInterfacesResponse><networkInterfaceSet>\
<item><networkInterfaceId>eni-2</networkInterfaceId><subnetId>subnet-2</subnetId><availabilityZone>us-east-1b</availabilityZone>\
<privateIpAddress>10.0.2.9</privateIpAddress><ipv6AddressesSet><item><ipv6Address>2600::9</ipv6Address></item></ipv6AddressesSet></item>\
<item><networkInterfaceId>eni-1</networkInterfaceId><subnetId>subnet-1</subnetId><availabilityZone>us-east-1a</availabilityZone>\
<privateIpAddress>10.0.1.9</privateIpAddress></item>\
</networkInterfaceSet></DescribeNetworkInterfacesResponse>";

const NOTIFICATIONS: &str = "<DescribeVpcEndpointConnectionNotificationsResponse><connectionNotificationSet>\
<item><connectionNotificationId>vpce-nfn-2</connectionNotificationId><vpcEndpointId>vpce-i</vpcEndpointId>\
<connectionNotificationType>Topic</connectionNotificationType><connectionNotificationArn>arn:aws:sns:us-east-1:123456789012:endpoints</connectionNotificationArn>\
<connectionEvents><item>Accept</item><item>Reject</item></connectionEvents><connectionNotificationState>Enabled</connectionNotificationState></item>\
</connectionNotificationSet></DescribeVpcEndpointConnectionNotificationsResponse>";

const NO_NOTIFICATIONS: &str = "<DescribeVpcEndpointConnectionNotificationsResponse><connectionNotificationSet/></DescribeVpcEndpointConnectionNotificationsResponse>";

#[tokio::test]
async fn an_endpoint_page_reads_the_endpoint_and_its_interfaces() {
    let vpc = client(|body| {
        if body.contains("Action=DescribeVpcEndpointConnectionNotifications&") {
            assert!(body.contains("Filter.1.Name=vpc-endpoint-id"), "{body}");
            assert!(body.contains("Filter.1.Value.1=vpce-i"), "{body}");
            return (200, NOTIFICATIONS);
        }
        if body.contains("Action=DescribeVpcEndpoints&") {
            assert!(body.contains("VpcEndpointId.1=vpce-i"), "{body}");
            (200, INTERFACE)
        } else {
            assert!(body.contains("Action=DescribeNetworkInterfaces&"), "{body}");
            assert!(body.contains("NetworkInterfaceId.1=eni-2"), "{body}");
            assert!(body.contains("NetworkInterfaceId.2=eni-1"), "{body}");
            (200, INTERFACES)
        }
    });
    let detail = vpc.vpc_endpoint_details("vpce-i").await.unwrap();
    assert_eq!(detail.notifications, None, "read by its tab");
    let e = &detail.endpoint;
    assert_eq!(e.state_message, "quota exceeded");
    assert_eq!(e.private_dns_enabled, Some(true));
    assert_eq!(e.ip_address_type, "dualstack");
    assert_eq!(e.dns_record_ip_type, "ipv4");
    assert_eq!(
        e.private_dns_only_for_inbound_resolver_endpoint,
        Some(false)
    );
    assert_eq!(e.dns_names, ["vpce-i.ssm.us-east-1.vpce.amazonaws.com"]);
    assert_eq!(e.subnet_ids, ["subnet-2", "subnet-1"]);
    assert_eq!(e.groups, [("sg-1".to_string(), "endpoints".to_string())]);
    assert_eq!(e.policy, "{\"Statement\":[]}");
    assert_eq!(detail.tags, [("Name".to_string(), "ssm".to_string())]);
    let notifications = vpc.endpoint_notifications("vpce-i").await.unwrap();
    let n = &notifications[0];
    assert_eq!(n.notification_id, "vpce-nfn-2");
    assert_eq!(n.topic_arn, "arn:aws:sns:us-east-1:123456789012:endpoints");
    assert_eq!(n.notification_type, "Topic");
    assert_eq!(n.events, "Accept, Reject");
    assert_eq!(n.state, "Enabled");
    let rows: Vec<_> = detail
        .interfaces
        .unwrap()
        .into_iter()
        .map(|i| {
            (
                i.subnet_id,
                i.availability_zone,
                i.network_interface_id,
                i.ipv4_address,
                i.ipv6_address,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                "subnet-1".into(),
                "us-east-1a".into(),
                "eni-1".into(),
                "10.0.1.9".into(),
                String::new()
            ),
            (
                "subnet-2".into(),
                "us-east-1b".into(),
                "eni-2".into(),
                "10.0.2.9".into(),
                "2600::9".into()
            ),
        ],
        "by subnet"
    );
}

#[tokio::test]
async fn denied_interfaces_fail_only_the_subnets_and_a_gateway_reads_none() {
    let vpc = client(|body| {
        if body.contains("Action=DescribeVpcEndpoints&") {
            (200, INTERFACE)
        } else {
            (403, DENIED)
        }
    });
    let detail = vpc.vpc_endpoint_details("vpce-i").await.unwrap();
    assert!(detail
        .interfaces
        .unwrap_err()
        .contains("DescribeNetworkInterfaces"));
    assert_eq!(detail.endpoint.vpc_id, "vpc-a");
    assert!(vpc
        .endpoint_notifications("vpce-i")
        .await
        .unwrap_err()
        .contains("DescribeVpcEndpointConnectionNotifications"));
    let vpc = client(|body| {
        if body.contains("Action=DescribeVpcEndpointConnectionNotifications&") {
            return (200, NO_NOTIFICATIONS);
        }
        assert!(body.contains("Action=DescribeVpcEndpoints&"), "{body}");
        (200, PAGE_2)
    });
    let gateway = vpc.vpc_endpoint_details("vpce-a").await.unwrap();
    assert_eq!(gateway.interfaces, Ok(Vec::new()));
    assert_eq!(vpc.endpoint_notifications("vpce-a").await, Ok(Vec::new()));
    let gone = client(|_| (200, PAGE_2))
        .vpc_endpoint_details("vpce-gone")
        .await
        .unwrap_err();
    assert!(format!("{gone:#}").contains("vpce-gone was not found"));
}
