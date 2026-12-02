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
