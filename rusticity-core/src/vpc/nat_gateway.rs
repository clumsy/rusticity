//! One NAT gateway with its secondary IPv4 addresses and tags, as its VPC
//! console page shows them. One read-only call: DescribeNatGateways for the
//! gateway. Never a mutating call.
use super::{NatGateway, VpcClient};
use anyhow::{anyhow, Result};
use aws_sdk_ec2::types::NatGatewayAddress;
use std::time::Duration;

/// Bound on the read.
const TIMEOUT: Duration = Duration::from_secs(30);

/// One IPv4 address of the gateway. Empty strings are fields the API did
/// not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NatAddress {
    pub private_ip: String,
    /// Public NAT gateways only.
    pub public_ip: String,
    pub allocation_id: String,
    pub association_id: String,
    pub network_interface_id: String,
    /// Regional NAT gateways only.
    pub availability_zone: String,
    /// As the API names it, e.g. `succeeded`.
    pub status: String,
    pub failure_message: String,
}

/// The page of one NAT gateway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NatGatewayDetail {
    pub gateway: NatGateway,
    /// Every address that is not the primary one, by private address.
    pub secondary: Vec<NatAddress>,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

fn address(a: &NatGatewayAddress) -> NatAddress {
    let text = |value: Option<&str>| value.unwrap_or_default().to_string();
    NatAddress {
        private_ip: text(a.private_ip()),
        public_ip: text(a.public_ip()),
        allocation_id: text(a.allocation_id()),
        association_id: text(a.association_id()),
        network_interface_id: text(a.network_interface_id()),
        availability_zone: text(a.availability_zone()),
        status: a
            .status()
            .map(|s| s.as_str().to_string())
            .unwrap_or_default(),
        failure_message: text(a.failure_message()),
    }
}

impl VpcClient {
    /// Read one NAT gateway with what its page shows. A gateway that is not
    /// in this Region is an error.
    pub async fn nat_gateway_details(&self, nat_gateway_id: &str) -> Result<NatGatewayDetail> {
        let described = tokio::time::timeout(
            TIMEOUT,
            self.config
                .ec2_client()
                .describe_nat_gateways()
                .nat_gateway_ids(nat_gateway_id)
                .send(),
        )
        .await
        .map_err(|_| anyhow!("NAT gateway read timed out after {}s", TIMEOUT.as_secs()))??;
        let sdk = described
            .nat_gateways()
            .iter()
            .find(|g| g.nat_gateway_id() == Some(nat_gateway_id))
            .ok_or_else(|| anyhow!("NAT gateway {nat_gateway_id} was not found in this Region"))?;
        let gateway = NatGateway::from_sdk(
            sdk,
            &self.config.region,
            self.partition(),
            &self.config.account_id,
        );
        let mut secondary: Vec<NatAddress> = sdk
            .nat_gateway_addresses()
            .iter()
            .filter(|a| {
                // The one the list shows as primary is not secondary.
                a.is_primary() != Some(true)
                    && !(a.is_primary().is_none() && sdk.nat_gateway_addresses().len() == 1)
            })
            .map(address)
            .collect();
        secondary.sort_by(|a, b| a.private_ip.cmp(&b.private_ip));
        let mut tags: Vec<(String, String)> = sdk
            .tags()
            .iter()
            .map(|t| {
                (
                    t.key().unwrap_or_default().to_string(),
                    t.value().unwrap_or_default().to_string(),
                )
            })
            .collect();
        tags.sort();
        Ok(NatGatewayDetail {
            gateway,
            secondary,
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
