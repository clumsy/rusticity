use crate::config::AwsConfig;
use crate::VpcClient;
use aws_smithy_http_client::test_util::infallible_client_fn;

const DENIED: &str = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>";

const SUBNET: &str = "<DescribeSubnetsResponse><subnetSet><item>\
<subnetId>subnet-1</subnetId><vpcId>vpc-a</vpcId><cidrBlock>10.0.1.0/24</cidrBlock>\
<availabilityZone>us-east-1a</availabilityZone><availableIpAddressCount>250</availableIpAddressCount>\
<state>available</state><ownerId>123456789012</ownerId>\
<tagSet><item><key>team</key><value>web</value></item><item><key>Name</key><value>web-a</value></item></tagSet>\
</item></subnetSet></DescribeSubnetsResponse>";

/// rtb-main is the main table of vpc-a; subnet-1 has no explicit table.
const TABLES: &str = "<DescribeRouteTablesResponse><routeTableSet>\
<item><routeTableId>rtb-other</routeTableId><vpcId>vpc-a</vpcId>\
<routeSet><item><destinationCidrBlock>0.0.0.0/0</destinationCidrBlock><gatewayId>igw-1</gatewayId><state>active</state></item></routeSet>\
<associationSet><item><subnetId>subnet-2</subnetId><main>false</main><associationState><state>associated</state></associationState></item></associationSet></item>\
<item><routeTableId>rtb-main</routeTableId><vpcId>vpc-a</vpcId>\
<routeSet><item><destinationCidrBlock>10.0.0.0/16</destinationCidrBlock><gatewayId>local</gatewayId><state>active</state></item></routeSet>\
<associationSet><item><main>true</main><associationState><state>associated</state></associationState></item></associationSet></item>\
</routeTableSet></DescribeRouteTablesResponse>";

const ACLS: &str = "<DescribeNetworkAclsResponse><networkAclSet><item>\
<networkAclId>acl-1</networkAclId><vpcId>vpc-a</vpcId>\
<associationSet><item><networkAclAssociationId>aclassoc-1</networkAclAssociationId><networkAclId>acl-1</networkAclId><subnetId>subnet-1</subnetId></item></associationSet>\
<entrySet>\
<item><ruleNumber>32767</ruleNumber><protocol>-1</protocol><ruleAction>deny</ruleAction><egress>false</egress><cidrBlock>0.0.0.0/0</cidrBlock></item>\
<item><ruleNumber>100</ruleNumber><protocol>6</protocol><ruleAction>allow</ruleAction><egress>false</egress><cidrBlock>0.0.0.0/0</cidrBlock><portRange><from>443</from><to>443</to></portRange></item>\
<item><ruleNumber>90</ruleNumber><protocol>1</protocol><ruleAction>deny</ruleAction><egress>false</egress><cidrBlock>10.9.0.0/16</cidrBlock><icmpTypeCode><code>-1</code><type>8</type></icmpTypeCode></item>\
<item><ruleNumber>100</ruleNumber><protocol>-1</protocol><ruleAction>allow</ruleAction><egress>true</egress><ipv6CidrBlock>::/0</ipv6CidrBlock></item>\
</entrySet></item></networkAclSet></DescribeNetworkAclsResponse>";

const ZONES: &str = "<DescribeAvailabilityZonesResponse><availabilityZoneInfo><item>\
<zoneName>us-east-1a</zoneName><networkBorderGroup>us-east-1</networkBorderGroup>\
</item></availabilityZoneInfo></DescribeAvailabilityZonesResponse>";

const FLOW_LOGS: &str = "<DescribeFlowLogsResponse><flowLogSet>\
<item><flowLogId>fl-2</flowLogId><trafficType>REJECT</trafficType><logDestinationType>s3</logDestinationType>\
<logDestination>arn:aws:s3:::logs</logDestination><maxAggregationInterval>60</maxAggregationInterval></item>\
<item><flowLogId>fl-1</flowLogId><trafficType>ALL</trafficType><logDestinationType>cloud-watch-logs</logDestinationType>\
<logGroupName>vpc-logs</logGroupName><logDestination>arn:aws:logs:us-east-1:123456789012:log-group:vpc-logs</logDestination>\
<deliverLogsPermissionArn>arn:aws:iam::123456789012:role/flow</deliverLogsPermissionArn>\
<maxAggregationInterval>600</maxAggregationInterval><logFormat>${version} ${srcaddr}</logFormat>\
<tagSet><item><key>Name</key><value>all-traffic</value></item></tagSet></item>\
</flowLogSet></DescribeFlowLogsResponse>";

const RESERVATIONS: &str = "<GetSubnetCidrReservationsResponse>\
<subnetIpv6CidrReservationSet><item><cidr>2001:db8::/80</cidr><reservationType>explicit</reservationType></item></subnetIpv6CidrReservationSet>\
<subnetIpv4CidrReservationSet><item><subnetCidrReservationId>scr-1</subnetCidrReservationId><cidr>10.0.1.0/28</cidr>\
<reservationType>prefix</reservationType><description>prefixes</description></item></subnetIpv4CidrReservationSet>\
</GetSubnetCidrReservationsResponse>";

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

fn ok(body: &str) -> (u16, &'static str) {
    if body.contains("Action=DescribeSubnets") {
        assert!(body.contains("SubnetId.1=subnet-1"), "{body}");
        (200, SUBNET)
    } else if body.contains("Action=DescribeRouteTables") {
        assert!(body.contains("Filter.1.Value.1=vpc-a"), "{body}");
        (200, TABLES)
    } else if body.contains("Action=DescribeNetworkAcls") {
        assert!(
            body.contains("Filter.1.Name=association.subnet-id"),
            "{body}"
        );
        assert!(body.contains("Filter.1.Value.1=subnet-"), "{body}");
        (200, ACLS)
    } else if body.contains("Action=DescribeFlowLogs") {
        assert!(body.contains("Filter.1.Name=resource-id"), "{body}");
        assert!(body.contains("Filter.1.Value.1=subnet-"), "{body}");
        (200, FLOW_LOGS)
    } else if body.contains("Action=GetSubnetCidrReservations") {
        assert!(body.contains("SubnetId=subnet-"), "{body}");
        (200, RESERVATIONS)
    } else {
        assert!(body.contains("Action=DescribeAvailabilityZones"), "{body}");
        (200, ZONES)
    }
}

#[tokio::test]
async fn the_page_reads_the_subnet_its_route_table_acl_and_tags() {
    let detail = client(ok)
        .subnet_details("subnet-1", "vpc-a")
        .await
        .unwrap();
    assert_eq!(detail.subnet.name, "web-a");
    assert_eq!(detail.subnet.route_table, "rtb-main", "the main table");
    assert_eq!(
        detail.subnet.internet_access,
        Some(false),
        "only another table routes to the internet gateway"
    );
    assert_eq!(detail.subnet.network_acl, "acl-1");
    assert_eq!(detail.subnet.network_border_group, "us-east-1");
    let routes = detail.routes.unwrap();
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0].destination, "10.0.0.0/16");

    let inbound: Vec<_> = detail
        .inbound
        .unwrap()
        .into_iter()
        .map(|r| {
            (
                r.rule_number,
                r.rule_type,
                r.protocol,
                r.port_range,
                r.peer,
                r.action,
            )
        })
        .collect();
    let row = |n: &str, t: &str, p: &str, ports: &str, peer: &str, a: &str| {
        (
            n.to_string(),
            t.to_string(),
            p.to_string(),
            ports.to_string(),
            peer.to_string(),
            a.to_string(),
        )
    };
    assert_eq!(
        inbound,
        [
            row(
                "90",
                "Custom ICMP - IPv4",
                "ICMP",
                "8",
                "10.9.0.0/16",
                "Deny"
            ),
            row("100", "HTTPS", "TCP", "443", "0.0.0.0/0", "Allow"),
            row("*", "All traffic", "All", "All", "0.0.0.0/0", "Deny"),
        ],
        "evaluation order, the default rule last"
    );
    let outbound = detail.outbound.unwrap();
    assert_eq!(outbound.len(), 1);
    assert_eq!(outbound[0].peer, "::/0");
    let logs = detail.flow_logs.unwrap();
    let ids: Vec<_> = logs.iter().map(|l| l.flow_log_id.as_str()).collect();
    assert_eq!(ids, ["fl-1", "fl-2"], "by ID");
    assert_eq!(logs[0].name, "all-traffic");
    assert_eq!(logs[0].filter, "ALL");
    assert_eq!(logs[0].destination_type, "cloud-watch-logs");
    assert_eq!(logs[0].destination, "vpc-logs", "the log group by name");
    assert_eq!(logs[0].iam_role, "arn:aws:iam::123456789012:role/flow");
    assert_eq!(logs[0].max_aggregation_interval, Some(600));
    assert_eq!(logs[0].log_format, "${version} ${srcaddr}");
    assert_eq!(logs[1].destination, "arn:aws:s3:::logs");
    let reservations = detail.reservations.unwrap();
    assert_eq!(
        reservations
            .iter()
            .map(|r| (r.cidr.as_str(), r.reservation_type.as_str(), r.ipv6))
            .collect::<Vec<_>>(),
        [
            ("10.0.1.0/28", "prefix", false),
            ("2001:db8::/80", "explicit", true)
        ],
        "IPv4 first"
    );
    assert_eq!(reservations[0].description, "prefixes");
    assert_eq!(
        detail.tags,
        [
            ("Name".to_string(), "web-a".to_string()),
            ("team".to_string(), "web".to_string()),
        ]
    );
}

#[tokio::test]
async fn a_denied_related_read_marks_only_what_it_fills() {
    let detail = client(|body| {
        if body.contains("Action=DescribeNetworkAcls")
            || body.contains("Action=DescribeRouteTables")
            || body.contains("Action=DescribeFlowLogs")
            || body.contains("Action=GetSubnetCidrReservations")
        {
            (403, DENIED)
        } else {
            ok(body)
        }
    })
    .subnet_details("subnet-1", "vpc-a")
    .await
    .unwrap();
    assert_eq!(detail.subnet.route_table, "Unavailable");
    assert_eq!(detail.subnet.internet_access, None, "not read");
    assert_eq!(detail.subnet.network_acl, "Unavailable");
    assert!(detail.routes.unwrap_err().contains("denied"));
    assert!(detail.inbound.is_err() && detail.outbound.is_err());
    assert!(detail.flow_logs.unwrap_err().contains("DescribeFlowLogs"));
    assert!(detail
        .reservations
        .unwrap_err()
        .contains("GetSubnetCidrReservations"));
    assert_eq!(
        detail.subnet.ipv4_cidr, "10.0.1.0/24",
        "the subnet still shows"
    );
}

#[tokio::test]
async fn a_subnet_that_is_gone_or_denied_is_an_error() {
    // The API answers with another subnet than the one asked for.
    let gone = client(|body| {
        if body.contains("Action=DescribeSubnets") {
            (200, SUBNET)
        } else {
            ok(body)
        }
    })
    .subnet_details("subnet-gone", "vpc-a")
    .await;
    assert!(gone
        .unwrap_err()
        .to_string()
        .contains("subnet-gone was not found"));
    let denied = client(|body| {
        if body.contains("Action=DescribeSubnets") {
            (403, DENIED)
        } else {
            ok(body)
        }
    })
    .subnet_details("subnet-1", "vpc-a")
    .await;
    assert!(denied.is_err());
}
