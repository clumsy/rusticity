//! Related resources of the VPC lists from faked EC2 describe responses:
//! only read-only, scoped calls, and only the IDs they name.
use super::*;

/// One response per EC2 action, as small as the readers need. `subnet-2`
/// has no route table of its own, so it takes the main one.
fn ec2_body(body: &str) -> String {
    let action = body
        .split('&')
        .find_map(|part| part.strip_prefix("Action="))
        .unwrap_or_default();
    let inner = match action {
        "DescribeSubnets" if body.contains("subnet-2") => {
            "<subnetSet><item><subnetId>subnet-2</subnetId><vpcId>vpc-1</vpcId></item></subnetSet>"
        }
        "DescribeSubnets" => {
            "<subnetSet><item><subnetId>subnet-1</subnetId><vpcId>vpc-1</vpcId>\
             <tagSet><item><key>Name</key><value>public-a</value></item></tagSet></item></subnetSet>"
        }
        "DescribeRouteTables" => {
            "<routeTableSet>\
             <item><routeTableId>rtb-1</routeTableId><vpcId>vpc-1</vpcId>\
             <associationSet><item><subnetId>subnet-1</subnetId><main>false</main></item></associationSet>\
             <routeSet><item><gatewayId>local</gatewayId></item><item><gatewayId>igw-1</gatewayId></item>\
             <item><natGatewayId>nat-1</natGatewayId></item></routeSet></item>\
             <item><routeTableId>rtb-main</routeTableId><vpcId>vpc-1</vpcId>\
             <associationSet><item><main>true</main></item></associationSet></item>\
             </routeTableSet>"
        }
        "DescribeNetworkAcls" => {
            "<networkAclSet><item><networkAclId>acl-1</networkAclId><vpcId>vpc-1</vpcId>\
             <associationSet><item><subnetId>subnet-1</subnetId></item></associationSet></item></networkAclSet>"
        }
        "DescribeSecurityGroups" => {
            "<securityGroupInfo><item><groupId>sg-1</groupId><groupName>web</groupName><vpcId>vpc-1</vpcId>\
             <ipPermissions><item><groups>\
             <item><userId>123456789012</userId><groupId>sg-2</groupId></item>\
             <item><userId>999999999999</userId><groupId>sg-9</groupId></item>\
             <item><userId>123456789012</userId><groupId>sg-1</groupId></item>\
             </groups></item></ipPermissions></item></securityGroupInfo>"
        }
        "DescribeInternetGateways" => {
            "<internetGatewaySet><item><internetGatewayId>igw-1</internetGatewayId>\
             <attachmentSet><item><vpcId>vpc-1</vpcId><state>available</state></item></attachmentSet>\
             </item></internetGatewaySet>"
        }
        "DescribeNatGateways" => {
            "<natGatewaySet>\
             <item><natGatewayId>nat-1</natGatewayId><vpcId>vpc-1</vpcId><subnetId>subnet-1</subnetId>\
             <state>available</state><natGatewayAddressSet><item><allocationId>eipalloc-1</allocationId>\
             <networkInterfaceId>eni-1</networkInterfaceId></item></natGatewayAddressSet></item>\
             <item><natGatewayId>nat-gone</natGatewayId><vpcId>vpc-1</vpcId><state>deleted</state></item>\
             </natGatewaySet>"
        }
        "DescribeVpcEndpoints" => {
            "<vpcEndpointSet><item><vpcEndpointId>vpce-1</vpcEndpointId><vpcId>vpc-1</vpcId>\
             <subnetIdSet><item>subnet-1</item></subnetIdSet><routeTableIdSet><item>rtb-1</item></routeTableIdSet>\
             <groupSet><item><groupId>sg-1</groupId></item></groupSet>\
             <networkInterfaceIdSet><item>eni-2</item></networkInterfaceIdSet></item></vpcEndpointSet>"
        }
        "DescribeAddresses" => {
            "<addressesSet><item><allocationId>eipalloc-1</allocationId><instanceId>i-1</instanceId>\
             <networkInterfaceId>eni-1</networkInterfaceId></item></addressesSet>"
        }
        "DescribeTransitGatewayAttachments" => {
            "<transitGatewayAttachments>\
             <item><transitGatewayAttachmentId>tgw-attach-1</transitGatewayAttachmentId>\
             <transitGatewayId>tgw-1</transitGatewayId><resourceType>vpc</resourceType>\
             <resourceId>vpc-1</resourceId></item>\
             <item><transitGatewayAttachmentId>tgw-attach-2</transitGatewayAttachmentId>\
             <transitGatewayId>tgw-1</transitGatewayId><resourceType>vpn</resourceType>\
             <resourceId>vpn-1</resourceId></item>\
             <item><transitGatewayAttachmentId>tgw-attach-3</transitGatewayAttachmentId>\
             <transitGatewayId>tgw-1</transitGatewayId><resourceType>peering</resourceType>\
             <resourceId>tgw-9</resourceId></item>\
             <item><transitGatewayAttachmentId>tgw-attach-4</transitGatewayAttachmentId>\
             <transitGatewayId>tgw-1</transitGatewayId><resourceType>direct-connect-gateway</resourceType>\
             <resourceId>11111111-2222-3333-4444-555555555555</resourceId></item>\
             </transitGatewayAttachments>"
        }
        "DescribeTransitGatewayPeeringAttachments" => {
            "<transitGatewayPeeringAttachments><item>\
             <transitGatewayAttachmentId>tgw-attach-3</transitGatewayAttachmentId>\
             <requesterTgwInfo><transitGatewayId>tgw-1</transitGatewayId>\
             <ownerId>123456789012</ownerId><region>us-east-1</region></requesterTgwInfo>\
             <accepterTgwInfo><transitGatewayId>tgw-9</transitGatewayId>\
             <ownerId>999999999999</ownerId><region>eu-west-1</region></accepterTgwInfo>\
             </item></transitGatewayPeeringAttachments>"
        }
        "DescribeTransitGatewayRouteTables" => {
            "<transitGatewayRouteTables><item>\
             <transitGatewayRouteTableId>tgw-rtb-1</transitGatewayRouteTableId>\
             <transitGatewayId>tgw-1</transitGatewayId></item></transitGatewayRouteTables>"
        }
        other => panic!("Unexpected EC2 action {other}: {body}"),
    };
    format!("<{action}Response>{inner}</{action}Response>")
}

/// Every result of `kind` `id`, and each request body sent.
async fn related(kind: ResourceKind, id: &str) -> (Vec<Resource>, Vec<String>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();
    let config = test_config(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap())
            .unwrap()
            .to_string();
        captured.lock().unwrap().push(body.clone());
        http::Response::builder()
            .status(200)
            .body(ec2_body(&body).into_bytes())
            .unwrap()
    });
    let source = Resource::new(kind, id, id, "us-east-1");
    let (tx, mut rx) = mpsc::channel(4);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    assert!(warnings.is_empty(), "{warnings:?}");
    let requests = requests.lock().unwrap().clone();
    (resources, requests)
}

/// The (kind, id) of each result, sorted.
fn found(resources: &[Resource]) -> Vec<(ResourceKind, String)> {
    let mut found: Vec<_> = resources.iter().map(|r| (r.kind, r.id.clone())).collect();
    found.sort();
    found
}

fn ids(pairs: &[(ResourceKind, &str)]) -> Vec<(ResourceKind, String)> {
    let mut ids: Vec<_> = pairs.iter().map(|(k, id)| (*k, id.to_string())).collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn a_vpc_lists_what_it_holds_with_filtered_reads() {
    use ResourceKind::*;
    let (resources, requests) = related(Vpc, "vpc-1").await;
    // Each kind once, from one filtered describe; a deleted NAT gateway is gone.
    assert_eq!(
        found(&resources),
        ids(&[
            (Subnet, "subnet-1"),
            (RouteTable, "rtb-1"),
            (RouteTable, "rtb-main"),
            (NetworkAcl, "acl-1"),
            (SecurityGroup, "sg-1"),
            (InternetGateway, "igw-1"),
            (NatGateway, "nat-1"),
            (VpcEndpoint, "vpce-1"),
        ])
    );
    let name = |id: &str| resources.iter().find(|r| r.id == id).unwrap().name.clone();
    assert_eq!(name("subnet-1"), "public-a", "the Name tag");
    assert_eq!(name("sg-1"), "web", "the group name");
    assert_eq!(name("rtb-1"), "rtb-1", "no Name tag");
    assert_eq!(requests.len(), VPC_PARTS);
    for body in &requests {
        assert!(body.contains("Action=Describe"), "{body}");
        assert!(
            body.contains("vpc-id") && body.contains("vpc-1"),
            "scoped: {body}"
        );
    }
}

#[tokio::test]
async fn a_subnet_names_its_vpc_route_table_and_network_acl() {
    use ResourceKind::*;
    let (resources, _) = related(Subnet, "subnet-1").await;
    assert_eq!(
        found(&resources),
        ids(&[(Vpc, "vpc-1"), (RouteTable, "rtb-1"), (NetworkAcl, "acl-1")])
    );
    // No route table of its own: the main one of its VPC.
    let (resources, _) = related(Subnet, "subnet-2").await;
    assert!(found(&resources).contains(&(RouteTable, "rtb-main".into())));
    assert!(!found(&resources).contains(&(RouteTable, "rtb-1".into())));
}

/// A source and the (kind, id) of everything it names.
type Case = (
    ResourceKind,
    &'static str,
    &'static [(ResourceKind, &'static str)],
);

#[tokio::test]
async fn each_vpc_resource_names_what_its_page_links_to() {
    use ResourceKind::*;
    let cases: [Case; 7] = [
        (
            RouteTable,
            "rtb-1",
            &[
                (Vpc, "vpc-1"),
                (Subnet, "subnet-1"),
                (InternetGateway, "igw-1"),
                (NatGateway, "nat-1"),
            ],
        ),
        (NetworkAcl, "acl-1", &[(Vpc, "vpc-1"), (Subnet, "subnet-1")]),
        (
            SecurityGroup,
            "sg-1",
            &[
                (Vpc, "vpc-1"),
                (SecurityGroup, "sg-2"),
                (SecurityGroup, "sg-9"),
            ],
        ),
        (InternetGateway, "igw-1", &[(Vpc, "vpc-1")]),
        (
            VpcEndpoint,
            "vpce-1",
            &[
                (Vpc, "vpc-1"),
                (Subnet, "subnet-1"),
                (RouteTable, "rtb-1"),
                (SecurityGroup, "sg-1"),
                (Reference, "network-interface/eni-2"),
            ],
        ),
        (
            ElasticIp,
            "eipalloc-1",
            &[(Instance, "i-1"), (Reference, "network-interface/eni-1")],
        ),
        (
            NatGateway,
            "nat-1",
            &[
                (Vpc, "vpc-1"),
                (Subnet, "subnet-1"),
                (ElasticIp, "eipalloc-1"),
                (Reference, "network-interface/eni-1"),
            ],
        ),
    ];
    for (kind, id, expected) in cases {
        let (resources, requests) = related(kind, id).await;
        assert_eq!(found(&resources), ids(expected), "{kind:?} {id}");
        assert!(
            requests
                .iter()
                .all(|b| b.contains("Action=Describe") && b.contains(id)),
            "one scoped read: {requests:?}"
        );
    }
}

#[tokio::test]
async fn a_group_in_another_account_keeps_that_account() {
    let (resources, _) = related(ResourceKind::SecurityGroup, "sg-1").await;
    let arn = |id: &str| resources.iter().find(|r| r.id == id).unwrap().arn.clone();
    assert_eq!(
        arn("sg-9"),
        "arn:aws:ec2:us-east-1:999999999999:security-group/sg-9"
    );
    assert_eq!(
        arn("sg-2"),
        "arn:aws:ec2:us-east-1:123456789012:security-group/sg-2"
    );
}

#[test]
fn stack_resources_of_these_types_resolve_to_their_kinds() {
    let config = test_config(|request| panic!("no request: {:?}", request.uri()));
    for (resource_type, id, kind) in [
        ("AWS::EC2::Subnet", "subnet-1", ResourceKind::Subnet),
        (
            "AWS::EC2::SecurityGroup",
            "sg-1",
            ResourceKind::SecurityGroup,
        ),
        ("AWS::EC2::RouteTable", "rtb-1", ResourceKind::RouteTable),
        (
            "AWS::EC2::InternetGateway",
            "igw-1",
            ResourceKind::InternetGateway,
        ),
        ("AWS::EC2::VPCEndpoint", "vpce-1", ResourceKind::VpcEndpoint),
        ("AWS::EC2::NatGateway", "nat-1", ResourceKind::NatGateway),
        ("AWS::EC2::NetworkAcl", "acl-1", ResourceKind::NetworkAcl),
    ] {
        let resource = super::super::cfn_resource(resource_type, id, &config).unwrap();
        assert_eq!((resource.kind, resource.id.as_str()), (kind, id));
    }
    // An Elastic IP physical ID is its address: kept as the stack names it.
    let eip = super::super::cfn_resource("AWS::EC2::EIP", "203.0.113.7", &config).unwrap();
    assert_eq!(eip.kind, ResourceKind::Reference);
}

#[tokio::test]
async fn a_transit_gateway_names_what_it_attaches_and_its_route_tables() {
    use ResourceKind::*;
    let (resources, requests) = related(TransitGateway, "tgw-1").await;
    let found: Vec<(ResourceKind, &str, &str, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.id.as_str(), r.region.as_str(), r.arn.as_str()))
        .collect();
    assert!(
        found.contains(&(
            Vpc,
            "vpc-1",
            "us-east-1",
            "arn:aws:ec2:us-east-1:123456789012:vpc/vpc-1"
        )),
        "{found:?}"
    );
    assert!(
        found.contains(&(
            TransitGateway,
            "tgw-9",
            "eu-west-1",
            "arn:aws:ec2:eu-west-1:999999999999:transit-gateway/tgw-9"
        )),
        "the peer, in its own Region and account: {found:?}"
    );
    for (id, resource_type) in [
        ("vpn-1", "vpn-connection"),
        ("tgw-rtb-1", "transit-gateway-route-table"),
    ] {
        let arn = format!("arn:aws:ec2:us-east-1:123456789012:{resource_type}/{id}");
        assert!(
            resources
                .iter()
                .any(|r| r.kind == Reference && r.arn == arn),
            "{arn}: {found:?}"
        );
    }
    assert_eq!(resources.len(), 4, "no Direct Connect gateway: {found:?}");
    assert_eq!(requests.len(), 3);
    for body in &requests {
        assert!(body.contains("Action=DescribeTransitGateway"), "{body}");
        assert!(
            body.contains("tgw-1") || body.contains("tgw-attach-3"),
            "scoped: {body}"
        );
    }
}

#[test]
fn route_table_and_attachment_ids_are_no_transit_gateways() {
    let mut config = crate::config::AwsConfig::dummy(Some("us-east-1".into()));
    config.account_id = "123456789012".into();
    let route_table = super::super::vpc::ec2_id(&config, "tgw-rtb-1").unwrap();
    assert_eq!(route_table.kind, ResourceKind::Reference);
    assert!(route_table
        .arn
        .ends_with(":transit-gateway-route-table/tgw-rtb-1"));
    let gateway = super::super::vpc::ec2_id(&config, "tgw-1").unwrap();
    assert_eq!(gateway.kind, ResourceKind::TransitGateway);
}
