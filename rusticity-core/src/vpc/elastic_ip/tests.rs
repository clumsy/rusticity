use crate::config::AwsConfig;
use crate::VpcClient;
use aws_smithy_http_client::test_util::infallible_client_fn;

const DENIED: &str = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>";

/// An address on an instance, one on a load balancer and an unused one.
const ADDRESSES: &str = "<DescribeAddressesResponse><addressesSet>\
<item><publicIp>203.0.113.9</publicIp><allocationId>eipalloc-b</allocationId><domain>vpc</domain>\
<networkBorderGroup>us-east-1</networkBorderGroup></item>\
<item><publicIp>198.51.100.7</publicIp><allocationId>eipalloc-a</allocationId><domain>vpc</domain>\
<instanceId>i-1</instanceId><associationId>eipassoc-1</associationId><networkInterfaceId>eni-1</networkInterfaceId>\
<networkInterfaceOwnerId>123456789012</networkInterfaceOwnerId><privateIpAddress>10.0.1.5</privateIpAddress>\
<networkBorderGroup>us-east-1</networkBorderGroup><tagSet><item><key>Name</key><value>web-ip</value></item></tagSet></item>\
<item><publicIp>198.51.100.8</publicIp><allocationId>eipalloc-c</allocationId><domain>vpc</domain>\
<serviceManaged>alb</serviceManaged><networkBorderGroup>us-east-1</networkBorderGroup></item>\
</addressesSet></DescribeAddressesResponse>";

/// The first page of reverse DNS records.
const RECORDS_1: &str = "<DescribeAddressesAttributeResponse><addressSet>\
<item><publicIp>198.51.100.7</publicIp><allocationId>eipalloc-a</allocationId><ptrRecord>web.example.com.</ptrRecord></item>\
</addressSet><nextToken>page2</nextToken></DescribeAddressesAttributeResponse>";

/// The second page: an address with no record.
const RECORDS_2: &str = "<DescribeAddressesAttributeResponse><addressSet>\
<item><publicIp>203.0.113.9</publicIp><allocationId>eipalloc-b</allocationId></item>\
</addressSet></DescribeAddressesAttributeResponse>";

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
async fn addresses_carry_their_association_and_every_page_of_reverse_dns() {
    let rows = client(|body| {
        if body.contains("Action=DescribeAddressesAttribute&") {
            assert!(body.contains("Attribute=domain-name"), "{body}");
            if body.contains("NextToken=page2") {
                (200, RECORDS_2)
            } else {
                (200, RECORDS_1)
            }
        } else {
            assert!(body.contains("Action=DescribeAddresses&"), "{body}");
            (200, ADDRESSES)
        }
    })
    .list_elastic_ips()
    .await
    .unwrap();
    let ips: Vec<_> = rows.iter().map(|r| r.public_ip.as_str()).collect();
    assert_eq!(ips, ["198.51.100.7", "198.51.100.8", "203.0.113.9"]);

    let web = &rows[0];
    assert_eq!(web.name, "web-ip");
    assert_eq!(web.allocation_id, "eipalloc-a");
    assert_eq!(web.reverse_dns, "web.example.com.");
    assert_eq!(
        (web.instance_id.as_str(), web.private_ip.as_str()),
        ("i-1", "10.0.1.5")
    );
    assert_eq!(web.association_id, "eipassoc-1");
    assert_eq!(web.network_interface_owner_id, "123456789012");
    assert_eq!(web.network_border_group, "us-east-1");
    assert_eq!(
        web.arn,
        "arn:aws:ec2:us-east-1:123456789012:elastic-ip/eipalloc-a"
    );

    assert_eq!(rows[1].reverse_dns, "", "not in the records: none set");
    assert_eq!(rows[2].reverse_dns, "", "a record with no PTR");
    assert!(rows[2].instance_id.is_empty() && rows[2].association_id.is_empty());
}

#[tokio::test]
async fn a_denied_reverse_dns_read_marks_only_that_column() {
    let rows = client(|body| {
        if body.contains("Action=DescribeAddressesAttribute&") {
            (403, DENIED)
        } else {
            (200, ADDRESSES)
        }
    })
    .list_elastic_ips()
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| r.reverse_dns == "Unavailable"));
}

#[tokio::test]
async fn a_denied_address_read_fails_the_list() {
    let vpc = client(|body| {
        if body.contains("Action=DescribeAddressesAttribute&") {
            (200, RECORDS_2)
        } else {
            (403, DENIED)
        }
    });
    assert!(vpc.list_elastic_ips().await.is_err());
}

/// One address with tags, its scope and pool.
const ONE: &str = "<DescribeAddressesResponse><addressesSet>\
<item><publicIp>198.51.100.7</publicIp><allocationId>eipalloc-a</allocationId><domain>vpc</domain>\
<instanceId>i-1</instanceId><associationId>eipassoc-1</associationId><networkInterfaceId>eni-1</networkInterfaceId>\
<networkInterfaceOwnerId>123456789012</networkInterfaceOwnerId><privateIpAddress>10.0.1.5</privateIpAddress>\
<publicIpv4Pool>amazon</publicIpv4Pool><networkBorderGroup>us-east-1</networkBorderGroup>\
<tagSet><item><key>team</key><value>web</value></item><item><key>Name</key><value>web-ip</value></item></tagSet>\
</item></addressesSet></DescribeAddressesResponse>";

const INTERFACE: &str = "<DescribeNetworkInterfacesResponse><networkInterfaceSet><item>\
<networkInterfaceId>eni-1</networkInterfaceId><association><publicIp>198.51.100.7</publicIp>\
<publicDnsName>ec2-198-51-100-7.compute-1.amazonaws.com</publicDnsName></association>\
</item></networkInterfaceSet></DescribeNetworkInterfacesResponse>";

/// nat-2 holds eipalloc-a; nat-1 another address.
const NATS: &str = "<DescribeNatGatewaysResponse><natGatewaySet>\
<item><natGatewayId>nat-1</natGatewayId><natGatewayAddressSet><item><allocationId>eipalloc-z</allocationId></item></natGatewayAddressSet></item>\
<item><natGatewayId>nat-2</natGatewayId><natGatewayAddressSet><item><allocationId>eipalloc-a</allocationId></item></natGatewayAddressSet></item>\
</natGatewaySet></DescribeNatGatewaysResponse>";

/// The page reads beyond the address: its interface and the NAT gateways.
fn extra(body: &str) -> Option<(u16, &'static str)> {
    if body.contains("Action=DescribeNetworkInterfaces&") {
        assert!(body.contains("NetworkInterfaceId.1=eni-1"), "{body}");
        Some((200, INTERFACE))
    } else if body.contains("Action=DescribeNatGateways&") {
        Some((200, NATS))
    } else {
        None
    }
}

#[tokio::test]
async fn one_address_reads_with_its_record_tags_scope_and_pool() {
    let detail = client(|body| {
        if let Some(answer) = extra(body) {
            return answer;
        }
        assert!(body.contains("AllocationId.1=eipalloc-a"), "scoped: {body}");
        if body.contains("Action=DescribeAddressesAttribute&") {
            (200, RECORDS_1)
        } else {
            (200, ONE)
        }
    })
    .elastic_ip_details("eipalloc-a")
    .await
    .unwrap();
    let a = &detail.address;
    assert_eq!(a.public_ip, "198.51.100.7");
    assert_eq!(a.reverse_dns, "web.example.com.");
    assert_eq!(a.network_interface_id, "eni-1");
    assert_eq!(
        (a.scope.as_str(), a.address_pool.as_str()),
        ("vpc", "amazon")
    );
    assert_eq!(
        detail.tags,
        [
            ("Name".to_string(), "web-ip".to_string()),
            ("team".to_string(), "web".to_string())
        ]
    );
    assert_eq!(
        detail.public_dns.as_deref(),
        Ok("ec2-198-51-100-7.compute-1.amazonaws.com")
    );
    assert_eq!(detail.nat_gateway_id.as_deref(), Ok("nat-2"));
}

#[tokio::test]
async fn a_denied_interface_or_nat_read_marks_only_its_field() {
    let detail = client(|body| {
        if body.contains("Action=DescribeNetworkInterfaces&")
            || body.contains("Action=DescribeNatGateways&")
        {
            (403, DENIED)
        } else if body.contains("Action=DescribeAddressesAttribute&") {
            (200, RECORDS_1)
        } else {
            (200, ONE)
        }
    })
    .elastic_ip_details("eipalloc-a")
    .await
    .unwrap();
    assert!(detail
        .public_dns
        .unwrap_err()
        .contains("DescribeNetworkInterfaces"));
    assert!(detail
        .nat_gateway_id
        .unwrap_err()
        .contains("DescribeNatGateways"));
    assert_eq!(detail.address.reverse_dns, "web.example.com.");
}

#[tokio::test]
async fn a_denied_record_marks_only_it_and_a_missing_address_fails() {
    let detail = client(|body| {
        if let Some(answer) = extra(body) {
            return answer;
        }
        if body.contains("Action=DescribeAddressesAttribute&") {
            (403, DENIED)
        } else {
            (200, ONE)
        }
    })
    .elastic_ip_details("eipalloc-a")
    .await
    .unwrap();
    assert_eq!(detail.address.reverse_dns, "Unavailable");
    assert_eq!(detail.address.instance_id, "i-1");

    let error = client(|body| {
        if body.contains("Action=DescribeAddressesAttribute&") {
            (200, RECORDS_2)
        } else {
            (200, ONE)
        }
    })
    .elastic_ip_details("eipalloc-gone")
    .await
    .unwrap_err();
    assert!(format!("{error:#}").contains("eipalloc-gone"), "{error:#}");
}
