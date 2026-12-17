//! Amazon Route 53 hosted zones as the console Hosted zones list shows them,
//! and the page of one zone. Read-only: ListHostedZones (every page); a zone
//! page reads GetHostedZone, then its records (ListResourceRecordSets, every
//! page), its tags (ListTagsForResource), and for a public zone its DNSSEC
//! status (GetDNSSEC) and query logging (ListQueryLoggingConfigs) at once,
//! each on its own. Route
//! 53 is global: every Region reads the same zones.
use crate::call::Lazy;
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_route53::types::{ResourceRecordSet, TagResourceType};

/// Bound on each read.
/// The most records one ListResourceRecordSets call returns.
const RECORDS_PER_CALL: i32 = 300;

/// One hosted zone. Enum values keep the API names (`STANDARD`, `ENABLED`);
/// empty strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostedZone {
    /// The bare ID, such as `Z0123456789ABCDEFGHIJ`.
    pub id: String,
    /// `arn:<partition>:route53:::hostedzone/<id>`.
    pub arn: String,
    /// As the API returns it: with its trailing dot, and characters other
    /// than `a-z`, `0-9`, `-` and `_` as `\ddd` octal escapes.
    pub name: String,
    pub private: bool,
    /// Its description; empty when it has none.
    pub comment: String,
    /// Its records, the NS and SOA records included; None when not returned.
    pub record_count: Option<i64>,
    /// `STANDARD` or `ADVANCED`.
    pub tier: String,
    /// The principal of the service that created it, such as
    /// `servicediscovery.amazonaws.com`; empty for a zone created in Route 53.
    pub linked_service: String,
    /// Whether Change History records its changes: `ENABLED` or `DISABLED`.
    pub change_history: String,
    /// Public DNS fallback of a private zone: `ENABLED`, `DISABLED`,
    /// `ENABLING` or `DISABLING`.
    pub public_dns_fallback: String,
    pub caller_reference: String,
}

impl HostedZone {
    fn from_sdk(zone: &aws_sdk_route53::types::HostedZone, partition: &str) -> Self {
        let id = bare_id(zone.id()).to_string();
        let config = zone.config();
        let features = zone.features();
        Self {
            arn: format!("arn:{partition}:route53:::hostedzone/{id}"),
            name: zone.name().to_string(),
            private: config.is_some_and(|c| c.private_zone()),
            comment: config
                .and_then(|c| c.comment())
                .unwrap_or_default()
                .to_string(),
            record_count: zone.resource_record_set_count(),
            tier: config
                .and_then(|c| c.hosted_zone_tier())
                .map(|t| t.as_str().to_string())
                .unwrap_or_default(),
            linked_service: zone
                .linked_service()
                .and_then(|l| l.service_principal())
                .unwrap_or_default()
                .to_string(),
            change_history: features
                .and_then(|f| f.change_history())
                .and_then(|c| c.status())
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            public_dns_fallback: features
                .and_then(|f| f.public_dns_fallback_status())
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            caller_reference: zone.caller_reference().to_string(),
            id,
        }
    }
}

/// How Route 53 answers queries for a record, with what tells it apart from
/// the other records of its name and type.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Routing {
    #[default]
    Simple,
    Weighted(i64),
    /// The Region of the resource.
    Latency(String),
    /// `PRIMARY` or `SECONDARY`.
    Failover(String),
    /// The location codes the API returned; country `*` is the default
    /// location.
    Geolocation {
        continent: String,
        country: String,
        subdivision: String,
    },
    /// The Region, the Local Zone group, or `latitude, longitude`.
    Geoproximity(String),
    MultivalueAnswer,
    /// The location in its CIDR collection.
    IpBased(String),
}

impl Routing {
    fn from_sdk(record: &ResourceRecordSet) -> Self {
        if let Some(weight) = record.weight() {
            return Self::Weighted(weight);
        }
        if let Some(region) = record.region() {
            return Self::Latency(region.as_str().to_string());
        }
        if let Some(failover) = record.failover() {
            return Self::Failover(failover.as_str().to_string());
        }
        if let Some(location) = record.geo_location() {
            let text = |value: Option<&str>| value.unwrap_or_default().to_string();
            return Self::Geolocation {
                continent: text(location.continent_code()),
                country: text(location.country_code()),
                subdivision: text(location.subdivision_code()),
            };
        }
        if let Some(location) = record.geo_proximity_location() {
            let place = location
                .aws_region()
                .or(location.local_zone_group())
                .map(str::to_string)
                .or_else(|| {
                    location
                        .coordinates()
                        .map(|c| format!("{}, {}", c.latitude(), c.longitude()))
                })
                .unwrap_or_default();
            return Self::Geoproximity(place);
        }
        if record.multi_value_answer().is_some() {
            return Self::MultivalueAnswer;
        }
        if let Some(cidr) = record.cidr_routing_config() {
            return Self::IpBased(cidr.location_name().to_string());
        }
        Self::Simple
    }
}

/// The target of an alias record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Alias {
    /// As the API returns it, with its trailing dot.
    pub dns_name: String,
    pub evaluate_target_health: bool,
}

/// One record of a zone, in the order the API lists them: by name with its
/// labels reversed, then by type.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Record {
    /// As the API returns it (see [`HostedZone::name`]).
    pub name: String,
    /// `A`, `AAAA`, `CNAME`, `NS`, `SOA` and so on.
    pub kind: String,
    pub routing: Routing,
    /// The values of a record that is not an alias, in API order.
    pub values: Vec<String>,
    pub alias: Option<Alias>,
    /// None for an alias record, which answers with the TTL of its target.
    pub ttl: Option<i64>,
    /// The ID of its health check; empty without one.
    pub health_check: String,
    /// The set identifier of a record with a routing policy other than
    /// simple; empty for a simple record.
    pub id: String,
}

impl Record {
    fn from_sdk(record: &ResourceRecordSet) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            name: record.name().to_string(),
            kind: record.r#type().as_str().to_string(),
            routing: Routing::from_sdk(record),
            values: record
                .resource_records()
                .iter()
                .map(|r| r.value().to_string())
                .collect(),
            alias: record.alias_target().map(|a| Alias {
                dns_name: a.dns_name().to_string(),
                evaluate_target_health: a.evaluate_target_health(),
            }),
            ttl: record.ttl(),
            health_check: text(record.health_check_id()),
            id: text(record.set_identifier()),
        }
    }
}

/// What the page of a zone reads: the zone again, then each tab on its own,
/// so one failed tab never empties the other.
#[derive(Debug, Clone)]
pub struct HostedZoneDetail {
    /// The fresh GetHostedZone.
    pub zone: HostedZone,
    /// The name servers Route 53 assigned; none for a private zone.
    pub name_servers: Vec<String>,
    /// The reusable delegation set the zone uses, when it has one.
    pub delegation_set_id: String,
    /// `vpc-123 (us-east-2)` per VPC a private zone is associated with.
    pub vpcs: Vec<String>,
    /// `SIGNING`, `NOT_SIGNING`, ...; read for a public zone only.
    pub dnssec: Result<String, String>,
    /// The CloudWatch Logs log group of each query logging configuration;
    /// read for a public zone only.
    pub query_logs: Result<Vec<String>, String>,
    /// The tabs, each read on its own the first time it is shown.
    pub records: Lazy<Vec<Record>>,
    pub tags: Lazy<Vec<(String, String)>>,
}

/// Every tab read empty: a starting point for fixtures.
impl Default for HostedZoneDetail {
    fn default() -> Self {
        Self {
            zone: HostedZone::default(),
            name_servers: Vec::new(),
            delegation_set_id: String::new(),
            vpcs: Vec::new(),
            dnssec: Ok(String::new()),
            query_logs: Ok(Vec::new()),
            records: Some(Ok(Vec::new())),
            tags: Some(Ok(Vec::new())),
        }
    }
}

/// `/hostedzone/Z123` -> `Z123`.
fn bare_id(id: &str) -> &str {
    id.rsplit('/').next().unwrap_or(id)
}

/// A failed tab read, with the call that failed.
fn failed(error: anyhow::Error) -> String {
    format!("{error:#}")
}

pub struct Route53Client {
    config: AwsConfig,
}

impl Route53Client {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every hosted zone of the account, by name.
    pub async fn list_hosted_zones(&self) -> Result<Vec<HostedZone>> {
        let zones: Vec<aws_sdk_route53::types::HostedZone> = crate::call::bounded(
            "Route 53 ListHostedZones",
            self.config
                .route53_client()
                .list_hosted_zones()
                .into_paginator()
                .items()
                .send()
                .try_collect(),
        )
        .await?;
        let partition = crate::arn::partition(&self.config);
        let mut zones: Vec<HostedZone> = zones
            .iter()
            .map(|zone| HostedZone::from_sdk(zone, partition))
            .collect();
        zones.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(zones)
    }

    /// The page of the zone `id`: GetHostedZone, then its DNSSEC status and
    /// query logging at once, each on its own. Its records and tags are each
    /// read when their tab is first shown.
    pub async fn hosted_zone_details(&self, id: &str) -> Result<HostedZoneDetail> {
        let client = self.config.route53_client();
        let got = crate::call::bounded(
            "Route 53 GetHostedZone",
            client.get_hosted_zone().id(id).send(),
        )
        .await?;
        let Some(zone) = got.hosted_zone() else {
            return Err(anyhow!("Route 53 hosted zone {id}: not returned"));
        };
        let private = zone.config().is_some_and(|c| c.private_zone());
        let (dnssec, query_logs) = tokio::join!(
            dnssec(&client, id, private),
            query_logs(&client, id, private)
        );
        Ok(HostedZoneDetail {
            zone: HostedZone::from_sdk(zone, crate::arn::partition(&self.config)),
            delegation_set_id: got
                .delegation_set()
                .and_then(|d| d.id())
                .map(|i| bare_id(i).to_string())
                .unwrap_or_default(),
            vpcs: got
                .vpcs()
                .iter()
                .filter_map(|v| {
                    let id = v.vpc_id()?;
                    Some(match v.vpc_region() {
                        Some(region) => format!("{id} ({})", region.as_str()),
                        None => id.to_string(),
                    })
                })
                .collect(),
            dnssec,
            query_logs,
            name_servers: got
                .delegation_set()
                .map(|d| d.name_servers().to_vec())
                .unwrap_or_default(),
            records: None,
            tags: None,
        })
    }

    /// The records of the zone `id`, for their tab.
    pub async fn records(&self, id: &str) -> std::result::Result<Vec<Record>, String> {
        records(&self.config.route53_client(), id)
            .await
            .map_err(failed)
    }

    /// The tags of the zone `id`, for their tab.
    pub async fn tags(&self, id: &str) -> std::result::Result<Vec<(String, String)>, String> {
        tags(&self.config.route53_client(), id)
            .await
            .map_err(failed)
    }
}

/// The DNSSEC signing status of a public zone, from GetDNSSEC.
async fn dnssec(
    client: &aws_sdk_route53::Client,
    zone: &str,
    private: bool,
) -> Result<String, String> {
    if private {
        return Ok(String::new());
    }
    let call = client.get_dnssec().hosted_zone_id(zone).send();
    let out = crate::call::section("Route 53 GetDNSSEC", call).await?;
    Ok(out
        .status()
        .and_then(|s| s.serve_signature())
        .unwrap_or_default()
        .to_string())
}

/// The log groups the queries of a public zone are logged to.
async fn query_logs(
    client: &aws_sdk_route53::Client,
    zone: &str,
    private: bool,
) -> Result<Vec<String>, String> {
    if private {
        return Ok(Vec::new());
    }
    let call = client
        .list_query_logging_configs()
        .hosted_zone_id(zone)
        .send();
    let out = crate::call::section("Route 53 ListQueryLoggingConfigs", call).await?;
    Ok(out
        .query_logging_configs()
        .iter()
        .map(|c| c.cloud_watch_logs_log_group_arn().to_string())
        .collect())
}

/// The Records tab: every record, page after page from where the last one
/// stopped.
async fn records(client: &aws_sdk_route53::Client, zone: &str) -> Result<Vec<Record>> {
    type Start = Option<(String, aws_sdk_route53::types::RrType, Option<String>)>;
    let mut records = Vec::new();
    let mut next: Start = None;
    // Where the page read last started, so a page that points back at it
    // ends the read instead of repeating it.
    let mut previous: Start = None;
    loop {
        let mut call = client
            .list_resource_record_sets()
            .hosted_zone_id(zone)
            .max_items(RECORDS_PER_CALL);
        if let Some((name, kind, identifier)) = next.take() {
            call = call
                .start_record_name(name)
                .start_record_type(kind)
                .set_start_record_identifier(identifier);
        }
        let page = crate::call::bounded("Route 53 ListResourceRecordSets", call.send()).await?;
        records.extend(page.resource_record_sets().iter().map(Record::from_sdk));
        if !page.is_truncated() {
            return Ok(records);
        }
        let (Some(name), Some(kind)) = (page.next_record_name(), page.next_record_type()) else {
            return Err(anyhow!(
                "Route 53 ListResourceRecordSets: a truncated page named no next record"
            ));
        };
        let start = Some((
            name.to_string(),
            kind.clone(),
            page.next_record_identifier().map(str::to_string),
        ));
        if start == previous {
            return Err(anyhow!(
                "Route 53 ListResourceRecordSets: the next page starts where this one did"
            ));
        }
        previous = start.clone();
        next = start;
    }
}

/// The Hosted zone tags tab.
async fn tags(client: &aws_sdk_route53::Client, zone: &str) -> Result<Vec<(String, String)>> {
    let out = crate::call::bounded(
        "Route 53 ListTagsForResource",
        client
            .list_tags_for_resource()
            .resource_type(TagResourceType::Hostedzone)
            .resource_id(zone)
            .send(),
    )
    .await?;
    Ok(out
        .resource_tag_set()
        .map(|set| {
            set.tags()
                .iter()
                .map(|t| {
                    (
                        t.key().unwrap_or_default().to_string(),
                        t.value().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default())
}

#[cfg(test)]
mod tests;
