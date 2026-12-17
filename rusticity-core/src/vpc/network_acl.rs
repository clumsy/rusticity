//! Network ACLs as the VPC console lists them, and one network ACL with its
//! rules, subnet associations and tags as its console page shows them. The
//! list is one paginated DescribeNetworkAcls read; a page reads the ACL and
//! the subnets of its VPC in parallel. Nothing is changed.
use super::{
    name_tag, resource_arn, route_table::associated, subnet::rules, AssociatedSubnet,
    NetworkAclRule, Subnet, VpcClient,
};
use crate::call::Lazy;
use crate::ec2::detail::Section;
use anyhow::{anyhow, Result};
use aws_sdk_ec2::types::{Filter, NetworkAcl as SdkNetworkAcl};
use std::time::Duration;

/// Bound on each of the reads of a page.
const TIMEOUT: Duration = Duration::from_secs(30);

/// One network ACL. Empty strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkAcl {
    /// The `Name` tag.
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

/// The page of one network ACL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkAclDetail {
    pub acl: NetworkAcl,
    /// In evaluation order, the default rule last.
    pub inbound: Vec<NetworkAclRule>,
    pub outbound: Vec<NetworkAclRule>,
    /// The associated subnets by subnet ID, or why the subnets of the VPC
    /// could not be read; read when its tab is first shown.
    pub subnets: Lazy<Vec<AssociatedSubnet>>,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

impl VpcClient {
    /// Read one network ACL with what its page shows. An ACL that is not in
    /// this Region is an error. Its subnet associations are read when their
    /// tab is first shown.
    pub async fn network_acl_details(&self, network_acl_id: &str) -> Result<NetworkAclDetail> {
        let client = self.config.ec2_client();
        let acls = client
            .describe_network_acls()
            .network_acl_ids(network_acl_id)
            .send();
        let acls = tokio::time::timeout(TIMEOUT, acls)
            .await
            .map_err(|_| anyhow!("Network ACL read timed out after {}s", TIMEOUT.as_secs()))??;
        let sdk = acls
            .network_acls()
            .iter()
            .find(|a| a.network_acl_id() == Some(network_acl_id))
            .ok_or_else(|| anyhow!("Network ACL {network_acl_id} was not found in this Region"))?;
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
        let acl = NetworkAcl::from_sdk(sdk, region, partition);
        let (inbound, outbound) = rules(sdk);
        let tags = crate::tags::sorted(sdk.tags().iter().map(|t| (t.key(), t.value())));
        Ok(NetworkAclDetail {
            acl,
            inbound,
            outbound,
            subnets: None,
            tags,
        })
    }

    /// The subnets of its VPC that the network ACL `acl` is associated
    /// with, by subnet ID.
    pub async fn acl_subnets(&self, acl: &NetworkAcl) -> Section<AssociatedSubnet> {
        let subnets = self
            .config
            .ec2_client()
            .describe_subnets()
            .filters(Filter::builder().name("vpc-id").values(&acl.vpc_id).build())
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>();
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
        match tokio::time::timeout(TIMEOUT, subnets).await {
            Ok(Ok(rows)) => {
                let mut own: Vec<AssociatedSubnet> = rows
                    .iter()
                    .map(|s| Subnet::from_sdk(s, region, partition))
                    .filter(|s| acl.subnets.contains(&s.subnet_id))
                    .map(|s| associated(&s))
                    .collect();
                own.sort_by(|a, b| a.subnet_id.cmp(&b.subnet_id));
                Ok(own)
            }
            Ok(Err(error)) => Err(format!("{:#}", anyhow::Error::from(error))),
            Err(_) => Err(format!(
                "Subnets read timed out after {}s",
                TIMEOUT.as_secs()
            )),
        }
    }

    /// Every network ACL in the Region, read-only, sorted by ID.
    pub async fn list_network_acls(&self) -> Result<Vec<NetworkAcl>> {
        let mut stream = self
            .config
            .ec2_client()
            .describe_network_acls()
            .into_paginator()
            .items()
            .send();
        let (region, partition) = (&self.config.region, crate::arn::partition(&self.config));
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
