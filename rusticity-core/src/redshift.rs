//! Read-only Amazon Redshift provisioned clusters, as the console Clusters
//! list and cluster page show them: DescribeClusters, every page; then
//! DescribeClusters for one, with its audit logging (DescribeLoggingStatus),
//! which fails on its own. No password, query or data is ever read, and
//! nothing is paused, resized or changed.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};
use aws_sdk_redshift::types::Cluster;

/// The most clusters one DescribeClusters call returns.
const PAGE_SIZE: i32 = 100;
/// The pages read before a list stops.
const PAGES: usize = 100;
/// The logs a cluster can write, by the names the API uses.
pub const LOG_TYPES: [&str; 3] = ["connectionlog", "userlog", "useractivitylog"];

/// One node of a cluster.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedshiftNode {
    /// `LEADER`, `SHARED`, `COMPUTE-0`, ...
    pub role: String,
    pub private_ip: String,
    pub public_ip: String,
}

/// One IAM role a cluster can assume.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedshiftRole {
    pub arn: String,
    /// `in-sync`, `adding` or `removing`.
    pub status: String,
    pub default: bool,
}

/// One cluster. Empty strings and `None` are fields the API did not return;
/// never its admin user or password.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedshiftCluster {
    pub id: String,
    /// Built from the Region, account and identifier: the API names none.
    pub arn: String,
    /// `available`, `creating`, `paused`, `modifying`, `resizing`, ...
    pub status: String,
    /// `Available`, `Unavailable`, `Maintenance`, `Modifying` or `Failed`.
    pub availability: String,
    /// `ra3.xlplus`, `dc2.large`, ...
    pub node_type: String,
    pub nodes: Option<i32>,
    pub version: String,
    pub database: String,
    /// `web.abc.us-east-2.redshift.amazonaws.com:5439`.
    pub endpoint: String,
    pub vpc_id: String,
    pub subnet_group: String,
    pub zone: String,
    pub security_groups: Vec<String>,
    pub public: Option<bool>,
    pub encrypted: Option<bool>,
    pub kms_key: String,
    pub enhanced_vpc_routing: Option<bool>,
    /// `Enabled` or `Disabled`.
    pub multi_az: String,
    /// MiB.
    pub storage_mb: Option<i64>,
    pub snapshot_retention: Option<i32>,
    pub maintenance_window: String,
    /// The Secrets Manager secret that holds the admin password, by ARN.
    pub password_secret: String,
    pub created: String,
    pub roles: Vec<RedshiftRole>,
    pub cluster_nodes: Vec<RedshiftNode>,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

/// Where a cluster writes its audit logs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditLogging {
    pub enabled: bool,
    /// `s3` or `cloudwatch`.
    pub destination: String,
    pub bucket: String,
    pub prefix: String,
    /// The [`LOG_TYPES`] it exports to CloudWatch Logs.
    pub exports: Vec<String>,
}

/// The page of one cluster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedshiftClusterDetail {
    pub cluster: RedshiftCluster,
    /// The error alone when the read failed.
    pub logging: std::result::Result<AuditLogging, String>,
}

impl RedshiftCluster {
    fn from_sdk(c: &Cluster, arn: String) -> Self {
        let endpoint = c.endpoint();
        let default_role = c.default_iam_role_arn().unwrap_or_default();
        Self {
            id: text(c.cluster_identifier()),
            arn,
            status: text(c.cluster_status()),
            availability: text(c.cluster_availability_status()),
            node_type: text(c.node_type()),
            nodes: c.number_of_nodes(),
            version: text(c.cluster_version()),
            database: text(c.db_name()),
            endpoint: match (
                endpoint.and_then(|e| e.address()),
                endpoint.and_then(|e| e.port()),
            ) {
                (Some(address), Some(port)) => format!("{address}:{port}"),
                (Some(address), None) => address.to_string(),
                _ => String::new(),
            },
            vpc_id: text(c.vpc_id()),
            subnet_group: text(c.cluster_subnet_group_name()),
            zone: text(c.availability_zone()),
            security_groups: c
                .vpc_security_groups()
                .iter()
                .filter_map(|g| g.vpc_security_group_id().map(str::to_string))
                .collect(),
            public: c.publicly_accessible(),
            encrypted: c.encrypted(),
            kms_key: text(c.kms_key_id()),
            enhanced_vpc_routing: c.enhanced_vpc_routing(),
            multi_az: text(c.multi_az()),
            storage_mb: c.total_storage_capacity_in_mega_bytes(),
            snapshot_retention: c.automated_snapshot_retention_period(),
            maintenance_window: text(c.preferred_maintenance_window()),
            password_secret: text(c.master_password_secret_arn()),
            created: utc(c.cluster_create_time()),
            roles: c
                .iam_roles()
                .iter()
                .map(|r| {
                    let arn = text(r.iam_role_arn());
                    RedshiftRole {
                        default: !arn.is_empty() && arn == default_role,
                        status: text(r.apply_status()),
                        arn,
                    }
                })
                .collect(),
            cluster_nodes: c
                .cluster_nodes()
                .iter()
                .map(|n| RedshiftNode {
                    role: text(n.node_role()),
                    private_ip: text(n.private_ip_address()),
                    public_ip: text(n.public_ip_address()),
                })
                .collect(),
            tags: crate::tags::sorted(c.tags().iter().map(|t| (t.key(), t.value()))),
        }
    }
}

pub struct RedshiftClient {
    config: AwsConfig,
}

impl RedshiftClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    fn arn(&self, id: &str) -> String {
        crate::arn::regional(&self.config, "redshift", &format!("cluster:{id}"))
    }

    /// Every provisioned cluster of the Region, by identifier.
    pub async fn list_clusters(&self) -> Result<Vec<RedshiftCluster>> {
        let client = self.config.redshift_client();
        let what = "Redshift DescribeClusters";
        let mut clusters: Vec<RedshiftCluster> =
            every_page(what, PAGES, anyhow::Error::msg, |marker| {
                let call = client
                    .describe_clusters()
                    .max_records(PAGE_SIZE)
                    .set_marker(marker)
                    .send();
                async move {
                    let page = bounded(what, call).await?;
                    let rows = page
                        .clusters()
                        .iter()
                        .map(|c| {
                            let arn = self.arn(c.cluster_identifier().unwrap_or_default());
                            RedshiftCluster::from_sdk(c, arn)
                        })
                        .collect();
                    Ok((rows, page.marker().map(str::to_string)))
                }
            })
            .await?;
        clusters.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(clusters)
    }

    /// The cluster `id`, read fresh.
    pub async fn cluster(&self, id: &str) -> Result<RedshiftCluster> {
        let call = self
            .config
            .redshift_client()
            .describe_clusters()
            .cluster_identifier(id)
            .send();
        let out = bounded("Redshift DescribeClusters", call).await?;
        out.clusters()
            .iter()
            .find(|c| c.cluster_identifier() == Some(id))
            .map(|c| RedshiftCluster::from_sdk(c, self.arn(id)))
            .ok_or_else(|| anyhow!("Redshift cluster not found or not accessible: {id}"))
    }

    /// Where the cluster `id` writes its audit logs.
    pub async fn logging(&self, id: &str) -> std::result::Result<AuditLogging, String> {
        let call = self
            .config
            .redshift_client()
            .describe_logging_status()
            .cluster_identifier(id)
            .send();
        let out = section("Redshift DescribeLoggingStatus", call).await?;
        Ok(AuditLogging {
            enabled: out.logging_enabled() == Some(true),
            destination: text(out.log_destination_type().map(|d| d.as_str())),
            bucket: text(out.bucket_name()),
            prefix: text(out.s3_key_prefix()),
            exports: out.log_exports().to_vec(),
        })
    }

    /// The page of the cluster `id`: the cluster, read again, and its audit
    /// logging at once.
    pub async fn cluster_details(&self, id: &str) -> Result<RedshiftClusterDetail> {
        let (cluster, logging) = tokio::join!(self.cluster(id), self.logging(id));
        Ok(RedshiftClusterDetail {
            cluster: cluster?,
            logging,
        })
    }
}

#[cfg(test)]
mod tests;
