use crate::config::AwsConfig;
use crate::VpcClient;
use aws_smithy_http_client::test_util::infallible_client_fn;

const DENIED: &str = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>";

const FLOW_LOGS: &str = "<DescribeFlowLogsResponse><flowLogSet>\
<item><flowLogId>fl-1</flowLogId><trafficType>ACCEPT</trafficType><logDestinationType>s3</logDestinationType>\
<logDestination>arn:aws:s3:::logs</logDestination></item>\
</flowLogSet></DescribeFlowLogsResponse>";

fn attribute(name: &str, value: bool) -> String {
    format!(
        "<DescribeVpcAttributeResponse><vpcId>vpc-a</vpcId><{name}><value>{value}</value></{name}></DescribeVpcAttributeResponse>"
    )
}

fn client(respond: fn(&str) -> (u16, String)) -> VpcClient {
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

fn ok(body: &str) -> (u16, String) {
    if body.contains("Action=DescribeFlowLogs") {
        assert!(body.contains("Filter.1.Name=resource-id"), "{body}");
        assert!(body.contains("Filter.1.Value.1=vpc-a"), "{body}");
        return (200, FLOW_LOGS.into());
    }
    assert!(body.contains("Action=DescribeVpcAttribute"), "{body}");
    assert!(body.contains("VpcId=vpc-a"), "{body}");
    if body.contains("Attribute=enableDnsHostnames") {
        (200, attribute("enableDnsHostnames", true))
    } else if body.contains("Attribute=enableDnsSupport") {
        (200, attribute("enableDnsSupport", true))
    } else {
        assert!(
            body.contains("Attribute=enableNetworkAddressUsageMetrics"),
            "{body}"
        );
        (200, attribute("enableNetworkAddressUsageMetrics", false))
    }
}

#[tokio::test]
async fn the_vpc_page_reads_its_attributes_and_flow_logs() {
    let sections = client(ok).vpc_sections("vpc-a").await;
    let attributes = sections.attributes.unwrap();
    assert_eq!(attributes.dns_hostnames, Some(true));
    assert_eq!(attributes.dns_resolution, Some(true));
    assert_eq!(attributes.address_usage_metrics, Some(false));
    let logs = sections.flow_logs.unwrap();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].flow_log_id, "fl-1");
    assert_eq!(logs[0].filter, "ACCEPT");
    assert_eq!(logs[0].destination, "arn:aws:s3:::logs", "no log group");
}

#[tokio::test]
async fn a_denied_part_fails_only_itself() {
    let sections = client(|body| {
        if body.contains("Attribute=enableDnsSupport") {
            (403, DENIED.into())
        } else {
            ok(body)
        }
    })
    .vpc_sections("vpc-a")
    .await;
    assert!(sections
        .attributes
        .unwrap_err()
        .contains("DescribeVpcAttribute"));
    assert_eq!(sections.flow_logs.unwrap().len(), 1);
    let sections = client(|body| {
        if body.contains("Action=DescribeFlowLogs") {
            (403, DENIED.into())
        } else {
            ok(body)
        }
    })
    .vpc_sections("vpc-a")
    .await;
    assert!(sections.attributes.is_ok());
    assert!(sections.flow_logs.unwrap_err().contains("DescribeFlowLogs"));
}
