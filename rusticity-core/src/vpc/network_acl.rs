//! Network ACLs as the VPC console lists them. One paginated
//! DescribeNetworkAcls read; nothing is changed.
use super::{name_tag, resource_arn, VpcClient};
use anyhow::Result;
use aws_sdk_ec2::types::NetworkAcl as SdkNetworkAcl;

/// One network ACL. Empty strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkAcl {
    /// The `Name` tag; matched by the filter, not a console column.
    pub name: String,
    pub network_acl_id: String,
    /// The subnets associated with this ACL.
    pub subnets: Vec<String>,
    /// This is the default network ACL of its VPC.
    pub is_default: Option<bool>,
    pub vpc_id: String,
    /// Every inbound entry, the default rule included, as the console counts
    /// them.
    pub inbound_rules: usize,
    pub outbound_rules: usize,
    pub owner_id: String,
    pub arn: String,
}

impl VpcClient {
    /// Every network ACL in the Region, read-only, sorted by ID.
    pub async fn list_network_acls(&self) -> Result<Vec<NetworkAcl>> {
        let mut stream = self
            .config
            .ec2_client()
            .describe_network_acls()
            .into_paginator()
            .items()
            .send();
        let (region, partition) = (&self.config.region, self.partition());
        let mut rows = Vec::new();
        while let Some(acl) = stream.next().await {
            rows.push(NetworkAcl::from_sdk(&acl?, region, partition));
        }
        rows.sort_by(|a, b| a.network_acl_id.cmp(&b.network_acl_id));
        Ok(rows)
    }
}

impl NetworkAcl {
    fn from_sdk(acl: &SdkNetworkAcl, region: &str, partition: &str) -> Self {
        let network_acl_id = acl.network_acl_id().unwrap_or_default().to_string();
        let owner_id = acl.owner_id().unwrap_or_default().to_string();
        let outbound_rules = acl
            .entries()
            .iter()
            .filter(|e| e.egress() == Some(true))
            .count();
        Self {
            name: name_tag(acl.tags()),
            subnets: acl
                .associations()
                .iter()
                .filter_map(|a| a.subnet_id())
                .map(String::from)
                .collect(),
            is_default: acl.is_default(),
            vpc_id: acl.vpc_id().unwrap_or_default().into(),
            inbound_rules: acl.entries().len() - outbound_rules,
            outbound_rules,
            arn: resource_arn(partition, region, &owner_id, "network-acl", &network_acl_id),
            network_acl_id,
            owner_id,
        }
    }
}

#[cfg(test)]
mod tests;
