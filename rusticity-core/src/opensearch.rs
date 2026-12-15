//! Read-only Amazon OpenSearch Service domains, as the console Domains list
//! and domain page show them: ListDomainNames, then DescribeDomains five
//! names at a time; a domain page reads its domain again (DescribeDomain)
//! with its packages (ListPackagesForDomain), VPC endpoints
//! (ListVpcEndpointsForDomain) and tags (ListTags), which fail on their own. No index, document or
//! access policy is ever read.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_opensearch::types::{DomainStatus, LogType};
use futures::stream::{self, StreamExt, TryStreamExt};

/// The pages read before a list stops.
const PAGES: usize = 100;
/// The most domains one DescribeDomains call describes.
const BATCH: usize = 5;
/// The DescribeDomains calls in flight at once.
const CONCURRENCY: usize = 4;

/// One kind of node of a domain.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Nodes {
    /// `Data nodes`, `Dedicated master nodes` or `UltraWarm nodes`.
    pub role: String,
    pub instance_type: String,
    pub count: Option<i32>,
}

/// One log a domain can publish to CloudWatch Logs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DomainLog {
    /// `Search slow logs`, `Index slow logs`, `Error logs` or `Audit logs`.
    pub kind: String,
    pub enabled: Option<bool>,
    pub log_group_arn: String,
}

/// One package associated with a domain.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DomainPackage {
    pub name: String,
    pub id: String,
    /// `TXT-DICTIONARY`, `ZIP-PLUGIN`, `PACKAGE-LICENSE`, ...
    pub kind: String,
    /// `ACTIVE`, `ASSOCIATING`, `DISSOCIATING`, ...
    pub status: String,
    pub version: String,
    /// The path the files are under on the nodes.
    pub reference_path: String,
    pub updated: String,
}

/// One VPC endpoint of a domain.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DomainVpcEndpoint {
    pub id: String,
    pub owner: String,
    /// `CREATING`, `ACTIVE`, `DELETING`, ...
    pub status: String,
}

/// One domain. Empty strings and `None` are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Domain {
    pub name: String,
    /// `123456789012/logs`.
    pub id: String,
    pub arn: String,
    /// `Active`, `Creating`, `Modifying`, `Deleting`, `Isolated`,
    /// `UpdatingServiceSoftware` or `UpgradingEngineVersion`.
    pub status: String,
    /// `OpenSearch_2.11` or `Elasticsearch_7.10`.
    pub version: String,
    /// The data nodes' instance type and count.
    pub instance_type: String,
    pub instance_count: Option<i32>,
    /// `gp3`, `gp2`, `io1` or `standard`; empty without EBS.
    pub volume_type: String,
    /// GiB per data node.
    pub volume_size: Option<i32>,
    pub iops: Option<i32>,
    /// MiB/s.
    pub throughput: Option<i32>,
    /// The public endpoint, else the VPC one; no scheme.
    pub endpoint: String,
    pub custom_endpoint: String,
    /// The ACM certificate of the custom endpoint.
    pub certificate_arn: String,
    pub vpc_id: String,
    pub subnets: Vec<String>,
    pub security_groups: Vec<String>,
    pub zone_awareness: Option<bool>,
    pub standby: Option<bool>,
    pub encryption_at_rest: Option<bool>,
    pub kms_key: String,
    pub node_to_node: Option<bool>,
    pub enforce_https: Option<bool>,
    pub tls_policy: String,
    pub fine_grained: Option<bool>,
    /// The Cognito user pool Dashboards signs in with, when on.
    pub user_pool_id: String,
    /// `ipv4` or `dualstack`.
    pub ip_address_type: String,
    /// Availability Zones of a zone-aware domain.
    pub availability_zones: Option<i32>,
    pub cold_storage: Option<bool>,
    pub internal_user_database: Option<bool>,
    pub saml: Option<bool>,
    pub jwt: Option<bool>,
    pub identity_center: Option<bool>,
    /// The running service software, `R20240101-P1`.
    pub software_version: String,
    pub software_update_available: Option<bool>,
    /// `COMPLETED`, `PENDING_UPDATE`, `IN_PROGRESS`...
    pub software_update_status: String,
    pub auto_software_update: Option<bool>,
    /// `ENABLED`, `DISABLED`, `ENABLE_IN_PROGRESS`...
    pub auto_tune: String,
    /// The start of the off-peak window as `02:00 UTC`;
    /// empty when the window is off.
    pub off_peak_window: String,
    pub nodes: Vec<Nodes>,
    /// In the console's order.
    pub logs: Vec<DomainLog>,
}

/// The page of one domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainDetail {
    pub domain: Domain,
    /// By name; the error alone when the read failed.
    pub packages: std::result::Result<Vec<DomainPackage>, String>,
    /// By ID; the error alone when the read failed.
    pub vpc_endpoints: std::result::Result<Vec<DomainVpcEndpoint>, String>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

/// The status the console shows: the processing status, else what the
/// flags tell.
fn status(d: &DomainStatus) -> String {
    if let Some(s) = d.domain_processing_status() {
        return s.as_str().to_string();
    }
    if d.deleted() == Some(true) {
        "Deleting"
    } else if d.created() == Some(false) {
        "Creating"
    } else if d.processing() == Some(true) {
        "Modifying"
    } else {
        "Active"
    }
    .into()
}

/// The console name of a log type.
fn log_kind(kind: &LogType) -> &'static str {
    match kind {
        LogType::SearchSlowLogs => "Search slow logs",
        LogType::IndexSlowLogs => "Index slow logs",
        LogType::EsApplicationLogs => "Error logs",
        LogType::AuditLogs => "Audit logs",
        _ => "",
    }
}

const LOG_ORDER: [LogType; 4] = [
    LogType::SearchSlowLogs,
    LogType::IndexSlowLogs,
    LogType::EsApplicationLogs,
    LogType::AuditLogs,
];

impl Domain {
    fn from_sdk(d: &DomainStatus) -> Self {
        let cluster = d.cluster_config();
        let ebs = d.ebs_options().filter(|e| e.ebs_enabled() != Some(false));
        let vpc = d.vpc_options();
        let at_rest = d.encryption_at_rest_options();
        let endpoints = d.domain_endpoint_options();
        let mut nodes = vec![Nodes {
            role: "Data nodes".into(),
            instance_type: text(cluster.and_then(|c| c.instance_type()).map(|t| t.as_str())),
            count: cluster.and_then(|c| c.instance_count()),
        }];
        if let Some(c) = cluster.filter(|c| c.dedicated_master_enabled() == Some(true)) {
            nodes.push(Nodes {
                role: "Dedicated master nodes".into(),
                instance_type: text(c.dedicated_master_type().map(|t| t.as_str())),
                count: c.dedicated_master_count(),
            });
        }
        if let Some(c) = cluster.filter(|c| c.warm_enabled() == Some(true)) {
            nodes.push(Nodes {
                role: "UltraWarm nodes".into(),
                instance_type: text(c.warm_type().map(|t| t.as_str())),
                count: c.warm_count(),
            });
        }
        let published = d.log_publishing_options();
        let logs = LOG_ORDER
            .iter()
            .map(|kind| {
                let option = published.and_then(|p| p.get(kind));
                DomainLog {
                    kind: log_kind(kind).into(),
                    enabled: Some(option.and_then(|o| o.enabled()) == Some(true)),
                    log_group_arn: text(option.and_then(|o| o.cloud_watch_logs_log_group_arn())),
                }
            })
            .collect();
        let endpoint = d
            .endpoint()
            .or_else(|| d.endpoints().and_then(|e| e.get("vpc")).map(String::as_str))
            .or(d.endpoint_v2());
        Self {
            name: d.domain_name().to_string(),
            id: d.domain_id().to_string(),
            arn: d.arn().to_string(),
            status: status(d),
            version: text(d.engine_version()),
            instance_type: nodes[0].instance_type.clone(),
            instance_count: nodes[0].count,
            volume_type: text(ebs.and_then(|e| e.volume_type()).map(|t| t.as_str())),
            volume_size: ebs.and_then(|e| e.volume_size()),
            iops: ebs.and_then(|e| e.iops()),
            throughput: ebs.and_then(|e| e.throughput()),
            endpoint: text(endpoint),
            custom_endpoint: text(
                endpoints
                    .filter(|e| e.custom_endpoint_enabled() == Some(true))
                    .and_then(|e| e.custom_endpoint()),
            ),
            certificate_arn: text(
                endpoints
                    .filter(|e| e.custom_endpoint_enabled() == Some(true))
                    .and_then(|e| e.custom_endpoint_certificate_arn()),
            ),
            vpc_id: text(vpc.and_then(|v| v.vpc_id())),
            subnets: vpc.map(|v| v.subnet_ids().to_vec()).unwrap_or_default(),
            security_groups: vpc
                .map(|v| v.security_group_ids().to_vec())
                .unwrap_or_default(),
            zone_awareness: cluster.and_then(|c| c.zone_awareness_enabled()),
            standby: cluster.and_then(|c| c.multi_az_with_standby_enabled()),
            encryption_at_rest: at_rest.and_then(|e| e.enabled()),
            kms_key: text(at_rest.and_then(|e| e.kms_key_id())),
            node_to_node: d
                .node_to_node_encryption_options()
                .and_then(|n| n.enabled()),
            enforce_https: endpoints.and_then(|e| e.enforce_https()),
            tls_policy: text(
                endpoints
                    .and_then(|e| e.tls_security_policy())
                    .map(|p| p.as_str()),
            ),
            fine_grained: d.advanced_security_options().and_then(|a| a.enabled()),
            user_pool_id: text(
                d.cognito_options()
                    .filter(|c| c.enabled() == Some(true))
                    .and_then(|c| c.user_pool_id()),
            ),
            ip_address_type: text(d.ip_address_type().map(|t| t.as_str())),
            availability_zones: cluster
                .and_then(|c| c.zone_awareness_config())
                .and_then(|z| z.availability_zone_count()),
            cold_storage: cluster
                .and_then(|c| c.cold_storage_options())
                .map(|c| c.enabled()),
            internal_user_database: d
                .advanced_security_options()
                .and_then(|a| a.internal_user_database_enabled()),
            saml: d
                .advanced_security_options()
                .and_then(|a| a.saml_options())
                .and_then(|s| s.enabled()),
            jwt: d
                .advanced_security_options()
                .and_then(|a| a.jwt_options())
                .and_then(|j| j.enabled()),
            identity_center: d
                .identity_center_options()
                .and_then(|i| i.enabled_api_access()),
            software_version: text(
                d.service_software_options()
                    .and_then(|s| s.current_version()),
            ),
            software_update_available: d
                .service_software_options()
                .and_then(|s| s.update_available()),
            software_update_status: text(
                d.service_software_options()
                    .and_then(|s| s.update_status())
                    .map(|s| s.as_str()),
            ),
            auto_software_update: d
                .software_update_options()
                .and_then(|s| s.auto_software_update_enabled()),
            auto_tune: text(
                d.auto_tune_options()
                    .and_then(|a| a.state())
                    .map(|s| s.as_str()),
            ),
            off_peak_window: d
                .off_peak_window_options()
                .filter(|o| o.enabled() == Some(true))
                .and_then(|o| o.off_peak_window())
                .and_then(|w| w.window_start_time())
                .map(|t| format!("{:02}:{:02} UTC", t.hours(), t.minutes()))
                .unwrap_or_default(),
            nodes,
            logs,
        }
    }
}

pub struct OpenSearchClient {
    config: AwsConfig,
}

impl OpenSearchClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// The domains `names`, in one DescribeDomains call.
    async fn describe(&self, names: Vec<String>) -> Result<Vec<Domain>> {
        let call = self
            .config
            .opensearch_client()
            .describe_domains()
            .set_domain_names(Some(names))
            .send();
        let out = bounded("OpenSearch DescribeDomains", call).await?;
        Ok(out
            .domain_status_list()
            .iter()
            .map(Domain::from_sdk)
            .collect())
    }

    /// Every domain of the Region, by name.
    pub async fn list_domains(&self) -> Result<Vec<Domain>> {
        let call = self.config.opensearch_client().list_domain_names().send();
        let out = bounded("OpenSearch ListDomainNames", call).await?;
        let names: Vec<String> = out
            .domain_names()
            .iter()
            .filter_map(|d| d.domain_name().map(str::to_string))
            .collect();
        let batches: Vec<Vec<Domain>> = stream::iter(names.chunks(BATCH).map(<[String]>::to_vec))
            .map(|batch| self.describe(batch))
            .buffer_unordered(CONCURRENCY)
            .try_collect()
            .await?;
        let mut domains: Vec<Domain> = batches.into_iter().flatten().collect();
        domains.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(domains)
    }

    /// The domain `name`, read fresh.
    pub async fn domain(&self, name: &str) -> Result<Domain> {
        let call = self
            .config
            .opensearch_client()
            .describe_domain()
            .domain_name(name)
            .send();
        let out = bounded("OpenSearch DescribeDomain", call).await?;
        // The SDK fills in a status the response left out: one without a
        // name is none.
        out.domain_status()
            .filter(|d| !d.domain_name().is_empty())
            .map(Domain::from_sdk)
            .ok_or_else(|| anyhow!("OpenSearch domain not found or not accessible: {name}"))
    }

    async fn tags(&self, arn: &str) -> std::result::Result<Vec<(String, String)>, String> {
        let call = self.config.opensearch_client().list_tags().arn(arn).send();
        let out = section("OpenSearch ListTags", call).await?;
        Ok(crate::tags::sorted(
            out.tag_list().iter().map(|t| (t.key(), t.value())),
        ))
    }

    /// The packages associated with the domain `name`.
    async fn packages(&self, name: &str) -> std::result::Result<Vec<DomainPackage>, String> {
        let client = self.config.opensearch_client();
        let what = "OpenSearch ListPackagesForDomain";
        let mut rows: Vec<DomainPackage> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_packages_for_domain()
                .domain_name(name)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .domain_package_details_list()
                    .iter()
                    .map(|p| DomainPackage {
                        name: text(p.package_name()),
                        id: text(p.package_id()),
                        kind: text(p.package_type().map(|t| t.as_str())),
                        status: text(p.domain_package_status().map(|s| s.as_str())),
                        version: text(p.package_version()),
                        reference_path: text(p.reference_path()),
                        updated: crate::time::utc(p.last_updated()),
                    })
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(rows)
    }

    /// The VPC endpoints of the domain `name`.
    async fn vpc_endpoints(
        &self,
        name: &str,
    ) -> std::result::Result<Vec<DomainVpcEndpoint>, String> {
        let client = self.config.opensearch_client();
        let what = "OpenSearch ListVpcEndpointsForDomain";
        let mut rows: Vec<DomainVpcEndpoint> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_vpc_endpoints_for_domain()
                .domain_name(name)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .vpc_endpoint_summary_list()
                    .iter()
                    .map(|e| DomainVpcEndpoint {
                        id: text(e.vpc_endpoint_id()),
                        owner: text(e.vpc_endpoint_owner()),
                        status: text(e.status().map(|s| s.as_str())),
                    })
                    .collect();
                Ok((
                    rows,
                    Some(page.next_token())
                        .filter(|t| !t.is_empty())
                        .map(str::to_string),
                ))
            }
        })
        .await?;
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(rows)
    }

    /// The page of the domain `name` at `arn`: the domain, read again, with
    /// its packages, VPC endpoints and tags at once.
    pub async fn domain_details(&self, name: &str, arn: &str) -> Result<DomainDetail> {
        let (domain, packages, vpc_endpoints, tags) = tokio::join!(
            self.domain(name),
            self.packages(name),
            self.vpc_endpoints(name),
            self.tags(arn)
        );
        Ok(DomainDetail {
            domain: domain?,
            packages,
            vpc_endpoints,
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
