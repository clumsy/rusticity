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
    pub cluster_role: String,
    pub subnets: Vec<String>,
    pub security_groups: Vec<String>,
    pub groups: Vec<InstanceGroup>,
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
        let tags = self.tags(&arn).await;
        let orchestrator = out.orchestrator();
        let eks = orchestrator.and_then(|o| o.eks());
        let vpc = out.vpc_config();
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
            cluster_role: text(out.cluster_role()),
            subnets: vpc.map(|v| v.subnets().to_vec()).unwrap_or_default(),
            security_groups: vpc
                .map(|v| v.security_group_ids().to_vec())
                .unwrap_or_default(),
            groups: out
                .instance_groups()
                .iter()
                .map(|g| InstanceGroup {
                    name: text(g.instance_group_name()),
                    instance_type: text(g.instance_type().map(|t| t.as_str())),
                    current: g.current_count(),
                    target: g.target_count(),
                    status: text(g.status().map(|s| s.as_str())),
                    execution_role: text(g.execution_role()),
                    lifecycle_scripts: text(g.life_cycle_config().and_then(|l| l.source_s3_uri())),
                })
                .collect(),
            nodes,
            tags,
        })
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
