//! One security group with its rules, VPC associations and tags, as its VPC
//! console page shows it. Three read-only calls in parallel:
//! DescribeSecurityGroups for the group and its tags,
//! DescribeSecurityGroupRules for its rules and
//! DescribeSecurityGroupVpcAssociations for the VPCs it is associated with.
//! Never a mutating call.
use super::{SecurityGroup, VpcClient};
use crate::call::Lazy;
use crate::ec2::detail::{rule_row, rules, Ec2SecurityGroupRule, Section};
use anyhow::{anyhow, Result};
use aws_sdk_ec2::types::{Filter, SecurityGroupVpcAssociation};
use std::time::Duration;

/// Bound on each of the two reads.
const TIMEOUT: Duration = Duration::from_secs(30);

/// One VPC a security group is associated with, beyond its own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VpcAssociation {
    pub vpc_id: String,
    pub vpc_owner_id: String,
    /// `associated`, `associating` and so on, as the API names it.
    pub state: String,
}

impl VpcAssociation {
    fn from_sdk(association: &SecurityGroupVpcAssociation) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            vpc_id: text(association.vpc_id()),
            vpc_owner_id: text(association.vpc_owner_id()),
            state: text(association.state().map(|s| s.as_str())),
        }
    }
}

/// The page of one security group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityGroupDetail {
    pub group: SecurityGroup,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
    /// The rules, or why they are unavailable; the group itself still shows.
    pub inbound: Section<Ec2SecurityGroupRule>,
    pub outbound: Section<Ec2SecurityGroupRule>,
    /// By VPC ID, or why they are unavailable; read when its tab is first
    /// shown.
    pub vpc_associations: Lazy<Vec<VpcAssociation>>,
}

impl VpcClient {
    /// Read one security group, its rules and tags. A group that is not in
    /// this Region is an error; the rules failing only marks their tabs. Its
    /// VPC associations are read when their tab is first shown.
    pub async fn security_group_details(&self, group_id: &str) -> Result<SecurityGroupDetail> {
        let ids = [group_id.to_string()];
        let describe = self
            .config
            .ec2_client()
            .describe_security_groups()
            .group_ids(group_id)
            .send();
        let rules = rules(&self.config, &ids);
        let (described, rules) = tokio::join!(
            tokio::time::timeout(TIMEOUT, describe),
            tokio::time::timeout(TIMEOUT, rules),
        );
        let described = described
            .map_err(|_| anyhow!("Security group read timed out after {}s", TIMEOUT.as_secs()))??;
        let sdk = described
            .security_groups()
            .iter()
            .find(|g| g.group_id() == Some(group_id))
            .ok_or_else(|| anyhow!("Security group {group_id} was not found in this Region"))?;
        let group = SecurityGroup::from_sdk(
            sdk,
            &self.config.region,
            crate::arn::partition(&self.config),
        );
        let tags = crate::tags::sorted(sdk.tags().iter().map(|t| (t.key(), t.value())));
        let (inbound, outbound) = match rules {
            Ok(Ok(rules)) => {
                let (mut inbound, mut outbound) = (Vec::new(), Vec::new());
                for rule in rules.iter().filter(|r| r.group_id() == Some(group_id)) {
                    let row = rule_row(rule, &group.group_name);
                    if rule.is_egress() == Some(true) {
                        outbound.push(row);
                    } else {
                        inbound.push(row);
                    }
                }
                (Ok(inbound), Ok(outbound))
            }
            Ok(Err(error)) => {
                let error = format!("{error:#}");
                (Err(error.clone()), Err(error))
            }
            Err(_) => {
                let error = format!(
                    "Security group rules read timed out after {}s",
                    TIMEOUT.as_secs()
                );
                (Err(error.clone()), Err(error))
            }
        };
        Ok(SecurityGroupDetail {
            group,
            tags,
            inbound,
            outbound,
            vpc_associations: None,
        })
    }

    /// The VPC associations of the security group `group_id`, by VPC ID.
    pub async fn vpc_associations(&self, group_id: &str) -> Section<VpcAssociation> {
        let associations = self
            .config
            .ec2_client()
            .describe_security_group_vpc_associations()
            .filters(Filter::builder().name("group-id").values(group_id).build())
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>();
        let rows =
            crate::call::section("EC2 DescribeSecurityGroupVpcAssociations", associations).await?;
        let mut rows: Vec<VpcAssociation> = rows.iter().map(VpcAssociation::from_sdk).collect();
        rows.sort_by(|a, b| a.vpc_id.cmp(&b.vpc_id));
        Ok(rows)
    }
}

#[cfg(test)]
mod tests;
