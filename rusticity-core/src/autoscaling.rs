//! Read-only EC2 Auto Scaling groups, as the console Auto Scaling groups
//! list and group page show them: DescribeAutoScalingGroups alone, every
//! page for the list, the one group by name for its page.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::text::text;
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
    pub zone_id: String,
    /// The weight it counts for, as returned (`2`).
    pub weighted_capacity: String,
}

/// One lifecycle hook, as its tab lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LifecycleHook {
    pub name: String,
    /// `autoscaling:EC2_INSTANCE_LAUNCHING` or `..._TERMINATING`.
    pub transition: String,
    /// Seconds.
    pub heartbeat_timeout: Option<i32>,
    /// `CONTINUE` or `ABANDON`.
    pub default_result: String,
}

/// One scaling activity, as the Activity tab lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activity {
    pub status: String,
    pub description: String,
    pub cause: String,
    pub start: String,
    pub end: String,
}

/// One instance refresh, as the Instance refresh tab lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstanceRefresh {
    pub id: String,
    pub status: String,
    pub status_reason: String,
    pub start: String,
    pub end: String,
    pub percentage_complete: Option<i32>,
    pub instances_to_update: Option<i32>,
}

/// One tag of a group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupTag {
    pub key: String,
    pub value: String,
    /// Whether new instances get it (`Tag new instances`).
    pub propagate: Option<bool>,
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
    pub tags: Vec<GroupTag>,
    pub desired_capacity_type: String,
    pub predicted: Option<i32>,
    pub zone_ids: Vec<String>,
    /// `balanced-best-effort`, `balanced-only`.
    pub zone_distribution: String,
    pub zonal_shift: Option<bool>,
    /// `ReplaceUnhealthy` or `IgnoreUnhealthy`.
    pub impaired_zone_health_check: String,
    /// VPC Lattice and load balancer traffic sources, by identifier.
    pub traffic_sources: Vec<String>,
    pub default_warmup: Option<i32>,
    pub min_healthy: Option<i32>,
    pub max_healthy: Option<i32>,
    /// What an abandoned terminate hook does, as returned.
    pub lifecycle_policy: String,
    pub capacity_reservation: String,
    pub scale_in_protected: Option<bool>,
    pub suspended: Vec<String>,
    pub metrics: Vec<String>,
    pub placement_group: String,
    /// `none`, `prevent-force-deletion`, `prevent-all-deletion`.
    pub deletion_protection: String,
    pub warm_pool_size: Option<i32>,
    pub operator: String,
    /// The instance types a mixed instances policy overrides with.
    pub override_types: Vec<String>,
    pub on_demand_base: Option<i32>,
    pub on_demand_percentage: Option<i32>,
    pub on_demand_strategy: String,
    pub spot_strategy: String,
    /// `None` until the page read it (a list row never has it); a failed
    /// read is its message and the page stays.
    pub hooks: Option<std::result::Result<Vec<LifecycleHook>, String>>,
    /// Whether the group has a warm pool configured.
    pub has_warm_pool: bool,
    /// Like `hooks`: the newest activities (one page of 100).
    pub activities: Option<std::result::Result<Vec<Activity>, String>>,
    /// Like `hooks`: the newest instance refreshes (one page of 100).
    pub refreshes: Option<std::result::Result<Vec<InstanceRefresh>, String>>,
    /// Like `hooks`: the instances of the warm pool, all pages.
    pub warm_pool: Option<std::result::Result<Vec<GroupInstance>, String>>,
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

fn group_instance(i: &aws_sdk_autoscaling::types::Instance) -> GroupInstance {
    GroupInstance {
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
        zone_id: text(i.availability_zone_id()),
        weighted_capacity: text(i.weighted_capacity()),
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
        let mut tags: Vec<GroupTag> = g
            .tags()
            .iter()
            .map(|t| GroupTag {
                key: text(t.key()),
                value: text(t.value()),
                propagate: t.propagate_at_launch(),
            })
            .collect();
        tags.sort_by(|a, b| a.key.cmp(&b.key));
        let mixed_policy = g.mixed_instances_policy();
        let distribution = mixed_policy.and_then(|p| p.instances_distribution());
        let override_types = mixed_policy
            .and_then(|p| p.launch_template())
            .map(|t| t.overrides())
            .unwrap_or_default()
            .iter()
            .filter_map(|o| o.instance_type().map(str::to_string))
            .collect();
        Self {
            name: text(g.auto_scaling_group_name()),
            arn: text(g.auto_scaling_group_arn()),
            launch,
            instances: g.instances().iter().map(group_instance).collect(),
            desired: g.desired_capacity(),
            min: g.min_size(),
            max: g.max_size(),
            zones: g.availability_zones().to_vec(),
            status: text(g.status()),
            health_check_type: text(g.health_check_type()),
            health_check_grace: g.health_check_grace_period(),
            default_cooldown: g.default_cooldown(),
            created: crate::time::utc(g.created_time()),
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
            desired_capacity_type: text(g.desired_capacity_type()),
            predicted: g.predicted_capacity(),
            zone_ids: g.availability_zone_ids().to_vec(),
            zone_distribution: text(
                g.availability_zone_distribution()
                    .and_then(|d| d.capacity_distribution_strategy())
                    .map(|s| s.as_str()),
            ),
            zonal_shift: g
                .availability_zone_impairment_policy()
                .and_then(|p| p.zonal_shift_enabled()),
            impaired_zone_health_check: text(
                g.availability_zone_impairment_policy()
                    .and_then(|p| p.impaired_zone_health_check_behavior())
                    .map(|b| b.as_str()),
            ),
            traffic_sources: g
                .traffic_sources()
                .iter()
                .filter_map(|t| t.identifier().map(str::to_string))
                .collect(),
            default_warmup: g.default_instance_warmup(),
            min_healthy: g
                .instance_maintenance_policy()
                .and_then(|p| p.min_healthy_percentage()),
            max_healthy: g
                .instance_maintenance_policy()
                .and_then(|p| p.max_healthy_percentage()),
            lifecycle_policy: text(
                g.instance_lifecycle_policy()
                    .and_then(|p| p.retention_triggers())
                    .and_then(|t| t.terminate_hook_abandon())
                    .map(|a| a.as_str()),
            ),
            capacity_reservation: text(
                g.capacity_reservation_specification()
                    .and_then(|c| c.capacity_reservation_preference())
                    .map(|p| p.as_str()),
            ),
            scale_in_protected: g.new_instances_protected_from_scale_in(),
            suspended: g
                .suspended_processes()
                .iter()
                .filter_map(|p| p.process_name().map(str::to_string))
                .collect(),
            metrics: g
                .enabled_metrics()
                .iter()
                .filter_map(|m| m.metric().map(str::to_string))
                .collect(),
            placement_group: text(g.placement_group()),
            deletion_protection: text(g.deletion_protection().map(|d| d.as_str())),
            warm_pool_size: g.warm_pool_size(),
            operator: text(g.operator().and_then(|o| o.principal())),
            override_types,
            on_demand_base: distribution.and_then(|d| d.on_demand_base_capacity()),
            on_demand_percentage: distribution
                .and_then(|d| d.on_demand_percentage_above_base_capacity()),
            on_demand_strategy: text(distribution.and_then(|d| d.on_demand_allocation_strategy())),
            spot_strategy: text(distribution.and_then(|d| d.spot_allocation_strategy())),
            hooks: None,
            has_warm_pool: g.warm_pool_configuration().is_some(),
            activities: None,
            refreshes: None,
            warm_pool: None,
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

    /// The group `name`, read fresh for its page, with its lifecycle hooks:
    /// a failed hooks read fills only [`AutoScalingGroup::hooks`].
    pub async fn group(&self, name: &str) -> Result<AutoScalingGroup> {
        let mut group = self.describe(name).await?;
        let (hooks, activities, refreshes, warm_pool) = tokio::join!(
            self.hooks(name),
            self.activities(name),
            self.refreshes(name),
            self.warm_pool(name, group.has_warm_pool),
        );
        group.hooks = Some(hooks);
        group.activities = Some(activities);
        group.refreshes = Some(refreshes);
        group.warm_pool = Some(warm_pool);
        Ok(group)
    }

    async fn activities(&self, name: &str) -> std::result::Result<Vec<Activity>, String> {
        let call = self
            .config
            .autoscaling_client()
            .describe_scaling_activities()
            .auto_scaling_group_name(name)
            .max_records(100)
            .send();
        let out = section("Auto Scaling DescribeScalingActivities", call).await?;
        Ok(out
            .activities()
            .iter()
            .map(|a| Activity {
                status: text(a.status_code().map(|s| s.as_str())),
                description: text(a.description()),
                cause: text(a.cause()),
                start: crate::time::utc(a.start_time()),
                end: crate::time::utc(a.end_time()),
            })
            .collect())
    }

    async fn refreshes(&self, name: &str) -> std::result::Result<Vec<InstanceRefresh>, String> {
        let call = self
            .config
            .autoscaling_client()
            .describe_instance_refreshes()
            .auto_scaling_group_name(name)
            .max_records(100)
            .send();
        let out = section("Auto Scaling DescribeInstanceRefreshes", call).await?;
        Ok(out
            .instance_refreshes()
            .iter()
            .map(|r| InstanceRefresh {
                id: text(r.instance_refresh_id()),
                status: text(r.status().map(|s| s.as_str())),
                status_reason: text(r.status_reason()),
                start: crate::time::utc(r.start_time()),
                end: crate::time::utc(r.end_time()),
                percentage_complete: r.percentage_complete(),
                instances_to_update: r.instances_to_update(),
            })
            .collect())
    }

    /// The warm pool's instances; nothing is read for a group without one.
    async fn warm_pool(
        &self,
        name: &str,
        configured: bool,
    ) -> std::result::Result<Vec<GroupInstance>, String> {
        if !configured {
            return Ok(Vec::new());
        }
        let pages = self
            .config
            .autoscaling_client()
            .describe_warm_pool()
            .auto_scaling_group_name(name)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = section("Auto Scaling DescribeWarmPool", pages).await?;
        Ok(pages
            .iter()
            .flat_map(|p| p.instances())
            .map(group_instance)
            .collect())
    }

    async fn hooks(&self, name: &str) -> std::result::Result<Vec<LifecycleHook>, String> {
        let call = self
            .config
            .autoscaling_client()
            .describe_lifecycle_hooks()
            .auto_scaling_group_name(name)
            .send();
        let out = section("Auto Scaling DescribeLifecycleHooks", call).await?;
        Ok(out
            .lifecycle_hooks()
            .iter()
            .map(|h| LifecycleHook {
                name: text(h.lifecycle_hook_name()),
                transition: text(h.lifecycle_transition()),
                heartbeat_timeout: h.heartbeat_timeout(),
                default_result: text(h.default_result()),
            })
            .collect())
    }

    /// The group alone, with no section read.
    pub async fn describe(&self, name: &str) -> Result<AutoScalingGroup> {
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
