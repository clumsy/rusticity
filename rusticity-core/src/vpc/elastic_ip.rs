//! Elastic IP addresses as the VPC console lists them. Two read-only calls in
//! parallel: DescribeAddresses (one call, it has no pages) for the addresses
//! and DescribeAddressesAttribute for their reverse DNS records. The page of
//! one address adds DescribeNetworkInterfaces for its public DNS name and
//! DescribeNatGateways for the NAT gateway that holds it. Nothing is
//! changed.
use super::{name_tag, resource_arn, VpcClient};
use anyhow::{anyhow, Result};
use aws_sdk_ec2::types::{Address, AddressAttributeName};
use std::collections::HashMap;
use std::time::Duration;

/// Bound on each of the reads.
const TIMEOUT: Duration = Duration::from_secs(30);

/// One Elastic IP address. Empty strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ElasticIp {
    /// The `Name` tag.
    pub name: String,
    pub public_ip: String,
    pub allocation_id: String,
    /// The PTR record, or `Unavailable` when its read failed.
    pub reverse_dns: String,
    pub instance_id: String,
    pub private_ip: String,
    pub association_id: String,
    pub network_interface_id: String,
    pub network_interface_owner_id: String,
    pub network_border_group: String,
    /// `vpc` or `standard`, as the API names the domain.
    pub scope: String,
    /// The public IPv4 pool, such as `amazon` or a BYOIP pool ID.
    pub address_pool: String,
    pub arn: String,
}

/// The page of one Elastic IP address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElasticIpDetail {
    /// With its reverse DNS record, `Unavailable` when its read failed.
    pub address: ElasticIp,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
    /// The public DNS name of its network interface, empty with none; or
    /// why it is unavailable.
    pub public_dns: Result<String, String>,
    /// The NAT gateway that holds the address, empty with none; or why it
    /// is unavailable.
    pub nat_gateway_id: Result<String, String>,
}

impl VpcClient {
    /// Every Elastic IP address in the Region with its reverse DNS record,
    /// read-only, sorted by public address. A failed reverse DNS read marks
    /// that column Unavailable instead of failing the list.
    pub async fn list_elastic_ips(&self) -> Result<Vec<ElasticIp>> {
        let client = self.config.ec2_client();
        let addresses = client.describe_addresses().send();
        let records = client
            .describe_addresses_attribute()
            .attribute(AddressAttributeName::DomainName)
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>();
        let (addresses, records) = tokio::join!(
            tokio::time::timeout(TIMEOUT, addresses),
            tokio::time::timeout(TIMEOUT, records),
        );
        let addresses = addresses.map_err(|_| {
            anyhow!(
                "Elastic IP addresses read timed out after {}s",
                TIMEOUT.as_secs()
            )
        })??;
        let records: Option<HashMap<String, String>> = match records {
            Ok(Ok(records)) => Some(
                records
                    .iter()
                    .filter_map(|r| {
                        Some((
                            r.allocation_id()?.to_string(),
                            r.ptr_record().unwrap_or_default().to_string(),
                        ))
                    })
                    .collect(),
            ),
            Ok(Err(error)) => {
                tracing::warn!("Elastic IP reverse DNS unavailable: {error}");
                None
            }
            Err(_) => {
                tracing::warn!("Elastic IP reverse DNS read timed out");
                None
            }
        };
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
        let owner = &self.config.account_id;
        let mut rows: Vec<ElasticIp> = addresses
            .addresses()
            .iter()
            .map(|a| {
                let mut row = ElasticIp::from_sdk(a, region, partition, owner);
                row.reverse_dns = match &records {
                    Some(records) => records.get(&row.allocation_id).cloned().unwrap_or_default(),
                    None => "Unavailable".into(),
                };
                row
            })
            .collect();
        rows.sort_by(|a, b| a.public_ip.cmp(&b.public_ip));
        Ok(rows)
    }

    /// One Elastic IP address with what its page shows: DescribeAddresses
    /// for the address and its tags, and DescribeAddressesAttribute for its
    /// reverse DNS record, in parallel. An address that is not in this
    /// Region is an error; a failed reverse DNS read marks only that field.
    pub async fn elastic_ip_details(&self, allocation_id: &str) -> Result<ElasticIpDetail> {
        let client = self.config.ec2_client();
        let addresses = client
            .describe_addresses()
            .allocation_ids(allocation_id)
            .send();
        let record = client
            .describe_addresses_attribute()
            .allocation_ids(allocation_id)
            .attribute(AddressAttributeName::DomainName)
            .send();
        let (addresses, record) = tokio::join!(
            tokio::time::timeout(TIMEOUT, addresses),
            tokio::time::timeout(TIMEOUT, record),
        );
        let addresses = addresses.map_err(|_| {
            anyhow!(
                "Elastic IP address read timed out after {}s",
                TIMEOUT.as_secs()
            )
        })??;
        let sdk = addresses
            .addresses()
            .iter()
            .find(|a| a.allocation_id() == Some(allocation_id))
            .ok_or_else(|| {
                anyhow!("Elastic IP address {allocation_id} was not found in this Region")
            })?;
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
        let mut address = ElasticIp::from_sdk(sdk, region, partition, &self.config.account_id);
        address.reverse_dns = match record {
            Ok(Ok(record)) => record
                .addresses()
                .iter()
                .find(|r| r.allocation_id() == Some(allocation_id))
                .and_then(|r| r.ptr_record())
                .unwrap_or_default()
                .to_string(),
            _ => "Unavailable".into(),
        };
        let tags = crate::tags::sorted(sdk.tags().iter().map(|t| (t.key(), t.value())));
        let (public_dns, nat_gateway_id) = tokio::join!(
            self.public_dns(&address.network_interface_id),
            self.nat_gateway_of(allocation_id),
        );
        Ok(ElasticIpDetail {
            address,
            tags,
            public_dns,
            nat_gateway_id,
        })
    }

    /// The public DNS name of the network interface `id`; empty without one.
    async fn public_dns(&self, id: &str) -> Result<String, String> {
        if id.is_empty() {
            return Ok(String::new());
        }
        let read = self
            .config
            .ec2_client()
            .describe_network_interfaces()
            .network_interface_ids(id)
            .send();
        let described = crate::call::section("EC2 DescribeNetworkInterfaces", read).await?;
        Ok(described
            .network_interfaces()
            .iter()
            .find(|n| n.network_interface_id() == Some(id))
            .and_then(|n| n.association())
            .and_then(|a| a.public_dns_name())
            .unwrap_or_default()
            .to_string())
    }

    /// The NAT gateway whose addresses hold `allocation_id`, from every NAT
    /// gateway in the Region (the API filters them by no allocation).
    async fn nat_gateway_of(&self, allocation_id: &str) -> Result<String, String> {
        let read = self
            .config
            .ec2_client()
            .describe_nat_gateways()
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>();
        let gateways = crate::call::section("EC2 DescribeNatGateways", read).await?;
        Ok(gateways
            .iter()
            .find(|g| {
                g.nat_gateway_addresses()
                    .iter()
                    .any(|a| a.allocation_id() == Some(allocation_id))
            })
            .and_then(|g| g.nat_gateway_id())
            .unwrap_or_default()
            .to_string())
    }
}

impl ElasticIp {
    fn from_sdk(address: &Address, region: &str, partition: &str, owner: &str) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        let allocation_id = text(address.allocation_id());
        Self {
            name: name_tag(address.tags()),
            public_ip: text(address.public_ip()),
            reverse_dns: String::new(),
            instance_id: text(address.instance_id()),
            private_ip: text(address.private_ip_address()),
            association_id: text(address.association_id()),
            network_interface_id: text(address.network_interface_id()),
            network_interface_owner_id: text(address.network_interface_owner_id()),
            network_border_group: text(address.network_border_group()),
            scope: address
                .domain()
                .map(|d| d.as_str().to_string())
                .unwrap_or_default(),
            address_pool: text(address.public_ipv4_pool()),
            arn: resource_arn(partition, region, owner, "elastic-ip", &allocation_id),
            allocation_id,
        }
    }
}

#[cfg(test)]
mod tests;
