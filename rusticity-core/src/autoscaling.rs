//! Read-only EC2 Auto Scaling groups, as the console Auto Scaling groups
//! list and group page show them: DescribeAutoScalingGroups alone, every
//! page for the list, the one group by name for its page.
use crate::call::bounded;
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_autoscaling::types::{AutoScalingGroup as SdkGroup, LaunchTemplateSpecification};

/// The most groups one DescribeAutoScalingGroups call returns.
const PAGE_SIZE: i32 = 100;

/// One instance of a group, as its Instance management tab lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupInstance {
    pub id: String,
    pub instance_type: String,
    pub zone: String,
    /// `InService`, `Pending`, `Terminating`, ...
    pub lifecycle: String,
    /// `Healthy` or `Unhealthy`.
    pub health: String,
    /// Its launch template and version, else its launch configuration.
    pub launch: String,
    pub protected: Option<bool>,
}

/// One group. Empty strings and `None` are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AutoScalingGroup {
    pub name: String,
    pub arn: String,
    /// `web-lt | Version $Default`, a mixed instances policy's template, or
    /// the launch configuration name.
    pub launch: String,
    pub instances: Vec<GroupInstance>,
    pub desired: Option<i32>,
    pub min: Option<i32>,
    pub max: Option<i32>,
    pub zones: Vec<String>,
    /// Empty unless the group is being deleted (`Delete in progress`).
    pub status: String,
    /// `EC2`, `ELB`, ...
    pub health_check_type: String,
    pub health_check_grace: Option<i32>,
    pub default_cooldown: Option<i32>,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub subnets: Vec<String>,
    pub target_groups: Vec<String>,
    /// Classic Load Balancers, by name.
    pub load_balancers: Vec<String>,
    pub termination_policies: Vec<String>,
    pub capacity_rebalance: Option<bool>,
    pub max_instance_lifetime: Option<i32>,
    pub service_linked_role: String,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

fn text(value: Option<&str>) -> String {
    value.unwrap_or_default().to_string()
}

/// `name | Version v`, as the console names a launch template.
fn template(spec: &LaunchTemplateSpecification) -> String {
    let name = spec
        .launch_template_name()
        .or(spec.launch_template_id())
        .unwrap_or_default();
    match spec.version() {
        Some(version) => format!("{name} | Version {version}"),
        None => name.to_string(),
    }
}

impl AutoScalingGroup {
    fn from_sdk(g: &SdkGroup) -> Self {
        let mixed = g
            .mixed_instances_policy()
            .and_then(|p| p.launch_template())
            .and_then(|t| t.launch_template_specification());
        let launch = g
            .launch_template()
            .or(mixed)
            .map(template)
            .unwrap_or_else(|| text(g.launch_configuration_name()));
        let mut tags: Vec<(String, String)> = g
            .tags()
            .iter()
            .map(|t| (text(t.key()), text(t.value())))
            .collect();
        tags.sort();
        Self {
            name: text(g.auto_scaling_group_name()),
            arn: text(g.auto_scaling_group_arn()),
            launch,
            instances: g
                .instances()
                .iter()
                .map(|i| GroupInstance {
                    id: text(i.instance_id()),
                    instance_type: text(i.instance_type()),
                    zone: text(i.availability_zone()),
                    lifecycle: text(i.lifecycle_state().map(|l| l.as_str())),
                    health: text(i.health_status()),
                    launch: i
                        .launch_template()
                        .map(template)
                        .unwrap_or_else(|| text(i.launch_configuration_name())),
                    protected: i.protected_from_scale_in(),
                })
                .collect(),
            desired: g.desired_capacity(),
            min: g.min_size(),
            max: g.max_size(),
            zones: g.availability_zones().to_vec(),
            status: text(g.status()),
            health_check_type: text(g.health_check_type()),
            health_check_grace: g.health_check_grace_period(),
            default_cooldown: g.default_cooldown(),
            created: crate::ec2::utc(g.created_time()),
            subnets: g
                .vpc_zone_identifier()
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
            target_groups: g.target_group_arns().to_vec(),
            load_balancers: g.load_balancer_names().to_vec(),
            termination_policies: g.termination_policies().to_vec(),
            capacity_rebalance: g.capacity_rebalance(),
            max_instance_lifetime: g.max_instance_lifetime(),
            service_linked_role: text(g.service_linked_role_arn()),
            tags,
        }
    }
}

pub struct AutoScalingClient {
    config: AwsConfig,
}

impl AutoScalingClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every group of the Region, by name.
    pub async fn list_groups(&self) -> Result<Vec<AutoScalingGroup>> {
        let pages = self
            .config
            .autoscaling_client()
            .describe_auto_scaling_groups()
            .max_records(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = bounded("Auto Scaling DescribeAutoScalingGroups", pages).await?;
        let mut groups: Vec<AutoScalingGroup> = pages
            .iter()
            .flat_map(|page| page.auto_scaling_groups())
            .map(AutoScalingGroup::from_sdk)
            .collect();
        groups.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(groups)
    }

    /// The group `name`, read fresh for its page.
    pub async fn group(&self, name: &str) -> Result<AutoScalingGroup> {
        let call = self
            .config
            .autoscaling_client()
            .describe_auto_scaling_groups()
            .auto_scaling_group_names(name)
            .send();
        let out = bounded("Auto Scaling DescribeAutoScalingGroups", call).await?;
        out.auto_scaling_groups()
            .iter()
            .find(|g| g.auto_scaling_group_name() == Some(name))
            .map(AutoScalingGroup::from_sdk)
            .ok_or_else(|| anyhow!("Auto Scaling group not found or not accessible: {name}"))
    }
}

#[cfg(test)]
mod tests;
