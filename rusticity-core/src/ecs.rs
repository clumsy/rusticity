//! Amazon ECS clusters as the console Clusters list shows them. Read-only:
//! ListClusters for the ARNs (every page), then DescribeClusters with their
//! settings, at most `BATCH` clusters per call, each call bounded by
//! `TIMEOUT`.
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_ecs::types::{Cluster, ClusterField};
use std::time::Duration;

/// Bound on each of the reads.
const TIMEOUT: Duration = Duration::from_secs(30);
/// The most clusters one DescribeClusters call takes.
const BATCH: usize = 100;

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
        }
    }
}

pub struct EcsClient {
    config: AwsConfig,
}

/// A read bounded by [`TIMEOUT`], with the SDK error spelled out.
async fn bounded<T, E>(
    what: &str,
    read: impl std::future::Future<Output = Result<T, E>>,
) -> Result<T>
where
    E: std::error::Error + Send + Sync + 'static,
{
    match tokio::time::timeout(TIMEOUT, read).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(anyhow!(
            "{what}: {}",
            aws_sdk_ecs::error::DisplayErrorContext(error)
        )),
        Err(_) => Err(anyhow!("{what} timed out after {}s", TIMEOUT.as_secs())),
    }
}

impl EcsClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every cluster in the Region, by name. A cluster gone between the two
    /// reads is left out.
    pub async fn list_clusters(&self) -> Result<Vec<EcsCluster>> {
        let client = self.config.ecs_client();
        let arns: Vec<String> = bounded(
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
            let described = bounded(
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
}

#[cfg(test)]
mod tests;
