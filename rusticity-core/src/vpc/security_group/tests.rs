use crate::config::AwsConfig;
use crate::VpcClient;
use aws_smithy_http_client::test_util::infallible_client_fn;

const DENIED: &str = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>";
const GROUP: &str = "<DescribeSecurityGroupsResponse><securityGroupInfo><item><groupId>sg-a</groupId><groupName>web</groupName><groupDescription>web access</groupDescription><vpcId>vpc-a</vpcId><ownerId>123456789012</ownerId><ipPermissions><item><ipProtocol>tcp</ipProtocol><fromPort>443</fromPort><toPort>443</toPort><ipRanges><item><cidrIp>0.0.0.0/0</cidrIp></item></ipRanges></item></ipPermissions><tagSet><item><key>team</key><value>web</value></item><item><key>Name</key><value>web-sg</value></item></tagSet></item></securityGroupInfo></DescribeSecurityGroupsResponse>";
const ASSOCIATIONS: &str = "<DescribeSecurityGroupVpcAssociationsResponse><securityGroupVpcAssociationSet>\
<item><groupId>sg-a</groupId><vpcId>vpc-z</vpcId><vpcOwnerId>210987654321</vpcOwnerId><state>associating</state></item>\
<item><groupId>sg-a</groupId><vpcId>vpc-b</vpcId><vpcOwnerId>123456789012</vpcOwnerId><state>associated</state></item>\
</securityGroupVpcAssociationSet></DescribeSecurityGroupVpcAssociationsResponse>";
const RULES: &str = "<DescribeSecurityGroupRulesResponse><securityGroupRuleSet><item><securityGroupRuleId>sgr-2</securityGroupRuleId><groupId>sg-a</groupId><isEgress>false</isEgress><ipProtocol>tcp</ipProtocol><fromPort>22</fromPort><toPort>22</toPort><cidrIpv6>::/0</cidrIpv6><description>ssh</description></item><item><securityGroupRuleId>sgr-1</securityGroupRuleId><groupId>sg-a</groupId><isEgress>false</isEgress><ipProtocol>tcp</ipProtocol><fromPort>443</fromPort><toPort>443</toPort><cidrIpv4>0.0.0.0/0</cidrIpv4><tagSet><item><key>Name</key><value>public-https</value></item></tagSet></item><item><securityGroupRuleId>sgr-3</securityGroupRuleId><groupId>sg-a</groupId><isEgress>true</isEgress><ipProtocol>-1</ipProtocol><fromPort>-1</fromPort><toPort>-1</toPort><referencedGroupInfo><groupId>sg-b</groupId></referencedGroupInfo></item><item><securityGroupRuleId>sgr-9</securityGroupRuleId><groupId>sg-other</groupId><isEgress>false</isEgress><ipProtocol>udp</ipProtocol><fromPort>53</fromPort><toPort>53</toPort><cidrIpv4>10.0.0.0/8</cidrIpv4></item></securityGroupRuleSet></DescribeSecurityGroupRulesResponse>";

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
async fn the_page_reads_the_group_its_tags_and_only_its_own_rules() {
    let vpc = client(|body| {
        if body.contains("Action=DescribeSecurityGroups&") {
            assert!(body.contains("GroupId.1=sg-a"), "{body}");
            (200, GROUP)
        } else if body.contains("Action=DescribeSecurityGroupVpcAssociations&") {
            assert!(body.contains("Filter.1.Name=group-id"), "{body}");
            assert!(body.contains("Filter.1.Value.1=sg-a"), "{body}");
            (200, ASSOCIATIONS)
        } else {
            assert!(
                body.contains("Action=DescribeSecurityGroupRules&"),
                "{body}"
            );
            assert!(body.contains("Filter.1.Name=group-id"), "{body}");
            (200, RULES)
        }
    });
    let detail = vpc.security_group_details("sg-a").await.unwrap();
    assert_eq!(detail.vpc_associations, None, "read by its tab");
    assert_eq!(detail.group.group_name, "web");
    assert_eq!(detail.group.name, "web-sg");
    assert_eq!(detail.group.description, "web access");
    assert_eq!(
        detail.tags,
        [
            ("Name".to_string(), "web-sg".to_string()),
            ("team".to_string(), "web".to_string()),
        ]
    );
    let inbound = detail.inbound.unwrap();
    let ids: Vec<_> = inbound.iter().map(|r| r.rule_id.as_str()).collect();
    assert_eq!(ids, ["sgr-2", "sgr-1"], "sg-other rules never show");
    let https = &inbound[1];
    assert_eq!(
        (
            https.name.as_str(),
            https.ip_version.as_str(),
            https.rule_type.as_str(),
            https.protocol.as_str(),
            https.port_range.as_str(),
            https.peer.as_str(),
        ),
        ("public-https", "IPv4", "HTTPS", "TCP", "443", "0.0.0.0/0")
    );
    assert_eq!(
        (
            inbound[0].ip_version.as_str(),
            inbound[0].rule_type.as_str()
        ),
        ("IPv6", "SSH")
    );
    let outbound = detail.outbound.unwrap();
    assert_eq!(outbound.len(), 1);
    assert_eq!(
        (
            outbound[0].ip_version.as_str(),
            outbound[0].rule_type.as_str(),
            outbound[0].protocol.as_str(),
            outbound[0].port_range.as_str(),
            outbound[0].peer.as_str(),
        ),
        ("", "All traffic", "All", "All", "sg-b")
    );
    let associations: Vec<_> = vpc
        .vpc_associations("sg-a")
        .await
        .unwrap()
        .into_iter()
        .map(|a| (a.vpc_id, a.vpc_owner_id, a.state))
        .collect();
    assert_eq!(
        associations,
        [
            ("vpc-b".into(), "123456789012".into(), "associated".into()),
            ("vpc-z".into(), "210987654321".into(), "associating".into()),
        ],
        "by VPC ID"
    );
}

#[tokio::test]
async fn denied_rules_leave_the_group_and_its_tags_on_the_page() {
    let vpc = client(|body| {
        if body.contains("Action=DescribeSecurityGroups&") {
            (200, GROUP)
        } else {
            (403, DENIED)
        }
    });
    let detail = vpc.security_group_details("sg-a").await.unwrap();
    assert_eq!(detail.group.group_id, "sg-a");
    assert_eq!(detail.tags.len(), 2);
    assert!(detail
        .inbound
        .unwrap_err()
        .contains("UnauthorizedOperation"));
    assert!(detail.outbound.is_err());
    assert!(vpc
        .vpc_associations("sg-a")
        .await
        .unwrap_err()
        .contains("DescribeSecurityGroupVpcAssociations"));
}

#[tokio::test]
async fn a_missing_or_denied_group_is_an_error() {
    let missing = client(|body| {
        if body.contains("Action=DescribeSecurityGroups&") {
            (
                200,
                "<DescribeSecurityGroupsResponse><securityGroupInfo/></DescribeSecurityGroupsResponse>",
            )
        } else {
            (200, RULES)
        }
    })
    .security_group_details("sg-a")
    .await
    .unwrap_err();
    assert!(format!("{missing:#}").contains("sg-a was not found"));
    let denied = client(|_| (403, DENIED))
        .security_group_details("sg-a")
        .await;
    assert!(denied.is_err());
}

#[test]
fn rule_types_follow_the_console_names() {
    use aws_sdk_ec2::types::SecurityGroupRule;
    let rule = |protocol: &str, from: i32, to: i32| {
        crate::ec2::detail::rule_row(
            &SecurityGroupRule::builder()
                .ip_protocol(protocol)
                .from_port(from)
                .to_port(to)
                .build(),
            "",
        )
    };
    let cases = [
        (("tcp", 0, 65535), ("All TCP", "0 - 65535")),
        (("udp", 0, 65535), ("All UDP", "0 - 65535")),
        (("udp", 53, 53), ("DNS (UDP)", "53")),
        (("tcp", 3306, 3306), ("MYSQL/Aurora", "3306")),
        (("tcp", 8080, 8090), ("Custom TCP", "8080 - 8090")),
        (("6", 5432, 5432), ("PostgreSQL", "5432")),
        (("icmp", -1, -1), ("All ICMP - IPv4", "All")),
        (("icmp", 8, -1), ("Custom ICMP - IPv4", "8")),
        (("icmpv6", -1, -1), ("All ICMP - IPv6", "All")),
        (("50", -1, -1), ("Custom protocol", "All")),
    ];
    for ((protocol, from, to), (rule_type, ports)) in cases {
        let row = rule(protocol, from, to);
        assert_eq!(
            (row.rule_type.as_str(), row.port_range.as_str()),
            (rule_type, ports),
            "{protocol} {from} {to}"
        );
    }
}
