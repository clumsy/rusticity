//! Read-only SageMaker HyperPod clusters, as the console Clusters list and
//! cluster page show them: ListClusters, every page; then DescribeCluster
//! for one, with its nodes (ListClusterNodes, every page) and its tags
//! (ListTags), each failing on its own. No node is ever reached, rebooted or
//! replaced, and nothing changes.
use super::SageMakerClient;
use crate::call::{bounded, section};
use crate::pagination::every_page;
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};
use aws_sdk_sagemaker::config::{
    interceptors::FinalizerInterceptorContextMut, ConfigBag, Intercept, RuntimeComponents,
};
use aws_sdk_sagemaker::error::BoxError;
use aws_sdk_sagemaker::types::{ClusterInstanceGroupDetails, ClusterInstanceStorageConfig};
use aws_smithy_runtime_api::client::ser_de::{DeserializeResponse, SharedResponseDeserializer};
use aws_smithy_types::body::SdkBody;

/// The most clusters or nodes one call returns.
const PAGE_SIZE: i32 = 100;
/// The pages read before a list stops.
const PAGES: usize = 100;

/// One cluster, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HyperPodCluster {
    pub name: String,
    pub arn: String,
    /// `InService`, `Creating`, `Updating`, `SystemUpdating`, `RollingBack`,
    /// `Deleting` or `Failed`.
    pub status: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
}

/// One instance group of a cluster.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstanceGroup {
    pub name: String,
    /// `ml.p5.48xlarge`.
    pub instance_type: String,
    pub current: Option<i32>,
    pub target: Option<i32>,
    /// `InService`, `Creating`, `Updating`, `Degraded`, ...
    pub status: String,
    pub execution_role: String,
    /// The S3 location of its lifecycle scripts.
    pub lifecycle_scripts: String,
    /// The scripts it runs from there: `on_create.sh`, then the one run once
    /// a node is ready, if any.
    pub scripts: Vec<String>,
    /// `UpToDate`, `UpdateAvailable`, `SecurityUpdateRequired` or `EndOfLife`.
    pub image_status: String,
    /// `3.0.8`.
    pub image_version: String,
    /// `Spot` or `On-Demand`, empty when it does not say.
    pub capacity: String,
    pub training_plan: String,
    /// The zones of its subnets, its own or the cluster's, from EC2
    /// DescribeSubnets; none when that read fails.
    pub zones: Vec<String>,
    /// Each operation in progress and on how many instances: `Scaling` 2.
    pub operations: Vec<(String, i32)>,
    /// GiB of the EBS volumes it adds to each instance.
    pub storage: Option<i32>,
    /// Its MIG layout, the `nvidia.com/mig.config` label of its nodes.
    pub gpu_partitions: String,
}

/// One node of a cluster.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClusterNode {
    pub instance_id: String,
    pub group: String,
    pub instance_type: String,
    /// `Running`, `Pending`, `Failure`, `ShuttingDown`, ...
    pub status: String,
    pub launched: String,
    pub private_dns: String,
    /// `2024-01-02 03:04:05 (UTC)`; empty when never updated.
    pub last_software_update: String,
    /// `3.0.8`.
    pub image_version: String,
    /// `UpToDate`, `UpdateAvailable`, `SecurityUpdateRequired` or `EndOfLife`.
    pub image_status: String,
}

/// One restricted instance group of a cluster.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestrictedGroup {
    pub name: String,
    pub status: String,
    pub instance_type: String,
    pub current: Option<i32>,
    pub training_plan: String,
    pub execution_role: String,
    /// GiB of the EBS volumes it adds to each instance.
    pub storage: Option<i32>,
}

/// The page of one cluster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HyperPodClusterDetail {
    pub cluster: HyperPodCluster,
    pub failure: String,
    /// `EKS` or `Slurm`.
    pub orchestrator: String,
    /// The EKS cluster it runs on, by ARN.
    pub eks_cluster: String,
    /// `Automatic` or `None`.
    pub node_recovery: String,
    /// `Continuous`; empty when the cluster has none.
    pub node_provisioning: String,
    /// `Enable` or `Disable`; empty when the API left the auto scaling out.
    pub auto_scaling: String,
    /// `InService`, `Failed`, ...; empty with no auto scaling.
    pub auto_scaling_status: String,
    pub cluster_role: String,
    pub subnets: Vec<String>,
    pub security_groups: Vec<String>,
    pub groups: Vec<InstanceGroup>,
    pub restricted_groups: Vec<RestrictedGroup>,
    /// The error alone when the read failed.
    pub nodes: std::result::Result<Vec<ClusterNode>, String>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

impl SageMakerClient {
    /// Every HyperPod cluster of the Region, by name.
    pub async fn list_clusters(&self) -> Result<Vec<HyperPodCluster>> {
        let client = self.config.sagemaker_client();
        let what = "SageMaker ListClusters";
        let mut clusters: Vec<HyperPodCluster> =
            every_page(what, PAGES, anyhow::Error::msg, |token| {
                let call = client
                    .list_clusters()
                    .max_results(PAGE_SIZE)
                    .set_next_token(token)
                    .send();
                async move {
                    let page = bounded(what, call).await?;
                    let rows = page
                        .cluster_summaries()
                        .iter()
                        .map(|c| HyperPodCluster {
                            name: text(c.cluster_name()),
                            arn: text(c.cluster_arn()),
                            status: text(c.cluster_status().map(|s| s.as_str())),
                            created: utc(c.creation_time()),
                        })
                        .collect();
                    Ok((rows, page.next_token().map(str::to_string)))
                }
            })
            .await?;
        clusters.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(clusters)
    }

    /// The nodes of the cluster `name`, every page.
    async fn cluster_nodes(&self, name: &str) -> std::result::Result<Vec<ClusterNode>, String> {
        let client = self.config.sagemaker_client();
        let what = "SageMaker ListClusterNodes";
        every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_cluster_nodes()
                .cluster_name(name)
                .max_results(PAGE_SIZE)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let nodes = page
                    .cluster_node_summaries()
                    .iter()
                    .map(|n| ClusterNode {
                        instance_id: text(n.instance_id()),
                        group: text(n.instance_group_name()),
                        instance_type: text(n.instance_type().map(|t| t.as_str())),
                        status: text(
                            n.instance_status()
                                .and_then(|s| s.status())
                                .map(|s| s.as_str()),
                        ),
                        launched: utc(n.launch_time()),
                        private_dns: text(n.private_dns_hostname()),
                        last_software_update: utc(n.last_software_update_time()),
                        image_version: text(n.current_image_release_version()),
                        image_status: text(n.image_version_status().map(|s| s.as_str())),
                    })
                    .collect();
                Ok((nodes, page.next_token().map(str::to_string)))
            }
        })
        .await
    }

    /// The cluster `name`, its name or ARN, read fresh, with its nodes and
    /// tags at once.
    pub async fn cluster_details(&self, name: &str) -> Result<HyperPodClusterDetail> {
        let call = self
            .config
            .sagemaker_client()
            .describe_cluster()
            .cluster_name(name)
            .customize()
            .interceptor(StatuslessAutoScaling)
            .send();
        let (out, nodes) = tokio::join!(
            bounded("SageMaker DescribeCluster", call),
            self.cluster_nodes(name)
        );
        let out = out?;
        // The SDK fills in a response the API left out: one with no name is
        // none.
        let cluster_name = out
            .cluster_name()
            .filter(|n| !n.is_empty())
            .ok_or_else(|| {
                anyhow!("SageMaker HyperPod cluster not found or not accessible: {name}")
            })?;
        let arn = text(out.cluster_arn());
        let vpc = out.vpc_config();
        let cluster_subnets = vpc.map(|v| v.subnets()).unwrap_or_default();
        let subnets_of = |g: &ClusterInstanceGroupDetails| -> Vec<String> {
            match g.override_vpc_config().map(|v| v.subnets()) {
                Some(own) if !own.is_empty() => own.to_vec(),
                _ => cluster_subnets.to_vec(),
            }
        };
        let mut every_subnet: Vec<String> =
            out.instance_groups().iter().flat_map(subnets_of).collect();
        every_subnet.sort();
        every_subnet.dedup();
        let (tags, zone_of) = tokio::join!(self.tags(&arn), self.zones(&every_subnet));
        let orchestrator = out.orchestrator();
        let eks = orchestrator.and_then(|o| o.eks());
        Ok(HyperPodClusterDetail {
            cluster: HyperPodCluster {
                name: cluster_name.to_string(),
                arn,
                status: text(out.cluster_status().map(|s| s.as_str())),
                created: utc(out.creation_time()),
            },
            failure: text(out.failure_message()),
            orchestrator: match orchestrator {
                Some(o) if o.eks().is_some() => "EKS".into(),
                Some(o) if o.slurm().is_some() => "Slurm".into(),
                _ => String::new(),
            },
            eks_cluster: text(eks.and_then(|e| e.cluster_arn())),
            node_recovery: text(out.node_recovery().map(|r| r.as_str())),
            node_provisioning: text(out.node_provisioning_mode().map(|m| m.as_str())),
            auto_scaling: text(out.auto_scaling().map(|a| a.mode().as_str())),
            auto_scaling_status: text(out.auto_scaling().map(|a| a.status().as_str())),
            cluster_role: text(out.cluster_role()),
            subnets: vpc.map(|v| v.subnets().to_vec()).unwrap_or_default(),
            security_groups: vpc
                .map(|v| v.security_group_ids().to_vec())
                .unwrap_or_default(),
            groups: out
                .instance_groups()
                .iter()
                .map(|g| {
                    let mut zones: Vec<String> = subnets_of(g)
                        .iter()
                        .filter_map(|s| zone_of.get(s).cloned())
                        .collect();
                    zones.sort();
                    zones.dedup();
                    instance_group(g, zones)
                })
                .collect(),
            restricted_groups: out
                .restricted_instance_groups()
                .iter()
                .map(|g| RestrictedGroup {
                    name: text(g.instance_group_name()),
                    status: text(g.status().map(|s| s.as_str())),
                    instance_type: text(g.instance_type().map(|t| t.as_str())),
                    current: g.current_count(),
                    training_plan: text(g.training_plan_arn()),
                    execution_role: text(g.execution_role()),
                    storage: ebs_storage(g.instance_storage_configs()),
                })
                .collect(),
            nodes,
            tags,
        })
    }
}

impl SageMakerClient {
    /// The Availability Zone of each subnet of `ids`; none when the read
    /// fails, which only leaves the zones out.
    async fn zones(&self, ids: &[String]) -> std::collections::HashMap<String, String> {
        if ids.is_empty() {
            return Default::default();
        }
        let call = self
            .config
            .ec2_client()
            .describe_subnets()
            .set_subnet_ids(Some(ids.to_vec()))
            .send();
        let Ok(out) = section("EC2 DescribeSubnets", call).await else {
            return Default::default();
        };
        out.subnets()
            .iter()
            .filter_map(|s| {
                Some((
                    s.subnet_id()?.to_string(),
                    s.availability_zone()?.to_string(),
                ))
            })
            .collect()
    }
}

/// GiB of the EBS volumes added to each instance, the root volume apart.
fn ebs_storage(configs: &[ClusterInstanceStorageConfig]) -> Option<i32> {
    configs
        .iter()
        .filter_map(|c| c.as_ebs_volume_config().ok())
        .filter(|v| v.root_volume() != Some(true))
        .filter_map(|v| v.volume_size_in_gb())
        .reduce(|a, b| a + b)
}

/// One instance group as its page shows it, in `zones`.
fn instance_group(g: &ClusterInstanceGroupDetails, zones: Vec<String>) -> InstanceGroup {
    let lifecycle = g.life_cycle_config();
    let capacity = g.capacity_requirements();
    let mut operations: Vec<(String, i32)> = g
        .active_operations()
        .map(|ops| {
            ops.iter()
                .map(|(op, n)| (op.as_str().to_string(), *n))
                .collect()
        })
        .unwrap_or_default();
    operations.sort();
    let storage = ebs_storage(g.instance_storage_configs());
    InstanceGroup {
        name: text(g.instance_group_name()),
        instance_type: text(g.instance_type().map(|t| t.as_str())),
        current: g.current_count(),
        target: g.target_count(),
        status: text(g.status().map(|s| s.as_str())),
        execution_role: text(g.execution_role()),
        lifecycle_scripts: text(lifecycle.and_then(|l| l.source_s3_uri())),
        scripts: [
            lifecycle.and_then(|l| l.on_create()),
            lifecycle.and_then(|l| l.on_init_complete()),
        ]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect(),
        image_status: text(g.image_version_status().map(|s| s.as_str())),
        image_version: text(g.current_image_release_version()),
        capacity: match capacity {
            Some(c) if c.spot().is_some() => "Spot".into(),
            Some(c) if c.on_demand().is_some() => "On-Demand".into(),
            _ => String::new(),
        },
        training_plan: text(g.training_plan_arn()),
        zones,
        operations,
        storage,
        gpu_partitions: text(
            g.kubernetes_config()
                .and_then(|k| k.current_labels())
                .and_then(|labels| labels.get("nvidia.com/mig.config"))
                .map(String::as_str),
        ),
    }
}

/// SageMaker leaves the status out of a cluster's auto scaling while auto
/// scaling is off (`{"Mode":"Disable"}`). The SDK requires that status, so
/// it fails the whole DescribeCluster read. On such a failure this drops
/// the auto scaling, which the page never shows, and parses the same
/// answer again. Nothing is sent twice.
#[derive(Debug)]
struct StatuslessAutoScaling;

impl Intercept for StatuslessAutoScaling {
    fn name(&self) -> &'static str {
        "StatuslessAutoScaling"
    }

    fn modify_before_attempt_completion(
        &self,
        context: &mut FinalizerInterceptorContextMut<'_>,
        _: &RuntimeComponents,
        cfg: &mut ConfigBag,
    ) -> std::result::Result<(), BoxError> {
        // A parse failure is no error of the operation: the service answered.
        let unparsed = matches!(context.output_or_error(), Some(Err(e)) if !e.is_operation_error());
        let Some(response) = context.response_mut().filter(|_| unparsed) else {
            return Ok(());
        };
        let Some(body) = response
            .body()
            .bytes()
            .and_then(without_statusless_auto_scaling)
        else {
            return Ok(());
        };
        *response.body_mut() = SdkBody::from(body);
        let (Some(parse), Some(response)) =
            (cfg.load::<SharedResponseDeserializer>(), context.response())
        else {
            return Ok(());
        };
        let parsed = parse.deserialize_nonstreaming_with_config(response, cfg);
        if let Some(read) = context.output_or_error_mut() {
            *read = parsed;
        }
        Ok(())
    }
}

/// `body` without its `AutoScaling` when that has no `Status`; None when
/// there is none to drop.
fn without_statusless_auto_scaling(body: &[u8]) -> Option<Vec<u8>> {
    let mut answer: serde_json::Value = serde_json::from_slice(body).ok()?;
    let fields = answer.as_object_mut()?;
    if fields.get("AutoScaling")?.get("Status").is_some() {
        return None;
    }
    fields.remove("AutoScaling");
    serde_json::to_vec(&answer).ok()
}

#[cfg(test)]
mod tests;
