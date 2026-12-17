//! Amazon ECS clusters as the console Clusters list shows them, and the page
//! of one cluster. Read-only: ListClusters for the ARNs (every page), then
//! DescribeClusters with their settings, at most `BATCH` clusters per call,
//! each call bounded by `TIMEOUT`. A cluster page reads its services, tasks,
//! capacity providers and container instances at once, each on its own.
use crate::call::Lazy;
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_ecs::types::{Cluster, ClusterField, DesiredStatus};
use futures::{stream, StreamExt, TryStreamExt};

pub mod task_definitions;

/// Bound on each of the reads.
/// The most clusters one DescribeClusters call takes, and the most tasks or
/// container instances one describe call takes.
const BATCH: usize = 100;
/// The most services one DescribeServices call takes.
const SERVICE_BATCH: usize = 10;
/// Describe calls of one tab in flight at a time.
const CONCURRENCY: usize = 4;

/// One cluster. Enum values keep the API names (`ACTIVE`, `enabled`); empty
/// strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EcsCluster {
    pub name: String,
    pub arn: String,
    /// `ACTIVE`, `PROVISIONING`, `DEPROVISIONING`, `FAILED` or `INACTIVE`.
    pub status: String,
    /// Services in the `ACTIVE` state.
    pub active_services: i32,
    pub running_tasks: i32,
    pub pending_tasks: i32,
    /// Container instances registered with the cluster.
    pub container_instances: i32,
    /// The `containerInsights` setting: `enabled`, `enhanced` or `disabled`;
    /// empty when the cluster has none.
    pub container_insights: String,
    /// The capacity providers of its default capacity provider strategy.
    pub capacity_providers: Vec<String>,
    /// Each of them with its base and weight, in strategy order.
    pub strategy: Vec<(String, i32, i32)>,
    /// The Service Connect default namespace; empty when it has none.
    pub default_namespace: String,
}

impl EcsCluster {
    fn from_sdk(cluster: &Cluster) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            name: text(cluster.cluster_name()),
            arn: text(cluster.cluster_arn()),
            status: text(cluster.status()),
            active_services: cluster.active_services_count(),
            running_tasks: cluster.running_tasks_count(),
            pending_tasks: cluster.pending_tasks_count(),
            container_instances: cluster.registered_container_instances_count(),
            container_insights: cluster
                .settings()
                .iter()
                .find(|s| s.name().map(|n| n.as_str()) == Some("containerInsights"))
                .and_then(|s| s.value())
                .unwrap_or_default()
                .to_string(),
            capacity_providers: cluster
                .default_capacity_provider_strategy()
                .iter()
                .map(|item| item.capacity_provider().to_string())
                .collect(),
            strategy: cluster
                .default_capacity_provider_strategy()
                .iter()
                .map(|i| (i.capacity_provider().to_string(), i.base(), i.weight()))
                .collect(),
            default_namespace: text(
                cluster
                    .service_connect_defaults()
                    .and_then(|d| d.namespace()),
            ),
        }
    }
}

/// A service of a cluster. Enum values keep the API names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EcsService {
    pub name: String,
    pub arn: String,
    /// `ACTIVE`, `DRAINING` or `INACTIVE`.
    pub status: String,
    /// `REPLICA` or `DAEMON`.
    pub scheduling_strategy: String,
    pub desired: i32,
    pub running: i32,
    pub pending: i32,
    /// `FARGATE`, `EC2`, `EXTERNAL` or `MANAGED_INSTANCES`; empty when the
    /// service runs on a capacity provider strategy.
    pub launch_type: String,
    /// The capacity providers of its strategy.
    pub capacity_providers: Vec<String>,
    /// The ARN of its task definition.
    pub task_definition: String,
    /// The rollout state of its primary deployment: `COMPLETED`,
    /// `IN_PROGRESS` or `FAILED`; empty when its deployment controller
    /// reports none.
    pub last_deployment: String,
    /// `LATEST`, `1.4.0`; empty when the service has none.
    pub platform_version: String,
}

impl EcsService {
    fn from_sdk(service: &aws_sdk_ecs::types::Service) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            name: text(service.service_name()),
            arn: text(service.service_arn()),
            status: text(service.status()),
            scheduling_strategy: service
                .scheduling_strategy()
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            desired: service.desired_count(),
            running: service.running_count(),
            pending: service.pending_count(),
            launch_type: service
                .launch_type()
                .map(|t| t.as_str().to_string())
                .unwrap_or_default(),
            capacity_providers: service
                .capacity_provider_strategy()
                .iter()
                .map(|item| item.capacity_provider().to_string())
                .collect(),
            task_definition: text(service.task_definition()),
            last_deployment: service
                .deployments()
                .iter()
                .find(|d| d.status() == Some("PRIMARY"))
                .and_then(|d| d.rollout_state())
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            platform_version: text(service.platform_version()),
        }
    }
}

/// A task of a cluster. Enum values keep the API names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EcsTask {
    pub arn: String,
    /// `RUNNING`, `PENDING`, `STOPPED` and so on.
    pub last_status: String,
    pub desired_status: String,
    /// The ARN of its task definition.
    pub task_definition: String,
    /// `HEALTHY`, `UNHEALTHY` or `UNKNOWN`.
    pub health_status: String,
    /// RFC 3339, in UTC.
    pub created: String,
    pub started_by: String,
    /// `service:<name>` for the tasks of a service.
    pub group: String,
    pub launch_type: String,
    pub capacity_provider: String,
    /// The ARN of the container instance it runs on; empty on Fargate.
    pub container_instance: String,
    /// RFC 3339, in UTC; empty until the task stops.
    pub stopped_at: String,
    pub stopped_reason: String,
}

impl EcsTask {
    fn from_sdk(task: &aws_sdk_ecs::types::Task) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            arn: text(task.task_arn()),
            last_status: text(task.last_status()),
            desired_status: text(task.desired_status()),
            task_definition: text(task.task_definition_arn()),
            health_status: task
                .health_status()
                .map(|h| h.as_str().to_string())
                .unwrap_or_default(),
            created: rfc3339(task.created_at()),
            started_by: text(task.started_by()),
            group: text(task.group()),
            launch_type: task
                .launch_type()
                .map(|t| t.as_str().to_string())
                .unwrap_or_default(),
            capacity_provider: text(task.capacity_provider_name()),
            container_instance: text(task.container_instance_arn()),
            stopped_at: rfc3339(task.stopped_at()),
            stopped_reason: text(task.stopped_reason()),
        }
    }
}

/// A capacity provider of a cluster.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapacityProvider {
    pub name: String,
    /// `FARGATE`, `FARGATE_SPOT`, `EC2_AUTOSCALING` or `MANAGED_INSTANCES`.
    pub kind: String,
    /// The ARN of its Auto Scaling group; empty for the other kinds.
    pub auto_scaling_group: String,
    /// `ENABLED` or `DISABLED`; empty without an Auto Scaling group.
    pub managed_scaling: String,
    pub managed_termination_protection: String,
    /// `ENABLED` or `DISABLED`; empty without an Auto Scaling group.
    pub managed_draining: String,
    /// Its base and weight in the default capacity provider strategy of the
    /// cluster; None when it is not in that strategy.
    pub base: Option<i32>,
    pub weight: Option<i32>,
}

/// A container instance registered with a cluster.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContainerInstance {
    pub arn: String,
    pub ec2_instance: String,
    /// `ACTIVE`, `DRAINING`, `REGISTERING` and so on.
    pub status: String,
    pub running_tasks: i32,
    /// The CPU units and memory MiB it has left; None when not reported.
    pub cpu_available: Option<i32>,
    pub memory_available: Option<i32>,
    pub agent_version: String,
    pub capacity_provider: String,
}

impl ContainerInstance {
    fn from_sdk(instance: &aws_sdk_ecs::types::ContainerInstance) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        let remaining = |name: &str| {
            instance
                .remaining_resources()
                .iter()
                .find(|r| r.name() == Some(name))
                .map(|r| r.integer_value())
        };
        Self {
            arn: text(instance.container_instance_arn()),
            ec2_instance: text(instance.ec2_instance_id()),
            status: text(instance.status()),
            running_tasks: instance.running_tasks_count(),
            cpu_available: remaining("CPU"),
            memory_available: remaining("MEMORY"),
            agent_version: text(instance.version_info().and_then(|v| v.agent_version())),
            capacity_provider: text(instance.capacity_provider_name()),
        }
    }
}

/// What the page of a cluster reads: the cluster again, then each tab on
/// its own, so one failed tab never empties the others.
#[derive(Debug, Clone)]
pub struct EcsClusterDetail {
    /// The fresh DescribeClusters, with its settings and tags.
    pub cluster: EcsCluster,
    /// Services draining, from the cluster statistics; None when they were
    /// not returned.
    pub draining_services: Option<i32>,
    pub tags: Vec<(String, String)>,
    /// The tabs below, each read on its own the first time it is shown.
    pub services: Lazy<Vec<EcsService>>,
    /// The tasks whose desired status is RUNNING, as the console lists them
    /// first.
    pub tasks: Lazy<Vec<EcsTask>>,
    /// The tasks whose desired status is STOPPED, which ECS keeps for about
    /// an hour after they stop.
    pub stopped_tasks: Lazy<Vec<EcsTask>>,
    /// Every capacity provider of the cluster, which the Infrastructure tab
    /// describes.
    pub providers: Vec<String>,
    /// The Infrastructure tab reads both.
    pub capacity_providers: Lazy<Vec<CapacityProvider>>,
    pub container_instances: Lazy<Vec<ContainerInstance>>,
}

/// Every tab read empty: a starting point for fixtures.
impl Default for EcsClusterDetail {
    fn default() -> Self {
        Self {
            cluster: EcsCluster::default(),
            draining_services: None,
            tags: Vec::new(),
            providers: Vec::new(),
            services: Some(Ok(Vec::new())),
            tasks: Some(Ok(Vec::new())),
            stopped_tasks: Some(Ok(Vec::new())),
            capacity_providers: Some(Ok(Vec::new())),
            container_instances: Some(Ok(Vec::new())),
        }
    }
}

fn rfc3339(value: Option<&aws_smithy_types::DateTime>) -> String {
    value
        .and_then(|d| d.fmt(aws_smithy_types::date_time::Format::DateTime).ok())
        .unwrap_or_default()
}

/// The services a cluster drains, from its statistics.
fn draining(cluster: &Cluster) -> Option<i32> {
    let counts: Vec<i32> = cluster
        .statistics()
        .iter()
        .filter(|s| {
            s.name()
                .is_some_and(|n| n.starts_with("draining") && n.ends_with("ServiceCount"))
        })
        .filter_map(|s| s.value()?.parse().ok())
        .collect();
    (!counts.is_empty()).then(|| counts.iter().sum())
}

/// A failed tab read, with the call that failed.
fn failed(error: anyhow::Error) -> String {
    format!("{error:#}")
}

pub struct EcsClient {
    config: AwsConfig,
}

impl EcsClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every cluster in the Region, by name. A cluster gone between the two
    /// reads is left out.
    pub async fn list_clusters(&self) -> Result<Vec<EcsCluster>> {
        let client = self.config.ecs_client();
        let arns: Vec<String> = crate::call::bounded(
            "ECS ListClusters",
            client
                .list_clusters()
                .into_paginator()
                .items()
                .send()
                .try_collect(),
        )
        .await?;
        let mut clusters = Vec::with_capacity(arns.len());
        for batch in arns.chunks(BATCH) {
            let described = crate::call::bounded(
                "ECS DescribeClusters",
                client
                    .describe_clusters()
                    .set_clusters(Some(batch.to_vec()))
                    .include(ClusterField::Settings)
                    .send(),
            )
            .await?;
            for failure in described.failures() {
                tracing::warn!(
                    "ECS cluster {} not described: {}",
                    failure.arn().unwrap_or_default(),
                    failure.reason().unwrap_or_default()
                );
            }
            clusters.extend(described.clusters().iter().map(EcsCluster::from_sdk));
        }
        clusters.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(clusters)
    }

    /// The page of `cluster` (its name or ARN): DescribeClusters with its
    /// settings, statistics and tags. Its services, tasks, capacity
    /// providers and container instances are each read when their tab is
    /// first shown.
    pub async fn cluster_details(&self, cluster: &str) -> Result<EcsClusterDetail> {
        let client = self.config.ecs_client();
        let described = crate::call::bounded(
            "ECS DescribeClusters",
            client
                .describe_clusters()
                .clusters(cluster)
                .include(ClusterField::Settings)
                .include(ClusterField::Statistics)
                .include(ClusterField::Tags)
                .send(),
        )
        .await?;
        let Some(found) = described.clusters().first() else {
            let reason = described
                .failures()
                .first()
                .and_then(|f| f.reason())
                .unwrap_or("not returned");
            return Err(anyhow!("ECS cluster {cluster}: {reason}"));
        };
        Ok(EcsClusterDetail {
            cluster: EcsCluster::from_sdk(found),
            draining_services: draining(found),
            tags: found
                .tags()
                .iter()
                .map(|t| {
                    (
                        t.key().unwrap_or_default().to_string(),
                        t.value().unwrap_or_default().to_string(),
                    )
                })
                .collect(),
            providers: found.capacity_providers().to_vec(),
            services: None,
            tasks: None,
            stopped_tasks: None,
            capacity_providers: None,
            container_instances: None,
        })
    }

    /// The services of `cluster` (its name or ARN), for its tab.
    pub async fn services(&self, cluster: &str) -> std::result::Result<Vec<EcsService>, String> {
        services(&self.config.ecs_client(), cluster)
            .await
            .map_err(failed)
    }

    /// The tasks of `cluster` whose desired status is RUNNING, or STOPPED
    /// when `stopped`, for their tab.
    pub async fn tasks(
        &self,
        cluster: &str,
        stopped: bool,
    ) -> std::result::Result<Vec<EcsTask>, String> {
        let desired = match stopped {
            true => DesiredStatus::Stopped,
            false => DesiredStatus::Running,
        };
        tasks(&self.config.ecs_client(), cluster, desired)
            .await
            .map_err(failed)
    }

    /// The capacity providers `providers` of `cluster` (its name or ARN),
    /// with their base and weight in its `strategy`, and its container
    /// instances, for the Infrastructure tab, each on its own.
    pub async fn infrastructure(
        &self,
        cluster: &str,
        providers: Vec<String>,
        strategy: &[(String, i32, i32)],
    ) -> Infrastructure {
        let client = self.config.ecs_client();
        let (providers, instances) = tokio::join!(
            capacity_providers(&client, providers, strategy),
            container_instances(&client, cluster),
        );
        (providers.map_err(failed), instances.map_err(failed))
    }
}

/// The capacity providers and the container instances of a cluster.
pub type Infrastructure = (
    std::result::Result<Vec<CapacityProvider>, String>,
    std::result::Result<Vec<ContainerInstance>, String>,
);

/// Describe `arns` in batches of `size`, at most [`CONCURRENCY`] calls at a
/// time, keeping their order.
async fn described<T, F, Fut>(arns: Vec<String>, size: usize, describe: F) -> Result<Vec<T>>
where
    F: Fn(Vec<String>) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<T>>>,
{
    let batches: Vec<Vec<String>> = arns.chunks(size).map(<[String]>::to_vec).collect();
    let read: Vec<Vec<T>> = stream::iter(batches)
        .map(describe)
        .buffered(CONCURRENCY)
        .try_collect()
        .await?;
    Ok(read.into_iter().flatten().collect())
}

/// A row an ECS describe call did not return, such as one deleted between
/// the list and the describe.
fn skipped(failures: &[aws_sdk_ecs::types::Failure]) {
    for failure in failures {
        tracing::warn!(
            "ECS {} not described: {}",
            failure.arn().unwrap_or_default(),
            failure.reason().unwrap_or_default()
        );
    }
}

/// The Services tab: every service, ten described per call.
async fn services(client: &aws_sdk_ecs::Client, cluster: &str) -> Result<Vec<EcsService>> {
    let arns: Vec<String> = crate::call::bounded(
        "ECS ListServices",
        client
            .list_services()
            .cluster(cluster)
            .max_results(100)
            .into_paginator()
            .items()
            .send()
            .try_collect(),
    )
    .await?;
    described(arns, SERVICE_BATCH, |batch| async move {
        let out = crate::call::bounded(
            "ECS DescribeServices",
            client
                .describe_services()
                .cluster(cluster)
                .set_services(Some(batch))
                .send(),
        )
        .await?;
        skipped(out.failures());
        Ok(out.services().iter().map(EcsService::from_sdk).collect())
    })
    .await
}

/// The Tasks tab: the tasks whose desired status is RUNNING (ListTasks with
/// no filter returns those), or the Stopped tasks tab's STOPPED ones.
async fn tasks(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
    desired: DesiredStatus,
) -> Result<Vec<EcsTask>> {
    let arns: Vec<String> = crate::call::bounded(
        "ECS ListTasks",
        client
            .list_tasks()
            .cluster(cluster)
            .set_desired_status(
                (desired == DesiredStatus::Stopped).then_some(DesiredStatus::Stopped),
            )
            .max_results(100)
            .into_paginator()
            .items()
            .send()
            .try_collect(),
    )
    .await?;
    described(arns, BATCH, |batch| async move {
        let out = crate::call::bounded(
            "ECS DescribeTasks",
            client
                .describe_tasks()
                .cluster(cluster)
                .set_tasks(Some(batch))
                .send(),
        )
        .await?;
        skipped(out.failures());
        Ok(out.tasks().iter().map(EcsTask::from_sdk).collect())
    })
    .await
}

/// The capacity providers of the cluster, with their place in its default
/// strategy. A cluster with none reads nothing.
async fn capacity_providers(
    client: &aws_sdk_ecs::Client,
    names: Vec<String>,
    strategy: &[(String, i32, i32)],
) -> Result<Vec<CapacityProvider>> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let out = crate::call::bounded(
        "ECS DescribeCapacityProviders",
        client
            .describe_capacity_providers()
            .set_capacity_providers(Some(names))
            .send(),
    )
    .await?;
    skipped(out.failures());
    Ok(out
        .capacity_providers()
        .iter()
        .map(|p| {
            let name = p.name().unwrap_or_default().to_string();
            let group = p.auto_scaling_group_provider();
            let place = strategy.iter().find(|(n, ..)| *n == name);
            CapacityProvider {
                kind: p
                    .r#type()
                    .map(|t| t.as_str().to_string())
                    .unwrap_or_default(),
                auto_scaling_group: group
                    .map(|g| g.auto_scaling_group_arn().to_string())
                    .unwrap_or_default(),
                managed_scaling: group
                    .and_then(|g| g.managed_scaling())
                    .and_then(|s| s.status())
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_default(),
                managed_termination_protection: group
                    .and_then(|g| g.managed_termination_protection())
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_default(),
                managed_draining: group
                    .and_then(|g| g.managed_draining())
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_default(),
                base: place.map(|(_, base, _)| *base),
                weight: place.map(|(.., weight)| *weight),
                name,
            }
        })
        .collect())
}

/// The container instances registered with the cluster.
async fn container_instances(
    client: &aws_sdk_ecs::Client,
    cluster: &str,
) -> Result<Vec<ContainerInstance>> {
    let arns: Vec<String> = crate::call::bounded(
        "ECS ListContainerInstances",
        client
            .list_container_instances()
            .cluster(cluster)
            .max_results(100)
            .into_paginator()
            .items()
            .send()
            .try_collect(),
    )
    .await?;
    described(arns, BATCH, |batch| async move {
        let out = crate::call::bounded(
            "ECS DescribeContainerInstances",
            client
                .describe_container_instances()
                .cluster(cluster)
                .set_container_instances(Some(batch))
                .send(),
        )
        .await?;
        skipped(out.failures());
        Ok(out
            .container_instances()
            .iter()
            .map(ContainerInstance::from_sdk)
            .collect())
    })
    .await
}

#[cfg(test)]
mod tests;
