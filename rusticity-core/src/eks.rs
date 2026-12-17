//! Amazon EKS clusters as the console Clusters list shows them. Read-only:
//! ListClusters for the names (every page), DescribeCluster for each, at
//! most `CONCURRENCY` at a time, and one DescribeClusterVersions for the
//! support dates of each Kubernetes version, in parallel with the clusters.
use crate::call::Lazy;
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_eks::types::Cluster;
use futures::{stream, StreamExt, TryStreamExt};
use std::collections::HashMap;
use std::time::Duration;

/// Bound on each of the reads.
const TIMEOUT: Duration = Duration::from_secs(30);
/// DescribeCluster calls in flight.
const CONCURRENCY: usize = 8;

/// One cluster. Enum values keep the API names (`ACTIVE`, `STANDARD`);
/// empty strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EksCluster {
    pub name: String,
    pub arn: String,
    /// `ACTIVE`, `CREATING`, `UPDATING`, `DELETING`, `FAILED` or `PENDING`.
    pub status: String,
    /// The Kubernetes version, such as `1.31`.
    pub version: String,
    /// The upgrade policy: `STANDARD` or `EXTENDED`.
    pub support_type: String,
    /// The provider of a connected cluster, such as `EKS_ANYWHERE`; empty
    /// for an EKS cluster.
    pub connector_provider: String,
    /// The support of its version: see [`VersionSupport`]. None when the
    /// versions read failed.
    pub support: Option<VersionSupport>,
    /// The API server endpoint URL.
    pub endpoint: String,
    /// RFC 3339, in UTC.
    pub created: String,
    /// The base64 certificate authority data.
    pub certificate_authority: String,
    /// EKS Auto Mode compute; None when the API did not say.
    pub auto_mode: Option<bool>,
    pub vpc_id: String,
    /// `API`, `API_AND_CONFIG_MAP` or `CONFIG_MAP`.
    pub authentication_mode: String,
    /// `standard`, `tier-xl`, `tier-2xl`, `tier-4xl` or `tier-8xl`.
    pub scaling_tier: String,
    /// The control plane runs on AWS Outposts.
    pub on_outposts: bool,
}

/// Where a Kubernetes version is in its EKS lifecycle.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionSupport {
    /// `STANDARD_SUPPORT`, `EXTENDED_SUPPORT` or `UNSUPPORTED`.
    pub status: String,
    /// `YYYY-MM-DD`, in UTC.
    pub end_of_standard: String,
    pub end_of_extended: String,
}

pub struct EksClient {
    config: AwsConfig,
}

fn date(value: Option<&aws_smithy_types::DateTime>) -> String {
    value
        .and_then(|d| d.fmt(aws_smithy_types::date_time::Format::DateTime).ok())
        .map(|d| d.chars().take(10).collect())
        .unwrap_or_default()
}

impl EksCluster {
    fn from_sdk(cluster: &Cluster) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            name: text(cluster.name()),
            arn: text(cluster.arn()),
            status: cluster
                .status()
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            version: text(cluster.version()),
            support_type: cluster
                .upgrade_policy()
                .and_then(|p| p.support_type())
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            connector_provider: cluster
                .connector_config()
                .and_then(|c| c.provider())
                .map(|p| p.to_string())
                .unwrap_or_default(),
            support: None,
            endpoint: text(cluster.endpoint()),
            created: cluster
                .created_at()
                .and_then(|d| d.fmt(aws_smithy_types::date_time::Format::DateTime).ok())
                .unwrap_or_default(),
            certificate_authority: text(cluster.certificate_authority().and_then(|c| c.data())),
            auto_mode: cluster.compute_config().and_then(|c| c.enabled()),
            vpc_id: text(cluster.resources_vpc_config().and_then(|v| v.vpc_id())),
            authentication_mode: cluster
                .access_config()
                .and_then(|a| a.authentication_mode())
                .map(|m| m.as_str().to_string())
                .unwrap_or_default(),
            scaling_tier: cluster
                .control_plane_scaling_config()
                .and_then(|s| s.tier())
                .map(|t| t.as_str().to_string())
                .unwrap_or_default(),
            on_outposts: cluster.outpost_config().is_some(),
        }
    }
}

impl EksClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every cluster in the Region, by name. A failed versions read leaves
    /// each support period unread instead of failing the list.
    pub async fn list_clusters(&self) -> Result<Vec<EksCluster>> {
        let client = self.config.eks_client();
        let clusters = async {
            let names: Vec<String> = client
                .list_clusters()
                .into_paginator()
                .items()
                .send()
                .try_collect()
                .await?;
            stream::iter(names)
                .map(|name| {
                    let client = client.clone();
                    async move {
                        let described = tokio::time::timeout(
                            TIMEOUT,
                            client.describe_cluster().name(&name).send(),
                        )
                        .await
                        .map_err(|_| {
                            anyhow!(
                                "EKS cluster {name} read timed out after {}s",
                                TIMEOUT.as_secs()
                            )
                        })??;
                        described
                            .cluster()
                            .map(EksCluster::from_sdk)
                            .ok_or_else(|| anyhow!("EKS cluster {name} was not returned"))
                    }
                })
                .buffer_unordered(CONCURRENCY)
                .try_collect::<Vec<_>>()
                .await
        };
        let versions = client
            .describe_cluster_versions()
            .into_paginator()
            .items()
            .send()
            .collect::<Vec<_>>();
        let (clusters, versions) = tokio::join!(
            tokio::time::timeout(TIMEOUT * 4, clusters),
            tokio::time::timeout(TIMEOUT, versions),
        );
        let mut clusters = clusters.map_err(|_| {
            anyhow!(
                "EKS clusters read timed out after {}s",
                (TIMEOUT * 4).as_secs()
            )
        })??;
        let versions: Option<HashMap<String, VersionSupport>> = match versions {
            Ok(items) => {
                let mut supports = HashMap::new();
                let mut failed = false;
                for item in items {
                    match item {
                        Ok(v) => {
                            supports.insert(
                                v.cluster_version().unwrap_or_default().to_string(),
                                VersionSupport {
                                    status: v
                                        .version_status()
                                        .map(|s| s.as_str().to_string())
                                        .unwrap_or_default(),
                                    end_of_standard: date(v.end_of_standard_support_date()),
                                    end_of_extended: date(v.end_of_extended_support_date()),
                                },
                            );
                        }
                        Err(error) => {
                            tracing::warn!("EKS versions unavailable: {error}");
                            failed = true;
                            break;
                        }
                    }
                }
                (!failed).then_some(supports)
            }
            Err(_) => {
                tracing::warn!("EKS versions read timed out");
                None
            }
        };
        for cluster in &mut clusters {
            cluster.support = versions
                .as_ref()
                .map(|v| v.get(&cluster.version).cloned().unwrap_or_default());
        }
        clusters.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(clusters)
    }

    /// One cluster for its page: DescribeCluster and the support of its
    /// version. Each tab reads when it is first shown; a failed tab read
    /// fails only that table, a failed DescribeCluster fails the page.
    pub async fn cluster_details(&self, name: &str) -> Result<EksClusterDetail> {
        let client = self.config.eks_client();
        let described = bounded(client.describe_cluster().name(name).send())
            .await
            .map_err(|e| anyhow!("{e}"))?;
        let cluster = described
            .cluster()
            .ok_or_else(|| anyhow!("EKS cluster {name} was not returned"))?;
        let mut detail = EksClusterDetail::from_sdk(cluster);
        detail.cluster.support = version_support(&client, &detail.cluster.version).await;
        Ok(detail)
    }

    /// The node groups and Fargate profiles of the cluster `name`, for the
    /// Compute tab, each on its own.
    pub async fn compute(&self, name: &str) -> (Lazy<Vec<NodeGroup>>, Lazy<Vec<FargateProfile>>) {
        let client = self.config.eks_client();
        let (groups, profiles) =
            tokio::join!(node_groups(&client, name), fargate_profiles(&client, name));
        (Some(groups), Some(profiles))
    }

    /// The add-ons of the cluster `name`, for their tab.
    pub async fn addons(&self, name: &str) -> std::result::Result<Vec<Addon>, String> {
        addons(&self.config.eks_client(), name).await
    }

    /// The access entries and Pod Identity associations of the cluster
    /// `name`, for the Access tab, each on its own.
    pub async fn access(&self, name: &str) -> (Lazy<Vec<AccessEntry>>, Lazy<Vec<PodIdentity>>) {
        let client = self.config.eks_client();
        let (entries, identities) =
            tokio::join!(access_entries(&client, name), pod_identities(&client, name));
        (Some(entries), Some(identities))
    }

    /// The upgrade insights of the cluster `name`, for their tab.
    pub async fn insights(&self, name: &str) -> std::result::Result<Vec<Insight>, String> {
        insights(&self.config.eks_client(), name).await
    }

    /// The update history of the cluster `name`, for its tab.
    pub async fn updates(&self, name: &str) -> std::result::Result<Vec<ClusterUpdate>, String> {
        updates(&self.config.eks_client(), name).await
    }
}

/// An entered cluster as its page shows it. The tab tables are each their
/// own read: an error names why that table is unavailable.
#[derive(Debug, Clone)]
pub struct EksClusterDetail {
    /// The fresh DescribeCluster, with the support of its version.
    pub cluster: EksCluster,
    pub role_arn: String,
    pub platform_version: String,
    /// The OpenID Connect provider URL.
    pub oidc_issuer: String,
    pub subnet_ids: Vec<String>,
    /// Additional security groups.
    pub security_group_ids: Vec<String>,
    pub cluster_security_group_id: String,
    pub endpoint_public_access: bool,
    pub endpoint_private_access: bool,
    pub service_ipv4_cidr: String,
    pub service_ipv6_cidr: String,
    /// `ipv4` or `ipv6`.
    pub ip_family: String,
    /// The CIDRs allowed to reach the public endpoint.
    pub public_access_cidrs: Vec<String>,
    /// The KMS key ARN of each secrets encryption config.
    pub secrets_key_arns: Vec<String>,
    pub deletion_protection: Option<bool>,
    pub zonal_shift: Option<bool>,
    /// Hybrid nodes: the CIDRs of the remote node and pod networks.
    pub remote_node_cidrs: Vec<String>,
    pub remote_pod_cidrs: Vec<String>,
    /// `api`, `audit` and so on, for each enabled control plane log type.
    pub enabled_logs: Vec<String>,
    /// The health issues of the cluster, `CODE: message`.
    pub health_issues: Vec<String>,
    pub tags: Vec<(String, String)>,
    /// The tabs below, each read on its own the first time it is shown:
    /// Compute reads node groups and Fargate profiles, Access its access
    /// entries and Pod Identity associations.
    pub node_groups: Lazy<Vec<NodeGroup>>,
    pub fargate_profiles: Lazy<Vec<FargateProfile>>,
    pub addons: Lazy<Vec<Addon>>,
    pub access_entries: Lazy<Vec<AccessEntry>>,
    pub pod_identities: Lazy<Vec<PodIdentity>>,
    pub insights: Lazy<Vec<Insight>>,
    pub updates: Lazy<Vec<ClusterUpdate>>,
}

/// A managed node group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeGroup {
    pub name: String,
    pub desired_size: Option<i32>,
    /// The AMI release version, such as `1.31.0-20241115`.
    pub release_version: String,
    /// `name (version)`; empty without a launch template.
    pub launch_template: String,
    /// `ACTIVE`, `CREATING`, `UPDATING`, `DELETING`, `DEGRADED` and so on.
    pub status: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FargateProfile {
    pub name: String,
    /// The namespace of each selector.
    pub namespaces: Vec<String>,
    pub status: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Addon {
    pub name: String,
    pub version: String,
    pub status: String,
    /// The IAM role for its service account (IRSA).
    pub role_arn: String,
    /// The IDs of its EKS Pod Identity associations.
    pub pod_identities: Vec<String>,
}

/// An EKS Pod Identity association.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PodIdentity {
    pub id: String,
    pub namespace: String,
    pub service_account: String,
    pub role_arn: String,
}

/// An upgrade insight of a cluster.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Insight {
    pub name: String,
    /// `PASSING`, `WARNING`, `ERROR` or `UNKNOWN`.
    pub status: String,
    pub category: String,
    pub kubernetes_version: String,
    pub description: String,
    /// RFC 3339, in UTC.
    pub last_refresh: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccessEntry {
    pub principal_arn: String,
    /// `STANDARD`, `EC2_LINUX` and so on.
    pub kind: String,
    pub username: String,
    pub groups: Vec<String>,
    /// The ARNs of the access policies associated with it.
    pub policies: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClusterUpdate {
    pub id: String,
    pub status: String,
    /// `VersionUpdate`, `EndpointAccessUpdate` and so on.
    pub kind: String,
    /// RFC 3339, in UTC.
    pub created: String,
}

/// Every tab read empty: a starting point for fixtures.
impl Default for EksClusterDetail {
    fn default() -> Self {
        Self {
            node_groups: Some(Ok(Vec::new())),
            fargate_profiles: Some(Ok(Vec::new())),
            addons: Some(Ok(Vec::new())),
            access_entries: Some(Ok(Vec::new())),
            pod_identities: Some(Ok(Vec::new())),
            insights: Some(Ok(Vec::new())),
            updates: Some(Ok(Vec::new())),
            ..Self::from_sdk(&Cluster::builder().build())
        }
    }
}

impl EksClusterDetail {
    fn from_sdk(cluster: &Cluster) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        let vpc = cluster.resources_vpc_config();
        let network = cluster.kubernetes_network_config();
        let tags = crate::tags::sorted(cluster.tags().into_iter().flatten());
        Self {
            cluster: EksCluster::from_sdk(cluster),
            role_arn: text(cluster.role_arn()),
            platform_version: text(cluster.platform_version()),
            oidc_issuer: text(
                cluster
                    .identity()
                    .and_then(|i| i.oidc())
                    .and_then(|o| o.issuer()),
            ),
            subnet_ids: vpc.map(|v| v.subnet_ids().to_vec()).unwrap_or_default(),
            security_group_ids: vpc
                .map(|v| v.security_group_ids().to_vec())
                .unwrap_or_default(),
            cluster_security_group_id: text(vpc.and_then(|v| v.cluster_security_group_id())),
            endpoint_public_access: vpc.is_some_and(|v| v.endpoint_public_access()),
            endpoint_private_access: vpc.is_some_and(|v| v.endpoint_private_access()),
            service_ipv4_cidr: text(network.and_then(|n| n.service_ipv4_cidr())),
            service_ipv6_cidr: text(network.and_then(|n| n.service_ipv6_cidr())),
            public_access_cidrs: vpc
                .map(|v| v.public_access_cidrs().to_vec())
                .unwrap_or_default(),
            secrets_key_arns: cluster
                .encryption_config()
                .iter()
                .filter_map(|e| e.provider().and_then(|p| p.key_arn()).map(str::to_string))
                .collect(),
            deletion_protection: cluster.deletion_protection(),
            zonal_shift: cluster.zonal_shift_config().and_then(|z| z.enabled()),
            remote_node_cidrs: cluster
                .remote_network_config()
                .iter()
                .flat_map(|r| r.remote_node_networks())
                .flat_map(|n| n.cidrs().iter().cloned())
                .collect(),
            remote_pod_cidrs: cluster
                .remote_network_config()
                .iter()
                .flat_map(|r| r.remote_pod_networks())
                .flat_map(|n| n.cidrs().iter().cloned())
                .collect(),
            enabled_logs: cluster
                .logging()
                .iter()
                .flat_map(|l| l.cluster_logging())
                .filter(|setup| setup.enabled() == Some(true))
                .flat_map(|setup| setup.types().iter().map(|t| t.as_str().to_string()))
                .collect(),
            health_issues: cluster
                .health()
                .iter()
                .flat_map(|h| h.issues())
                .map(|i| issue(i.code().map(|c| c.as_str()), i.message()))
                .collect(),
            ip_family: network
                .and_then(|n| n.ip_family())
                .map(|f| f.as_str().to_string())
                .unwrap_or_default(),
            tags,
            node_groups: None,
            fargate_profiles: None,
            addons: None,
            access_entries: None,
            pod_identities: None,
            insights: None,
            updates: None,
        }
    }
}

/// `CODE: message` of a health issue.
fn issue(code: Option<&str>, message: Option<&str>) -> String {
    match (code, message) {
        (Some(code), Some(message)) => format!("{code}: {message}"),
        (Some(text), None) | (None, Some(text)) => text.to_string(),
        (None, None) => String::new(),
    }
}

/// A read bounded by [`TIMEOUT`], with the SDK error spelled out.
async fn bounded<T, E>(
    read: impl std::future::Future<Output = std::result::Result<T, E>>,
) -> std::result::Result<T, String>
where
    E: std::error::Error + 'static,
{
    match tokio::time::timeout(TIMEOUT, read).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(aws_sdk_eks::error::DisplayErrorContext(error).to_string()),
        Err(_) => Err(format!("read timed out after {}s", TIMEOUT.as_secs())),
    }
}

/// Describe each of `names`, at most [`CONCURRENCY`] at a time.
async fn each<T, F, Fut>(names: Vec<String>, describe: F) -> std::result::Result<Vec<T>, String>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = std::result::Result<T, String>>,
{
    stream::iter(names)
        .map(describe)
        .buffer_unordered(CONCURRENCY)
        .try_collect()
        .await
}

fn rfc3339(value: Option<&aws_smithy_types::DateTime>) -> String {
    value
        .and_then(|d| d.fmt(aws_smithy_types::date_time::Format::DateTime).ok())
        .unwrap_or_default()
}

async fn version_support(client: &aws_sdk_eks::Client, version: &str) -> Option<VersionSupport> {
    let found = bounded(
        client
            .describe_cluster_versions()
            .cluster_versions(version)
            .send(),
    )
    .await
    .ok()?;
    let v = found
        .cluster_versions()
        .iter()
        .find(|v| v.cluster_version() == Some(version))?;
    Some(VersionSupport {
        status: v
            .version_status()
            .map(|s| s.as_str().to_string())
            .unwrap_or_default(),
        end_of_standard: date(v.end_of_standard_support_date()),
        end_of_extended: date(v.end_of_extended_support_date()),
    })
}

async fn node_groups(
    client: &aws_sdk_eks::Client,
    cluster: &str,
) -> std::result::Result<Vec<NodeGroup>, String> {
    let names = bounded(
        client
            .list_nodegroups()
            .cluster_name(cluster)
            .into_paginator()
            .items()
            .send()
            .try_collect(),
    )
    .await?;
    each(names, |name| async move {
        let read = bounded(
            client
                .describe_nodegroup()
                .cluster_name(cluster)
                .nodegroup_name(&name)
                .send(),
        )
        .await?;
        let group = read.nodegroup();
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Ok(NodeGroup {
            desired_size: group
                .and_then(|g| g.scaling_config())
                .and_then(|s| s.desired_size()),
            release_version: text(group.and_then(|g| g.release_version())),
            launch_template: group
                .and_then(|g| g.launch_template())
                .map(|t| match (t.name(), t.version()) {
                    (Some(name), Some(version)) => format!("{name} ({version})"),
                    (Some(name), None) => name.to_string(),
                    _ => text(t.id()),
                })
                .unwrap_or_default(),
            status: group
                .and_then(|g| g.status())
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            name,
        })
    })
    .await
}

async fn fargate_profiles(
    client: &aws_sdk_eks::Client,
    cluster: &str,
) -> std::result::Result<Vec<FargateProfile>, String> {
    let names = bounded(
        client
            .list_fargate_profiles()
            .cluster_name(cluster)
            .into_paginator()
            .items()
            .send()
            .try_collect(),
    )
    .await?;
    each(names, |name| async move {
        let read = bounded(
            client
                .describe_fargate_profile()
                .cluster_name(cluster)
                .fargate_profile_name(&name)
                .send(),
        )
        .await?;
        let profile = read.fargate_profile();
        Ok(FargateProfile {
            namespaces: profile
                .map(|p| {
                    p.selectors()
                        .iter()
                        .filter_map(|s| s.namespace().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            status: profile
                .and_then(|p| p.status())
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            name,
        })
    })
    .await
}

async fn addons(
    client: &aws_sdk_eks::Client,
    cluster: &str,
) -> std::result::Result<Vec<Addon>, String> {
    let names = bounded(
        client
            .list_addons()
            .cluster_name(cluster)
            .into_paginator()
            .items()
            .send()
            .try_collect(),
    )
    .await?;
    each(names, |name| async move {
        let read = bounded(
            client
                .describe_addon()
                .cluster_name(cluster)
                .addon_name(&name)
                .send(),
        )
        .await?;
        let addon = read.addon();
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Ok(Addon {
            version: text(addon.and_then(|a| a.addon_version())),
            status: addon
                .and_then(|a| a.status())
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            role_arn: text(addon.and_then(|a| a.service_account_role_arn())),
            pod_identities: addon
                .map(|a| {
                    a.pod_identity_associations()
                        .iter()
                        .map(|arn| arn.rsplit('/').next().unwrap_or(arn).to_string())
                        .collect()
                })
                .unwrap_or_default(),
            name,
        })
    })
    .await
}

async fn access_entries(
    client: &aws_sdk_eks::Client,
    cluster: &str,
) -> std::result::Result<Vec<AccessEntry>, String> {
    let principals = bounded(
        client
            .list_access_entries()
            .cluster_name(cluster)
            .into_paginator()
            .items()
            .send()
            .try_collect(),
    )
    .await?;
    each(principals, |principal| async move {
        let (entry, policies) = tokio::join!(
            bounded(
                client
                    .describe_access_entry()
                    .cluster_name(cluster)
                    .principal_arn(&principal)
                    .send(),
            ),
            bounded(
                client
                    .list_associated_access_policies()
                    .cluster_name(cluster)
                    .principal_arn(&principal)
                    .into_paginator()
                    .send()
                    .try_collect(),
            ),
        );
        let entry = entry?;
        let entry = entry.access_entry();
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Ok(AccessEntry {
            kind: text(entry.and_then(|e| e.r#type())),
            username: text(entry.and_then(|e| e.username())),
            groups: entry
                .map(|e| e.kubernetes_groups().to_vec())
                .unwrap_or_default(),
            policies: policies?
                .iter()
                .flat_map(|page| page.associated_access_policies())
                .filter_map(|p| p.policy_arn().map(str::to_string))
                .collect(),
            principal_arn: principal,
        })
    })
    .await
}

async fn pod_identities(
    client: &aws_sdk_eks::Client,
    cluster: &str,
) -> std::result::Result<Vec<PodIdentity>, String> {
    let summaries: Vec<_> = bounded(
        client
            .list_pod_identity_associations()
            .cluster_name(cluster)
            .into_paginator()
            .items()
            .send()
            .try_collect(),
    )
    .await?;
    each(
        summaries
            .iter()
            .map(|s| s.association_id().unwrap_or_default().to_string())
            .collect(),
        |id| async move {
            let read = bounded(
                client
                    .describe_pod_identity_association()
                    .cluster_name(cluster)
                    .association_id(&id)
                    .send(),
            )
            .await?;
            let association = read.association();
            let text = |value: Option<&str>| value.unwrap_or_default().to_string();
            Ok(PodIdentity {
                namespace: text(association.and_then(|a| a.namespace())),
                service_account: text(association.and_then(|a| a.service_account())),
                role_arn: text(association.and_then(|a| a.role_arn())),
                id,
            })
        },
    )
    .await
}

async fn insights(
    client: &aws_sdk_eks::Client,
    cluster: &str,
) -> std::result::Result<Vec<Insight>, String> {
    let found: Vec<_> = bounded(
        client
            .list_insights()
            .cluster_name(cluster)
            .into_paginator()
            .items()
            .send()
            .try_collect(),
    )
    .await?;
    Ok(found
        .iter()
        .map(|i| Insight {
            name: i.name().unwrap_or_default().to_string(),
            status: i
                .insight_status()
                .and_then(|s| s.status())
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            category: i
                .category()
                .map(|c| c.as_str().to_string())
                .unwrap_or_default(),
            kubernetes_version: i.kubernetes_version().unwrap_or_default().to_string(),
            description: i.description().unwrap_or_default().to_string(),
            last_refresh: rfc3339(i.last_refresh_time()),
        })
        .collect())
}

async fn updates(
    client: &aws_sdk_eks::Client,
    cluster: &str,
) -> std::result::Result<Vec<ClusterUpdate>, String> {
    let ids = bounded(
        client
            .list_updates()
            .name(cluster)
            .into_paginator()
            .items()
            .send()
            .try_collect(),
    )
    .await?;
    each(ids, |id| async move {
        let read = bounded(client.describe_update().name(cluster).update_id(&id).send()).await?;
        let update = read.update();
        Ok(ClusterUpdate {
            status: update
                .and_then(|u| u.status())
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            kind: update
                .and_then(|u| u.r#type())
                .map(|t| t.as_str().to_string())
                .unwrap_or_default(),
            created: rfc3339(update.and_then(|u| u.created_at())),
            id,
        })
    })
    .await
}

#[cfg(test)]
mod tests;
