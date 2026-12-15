//! Read-only Amazon Redshift provisioned clusters, as the console Clusters
//! list and cluster page show them: DescribeClusters, every page; then
//! DescribeClusters for one, with its audit logging (DescribeLoggingStatus),
//! snapshots (DescribeClusterSnapshots) and datashares
//! (DescribeDataSharesForProducer), each failing on its own. No password, query or data is ever read, and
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

/// One snapshot of a cluster.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedshiftSnapshot {
    pub id: String,
    /// `available`, `creating`, `failed`, ...
    pub status: String,
    /// `automated` or `manual`.
    pub kind: String,
    pub created: String,
    /// MiB.
    pub size_mb: Option<i64>,
    pub node_type: String,
    pub nodes: Option<i32>,
    pub encrypted: Option<bool>,
    /// Days left of a manual snapshot's retention.
    pub remaining_days: Option<i32>,
}

/// One datashare the cluster produces.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedshiftDatashare {
    /// The last part of its ARN.
    pub name: String,
    pub arn: String,
    pub publicly_accessible: Option<bool>,
    /// `AUTHORIZED`, `PENDING_AUTHORIZATION`, ...: the first consumer's, or
    /// empty without one.
    pub status: String,
    /// The consumers it is shared with, by namespace or account.
    pub consumers: Vec<String>,
    pub created: String,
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
    /// The namespace ID: the last part of its ARN.
    pub namespace: String,
    /// The ARN the datashares of the cluster name as their producer.
    pub namespace_arn: String,
    pub modify_status: String,
    /// `Node type: ra3.xlplus, Nodes: 4`; what a pending change sets.
    pub pending_values: String,
    pub pending_actions: Vec<String>,
    pub revision: String,
    pub allow_version_upgrade: Option<bool>,
    pub maintenance_track: String,
    /// The next maintenance window's start.
    pub next_maintenance: String,
    pub secondary_zone: String,
    /// `52.1.2.3 (active)`.
    pub elastic_ip: String,
    /// `ipv4` or `dualstack`.
    pub ip_address_type: String,
    /// `enabled` or `disabled`.
    pub zone_relocation: String,
    /// `default.redshift-1.0 (in-sync)` per parameter group.
    pub parameter_groups: Vec<String>,
    pub manual_snapshot_retention: Option<i32>,
    pub snapshot_schedule: String,
    pub next_snapshot: String,
    /// The Region snapshots are copied to.
    pub snapshot_copy_region: String,
    pub default_role: String,
    pub lakehouse: String,
    pub catalog_arn: String,
    pub extra_compute: String,
    pub custom_domain: String,
    pub custom_domain_certificate: String,
    pub custom_domain_expiry: String,
    pub password_secret_kms_key: String,
    pub restore_status: String,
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
    /// When the last log reached its destination.
    pub last_delivery: String,
    pub last_failure: String,
    pub last_failure_message: String,
}

/// The page of one cluster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedshiftClusterDetail {
    pub cluster: RedshiftCluster,
    /// The error alone when the read failed.
    pub logging: std::result::Result<AuditLogging, String>,
    /// Newest first; the error alone when the read failed.
    pub snapshots: std::result::Result<Vec<RedshiftSnapshot>, String>,
    pub datashares: std::result::Result<Vec<RedshiftDatashare>, String>,
}

impl RedshiftCluster {
    fn from_sdk(c: &Cluster, arn: String) -> Self {
        let endpoint = c.endpoint();
        let default_role = c.default_iam_role_arn().unwrap_or_default();
        let pending = c.pending_modified_values().map(|p| {
            [
                ("Node type", p.node_type().map(str::to_string)),
                ("Nodes", p.number_of_nodes().map(|n| n.to_string())),
                ("Cluster type", p.cluster_type().map(str::to_string)),
                ("Cluster version", p.cluster_version().map(str::to_string)),
                (
                    "Snapshot retention",
                    p.automated_snapshot_retention_period()
                        .map(|n| format!("{n} days")),
                ),
                (
                    "Publicly accessible",
                    p.publicly_accessible().map(|b| b.to_string()),
                ),
                (
                    "Enhanced VPC routing",
                    p.enhanced_vpc_routing().map(|b| b.to_string()),
                ),
                (
                    "Maintenance track",
                    p.maintenance_track_name().map(str::to_string),
                ),
            ]
            .into_iter()
            .filter_map(|(label, v)| Some(format!("{label}: {}", v?)))
            .collect::<Vec<_>>()
            .join(", ")
        });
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
            namespace_arn: text(c.cluster_namespace_arn()),
            namespace: c
                .cluster_namespace_arn()
                .and_then(|a| a.rsplit(':').next())
                .unwrap_or_default()
                .to_string(),
            modify_status: text(c.modify_status()),
            pending_values: pending.unwrap_or_default(),
            pending_actions: c.pending_actions().to_vec(),
            revision: text(c.cluster_revision_number()),
            allow_version_upgrade: c.allow_version_upgrade(),
            maintenance_track: text(c.maintenance_track_name()),
            next_maintenance: utc(c.next_maintenance_window_start_time()),
            secondary_zone: text(c.multi_az_secondary().and_then(|s| s.availability_zone())),
            elastic_ip: match c.elastic_ip_status() {
                Some(e) => match (e.elastic_ip(), e.status()) {
                    (Some(ip), Some(status)) => format!("{ip} ({status})"),
                    (Some(ip), None) => ip.into(),
                    _ => String::new(),
                },
                None => String::new(),
            },
            ip_address_type: text(c.ip_address_type()),
            zone_relocation: text(c.availability_zone_relocation_status()),
            parameter_groups: c
                .cluster_parameter_groups()
                .iter()
                .filter_map(|g| {
                    let name = g.parameter_group_name()?;
                    Some(match g.parameter_apply_status() {
                        Some(status) => format!("{name} ({status})"),
                        None => name.into(),
                    })
                })
                .collect(),
            manual_snapshot_retention: c.manual_snapshot_retention_period(),
            snapshot_schedule: text(c.snapshot_schedule_identifier()),
            next_snapshot: utc(c.expected_next_snapshot_schedule_time()),
            snapshot_copy_region: text(
                c.cluster_snapshot_copy_status()
                    .and_then(|s| s.destination_region()),
            ),
            default_role: text(c.default_iam_role_arn()),
            lakehouse: text(c.lakehouse_registration_status()),
            catalog_arn: text(c.catalog_arn()),
            extra_compute: text(c.extra_compute_for_automatic_optimization()),
            custom_domain: text(c.custom_domain_name()),
            custom_domain_certificate: text(c.custom_domain_certificate_arn()),
            custom_domain_expiry: utc(c.custom_domain_certificate_expiry_date()),
            password_secret_kms_key: text(c.master_password_secret_kms_key_id()),
            restore_status: text(c.restore_status().and_then(|r| r.status())),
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
            last_delivery: utc(out.last_successful_delivery_time()),
            last_failure: utc(out.last_failure_time()),
            last_failure_message: text(out.last_failure_message()),
        })
    }

    /// The snapshots of the cluster `id`, newest first.
    pub async fn snapshots(&self, id: &str) -> std::result::Result<Vec<RedshiftSnapshot>, String> {
        let client = self.config.redshift_client();
        let what = "Redshift DescribeClusterSnapshots";
        let mut rows: Vec<(Option<i64>, RedshiftSnapshot)> =
            every_page(what, PAGES, String::from, |marker| {
                let call = client
                    .describe_cluster_snapshots()
                    .cluster_identifier(id)
                    .max_records(PAGE_SIZE)
                    .set_marker(marker)
                    .send();
                async move {
                    let page = section(what, call).await?;
                    let rows = page
                        .snapshots()
                        .iter()
                        .map(|s| {
                            (
                                s.snapshot_create_time().map(|t| t.secs()),
                                RedshiftSnapshot {
                                    id: text(s.snapshot_identifier()),
                                    status: text(s.status()),
                                    kind: text(s.snapshot_type()),
                                    created: utc(s.snapshot_create_time()),
                                    size_mb: s
                                        .total_backup_size_in_mega_bytes()
                                        .map(|mb| mb.round() as i64),
                                    node_type: text(s.node_type()),
                                    nodes: s.number_of_nodes(),
                                    encrypted: s.encrypted(),
                                    remaining_days: s.manual_snapshot_remaining_days(),
                                },
                            )
                        })
                        .collect();
                    Ok((rows, page.marker().map(str::to_string)))
                }
            })
            .await?;
        rows.sort_by_key(|a| std::cmp::Reverse(a.0));
        Ok(rows.into_iter().map(|(_, s)| s).collect())
    }

    /// The datashares the namespace `producer` shares out, by name.
    pub async fn datashares(
        &self,
        producer: &str,
    ) -> std::result::Result<Vec<RedshiftDatashare>, String> {
        if producer.is_empty() {
            return Ok(Vec::new());
        }
        let client = self.config.redshift_client();
        let what = "Redshift DescribeDataSharesForProducer";
        let mut rows: Vec<RedshiftDatashare> = every_page(what, PAGES, String::from, |marker| {
            let call = client
                .describe_data_shares_for_producer()
                .producer_arn(producer)
                .max_records(PAGE_SIZE)
                .set_marker(marker)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .data_shares()
                    .iter()
                    .map(|d| {
                        let arn = text(d.data_share_arn());
                        let first = d.data_share_associations().first();
                        RedshiftDatashare {
                            name: arn.rsplit(':').next().unwrap_or_default().to_string(),
                            publicly_accessible: d.allow_publicly_accessible_consumers(),
                            status: text(first.and_then(|a| a.status()).map(|s| s.as_str())),
                            consumers: d
                                .data_share_associations()
                                .iter()
                                .filter_map(|a| a.consumer_identifier().map(str::to_string))
                                .collect(),
                            created: utc(first.and_then(|a| a.created_date())),
                            arn,
                        }
                    })
                    .collect();
                Ok((rows, page.marker().map(str::to_string)))
            }
        })
        .await?;
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(rows)
    }

    /// The page of the cluster `id`: the cluster, read again, with its audit
    /// logging, snapshots and datashares at once.
    pub async fn cluster_details(&self, id: &str) -> Result<RedshiftClusterDetail> {
        let (cluster, logging, snapshots) =
            tokio::join!(self.cluster(id), self.logging(id), self.snapshots(id));
        let cluster = cluster?;
        let datashares = self.datashares(&cluster.namespace_arn).await;
        Ok(RedshiftClusterDetail {
            cluster,
            logging,
            snapshots,
            datashares,
        })
    }
}

#[cfg(test)]
mod tests;
