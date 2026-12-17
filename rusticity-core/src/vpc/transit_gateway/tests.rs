use crate::config::AwsConfig;
use crate::VpcClient;
use aws_smithy_http_client::test_util::infallible_client_fn;

const DENIED: &str = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>";

const PAGE_1: &str = "<DescribeTransitGatewaysResponse><transitGatewaySet><item>\
<transitGatewayId>tgw-b</transitGatewayId><transitGatewayArn>arn:aws:ec2:us-east-1:123456789012:transit-gateway/tgw-b</transitGatewayArn>\
<state>pending</state><ownerId>123456789012</ownerId><description>hub</description>\
<options><amazonSideAsn>64512</amazonSideAsn></options>\
<tagSet><item><key>Name</key><value>hub</value></item></tagSet>\
</item></transitGatewaySet><nextToken>page2</nextToken></DescribeTransitGatewaysResponse>";

const PAGE_2: &str = "<DescribeTransitGatewaysResponse><transitGatewaySet><item>\
<transitGatewayId>tgw-a</transitGatewayId><state>available</state><ownerId>999999999999</ownerId>\
</item></transitGatewaySet></DescribeTransitGatewaysResponse>";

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
async fn gateways_read_every_page_sorted_by_id() {
    let rows = client(|body| {
        assert!(body.contains("Action=DescribeTransitGateways&"), "{body}");
        if body.contains("NextToken=page2") {
            (200, PAGE_2)
        } else {
            (200, PAGE_1)
        }
    })
    .list_transit_gateways()
    .await
    .unwrap();
    let ids: Vec<_> = rows.iter().map(|r| r.transit_gateway_id.as_str()).collect();
    assert_eq!(ids, ["tgw-a", "tgw-b"]);
    let a = &rows[0];
    assert_eq!(a.owner_id, "999999999999");
    assert_eq!(a.state, "available");
    assert!(a.name.is_empty() && a.amazon_side_asn.is_empty());
    assert_eq!(
        a.arn,
        "arn:aws:ec2:us-east-1:999999999999:transit-gateway/tgw-a"
    );
    let b = &rows[1];
    assert_eq!(
        (b.name.as_str(), b.amazon_side_asn.as_str()),
        ("hub", "64512")
    );
    assert_eq!(b.description, "hub");
    assert_eq!(
        b.arn,
        "arn:aws:ec2:us-east-1:123456789012:transit-gateway/tgw-b"
    );
}

#[tokio::test]
async fn a_denied_read_fails_the_list() {
    assert!(client(|_| (403, DENIED))
        .list_transit_gateways()
        .await
        .is_err());
}

const GATEWAY: &str = "<DescribeTransitGatewaysResponse><transitGatewaySet><item>\
<transitGatewayId>tgw-1</transitGatewayId><state>available</state><ownerId>123456789012</ownerId>\
<options><amazonSideAsn>64512</amazonSideAsn><autoAcceptSharedAttachments>disable</autoAcceptSharedAttachments>\
<defaultRouteTableAssociation>enable</defaultRouteTableAssociation><associationDefaultRouteTableId>tgw-rtb-1</associationDefaultRouteTableId>\
<defaultRouteTablePropagation>enable</defaultRouteTablePropagation><propagationDefaultRouteTableId>tgw-rtb-1</propagationDefaultRouteTableId>\
<vpnEcmpSupport>enable</vpnEcmpSupport><dnsSupport>enable</dnsSupport><multicastSupport>disable</multicastSupport>\
<securityGroupReferencingSupport>disable</securityGroupReferencingSupport>\
<transitGatewayCidrBlocks><item>10.8.0.0/24</item><item>10.9.0.0/24</item></transitGatewayCidrBlocks></options>\
<tagSet><item><key>Team</key><value>net</value></item><item><key>Name</key><value>hub</value></item></tagSet>\
</item></transitGatewaySet></DescribeTransitGatewaysResponse>";

const ATTACHMENTS: &str = "<DescribeTransitGatewayAttachmentsResponse><transitGatewayAttachments>\
<item><transitGatewayAttachmentId>tgw-attach-b</transitGatewayAttachmentId><transitGatewayId>tgw-1</transitGatewayId>\
<resourceType>vpn</resourceType><resourceId>vpn-1</resourceId><resourceOwnerId>123456789012</resourceOwnerId><state>pending</state></item>\
<item><transitGatewayAttachmentId>tgw-attach-a</transitGatewayAttachmentId><transitGatewayId>tgw-1</transitGatewayId>\
<resourceType>vpc</resourceType><resourceId>vpc-1</resourceId><resourceOwnerId>111111111111</resourceOwnerId><state>available</state>\
<association><transitGatewayRouteTableId>tgw-rtb-1</transitGatewayRouteTableId><state>associated</state></association></item>\
</transitGatewayAttachments></DescribeTransitGatewayAttachmentsResponse>";

const ROUTE_TABLES: &str = "<DescribeTransitGatewayRouteTablesResponse><transitGatewayRouteTables>\
<item><transitGatewayRouteTableId>tgw-rtb-2</transitGatewayRouteTableId><state>available</state>\
<defaultAssociationRouteTable>false</defaultAssociationRouteTable><defaultPropagationRouteTable>false</defaultPropagationRouteTable>\
<tagSet><item><key>Name</key><value>prod</value></item></tagSet></item>\
<item><transitGatewayRouteTableId>tgw-rtb-1</transitGatewayRouteTableId><state>available</state>\
<defaultAssociationRouteTable>true</defaultAssociationRouteTable><defaultPropagationRouteTable>true</defaultPropagationRouteTable></item>\
</transitGatewayRouteTables></DescribeTransitGatewayRouteTablesResponse>";

#[tokio::test]
async fn a_gateway_page_reads_the_gateway_its_attachments_and_its_tab_the_route_tables() {
    let ec2 = client(|body| {
        if body.contains("Action=DescribeTransitGatewayAttachments&") {
            assert!(body.contains("Filter.1.Name=transit-gateway-id"), "{body}");
            assert!(body.contains("Filter.1.Value.1=tgw-1"), "{body}");
            (200, ATTACHMENTS)
        } else if body.contains("Action=DescribeTransitGatewayRouteTables&") {
            assert!(body.contains("Filter.1.Name=transit-gateway-id"), "{body}");
            assert!(body.contains("Filter.1.Value.1=tgw-1"), "{body}");
            (200, ROUTE_TABLES)
        } else {
            assert!(body.contains("Action=DescribeTransitGateways&"), "{body}");
            assert!(body.contains("TransitGatewayIds.1=tgw-1"), "{body}");
            (200, GATEWAY)
        }
    });
    let detail = ec2.transit_gateway_details("tgw-1").await.unwrap();
    assert_eq!(detail.route_tables, None, "read by its tab");
    let g = &detail.gateway;
    assert_eq!(g.name, "hub");
    assert_eq!(g.dns_support, "enable");
    assert_eq!(g.vpn_ecmp_support, "enable");
    assert_eq!(g.multicast_support, "disable");
    assert_eq!(g.security_group_referencing_support, "disable");
    assert_eq!(g.auto_accept_shared_attachments, "disable");
    assert_eq!(g.default_route_table_association, "enable");
    assert_eq!(g.association_route_table_id, "tgw-rtb-1");
    assert_eq!(g.default_route_table_propagation, "enable");
    assert_eq!(g.propagation_route_table_id, "tgw-rtb-1");
    assert_eq!(g.cidr_blocks, ["10.8.0.0/24", "10.9.0.0/24"]);
    assert_eq!(
        detail.tags,
        [
            ("Name".to_string(), "hub".to_string()),
            ("Team".to_string(), "net".to_string())
        ]
    );
    let attachments = detail.attachments.unwrap();
    let ids: Vec<_> = attachments
        .iter()
        .map(|a| a.attachment_id.as_str())
        .collect();
    assert_eq!(ids, ["tgw-attach-a", "tgw-attach-b"]);
    let vpc = &attachments[0];
    assert_eq!(
        (
            vpc.resource_type.as_str(),
            vpc.resource_id.as_str(),
            vpc.resource_owner_id.as_str(),
            vpc.state.as_str(),
            vpc.association_route_table_id.as_str()
        ),
        ("vpc", "vpc-1", "111111111111", "available", "tgw-rtb-1")
    );
    assert!(attachments[1].association_route_table_id.is_empty());
    let tables = ec2.transit_gateway_route_tables("tgw-1").await.unwrap();
    let ids: Vec<_> = tables.iter().map(|t| t.route_table_id.as_str()).collect();
    assert_eq!(ids, ["tgw-rtb-1", "tgw-rtb-2"]);
    assert_eq!(tables[0].default_association, Some(true));
    assert_eq!(tables[1].default_propagation, Some(false));
    assert_eq!(tables[1].name, "prod");
}

#[tokio::test]
async fn denied_attachments_fail_only_their_tab() {
    let ec2 = client(|body| {
        if body.contains("Action=DescribeTransitGatewayAttachments&") {
            (403, DENIED)
        } else if body.contains("Action=DescribeTransitGatewayRouteTables&") {
            (200, ROUTE_TABLES)
        } else {
            (200, GATEWAY)
        }
    });
    let detail = ec2.transit_gateway_details("tgw-1").await.unwrap();
    let error = detail.attachments.unwrap_err();
    assert!(
        error.starts_with("EC2 DescribeTransitGatewayAttachments: "),
        "{error}"
    );
    assert_eq!(
        ec2.transit_gateway_route_tables("tgw-1")
            .await
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn a_gateway_outside_the_region_is_not_found() {
    let error = client(|_| {
        (
            200,
            "<DescribeTransitGatewaysResponse><transitGatewaySet/></DescribeTransitGatewaysResponse>",
        )
    })
    .transit_gateway_details("tgw-9")
    .await
    .unwrap_err()
    .to_string();
    assert_eq!(error, "Transit gateway tgw-9 was not found in this Region");
}
