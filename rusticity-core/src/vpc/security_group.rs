//! One security group with its rules and tags, as its VPC console page shows
//! it. Two read-only calls: DescribeSecurityGroups for the group and its
//! tags, and DescribeSecurityGroupRules for its rules. Never a mutating call.
use super::{SecurityGroup, VpcClient};
use crate::ec2::detail::{rule_row, rules, Ec2SecurityGroupRule, Section};
use anyhow::{anyhow, Result};
use std::time::Duration;

/// Bound on each of the two reads.
const TIMEOUT: Duration = Duration::from_secs(30);

/// The page of one security group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityGroupDetail {
    pub group: SecurityGroup,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
    /// The rules, or why they are unavailable; the group itself still shows.
    pub inbound: Section<Ec2SecurityGroupRule>,
    pub outbound: Section<Ec2SecurityGroupRule>,
}

impl VpcClient {
    /// Read one security group, its rules and its tags. A group that is not
    /// in this Region is an error.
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
        let group = SecurityGroup::from_sdk(sdk, &self.config.region, self.partition());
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
        })
    }
}

#[cfg(test)]
mod tests;
