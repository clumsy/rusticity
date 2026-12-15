use crate::config::AwsConfig;
use crate::VpcClient;
use aws_smithy_http_client::test_util::infallible_client_fn;

const DENIED: &str = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>";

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
async fn route_tables_read_every_page_with_their_current_associations() {
    let rows = client(|body| {
        assert!(body.contains("Action=DescribeRouteTables&"), "{body}");
        if body.contains("NextToken=page2") {
            (200, "<DescribeRouteTablesResponse><routeTableSet><item><routeTableId>rtb-a</routeTableId><vpcId>vpc-a</vpcId><ownerId>123456789012</ownerId><associationSet><item><main>true</main><associationState><state>associated</state></associationState></item></associationSet><tagSet><item><key>Name</key><value>main-table</value></item></tagSet></item></routeTableSet></DescribeRouteTablesResponse>")
        } else {
            (200, "<DescribeRouteTablesResponse><routeTableSet><item><routeTableId>rtb-b</routeTableId><vpcId>vpc-a</vpcId><ownerId>123456789012</ownerId><associationSet><item><main>false</main><subnetId>subnet-1</subnetId><associationState><state>associated</state></associationState></item><item><main>false</main><subnetId>subnet-2</subnetId></item><item><main>false</main><subnetId>subnet-gone</subnetId><associationState><state>disassociated</state></associationState></item><item><main>false</main><gatewayId>igw-a</gatewayId><associationState><state>associated</state></associationState></item></associationSet></item></routeTableSet><nextToken>page2</nextToken></DescribeRouteTablesResponse>")
        }
    })
    .list_route_tables()
    .await
    .unwrap();
    let ids: Vec<_> = rows.iter().map(|r| r.route_table_id.as_str()).collect();
    assert_eq!(ids, ["rtb-a", "rtb-b"]);
    assert!(rows[0].main && rows[0].explicit_subnets.is_empty());
    assert_eq!(rows[0].name, "main-table");
    assert!(!rows[1].main);
    assert_eq!(rows[1].explicit_subnets, ["subnet-1", "subnet-2"]);
    assert_eq!(rows[1].edge_gateways, ["igw-a"]);
    assert_eq!(
        rows[1].arn,
        "arn:aws:ec2:us-east-1:123456789012:route-table/rtb-b"
    );
}

#[tokio::test]
async fn internet_gateways_show_attachment_state_and_a_detached_gateway() {
    let rows = client(|body| {
        assert!(body.contains("Action=DescribeInternetGateways&"), "{body}");
        (200, "<DescribeInternetGatewaysResponse><internetGatewaySet><item><internetGatewayId>igw-b</internetGatewayId><ownerId>123456789012</ownerId><attachmentSet/></item><item><internetGatewayId>igw-a</internetGatewayId><ownerId>123456789012</ownerId><attachmentSet><item><vpcId>vpc-a</vpcId><state>available</state></item></attachmentSet></item></internetGatewaySet></DescribeInternetGatewaysResponse>")
    })
    .list_internet_gateways()
    .await
    .unwrap();
    let rows: Vec<_> = rows
        .iter()
        .map(|g| {
            (
                g.internet_gateway_id.as_str(),
                g.state.as_str(),
                g.vpc_id.as_str(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [("igw-a", "available", "vpc-a"), ("igw-b", "detached", "")]
    );
}

#[tokio::test]
async fn an_internet_gateway_page_reads_the_gateway_and_its_tags() {
    let detail = client(|body| {
        assert!(body.contains("Action=DescribeInternetGateways&"), "{body}");
        assert!(body.contains("InternetGatewayId.1=igw-a"), "{body}");
        (200, "<DescribeInternetGatewaysResponse><internetGatewaySet><item><internetGatewayId>igw-a</internetGatewayId><ownerId>123456789012</ownerId><attachmentSet><item><vpcId>vpc-a</vpcId><state>available</state></item></attachmentSet><tagSet><item><key>team</key><value>net</value></item><item><key>Name</key><value>main-igw</value></item></tagSet></item></internetGatewaySet></DescribeInternetGatewaysResponse>")
    })
    .internet_gateway_details("igw-a")
    .await
    .unwrap();
    assert_eq!(detail.gateway.name, "main-igw");
    assert_eq!(detail.gateway.vpc_id, "vpc-a");
    assert_eq!(
        detail.tags,
        [
            ("Name".to_string(), "main-igw".to_string()),
            ("team".to_string(), "net".to_string()),
        ]
    );
    let gone = client(|_| {
        (
            200,
            "<DescribeInternetGatewaysResponse><internetGatewaySet/></DescribeInternetGatewaysResponse>",
        )
    })
    .internet_gateway_details("igw-a")
    .await
    .unwrap_err();
    assert!(format!("{gone:#}").contains("igw-a was not found"));
    let denied = client(|_| (403, DENIED))
        .internet_gateway_details("igw-a")
        .await
        .unwrap_err();
    assert!(format!("{denied:#}").contains("DescribeInternetGateways"));
}

#[tokio::test]
async fn nat_gateways_show_the_primary_address_and_regional_mode() {
    let rows = client(|body| {
        assert!(body.contains("Action=DescribeNatGateways&"), "{body}");
        (200, "<DescribeNatGatewaysResponse><natGatewaySet><item><natGatewayId>nat-b</natGatewayId><vpcId>vpc-a</vpcId><connectivityType>public</connectivityType><availabilityMode>regional</availabilityMode><state>failed</state><failureMessage>No Elastic IP</failureMessage><createTime>2026-01-02T03:04:05.000Z</createTime><deleteTime>2026-01-03T00:00:00.000Z</deleteTime><natGatewayAddressSet><item><publicIp>203.0.113.9</publicIp><isPrimary>false</isPrimary></item></natGatewayAddressSet></item><item><natGatewayId>nat-a</natGatewayId><vpcId>vpc-a</vpcId><subnetId>subnet-1</subnetId><connectivityType>private</connectivityType><availabilityMode>zonal</availabilityMode><state>available</state><natGatewayAddressSet><item><privateIp>10.0.0.9</privateIp><isPrimary>false</isPrimary></item><item><publicIp>203.0.113.5</publicIp><privateIp>10.0.0.5</privateIp><networkInterfaceId>eni-a</networkInterfaceId><isPrimary>true</isPrimary></item></natGatewayAddressSet></item></natGatewaySet></DescribeNatGatewaysResponse>")
    })
    .list_nat_gateways()
    .await
    .unwrap();
    let ids: Vec<_> = rows.iter().map(|n| n.nat_gateway_id.as_str()).collect();
    assert_eq!(ids, ["nat-a", "nat-b"]);
    let a = &rows[0];
    assert_eq!(
        (
            a.primary_public_ip.as_str(),
            a.primary_private_ip.as_str(),
            a.primary_network_interface.as_str()
        ),
        ("203.0.113.5", "10.0.0.5", "eni-a")
    );
    assert_eq!(
        (a.connectivity_type.as_str(), a.availability_mode.as_str()),
        ("private", "zonal")
    );
    assert_eq!(a.subnet_id, "subnet-1");
    assert_eq!(a.arn, "arn:aws:ec2:us-east-1:123456789012:natgateway/nat-a");
    let b = &rows[1];
    assert_eq!(b.state_message, "No Elastic IP");
    assert_eq!(b.availability_mode, "regional");
    assert!(b.subnet_id.is_empty() && b.primary_public_ip.is_empty());
    assert_eq!(b.created, "2026-01-02 03:04:05 (UTC)");
    assert_eq!(b.deleted, "2026-01-03 00:00:00 (UTC)");
}

#[tokio::test]
async fn a_denied_read_is_an_error_not_an_empty_list() {
    let vpc = client(|_| (403, DENIED));
    assert!(vpc.list_route_tables().await.is_err());
    assert!(vpc.list_internet_gateways().await.is_err());
    assert!(vpc.list_nat_gateways().await.is_err());
}
