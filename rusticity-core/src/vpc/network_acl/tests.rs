use crate::config::AwsConfig;
use crate::VpcClient;
use aws_smithy_http_client::test_util::infallible_client_fn;

const DENIED: &str = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>";

/// The second page: a custom ACL with no subnets and no rules but the
/// default ones.
const PAGE_2: &str = "<DescribeNetworkAclsResponse><networkAclSet><item>\
<networkAclId>acl-a</networkAclId><vpcId>vpc-a</vpcId><default>false</default><ownerId>123456789012</ownerId>\
<associationSet/>\
<entrySet>\
<item><ruleNumber>32767</ruleNumber><protocol>-1</protocol><ruleAction>deny</ruleAction><egress>false</egress><cidrBlock>0.0.0.0/0</cidrBlock></item>\
<item><ruleNumber>32767</ruleNumber><protocol>-1</protocol><ruleAction>deny</ruleAction><egress>true</egress><cidrBlock>0.0.0.0/0</cidrBlock></item>\
</entrySet>\
<tagSet><item><key>Name</key><value>locked</value></item></tagSet>\
</item></networkAclSet></DescribeNetworkAclsResponse>";

/// The first page: the default ACL of the VPC with two subnets and IPv6
/// rules, then a token for the second page.
const PAGE_1: &str = "<DescribeNetworkAclsResponse><networkAclSet><item>\
<networkAclId>acl-b</networkAclId><vpcId>vpc-a</vpcId><default>true</default><ownerId>123456789012</ownerId>\
<associationSet>\
<item><networkAclAssociationId>aclassoc-1</networkAclAssociationId><networkAclId>acl-b</networkAclId><subnetId>subnet-1</subnetId></item>\
<item><networkAclAssociationId>aclassoc-2</networkAclAssociationId><networkAclId>acl-b</networkAclId><subnetId>subnet-2</subnetId></item>\
</associationSet>\
<entrySet>\
<item><ruleNumber>100</ruleNumber><protocol>-1</protocol><ruleAction>allow</ruleAction><egress>false</egress><cidrBlock>0.0.0.0/0</cidrBlock></item>\
<item><ruleNumber>101</ruleNumber><protocol>-1</protocol><ruleAction>allow</ruleAction><egress>false</egress><ipv6CidrBlock>::/0</ipv6CidrBlock></item>\
<item><ruleNumber>32767</ruleNumber><protocol>-1</protocol><ruleAction>deny</ruleAction><egress>false</egress><cidrBlock>0.0.0.0/0</cidrBlock></item>\
<item><ruleNumber>100</ruleNumber><protocol>-1</protocol><ruleAction>allow</ruleAction><egress>true</egress><cidrBlock>0.0.0.0/0</cidrBlock></item>\
<item><ruleNumber>32767</ruleNumber><protocol>-1</protocol><ruleAction>deny</ruleAction><egress>true</egress><cidrBlock>0.0.0.0/0</cidrBlock></item>\
</entrySet>\
</item></networkAclSet><nextToken>page2</nextToken></DescribeNetworkAclsResponse>";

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
async fn network_acls_read_every_page_with_subnets_and_rule_counts() {
    let rows = client(|body| {
        assert!(body.contains("Action=DescribeNetworkAcls&"), "{body}");
        if body.contains("NextToken=page2") {
            (200, PAGE_2)
        } else {
            (200, PAGE_1)
        }
    })
    .list_network_acls()
    .await
    .unwrap();
    let ids: Vec<_> = rows.iter().map(|r| r.network_acl_id.as_str()).collect();
    assert_eq!(ids, ["acl-a", "acl-b"], "sorted by ID across pages");

    let custom = &rows[0];
    assert_eq!(custom.name, "locked");
    assert!(custom.subnets.is_empty());
    assert_eq!(custom.is_default, Some(false));
    assert_eq!((custom.inbound_rules, custom.outbound_rules), (1, 1));

    let default = &rows[1];
    assert_eq!(default.subnets, ["subnet-1", "subnet-2"]);
    assert_eq!(default.is_default, Some(true));
    assert_eq!(default.vpc_id, "vpc-a");
    assert_eq!(default.owner_id, "123456789012");
    assert_eq!(
        (default.inbound_rules, default.outbound_rules),
        (3, 2),
        "every entry counts, the IPv6 and default rules included"
    );
    assert_eq!(
        default.arn,
        "arn:aws:ec2:us-east-1:123456789012:network-acl/acl-b"
    );
}

#[tokio::test]
async fn a_denied_read_fails_the_list() {
    let vpc = client(|_| (403, DENIED));
    assert!(vpc.list_network_acls().await.is_err());
}

/// One ACL with an ICMP deny, an HTTPS allow and the default rules, tagged,
/// on two of the three subnets of its VPC.
const ONE_ACL: &str = "<DescribeNetworkAclsResponse><networkAclSet><item>\
<networkAclId>acl-b</networkAclId><vpcId>vpc-a</vpcId><default>false</default><ownerId>123456789012</ownerId>\
<associationSet>\
<item><networkAclAssociationId>aclassoc-2</networkAclAssociationId><networkAclId>acl-b</networkAclId><subnetId>subnet-2</subnetId></item>\
<item><networkAclAssociationId>aclassoc-1</networkAclAssociationId><networkAclId>acl-b</networkAclId><subnetId>subnet-1</subnetId></item>\
</associationSet>\
<entrySet>\
<item><ruleNumber>32767</ruleNumber><protocol>-1</protocol><ruleAction>deny</ruleAction><egress>false</egress><cidrBlock>0.0.0.0/0</cidrBlock></item>\
<item><ruleNumber>100</ruleNumber><protocol>6</protocol><ruleAction>allow</ruleAction><egress>false</egress><cidrBlock>0.0.0.0/0</cidrBlock><portRange><from>443</from><to>443</to></portRange></item>\
<item><ruleNumber>90</ruleNumber><protocol>1</protocol><ruleAction>deny</ruleAction><egress>false</egress><cidrBlock>10.9.0.0/16</cidrBlock><icmpTypeCode><type>8</type><code>-1</code></icmpTypeCode></item>\
<item><ruleNumber>32767</ruleNumber><protocol>-1</protocol><ruleAction>deny</ruleAction><egress>true</egress><cidrBlock>0.0.0.0/0</cidrBlock></item>\
</entrySet>\
<tagSet><item><key>team</key><value>net</value></item><item><key>Name</key><value>web-acl</value></item></tagSet>\
</item></networkAclSet></DescribeNetworkAclsResponse>";

const VPC_SUBNETS: &str = "<DescribeSubnetsResponse><subnetSet>\
<item><subnetId>subnet-2</subnetId><vpcId>vpc-a</vpcId><cidrBlock>10.0.2.0/24</cidrBlock></item>\
<item><subnetId>subnet-3</subnetId><vpcId>vpc-a</vpcId><cidrBlock>10.0.3.0/24</cidrBlock></item>\
<item><subnetId>subnet-1</subnetId><vpcId>vpc-a</vpcId><cidrBlock>10.0.1.0/24</cidrBlock>\
<tagSet><item><key>Name</key><value>web-a</value></item></tagSet></item>\
</subnetSet></DescribeSubnetsResponse>";

#[tokio::test]
async fn a_page_reads_its_rules_and_tags_and_its_tab_the_subnets() {
    let vpc = client(|body| {
        if body.contains("Action=DescribeNetworkAcls&") {
            assert!(body.contains("NetworkAclId.1=acl-b"), "{body}");
            (200, ONE_ACL)
        } else {
            assert!(body.contains("Action=DescribeSubnets&"), "{body}");
            assert!(body.contains("Filter.1.Name=vpc-id"), "{body}");
            assert!(body.contains("Filter.1.Value.1=vpc-a"), "{body}");
            (200, VPC_SUBNETS)
        }
    });
    let detail = vpc.network_acl_details("acl-b").await.unwrap();
    assert_eq!(detail.subnets, None, "read by its tab");
    assert_eq!(detail.acl.network_acl_id, "acl-b");
    assert_eq!(detail.acl.name, "web-acl");
    assert_eq!(
        (detail.acl.inbound_rules, detail.acl.outbound_rules),
        (3, 1)
    );

    let numbers: Vec<_> = detail
        .inbound
        .iter()
        .map(|r| r.rule_number.as_str())
        .collect();
    assert_eq!(
        numbers,
        ["90", "100", "*"],
        "evaluation order, default last"
    );
    assert_eq!(detail.inbound[0].action, "Deny");
    assert_eq!(detail.inbound[1].port_range, "443");
    assert_eq!(detail.outbound.len(), 1);
    assert_eq!(detail.outbound[0].rule_number, "*");

    let subnets = vpc.acl_subnets(&detail.acl).await.unwrap();
    let ids: Vec<_> = subnets.iter().map(|s| s.subnet_id.as_str()).collect();
    assert_eq!(ids, ["subnet-1", "subnet-2"], "only its own, by ID");
    assert_eq!(subnets[0].name, "web-a");
    assert_eq!(subnets[0].ipv4_cidr, "10.0.1.0/24");

    assert_eq!(
        detail.tags,
        [
            ("Name".into(), "web-acl".into()),
            ("team".into(), "net".into())
        ]
    );
}

#[tokio::test]
async fn a_denied_subnets_read_fails_only_the_subnet_associations() {
    let vpc = client(|body| {
        if body.contains("Action=DescribeNetworkAcls&") {
            (200, ONE_ACL)
        } else {
            (403, DENIED)
        }
    });
    let detail = vpc.network_acl_details("acl-b").await.unwrap();
    assert!(vpc
        .acl_subnets(&detail.acl)
        .await
        .unwrap_err()
        .contains("UnauthorizedOperation"));
    assert_eq!(detail.inbound.len(), 3, "the rules still show");
}

#[tokio::test]
async fn a_missing_or_denied_acl_fails_the_page() {
    let missing = client(|body| {
        if body.contains("Action=DescribeNetworkAcls&") {
            (
                200,
                "<DescribeNetworkAclsResponse><networkAclSet/></DescribeNetworkAclsResponse>",
            )
        } else {
            (200, VPC_SUBNETS)
        }
    })
    .network_acl_details("acl-b")
    .await;
    assert!(missing.unwrap_err().to_string().contains("was not found"));
    let denied = client(|body| {
        if body.contains("Action=DescribeNetworkAcls&") {
            (403, DENIED)
        } else {
            (200, VPC_SUBNETS)
        }
    });
    assert!(denied.network_acl_details("acl-b").await.is_err());
}
