//! VPC endpoints as the VPC console lists them: one paginated
//! DescribeVpcEndpoints read. The page of one endpoint adds
//! DescribeNetworkInterfaces for its interfaces and
//! DescribeVpcEndpointConnectionNotifications for its notifications.
//! Nothing is changed.
use super::{name_tag, resource_arn, VpcClient};
use crate::call::Lazy;
use crate::ec2::detail::Section;
use anyhow::{anyhow, Result};
use aws_sdk_ec2::types::{
    ConnectionNotification, Filter, NetworkInterface, VpcEndpoint as SdkVpcEndpoint,
};

/// One VPC endpoint. Empty strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VpcEndpoint {
    /// The `Name` tag.
    pub name: String,
    pub vpc_endpoint_id: String,
    pub vpc_id: String,
    /// Empty for a resource or service network endpoint, which names no
    /// service.
    pub service_name: String,
    /// `Interface`, `Gateway`, `GatewayLoadBalancer` and so on, as the API
    /// names it.
    pub endpoint_type: String,
    /// `Available`, `PendingAcceptance` and so on, as the API names it.
    pub state: String,
    pub created: String,
    pub owner_id: String,
    pub arn: String,
    /// Why the endpoint is in its state, when the API says.
    pub state_message: String,
    pub private_dns_enabled: Option<bool>,
    /// `ipv4`, `dualstack` and so on, as the API names it.
    pub dns_record_ip_type: String,
    pub private_dns_only_for_inbound_resolver_endpoint: Option<bool>,
    /// `ipv4`, `dualstack` or `ipv6`, as the API names it.
    pub ip_address_type: String,
    pub dns_names: Vec<String>,
    pub service_network_arn: String,
    pub resource_configuration_arn: String,
    pub subnet_ids: Vec<String>,
    pub network_interface_ids: Vec<String>,
    /// The security groups, as (ID, name).
    pub groups: Vec<(String, String)>,
    pub route_table_ids: Vec<String>,
    pub policy: String,
}

/// One network interface of an endpoint, as its Subnets tab lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EndpointInterface {
    pub subnet_id: String,
    pub availability_zone: String,
    pub network_interface_id: String,
    pub ipv4_address: String,
    /// Every IPv6 address, comma-separated.
    pub ipv6_address: String,
}

impl EndpointInterface {
    fn from_sdk(eni: &NetworkInterface) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            subnet_id: text(eni.subnet_id()),
            availability_zone: text(eni.availability_zone()),
            network_interface_id: text(eni.network_interface_id()),
            ipv4_address: text(eni.private_ip_address()),
            ipv6_address: eni
                .ipv6_addresses()
                .iter()
                .filter_map(|a| a.ipv6_address())
                .collect::<Vec<_>>()
                .join(", "),
        }
    }
}

/// One connection notification of an endpoint.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EndpointNotification {
    pub notification_id: String,
    /// The SNS topic it publishes to.
    pub topic_arn: String,
    /// `Topic`, as the API names it.
    pub notification_type: String,
    /// `Accept`, `Connect` and so on, comma-separated.
    pub events: String,
    /// `Enabled` or `Disabled`, as the API names it.
    pub state: String,
}

impl EndpointNotification {
    fn from_sdk(n: &ConnectionNotification) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            notification_id: text(n.connection_notification_id()),
            topic_arn: text(n.connection_notification_arn()),
            notification_type: text(n.connection_notification_type().map(|t| t.as_str())),
            events: n.connection_events().join(", "),
            state: text(n.connection_notification_state().map(|s| s.as_str())),
        }
    }
}

/// The page of one VPC endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VpcEndpointDetail {
    pub endpoint: VpcEndpoint,
    /// Its network interfaces by subnet ID, or why they are unavailable;
    /// empty for an endpoint with none, such as a gateway endpoint.
    pub interfaces: Section<EndpointInterface>,
    /// By notification ID, or why they are unavailable; read when its tab
    /// is first shown.
    pub notifications: Lazy<Vec<EndpointNotification>>,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

impl VpcClient {
    /// Every VPC endpoint in the Region, read-only, sorted by ID.
    pub async fn list_vpc_endpoints(&self) -> Result<Vec<VpcEndpoint>> {
        let mut stream = self
            .config
            .ec2_client()
            .describe_vpc_endpoints()
            .into_paginator()
            .items()
            .send();
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
        let mut rows = Vec::new();
        while let Some(endpoint) = stream.next().await {
            rows.push(VpcEndpoint::from_sdk(&endpoint?, region, partition));
        }
        rows.sort_by(|a, b| a.vpc_endpoint_id.cmp(&b.vpc_endpoint_id));
        Ok(rows)
    }

    /// One VPC endpoint with what its page shows: DescribeVpcEndpoints for
    /// the endpoint and its tags, then DescribeNetworkInterfaces for its
    /// interfaces. An endpoint that is not in this Region is an error; the
    /// interfaces failing only marks their tab. Its notifications are read
    /// when their tab is first shown.
    pub async fn vpc_endpoint_details(&self, vpc_endpoint_id: &str) -> Result<VpcEndpointDetail> {
        let client = self.config.ec2_client();
        let read = client
            .describe_vpc_endpoints()
            .vpc_endpoint_ids(vpc_endpoint_id)
            .send();
        let described = crate::call::bounded("EC2 DescribeVpcEndpoints", read).await?;
        let sdk = described
            .vpc_endpoints()
            .iter()
            .find(|e| e.vpc_endpoint_id() == Some(vpc_endpoint_id))
            .ok_or_else(|| {
                anyhow!("VPC endpoint {vpc_endpoint_id} was not found in this Region")
            })?;
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
        let endpoint = VpcEndpoint::from_sdk(sdk, region, partition);
        let interfaces = async {
            if endpoint.network_interface_ids.is_empty() {
                return Ok(Vec::new());
            }
            let read = client
                .describe_network_interfaces()
                .set_network_interface_ids(Some(endpoint.network_interface_ids.clone()))
                .into_paginator()
                .items()
                .send()
                .collect::<Result<Vec<_>, _>>();
            crate::call::section("EC2 DescribeNetworkInterfaces", read)
                .await
                .map(|enis| {
                    let mut rows: Vec<EndpointInterface> =
                        enis.iter().map(EndpointInterface::from_sdk).collect();
                    rows.sort_by(|a, b| a.subnet_id.cmp(&b.subnet_id));
                    rows
                })
        };
        let interfaces = interfaces.await;
        Ok(VpcEndpointDetail {
            tags: crate::tags::sorted(sdk.tags().iter().map(|t| (t.key(), t.value()))),
            endpoint,
            interfaces,
            notifications: None,
        })
    }

    /// The connection notifications of the VPC endpoint `vpc_endpoint_id`,
    /// by notification ID.
    pub async fn endpoint_notifications(
        &self,
        vpc_endpoint_id: &str,
    ) -> Section<EndpointNotification> {
        let read = self
            .config
            .ec2_client()
            .describe_vpc_endpoint_connection_notifications()
            .filters(
                Filter::builder()
                    .name("vpc-endpoint-id")
                    .values(vpc_endpoint_id)
                    .build(),
            )
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>();
        let rows =
            crate::call::section("EC2 DescribeVpcEndpointConnectionNotifications", read).await?;
        let mut rows: Vec<EndpointNotification> =
            rows.iter().map(EndpointNotification::from_sdk).collect();
        rows.sort_by(|a, b| a.notification_id.cmp(&b.notification_id));
        Ok(rows)
    }
}

impl VpcEndpoint {
    fn from_sdk(endpoint: &SdkVpcEndpoint, region: &str, partition: &str) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        let vpc_endpoint_id = text(endpoint.vpc_endpoint_id());
        let owner_id = text(endpoint.owner_id());
        let dns = endpoint.dns_options();
        let list = |ids: &[String]| ids.to_vec();
        Self {
            state_message: text(
                endpoint
                    .last_error()
                    .and_then(|e| e.message())
                    .or(endpoint.failure_reason()),
            ),
            private_dns_enabled: endpoint.private_dns_enabled(),
            dns_record_ip_type: text(dns.and_then(|d| d.dns_record_ip_type()).map(|t| t.as_str())),
            private_dns_only_for_inbound_resolver_endpoint: dns
                .and_then(|d| d.private_dns_only_for_inbound_resolver_endpoint()),
            ip_address_type: text(endpoint.ip_address_type().map(|t| t.as_str())),
            dns_names: endpoint
                .dns_entries()
                .iter()
                .filter_map(|e| e.dns_name())
                .map(String::from)
                .collect(),
            service_network_arn: text(endpoint.service_network_arn()),
            resource_configuration_arn: text(endpoint.resource_configuration_arn()),
            subnet_ids: list(endpoint.subnet_ids()),
            network_interface_ids: list(endpoint.network_interface_ids()),
            groups: endpoint
                .groups()
                .iter()
                .map(|g| (text(g.group_id()), text(g.group_name())))
                .collect(),
            route_table_ids: list(endpoint.route_table_ids()),
            policy: text(endpoint.policy_document()),
            name: name_tag(endpoint.tags()),
            vpc_id: text(endpoint.vpc_id()),
            service_name: text(endpoint.service_name()),
            endpoint_type: text(endpoint.vpc_endpoint_type().map(|t| t.as_str())),
            state: text(endpoint.state().map(|s| s.as_str())),
            created: crate::time::utc(endpoint.creation_timestamp()),
            arn: resource_arn(
                partition,
                region,
                &owner_id,
                "vpc-endpoint",
                &vpc_endpoint_id,
            ),
            vpc_endpoint_id,
            owner_id,
        }
    }
}

#[cfg(test)]
mod tests;
