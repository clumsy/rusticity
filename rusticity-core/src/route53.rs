//! Amazon Route 53 hosted zones as the console Hosted zones list shows them,
//! and the page of one zone. Read-only: ListHostedZones (every page); a zone
//! page reads GetHostedZone, then its records (ListResourceRecordSets, every
//! page) and its tags (ListTagsForResource) at once, each on its own. Route
//! 53 is global: every Region reads the same zones.
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_route53::types::{ResourceRecordSet, TagResourceType};
use std::time::Duration;

/// Bound on each read.
const TIMEOUT: Duration = Duration::from_secs(30);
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
    pub records: Result<Vec<Record>, String>,
    pub tags: Result<Vec<(String, String)>, String>,
}

/// Every tab read empty: a starting point for fixtures.
impl Default for HostedZoneDetail {
    fn default() -> Self {
        Self {
            zone: HostedZone::default(),
            name_servers: Vec::new(),
            records: Ok(Vec::new()),
            tags: Ok(Vec::new()),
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
            aws_sdk_route53::error::DisplayErrorContext(error)
        )),
        Err(_) => Err(anyhow!("{what} timed out after {}s", TIMEOUT.as_secs())),
    }
}

pub struct Route53Client {
    config: AwsConfig,
}

impl Route53Client {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// The partition of the caller role, else of the Region.
    fn partition(&self) -> &str {
        self.config
            .role_arn
            .strip_prefix("arn:")
            .and_then(|arn| arn.split(':').next())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| crate::vpc::partition_for_region(&self.config.region))
    }

    /// Every hosted zone of the account, by name.
    pub async fn list_hosted_zones(&self) -> Result<Vec<HostedZone>> {
        let zones: Vec<aws_sdk_route53::types::HostedZone> = bounded(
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
        let partition = self.partition();
        let mut zones: Vec<HostedZone> = zones
            .iter()
            .map(|zone| HostedZone::from_sdk(zone, partition))
            .collect();
        zones.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(zones)
    }

    /// The page of the zone `id`: GetHostedZone, then its records and its
    /// tags at once, each on its own.
    pub async fn hosted_zone_details(&self, id: &str) -> Result<HostedZoneDetail> {
        let client = self.config.route53_client();
        let got = bounded(
            "Route 53 GetHostedZone",
            client.get_hosted_zone().id(id).send(),
        )
        .await?;
        let Some(zone) = got.hosted_zone() else {
            return Err(anyhow!("Route 53 hosted zone {id}: not returned"));
        };
        let (records, tags) = tokio::join!(records(&client, id), tags(&client, id));
        Ok(HostedZoneDetail {
            zone: HostedZone::from_sdk(zone, self.partition()),
            name_servers: got
                .delegation_set()
                .map(|d| d.name_servers().to_vec())
                .unwrap_or_default(),
            records: records.map_err(failed),
            tags: tags.map_err(failed),
        })
    }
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
        let page = bounded("Route 53 ListResourceRecordSets", call.send()).await?;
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
    let out = bounded(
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
