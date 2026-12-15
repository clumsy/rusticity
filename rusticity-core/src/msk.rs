//! Read-only Amazon MSK clusters, as the console Clusters list and cluster
//! page show them: ListClustersV2, every page, provisioned and serverless;
//! then one cluster with DescribeClusterV2, its brokers (ListNodes, every
//! page), its bootstrap servers (GetBootstrapBrokers) and its operations
//! (ListClusterOperationsV2), each failing on its own. No topic, message or
//! secret value is read, and nothing is ever created, changed or deleted.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};
use aws_sdk_kafka::types::{Cluster as SdkCluster, ClusterType};

/// The pages read before a list stops.
const PAGES: usize = 100;
/// The pages of operations read: the newest come first.
/// shortcut: older operations are left out; upgrade by paging on demand.
const OPERATION_PAGES: usize = 5;

/// One cluster, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cluster {
    pub name: String,
    pub arn: String,
    /// `ACTIVE`, `CREATING`, `UPDATING`, `DELETING`, `FAILED`, `HEALING`,
    /// `MAINTENANCE` or `REBOOTING_BROKER`.
    pub state: String,
    /// `PROVISIONED` or `SERVERLESS`.
    pub cluster_type: String,
    /// `3.6.0`; empty for a serverless cluster.
    pub kafka_version: String,
    /// `kafka.m5.large`; empty for a serverless cluster.
    pub broker_type: String,
    pub brokers: Option<i32>,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
}

/// One broker of a provisioned cluster.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Broker {
    pub id: Option<f64>,
    pub client_subnet: String,
    pub client_ip: String,
    pub instance_type: String,
    pub endpoints: Vec<String>,
    pub eni: String,
}

/// One bootstrap broker string: how clients authenticate, on which network.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BootstrapServers {
    /// `Plaintext`, `TLS`, `SASL/SCRAM` or `IAM`.
    pub authentication: &'static str,
    /// `Private`, `Public` or `Multi-VPC`.
    pub network: &'static str,
    /// `b-1.web.abc.c2.kafka.us-east-2.amazonaws.com:9098,b-2...`.
    pub servers: String,
}

/// One cluster operation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Operation {
    pub arn: String,
    /// `UPDATE_BROKER_COUNT`.
    pub operation_type: String,
    /// `UPDATE_COMPLETE`.
    pub state: String,
    pub start: String,
    pub end: String,
}

/// The page of one cluster.
#[derive(Debug, Clone, PartialEq)]
pub struct ClusterDetail {
    pub cluster: Cluster,
    /// `code: message` of a failed or changing cluster.
    pub state_message: String,
    pub active_operation: String,
    /// GiB of EBS storage per broker.
    pub storage_per_broker: Option<i32>,
    /// `LOCAL` or `TIERED`.
    pub storage_mode: String,
    /// `ZooKeeper` or `KRaft`; empty for a serverless cluster.
    pub metadata_mode: &'static str,
    /// `TLS`, `TLS_PLAINTEXT` or `PLAINTEXT`.
    pub client_broker_encryption: String,
    pub in_cluster_encryption: Option<bool>,
    pub kms_key: String,
    /// The authentication methods turned on: `IAM`, `SASL/SCRAM`, `TLS`,
    /// `Unauthenticated`.
    pub authentication: Vec<&'static str>,
    /// The private CAs of TLS client authentication.
    pub certificate_authorities: Vec<String>,
    /// `DEFAULT`, `PER_BROKER`, `PER_TOPIC_PER_BROKER` or
    /// `PER_TOPIC_PER_PARTITION`.
    pub monitoring: String,
    pub jmx_exporter: Option<bool>,
    pub node_exporter: Option<bool>,
    /// The broker log destinations turned on; empty when off.
    pub log_group: String,
    pub log_bucket: String,
    pub log_prefix: String,
    pub firehose_stream: String,
    pub configuration_arn: String,
    pub configuration_revision: Option<i64>,
    pub subnets: Vec<String>,
    pub security_groups: Vec<String>,
    /// Sorted by key; from DescribeClusterV2 itself.
    pub tags: Vec<(String, String)>,
    /// By broker ID; empty for a serverless cluster, which has none. The
    /// error alone when the read failed.
    pub brokers: std::result::Result<Vec<Broker>, String>,
    pub bootstrap: std::result::Result<Vec<BootstrapServers>, String>,
    /// Newest first.
    pub operations: std::result::Result<Vec<Operation>, String>,
}

fn cluster(c: &SdkCluster) -> Cluster {
    let provisioned = c.provisioned();
    let group = provisioned.and_then(|p| p.broker_node_group_info());
    Cluster {
        name: text(c.cluster_name()),
        arn: text(c.cluster_arn()),
        state: text(c.state().map(|s| s.as_str())),
        cluster_type: text(c.cluster_type().map(|t| t.as_str())),
        kafka_version: text(
            provisioned
                .and_then(|p| p.current_broker_software_info())
                .and_then(|s| s.kafka_version()),
        ),
        broker_type: text(group.and_then(|g| g.instance_type())),
        brokers: provisioned.and_then(|p| p.number_of_broker_nodes()),
        created: utc(c.creation_time()),
    }
}

/// The page fields DescribeClusterV2 returns; the tab reads stay empty.
fn detail(c: &SdkCluster) -> ClusterDetail {
    let state_message = c
        .state_info()
        .map(|s| {
            [s.code(), s.message()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(": ")
        })
        .unwrap_or_default();
    let tags = crate::tags::sorted(c.tags().into_iter().flatten());
    let mut d = ClusterDetail {
        cluster: cluster(c),
        state_message,
        active_operation: text(c.active_operation_arn()),
        tags,
        storage_per_broker: None,
        storage_mode: String::new(),
        metadata_mode: "",
        client_broker_encryption: String::new(),
        in_cluster_encryption: None,
        kms_key: String::new(),
        authentication: Vec::new(),
        certificate_authorities: Vec::new(),
        monitoring: String::new(),
        jmx_exporter: None,
        node_exporter: None,
        log_group: String::new(),
        log_bucket: String::new(),
        log_prefix: String::new(),
        firehose_stream: String::new(),
        configuration_arn: String::new(),
        configuration_revision: None,
        subnets: Vec::new(),
        security_groups: Vec::new(),
        brokers: Ok(Vec::new()),
        bootstrap: Ok(Vec::new()),
        operations: Ok(Vec::new()),
    };
    if let Some(p) = c.provisioned() {
        let group = p.broker_node_group_info();
        d.storage_per_broker = group
            .and_then(|g| g.storage_info())
            .and_then(|s| s.ebs_storage_info())
            .and_then(|e| e.volume_size());
        d.storage_mode = text(p.storage_mode().map(|m| m.as_str()));
        // A ZooKeeper cluster returns its ZooKeeper connection strings; a
        // KRaft one has none.
        let zookeeper = [
            p.zookeeper_connect_string(),
            p.zookeeper_connect_string_tls(),
        ]
        .into_iter()
        .flatten()
        .any(|s| !s.is_empty());
        d.metadata_mode = if zookeeper { "ZooKeeper" } else { "KRaft" };
        let encryption = p.encryption_info();
        let transit = encryption.and_then(|e| e.encryption_in_transit());
        d.client_broker_encryption =
            text(transit.and_then(|t| t.client_broker()).map(|b| b.as_str()));
        d.in_cluster_encryption = transit.and_then(|t| t.in_cluster());
        d.kms_key = text(
            encryption
                .and_then(|e| e.encryption_at_rest())
                .and_then(|r| r.data_volume_kms_key_id()),
        );
        if let Some(auth) = p.client_authentication() {
            let sasl = auth.sasl();
            let on = |flag: Option<bool>| flag == Some(true);
            if on(sasl.and_then(|s| s.iam()).and_then(|i| i.enabled())) {
                d.authentication.push("IAM");
            }
            if on(sasl.and_then(|s| s.scram()).and_then(|s| s.enabled())) {
                d.authentication.push("SASL/SCRAM");
            }
            if on(auth.tls().and_then(|t| t.enabled())) {
                d.authentication.push("TLS");
                d.certificate_authorities = auth
                    .tls()
                    .map(|t| t.certificate_authority_arn_list().to_vec())
                    .unwrap_or_default();
            }
            if on(auth.unauthenticated().and_then(|u| u.enabled())) {
                d.authentication.push("Unauthenticated");
            }
        }
        d.monitoring = text(p.enhanced_monitoring().map(|m| m.as_str()));
        let prometheus = p.open_monitoring().and_then(|o| o.prometheus());
        d.jmx_exporter = prometheus
            .and_then(|p| p.jmx_exporter())
            .and_then(|j| j.enabled_in_broker());
        d.node_exporter = prometheus
            .and_then(|p| p.node_exporter())
            .and_then(|n| n.enabled_in_broker());
        let logs = p.logging_info().and_then(|l| l.broker_logs());
        if let Some(cw) = logs.and_then(|l| l.cloud_watch_logs()) {
            if cw.enabled() == Some(true) {
                d.log_group = text(cw.log_group());
            }
        }
        if let Some(s3) = logs.and_then(|l| l.s3()) {
            if s3.enabled() == Some(true) {
                d.log_bucket = text(s3.bucket());
                d.log_prefix = text(s3.prefix());
            }
        }
        if let Some(firehose) = logs.and_then(|l| l.firehose()) {
            if firehose.enabled() == Some(true) {
                d.firehose_stream = text(firehose.delivery_stream());
            }
        }
        let software = p.current_broker_software_info();
        d.configuration_arn = text(software.and_then(|s| s.configuration_arn()));
        d.configuration_revision = software.and_then(|s| s.configuration_revision());
        d.subnets = group
            .map(|g| g.client_subnets().to_vec())
            .unwrap_or_default();
        d.security_groups = group
            .map(|g| g.security_groups().to_vec())
            .unwrap_or_default();
    }
    if let Some(s) = c.serverless() {
        let iam = s
            .client_authentication()
            .and_then(|a| a.sasl())
            .and_then(|s| s.iam())
            .and_then(|i| i.enabled());
        if iam == Some(true) {
            d.authentication.push("IAM");
        }
        for vpc in s.vpc_configs() {
            d.subnets.extend(vpc.subnet_ids().iter().cloned());
            d.security_groups
                .extend(vpc.security_group_ids().iter().cloned());
        }
    }
    d
}

pub struct MskClient {
    config: AwsConfig,
}

impl MskClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every cluster, provisioned and serverless, by name.
    pub async fn list_clusters(&self) -> Result<Vec<Cluster>> {
        let client = self.config.kafka_client();
        let what = "MSK ListClustersV2";
        let mut clusters: Vec<Cluster> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client.list_clusters_v2().set_next_token(token).send();
            async move {
                let page = bounded(what, call).await?;
                let rows = page.cluster_info_list().iter().map(cluster).collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        clusters.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.arn.cmp(&b.arn)));
        Ok(clusters)
    }

    /// The cluster `arn` alone, with no tab read.
    async fn cluster(&self, arn: &str) -> Result<ClusterDetail> {
        let call = self
            .config
            .kafka_client()
            .describe_cluster_v2()
            .cluster_arn(arn)
            .send();
        let out = bounded("MSK DescribeClusterV2", call).await?;
        out.cluster_info()
            .filter(|c| !c.cluster_arn().unwrap_or_default().is_empty())
            .map(detail)
            .ok_or_else(|| anyhow!("MSK cluster not found or not accessible: {arn}"))
    }

    /// What the cluster `arn` runs in and with: its subnets and security
    /// groups, then the ARNs of its KMS key, broker log group, bucket and
    /// Firehose stream, its configuration and its SASL/SCRAM secrets
    /// (ListScramSecrets: their ARNs only, never a value).
    pub async fn references(&self, arn: &str) -> Result<(ClusterDetail, Vec<String>)> {
        let d = self.cluster(arn).await?;
        let config = &self.config;
        let mut arns = vec![
            d.kms_key.clone(),
            match d.log_group.as_str() {
                "" => String::new(),
                group => crate::arn::regional(config, "logs", &format!("log-group:{group}")),
            },
            crate::arn::bucket(config, &d.log_bucket),
            match d.firehose_stream.as_str() {
                "" => String::new(),
                stream => {
                    crate::arn::regional(config, "firehose", &format!("deliverystream/{stream}"))
                }
            },
            d.configuration_arn.clone(),
        ];
        if d.authentication.contains(&"SASL/SCRAM") {
            let client = config.kafka_client();
            let what = "MSK ListScramSecrets";
            let secrets: Vec<String> = every_page(what, PAGES, anyhow::Error::msg, |token| {
                let call = client
                    .list_scram_secrets()
                    .cluster_arn(arn)
                    .set_next_token(token)
                    .send();
                async move {
                    let page = bounded(what, call).await?;
                    Ok((
                        page.secret_arn_list().to_vec(),
                        page.next_token().map(str::to_string),
                    ))
                }
            })
            .await?;
            arns.extend(secrets);
        }
        arns.retain(|a| !a.is_empty());
        Ok((d, arns))
    }

    /// The page of the cluster `arn`: the cluster, then its brokers,
    /// bootstrap servers and operations at once.
    pub async fn cluster_details(&self, arn: &str) -> Result<ClusterDetail> {
        let mut d = self.cluster(arn).await?;
        let provisioned = d.cluster.cluster_type != ClusterType::Serverless.as_str();
        let (brokers, bootstrap, operations) = tokio::join!(
            self.brokers(arn, provisioned),
            self.bootstrap(arn),
            self.operations(arn)
        );
        d.brokers = brokers;
        d.bootstrap = bootstrap;
        d.operations = operations;
        Ok(d)
    }

    /// The brokers of a provisioned cluster; a serverless one has none and
    /// is not asked.
    async fn brokers(
        &self,
        arn: &str,
        provisioned: bool,
    ) -> std::result::Result<Vec<Broker>, String> {
        if !provisioned {
            return Ok(Vec::new());
        }
        let client = self.config.kafka_client();
        let what = "MSK ListNodes";
        let mut brokers: Vec<Broker> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_nodes()
                .cluster_arn(arn)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .node_info_list()
                    .iter()
                    .filter_map(|n| {
                        let b = n.broker_node_info()?;
                        Some(Broker {
                            id: b.broker_id(),
                            client_subnet: text(b.client_subnet()),
                            client_ip: text(b.client_vpc_ip_address()),
                            instance_type: text(n.instance_type()),
                            endpoints: b.endpoints().to_vec(),
                            eni: text(b.attached_eni_id()),
                        })
                    })
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        brokers.sort_by(|a, b| {
            a.id.unwrap_or(f64::MAX)
                .total_cmp(&b.id.unwrap_or(f64::MAX))
        });
        Ok(brokers)
    }

    /// One row for each bootstrap string the cluster returns.
    async fn bootstrap(&self, arn: &str) -> std::result::Result<Vec<BootstrapServers>, String> {
        let call = self
            .config
            .kafka_client()
            .get_bootstrap_brokers()
            .cluster_arn(arn)
            .send();
        let o = section("MSK GetBootstrapBrokers", call).await?;
        let strings = [
            ("Plaintext", "Private", o.bootstrap_broker_string()),
            ("TLS", "Private", o.bootstrap_broker_string_tls()),
            (
                "SASL/SCRAM",
                "Private",
                o.bootstrap_broker_string_sasl_scram(),
            ),
            ("IAM", "Private", o.bootstrap_broker_string_sasl_iam()),
            ("TLS", "Public", o.bootstrap_broker_string_public_tls()),
            (
                "SASL/SCRAM",
                "Public",
                o.bootstrap_broker_string_public_sasl_scram(),
            ),
            ("IAM", "Public", o.bootstrap_broker_string_public_sasl_iam()),
            (
                "TLS",
                "Multi-VPC",
                o.bootstrap_broker_string_vpc_connectivity_tls(),
            ),
            (
                "SASL/SCRAM",
                "Multi-VPC",
                o.bootstrap_broker_string_vpc_connectivity_sasl_scram(),
            ),
            (
                "IAM",
                "Multi-VPC",
                o.bootstrap_broker_string_vpc_connectivity_sasl_iam(),
            ),
        ];
        Ok(strings
            .into_iter()
            .filter_map(|(authentication, network, servers)| {
                let servers = servers.filter(|s| !s.is_empty())?;
                Some(BootstrapServers {
                    authentication,
                    network,
                    servers: servers.to_string(),
                })
            })
            .collect())
    }

    /// The cluster's operations, newest first: the first
    /// [`OPERATION_PAGES`] pages.
    async fn operations(&self, arn: &str) -> std::result::Result<Vec<Operation>, String> {
        let client = self.config.kafka_client();
        let mut rows = Vec::new();
        let mut token = None;
        for _ in 0..OPERATION_PAGES {
            let call = client
                .list_cluster_operations_v2()
                .cluster_arn(arn)
                .set_next_token(token.take())
                .send();
            let page = section("MSK ListClusterOperationsV2", call).await?;
            rows.extend(page.cluster_operation_info_list().iter().map(|o| {
                let row = Operation {
                    arn: text(o.operation_arn()),
                    operation_type: text(o.operation_type()),
                    state: text(o.operation_state()),
                    start: utc(o.start_time()),
                    end: utc(o.end_time()),
                };
                (o.start_time().map(|t| t.as_nanos()), row)
            }));
            token = page
                .next_token()
                .filter(|t| !t.is_empty())
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        rows.sort_by_key(|a| std::cmp::Reverse(a.0));
        Ok(rows.into_iter().map(|(_, o)| o).collect())
    }
}

#[cfg(test)]
mod tests;
