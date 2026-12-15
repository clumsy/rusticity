//! Route tables, internet gateways and NAT gateways as the VPC console lists
//! them. Every read is a paginated describe; nothing is changed.
use super::{name_tag, resource_arn, VpcClient};
use anyhow::Result;
use aws_sdk_ec2::types::{
    InternetGateway as SdkInternetGateway, NatGateway as SdkNatGateway, NatGatewayAddress,
    RouteTable as SdkRouteTable, RouteTableAssociationStateCode,
};

/// One route table. Empty strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RouteTable {
    /// The `Name` tag.
    pub name: String,
    pub route_table_id: String,
    /// Subnets associated with this table by an explicit association.
    pub explicit_subnets: Vec<String>,
    /// Gateways associated with this table (edge associations).
    pub edge_gateways: Vec<String>,
    /// This is the main route table of its VPC.
    pub main: bool,
    pub vpc_id: String,
    pub owner_id: String,
    pub arn: String,
}

/// One internet gateway.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InternetGateway {
    /// The `Name` tag.
    pub name: String,
    pub internet_gateway_id: String,
    /// The attachment state as the API names it (`available` is attached),
    /// or `detached` when the gateway has no attachment.
    pub state: String,
    pub vpc_id: String,
    pub owner_id: String,
    pub arn: String,
}

/// The page of one internet gateway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InternetGatewayDetail {
    pub gateway: InternetGateway,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

/// One NAT gateway. Empty strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NatGateway {
    /// The `Name` tag.
    pub name: String,
    pub nat_gateway_id: String,
    /// `public` or `private`.
    pub connectivity_type: String,
    /// `zonal` or `regional`.
    pub availability_mode: String,
    pub state: String,
    /// Why the gateway failed, if it did.
    pub state_message: String,
    pub primary_public_ip: String,
    pub primary_private_ip: String,
    pub primary_network_interface: String,
    pub vpc_id: String,
    /// Empty for a regional NAT gateway, which has no subnet.
    pub subnet_id: String,
    pub created: String,
    pub deleted: String,
    pub arn: String,
}

impl VpcClient {
    /// Every route table in the Region, read-only, sorted by ID.
    pub async fn list_route_tables(&self) -> Result<Vec<RouteTable>> {
        let mut stream = self
            .config
            .ec2_client()
            .describe_route_tables()
            .into_paginator()
            .items()
            .send();
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
        let mut rows = Vec::new();
        while let Some(table) = stream.next().await {
            rows.push(RouteTable::from_sdk(&table?, region, partition));
        }
        rows.sort_by(|a, b| a.route_table_id.cmp(&b.route_table_id));
        Ok(rows)
    }

    /// Every internet gateway in the Region, read-only, sorted by ID.
    pub async fn list_internet_gateways(&self) -> Result<Vec<InternetGateway>> {
        let mut stream = self
            .config
            .ec2_client()
            .describe_internet_gateways()
            .into_paginator()
            .items()
            .send();
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
        let mut rows = Vec::new();
        while let Some(gateway) = stream.next().await {
            rows.push(InternetGateway::from_sdk(&gateway?, region, partition));
        }
        rows.sort_by(|a, b| a.internet_gateway_id.cmp(&b.internet_gateway_id));
        Ok(rows)
    }

    /// One internet gateway with its tags, as its page shows it: one
    /// DescribeInternetGateways call. A gateway that is not in this Region
    /// is an error.
    pub async fn internet_gateway_details(
        &self,
        internet_gateway_id: &str,
    ) -> Result<InternetGatewayDetail> {
        let read = self
            .config
            .ec2_client()
            .describe_internet_gateways()
            .internet_gateway_ids(internet_gateway_id)
            .send();
        let described = crate::call::bounded("EC2 DescribeInternetGateways", read).await?;
        let sdk = described
            .internet_gateways()
            .iter()
            .find(|g| g.internet_gateway_id() == Some(internet_gateway_id))
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "Internet gateway {internet_gateway_id} was not found in this Region"
                )
            })?;
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
        Ok(InternetGatewayDetail {
            gateway: InternetGateway::from_sdk(sdk, region, partition),
            tags: crate::tags::sorted(sdk.tags().iter().map(|t| (t.key(), t.value()))),
        })
    }

    /// Every NAT gateway in the Region, including recently deleted ones as
    /// the console lists them, read-only, sorted by ID.
    pub async fn list_nat_gateways(&self) -> Result<Vec<NatGateway>> {
        let mut stream = self
            .config
            .ec2_client()
            .describe_nat_gateways()
            .into_paginator()
            .items()
            .send();
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
        let owner = &self.config.account_id;
        let mut rows = Vec::new();
        while let Some(gateway) = stream.next().await {
            rows.push(NatGateway::from_sdk(&gateway?, region, partition, owner));
        }
        rows.sort_by(|a, b| a.nat_gateway_id.cmp(&b.nat_gateway_id));
        Ok(rows)
    }
}

impl RouteTable {
    pub(super) fn from_sdk(table: &SdkRouteTable, region: &str, partition: &str) -> Self {
        let route_table_id = table.route_table_id().unwrap_or_default().to_string();
        let owner_id = table.owner_id().unwrap_or_default().to_string();
        // A disassociated or failed association no longer routes anything.
        let current: Vec<_> = table
            .associations()
            .iter()
            .filter(|a| {
                !matches!(
                    a.association_state().and_then(|s| s.state()),
                    Some(
                        RouteTableAssociationStateCode::Disassociated
                            | RouteTableAssociationStateCode::Failed
                    )
                )
            })
            .collect();
        Self {
            name: name_tag(table.tags()),
            explicit_subnets: current
                .iter()
                .filter_map(|a| a.subnet_id())
                .map(String::from)
                .collect(),
            edge_gateways: current
                .iter()
                .filter_map(|a| a.gateway_id())
                .map(String::from)
                .collect(),
            main: current.iter().any(|a| a.main() == Some(true)),
            vpc_id: table.vpc_id().unwrap_or_default().into(),
            arn: resource_arn(partition, region, &owner_id, "route-table", &route_table_id),
            route_table_id,
            owner_id,
        }
    }
}

impl InternetGateway {
    fn from_sdk(gateway: &SdkInternetGateway, region: &str, partition: &str) -> Self {
        let internet_gateway_id = gateway
            .internet_gateway_id()
            .unwrap_or_default()
            .to_string();
        let owner_id = gateway.owner_id().unwrap_or_default().to_string();
        let attachment = gateway.attachments().first();
        Self {
            name: name_tag(gateway.tags()),
            state: attachment
                .map(|a| a.state().map(|s| s.as_str()).unwrap_or_default())
                .unwrap_or("detached")
                .into(),
            vpc_id: attachment
                .and_then(|a| a.vpc_id())
                .unwrap_or_default()
                .into(),
            arn: resource_arn(
                partition,
                region,
                &owner_id,
                "internet-gateway",
                &internet_gateway_id,
            ),
            internet_gateway_id,
            owner_id,
        }
    }
}

/// The address the API marks primary; a lone address without the flag is
/// the primary one of an older gateway.
fn primary(addresses: &[NatGatewayAddress]) -> Option<&NatGatewayAddress> {
    addresses
        .iter()
        .find(|a| a.is_primary() == Some(true))
        .or(match addresses {
            [only] if only.is_primary().is_none() => Some(only),
            _ => None,
        })
}

impl NatGateway {
    pub(super) fn from_sdk(
        gateway: &SdkNatGateway,
        region: &str,
        partition: &str,
        owner: &str,
    ) -> Self {
        let nat_gateway_id = gateway.nat_gateway_id().unwrap_or_default().to_string();
        let address = primary(gateway.nat_gateway_addresses());
        let field = |get: fn(&NatGatewayAddress) -> Option<&str>| -> String {
            address.and_then(get).unwrap_or_default().into()
        };
        Self {
            name: name_tag(gateway.tags()),
            connectivity_type: gateway
                .connectivity_type()
                .map(|t| t.as_str())
                .unwrap_or_default()
                .into(),
            availability_mode: gateway
                .availability_mode()
                .map(|m| m.as_str())
                .unwrap_or_default()
                .into(),
            state: gateway
                .state()
                .map(|s| s.as_str())
                .unwrap_or_default()
                .into(),
            state_message: gateway.failure_message().unwrap_or_default().into(),
            primary_public_ip: field(NatGatewayAddress::public_ip),
            primary_private_ip: field(NatGatewayAddress::private_ip),
            primary_network_interface: field(NatGatewayAddress::network_interface_id),
            vpc_id: gateway.vpc_id().unwrap_or_default().into(),
            subnet_id: gateway.subnet_id().unwrap_or_default().into(),
            created: crate::time::utc(gateway.create_time()),
            deleted: crate::time::utc(gateway.delete_time()),
            arn: resource_arn(partition, region, owner, "natgateway", &nat_gateway_id),
            nat_gateway_id,
        }
    }
}

#[cfg(test)]
mod tests;
