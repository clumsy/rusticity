use crate::config::AwsConfig;
use crate::vpc::route_table::RouteTableDetail;
use crate::VpcClient;
use aws_smithy_http_client::test_util::infallible_client_fn;

const DENIED: &str = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>";

/// `rtb-a` (custom, with subnet-1 and an edge gateway) and `rtb-main` (main,
/// with subnet-2 explicitly associated) in vpc-a.
const TABLES: &str = "<DescribeRouteTablesResponse><routeTableSet>\
<item><routeTableId>rtb-a</routeTableId><vpcId>vpc-a</vpcId><ownerId>123456789012</ownerId>\
<routeSet>\
<item><destinationCidrBlock>10.0.0.0/16</destinationCidrBlock><gatewayId>local</gatewayId><state>active</state><origin>CreateRouteTable</origin></item>\
<item><destinationCidrBlock>0.0.0.0/0</destinationCidrBlock><natGatewayId>nat-1</natGatewayId><state>blackhole</state><origin>CreateRoute</origin></item>\
<item><destinationIpv6CidrBlock>::/0</destinationIpv6CidrBlock><gatewayId>vgw-1</gatewayId><state>active</state><origin>EnableVgwRoutePropagation</origin></item>\
</routeSet>\
<associationSet>\
<item><routeTableAssociationId>rtbassoc-1</routeTableAssociationId><routeTableId>rtb-a</routeTableId><subnetId>subnet-1</subnetId><main>false</main><associationState><state>associated</state></associationState></item>\
<item><routeTableAssociationId>rtbassoc-2</routeTableAssociationId><routeTableId>rtb-a</routeTableId><gatewayId>igw-1</gatewayId><main>false</main><associationState><state>associated</state></associationState></item>\
<item><routeTableAssociationId>rtbassoc-old</routeTableAssociationId><routeTableId>rtb-a</routeTableId><subnetId>subnet-3</subnetId><main>false</main><associationState><state>disassociated</state></associationState></item>\
</associationSet>\
<propagatingVgwSet><item><gatewayId>vgw-1</gatewayId></item><item><gatewayId>vgw-old</gatewayId></item></propagatingVgwSet>\
<tagSet><item><key>team</key><value>net</value></item><item><key>Name</key><value>public</value></item></tagSet></item>\
<item><routeTableId>rtb-main</routeTableId><vpcId>vpc-a</vpcId><ownerId>123456789012</ownerId>\
<associationSet>\
<item><routeTableAssociationId>rtbassoc-m</routeTableAssociationId><routeTableId>rtb-main</routeTableId><main>true</main><associationState><state>associated</state></associationState></item>\
<item><routeTableAssociationId>rtbassoc-3</routeTableAssociationId><routeTableId>rtb-main</routeTableId><subnetId>subnet-2</subnetId><main>false</main><associationState><state>associated</state></associationState></item>\
</associationSet></item>\
</routeTableSet></DescribeRouteTablesResponse>";

const SUBNETS: &str = "<DescribeSubnetsResponse><subnetSet>\
<item><subnetId>subnet-1</subnetId><vpcId>vpc-a</vpcId><cidrBlock>10.0.1.0/24</cidrBlock>\
<ipv6CidrBlockAssociationSet><item><ipv6CidrBlock>2600:1f18::/64</ipv6CidrBlock><associationId>a1</associationId><ipv6CidrBlockState><state>associated</state></ipv6CidrBlockState></item></ipv6CidrBlockAssociationSet>\
<tagSet><item><key>Name</key><value>web-a</value></item></tagSet></item>\
<item><subnetId>subnet-2</subnetId><vpcId>vpc-a</vpcId><cidrBlock>10.0.2.0/24</cidrBlock></item>\
<item><subnetId>subnet-3</subnetId><vpcId>vpc-a</vpcId><cidrBlock>10.0.3.0/24</cidrBlock></item>\
</subnetSet></DescribeSubnetsResponse>";

/// vgw-2 is attached but not propagated; vgw-old is propagated but no
/// longer attached.
const GATEWAYS: &str = "<DescribeVpnGatewaysResponse><vpnGatewaySet>\
<item><vpnGatewayId>vgw-2</vpnGatewayId></item><item><vpnGatewayId>vgw-1</vpnGatewayId></item>\
</vpnGatewaySet></DescribeVpnGatewaysResponse>";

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
    if body.contains("Action=DescribeVpnGateways") {
        assert!(body.contains("Filter.1.Name=attachment.vpc-id"), "{body}");
        assert!(body.contains("Filter.1.Value.1=vpc-a"), "{body}");
        return (200, GATEWAYS);
    }
    assert!(body.contains("Filter.1.Name=vpc-id"), "{body}");
    assert!(body.contains("Filter.1.Value.1=vpc-a"), "{body}");
    if body.contains("Action=DescribeRouteTables") {
        (200, TABLES)
    } else {
        assert!(body.contains("Action=DescribeSubnets"), "{body}");
        (200, SUBNETS)
    }
}

/// The page of the route table `id` of `vpc-a`, then the own read of each
/// of its tabs.
async fn with_tabs(vpc: &VpcClient, id: &str) -> RouteTableDetail {
    let mut detail = vpc.route_table_details(id, "vpc-a").await.unwrap();
    (detail.explicit_subnets, detail.implicit_subnets) = vpc.route_table_subnets(&detail).await;
    detail.propagation = Some(vpc.route_propagation(&detail).await);
    detail
}

#[tokio::test]
async fn the_page_reads_routes_and_tags_and_each_tab_its_associations() {
    let detail = client(|body| {
        assert!(
            body.contains("Action=DescribeRouteTables"),
            "the table alone: {body}"
        );
        ok(body)
    })
    .route_table_details("rtb-a", "vpc-a")
    .await
    .unwrap();
    assert_eq!(
        (&detail.explicit_subnets, &detail.propagation),
        (&None, &None)
    );
    let detail = with_tabs(&client(ok), "rtb-a").await;
    assert_eq!(detail.table.route_table_id, "rtb-a");
    assert_eq!(detail.table.name, "public");
    assert!(!detail.table.main);

    let routes: Vec<_> = detail
        .routes
        .iter()
        .map(|r| {
            (
                r.destination.as_str(),
                r.target.as_str(),
                r.status.as_str(),
                r.propagated,
            )
        })
        .collect();
    assert_eq!(
        routes,
        [
            ("10.0.0.0/16", "local", "active", false),
            ("0.0.0.0/0", "nat-1", "blackhole", false),
            ("::/0", "vgw-1", "active", true),
        ]
    );

    let explicit = detail.explicit_subnets.unwrap().unwrap();
    assert_eq!(explicit.len(), 1, "the disassociated subnet-3 is not one");
    assert_eq!(
        (
            explicit[0].name.as_str(),
            explicit[0].subnet_id.as_str(),
            explicit[0].ipv4_cidr.as_str(),
            explicit[0].ipv6_cidr.as_str(),
        ),
        ("web-a", "subnet-1", "10.0.1.0/24", "2600:1f18::/64")
    );
    let implicit: Vec<_> = detail
        .implicit_subnets
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|s| s.subnet_id)
        .collect();
    assert_eq!(implicit, ["subnet-3"], "subnet-2 is explicit on rtb-main");

    assert_eq!(detail.edges.len(), 1);
    assert_eq!(
        (
            detail.edges[0].gateway_id.as_str(),
            detail.edges[0].association_id.as_str(),
            detail.edges[0].state.as_str(),
        ),
        ("igw-1", "rtbassoc-2", "associated")
    );
    assert_eq!(
        detail.tags,
        [
            ("Name".to_string(), "public".to_string()),
            ("team".to_string(), "net".to_string()),
        ]
    );
    let propagation: Vec<_> = detail
        .propagation
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|p| (p.gateway_id, p.propagating))
        .collect();
    assert_eq!(
        propagation,
        [
            ("vgw-1".to_string(), true),
            ("vgw-2".to_string(), false),
            ("vgw-old".to_string(), true),
        ]
    );
}

#[tokio::test]
async fn a_denied_subnets_read_marks_only_the_subnet_sections() {
    let detail = with_tabs(
        &client(|body| {
            if body.contains("Action=DescribeSubnets") {
                (403, DENIED)
            } else {
                ok(body)
            }
        }),
        "rtb-a",
    )
    .await;
    assert!(detail
        .explicit_subnets
        .unwrap()
        .unwrap_err()
        .contains("denied"));
    assert!(detail.implicit_subnets.unwrap().is_err());
    assert_eq!(detail.routes.len(), 3, "the table itself still shows");
    let detail = with_tabs(
        &client(|body| {
            if body.contains("Action=DescribeVpnGateways") {
                (403, DENIED)
            } else {
                ok(body)
            }
        }),
        "rtb-a",
    )
    .await;
    assert!(detail
        .propagation
        .unwrap()
        .unwrap_err()
        .contains("DescribeVpnGateways"));
    assert!(detail.explicit_subnets.unwrap().is_ok());
}

#[tokio::test]
async fn a_table_that_is_gone_or_denied_is_an_error() {
    let gone = client(ok).route_table_details("rtb-gone", "vpc-a").await;
    assert!(gone
        .unwrap_err()
        .to_string()
        .contains("rtb-gone was not found"));
    let denied = client(|body| {
        if body.contains("Action=DescribeRouteTables") {
            (403, DENIED)
        } else {
            ok(body)
        }
    })
    .route_table_details("rtb-a", "vpc-a")
    .await;
    assert!(denied.is_err());
}
