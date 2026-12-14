//! VPC endpoints as the VPC console lists them. One paginated
//! DescribeVpcEndpoints read; nothing is changed.
use super::{name_tag, resource_arn, VpcClient};
use anyhow::Result;
use aws_sdk_ec2::types::VpcEndpoint as SdkVpcEndpoint;

/// One VPC endpoint. Empty strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VpcEndpoint {
    /// The `Name` tag; matched by the filter, not a console column.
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
}

impl VpcEndpoint {
    fn from_sdk(endpoint: &SdkVpcEndpoint, region: &str, partition: &str) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        let vpc_endpoint_id = text(endpoint.vpc_endpoint_id());
        let owner_id = text(endpoint.owner_id());
        Self {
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
