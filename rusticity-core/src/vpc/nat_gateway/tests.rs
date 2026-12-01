use crate::config::AwsConfig;
use crate::VpcClient;
use aws_smithy_http_client::test_util::infallible_client_fn;

const DENIED: &str = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>";

const GATEWAY: &str = "<DescribeNatGatewaysResponse><natGatewaySet><item>\
<natGatewayId>nat-1</natGatewayId><vpcId>vpc-a</vpcId><subnetId>subnet-1</subnetId>\
<state>available</state><connectivityType>public</connectivityType>\
<natGatewayAddressSet>\
<item><privateIp>10.0.1.9</privateIp><publicIp>3.3.3.9</publicIp><allocationId>eipalloc-9</allocationId><associationId>eipassoc-9</associationId><networkInterfaceId>eni-1</networkInterfaceId><isPrimary>false</isPrimary><status>succeeded</status></item>\
<item><privateIp>10.0.1.5</privateIp><publicIp>3.3.3.5</publicIp><allocationId>eipalloc-1</allocationId><networkInterfaceId>eni-1</networkInterfaceId><isPrimary>true</isPrimary><status>succeeded</status></item>\
<item><privateIp>10.0.1.7</privateIp><networkInterfaceId>eni-1</networkInterfaceId><isPrimary>false</isPrimary><status>failed</status><failureMessage>No free address</failureMessage></item>\
</natGatewayAddressSet>\
<tagSet><item><key>team</key><value>net</value></item><item><key>Name</key><value>egress</value></item></tagSet>\
</item></natGatewaySet></DescribeNatGatewaysResponse>";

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
async fn the_page_reads_the_gateway_its_secondary_addresses_and_tags() {
    let detail = client(|body| {
        assert!(body.contains("Action=DescribeNatGateways"), "{body}");
        assert!(body.contains("NatGatewayId.1=nat-1"), "{body}");
        (200, GATEWAY)
    })
    .nat_gateway_details("nat-1")
    .await
    .unwrap();
    assert_eq!(detail.gateway.name, "egress");
    assert_eq!(detail.gateway.primary_public_ip, "3.3.3.5");
    let private: Vec<_> = detail
        .secondary
        .iter()
        .map(|a| a.private_ip.as_str())
        .collect();
    assert_eq!(private, ["10.0.1.7", "10.0.1.9"], "the primary is not one");
    assert_eq!(detail.secondary[0].status, "failed");
    assert_eq!(detail.secondary[0].failure_message, "No free address");
    assert_eq!(detail.secondary[1].allocation_id, "eipalloc-9");
    assert_eq!(detail.secondary[1].association_id, "eipassoc-9");
    assert_eq!(
        detail.tags,
        [
            ("Name".to_string(), "egress".to_string()),
            ("team".to_string(), "net".to_string()),
        ]
    );
}

#[tokio::test]
async fn a_gateway_that_is_gone_or_denied_is_an_error() {
    let gone = client(|_| (200, GATEWAY))
        .nat_gateway_details("nat-gone")
        .await;
    assert!(gone
        .unwrap_err()
        .to_string()
        .contains("nat-gone was not found"));
    assert!(client(|_| (403, DENIED))
        .nat_gateway_details("nat-1")
        .await
        .is_err());
}
