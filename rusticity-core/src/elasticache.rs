//! Read-only ElastiCache caches, as the console lists node-based caches:
//! every replication group (a Valkey or Redis OSS cache) and every cluster
//! outside one (a Memcached cache), from DescribeReplicationGroups and
//! DescribeCacheClusters, every page. A cache page reads its cache again
//! and its tags with ListTagsForResource, which fails on its own. No data
//! is ever read from a cache.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_elasticache::types::{CacheCluster, Endpoint, ReplicationGroup};
use std::collections::HashMap;

/// The most items one Describe call returns.
const PAGE_SIZE: i32 = 100;

/// One node of a cache.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CacheNode {
    /// The member cluster of a replication group, else the node ID.
    pub name: String,
    /// The shard (node group) of a replication group node.
    pub shard: String,
    /// `primary` or `replica`; empty for a Memcached node.
    pub role: String,
    pub zone: String,
    /// `available`, `creating`, ...
    pub status: String,
    /// `host:port`.
    pub endpoint: String,
    pub node_type: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
}

/// One shard (node group) of a replication group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shard {
    pub name: String,
    pub status: String,
    /// The key slots, such as `0-5461`; empty without cluster mode.
    pub slots: String,
    pub nodes: usize,
}

/// The subnet group of a cache.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubnetGroup {
    pub vpc_id: String,
    pub subnet_ids: Vec<String>,
}

/// One log delivery of a cache.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogDelivery {
    /// `slow-log` or `engine-log`.
    pub log_type: String,
    /// `text` or `json`.
    pub format: String,
    /// `cloudwatch-logs` or `kinesis-firehose`.
    pub destination_type: String,
    /// The log group or the delivery stream.
    pub destination: String,
    /// `active`, `enabling`, `modifying`, `disabling` or `error`.
    pub status: String,
}

/// A backup (snapshot) of a cache.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Backup {
    pub name: String,
    /// `available`, `creating`, ...
    pub status: String,
    /// `automated` or `manual`.
    pub source: String,
    /// The earliest node snapshot: `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub shards: Option<i32>,
}

/// A service update that applies to a cache.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceUpdate {
    pub name: String,
    /// The status of the update action on this cache, such as `not-applied`.
    pub status: String,
    /// `security-update`.
    pub kind: String,
    pub severity: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub released: String,
    pub apply_by: String,
    /// `2/5`, as the API words it.
    pub nodes_updated: String,
}

/// One cache. Enum values keep the API names (`valkey`, `enabled`); empty
/// strings and `None` are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cache {
    pub name: String,
    pub arn: String,
    /// A replication group, else a cluster on its own.
    pub group: bool,
    /// `valkey`, `redis` or `memcached`.
    pub engine: String,
    pub engine_version: String,
    pub node_type: String,
    pub status: String,
    /// Shards of a replication group.
    pub shards: Option<usize>,
    pub nodes: Vec<CacheNode>,
    pub shard_list: Vec<Shard>,
    /// `enabled`, `disabled` or `compatible`; empty for Memcached.
    pub cluster_mode: String,
    pub multi_az: String,
    pub automatic_failover: String,
    pub transit_encryption: Option<bool>,
    pub at_rest_encryption: Option<bool>,
    pub description: String,
    /// The configuration endpoint, else the primary one: `host:port`.
    pub endpoint: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub kms_key: String,
    /// `enabled` or `disabled`; empty when the API did not say.
    pub data_tiering: String,
    pub global_datastore: String,
    /// `primary` or `secondary`.
    pub global_datastore_role: String,
    pub reader_endpoint: String,
    pub outpost_arns: Vec<String>,
    /// `ipv4`, `ipv6` or `dual_stack`.
    pub network_type: String,
    pub ip_discovery: String,
    /// `preferred` or `required`.
    pub transit_encryption_mode: String,
    pub user_groups: Vec<String>,
    pub subnet_group: String,
    pub security_groups: Vec<String>,
    pub maintenance_window: String,
    pub auto_minor_version_upgrade: Option<bool>,
    pub sns_topic: String,
    /// Days; 0 means automatic backups are off.
    pub backup_retention: Option<i32>,
    pub backup_window: String,
    pub logs: Vec<LogDelivery>,
}

/// The page of one cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheDetail {
    pub cache: Cache,
    /// Sorted by key; the error alone when the tags read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
    pub backups: std::result::Result<Vec<Backup>, String>,
    pub service_updates: std::result::Result<Vec<ServiceUpdate>, String>,
    pub subnet_group: std::result::Result<SubnetGroup, String>,
}

fn log_deliveries(
    configs: &[aws_sdk_elasticache::types::LogDeliveryConfiguration],
) -> Vec<LogDelivery> {
    configs
        .iter()
        .map(|l| {
            let details = l.destination_details();
            LogDelivery {
                log_type: text(l.log_type().map(|t| t.as_str())),
                format: text(l.log_format().map(|f| f.as_str())),
                destination_type: text(l.destination_type().map(|t| t.as_str())),
                destination: text(
                    details
                        .and_then(|d| d.cloud_watch_logs_details())
                        .and_then(|c| c.log_group())
                        .or(details
                            .and_then(|d| d.kinesis_firehose_details())
                            .and_then(|k| k.delivery_stream())),
                ),
                status: text(l.status().map(|s| s.as_str())),
            }
        })
        .collect()
}

fn security_group_ids(c: Option<&&CacheCluster>) -> Vec<String> {
    c.map(|c| {
        c.security_groups()
            .iter()
            .filter_map(|g| g.security_group_id().map(str::to_string))
            .collect()
    })
    .unwrap_or_default()
}

fn endpoint(e: Option<&Endpoint>) -> String {
    match e.and_then(|e| e.address()) {
        Some(host) => match e.and_then(|e| e.port()) {
            Some(port) => format!("{host}:{port}"),
            None => host.to_string(),
        },
        None => String::new(),
    }
}

/// A replication group, its member clusters giving the engine version and
/// each node's status.
fn group(g: &ReplicationGroup, clusters: &HashMap<String, &CacheCluster>) -> Cache {
    let member = g
        .member_clusters()
        .first()
        .and_then(|id| clusters.get(id.as_str()));
    let nodes: Vec<CacheNode> = g
        .node_groups()
        .iter()
        .flat_map(|shard| {
            shard.node_group_members().iter().map(|m| {
                let name = text(m.cache_cluster_id());
                let member = clusters.get(name.as_str());
                CacheNode {
                    node_type: text(member.and_then(|c| c.cache_node_type())),
                    created: crate::time::utc(member.and_then(|c| c.cache_cluster_create_time())),
                    status: clusters
                        .get(name.as_str())
                        .map(|c| text(c.cache_cluster_status()))
                        .unwrap_or_default(),
                    shard: text(shard.node_group_id()),
                    role: text(m.current_role()),
                    zone: text(m.preferred_availability_zone()),
                    endpoint: endpoint(m.read_endpoint()),
                    name,
                }
            })
        })
        .collect();
    let primary = g.node_groups().first().and_then(|s| s.primary_endpoint());
    Cache {
        name: text(g.replication_group_id()),
        arn: text(g.arn()),
        group: true,
        engine: text(g.engine().or(member.and_then(|c| c.engine()))),
        engine_version: text(member.and_then(|c| c.engine_version())),
        node_type: text(g.cache_node_type()),
        status: text(g.status()),
        shards: Some(g.node_groups().len()),
        shard_list: g
            .node_groups()
            .iter()
            .map(|s| Shard {
                name: text(s.node_group_id()),
                status: text(s.status()),
                slots: text(s.slots()),
                nodes: s.node_group_members().len(),
            })
            .collect(),
        nodes,
        cluster_mode: text(g.cluster_mode().map(|m| m.as_str())),
        multi_az: text(g.multi_az().map(|m| m.as_str())),
        automatic_failover: text(g.automatic_failover().map(|a| a.as_str())),
        transit_encryption: g.transit_encryption_enabled(),
        at_rest_encryption: g.at_rest_encryption_enabled(),
        description: text(g.description()),
        endpoint: endpoint(g.configuration_endpoint().or(primary)),
        created: crate::time::utc(g.replication_group_create_time()),
        kms_key: text(g.kms_key_id()),
        data_tiering: text(g.data_tiering().map(|d| d.as_str())),
        global_datastore: text(
            g.global_replication_group_info()
                .and_then(|i| i.global_replication_group_id()),
        ),
        global_datastore_role: text(
            g.global_replication_group_info()
                .and_then(|i| i.global_replication_group_member_role()),
        ),
        reader_endpoint: endpoint(g.node_groups().first().and_then(|s| s.reader_endpoint())),
        outpost_arns: g.member_clusters_outpost_arns().to_vec(),
        network_type: text(g.network_type().map(|n| n.as_str())),
        ip_discovery: text(g.ip_discovery().map(|n| n.as_str())),
        transit_encryption_mode: text(g.transit_encryption_mode().map(|n| n.as_str())),
        user_groups: g.user_group_ids().to_vec(),
        subnet_group: text(member.and_then(|c| c.cache_subnet_group_name())),
        security_groups: security_group_ids(member),
        maintenance_window: text(member.and_then(|c| c.preferred_maintenance_window())),
        auto_minor_version_upgrade: g.auto_minor_version_upgrade(),
        sns_topic: text(
            member
                .and_then(|c| c.notification_configuration())
                .and_then(|n| n.topic_arn()),
        ),
        backup_retention: g.snapshot_retention_limit(),
        backup_window: text(g.snapshot_window()),
        logs: log_deliveries(g.log_delivery_configurations()),
    }
}

/// A cluster outside a replication group, with its nodes.
fn cluster(c: &CacheCluster) -> Cache {
    Cache {
        name: text(c.cache_cluster_id()),
        arn: text(c.arn()),
        group: false,
        engine: text(c.engine()),
        engine_version: text(c.engine_version()),
        node_type: text(c.cache_node_type()),
        status: text(c.cache_cluster_status()),
        shards: None,
        nodes: c
            .cache_nodes()
            .iter()
            .map(|n| CacheNode {
                name: text(n.cache_node_id()),
                zone: text(n.customer_availability_zone()),
                status: text(n.cache_node_status()),
                endpoint: endpoint(n.endpoint()),
                node_type: text(c.cache_node_type()),
                created: crate::time::utc(n.cache_node_create_time()),
                ..Default::default()
            })
            .collect(),
        transit_encryption: c.transit_encryption_enabled(),
        at_rest_encryption: c.at_rest_encryption_enabled(),
        endpoint: endpoint(c.configuration_endpoint()),
        created: crate::time::utc(c.cache_cluster_create_time()),
        outpost_arns: c
            .preferred_outpost_arn()
            .map(str::to_string)
            .into_iter()
            .collect(),
        network_type: text(c.network_type().map(|n| n.as_str())),
        ip_discovery: text(c.ip_discovery().map(|n| n.as_str())),
        transit_encryption_mode: text(c.transit_encryption_mode().map(|n| n.as_str())),
        subnet_group: text(c.cache_subnet_group_name()),
        security_groups: security_group_ids(Some(&c)),
        maintenance_window: text(c.preferred_maintenance_window()),
        auto_minor_version_upgrade: c.auto_minor_version_upgrade(),
        sns_topic: text(c.notification_configuration().and_then(|n| n.topic_arn())),
        backup_retention: c.snapshot_retention_limit(),
        backup_window: text(c.snapshot_window()),
        logs: log_deliveries(c.log_delivery_configurations()),
        ..Default::default()
    }
}

pub struct ElastiCacheClient {
    config: AwsConfig,
}

impl ElastiCacheClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every cluster of the Region, with its nodes.
    async fn clusters(&self, id: Option<&str>) -> Result<Vec<CacheCluster>> {
        let pages = self
            .config
            .elasticache_client()
            .describe_cache_clusters()
            .set_cache_cluster_id(id.map(str::to_string))
            .show_cache_node_info(true)
            .max_records(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = bounded("ElastiCache DescribeCacheClusters", pages).await?;
        Ok(pages
            .iter()
            .flat_map(|p| p.cache_clusters().to_vec())
            .collect())
    }

    async fn groups(&self, id: Option<&str>) -> Result<Vec<ReplicationGroup>> {
        let pages = self
            .config
            .elasticache_client()
            .describe_replication_groups()
            .set_replication_group_id(id.map(str::to_string))
            .max_records(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = bounded("ElastiCache DescribeReplicationGroups", pages).await?;
        Ok(pages
            .iter()
            .flat_map(|p| p.replication_groups().to_vec())
            .collect())
    }

    /// Every cache of the Region, by name: the replication groups and the
    /// clusters outside one.
    pub async fn list_caches(&self) -> Result<Vec<Cache>> {
        let (groups, clusters) = tokio::join!(self.groups(None), self.clusters(None));
        let (groups, clusters) = (groups?, clusters?);
        let by_id: HashMap<String, &CacheCluster> = clusters
            .iter()
            .map(|c| (text(c.cache_cluster_id()), c))
            .collect();
        let mut caches: Vec<Cache> = groups.iter().map(|g| group(g, &by_id)).collect();
        caches.extend(
            clusters
                .iter()
                .filter(|c| c.replication_group_id().is_none())
                .map(cluster),
        );
        caches.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(caches)
    }

    /// The backups of the cache, every page.
    async fn backups(&self, cache: &Cache) -> std::result::Result<Vec<Backup>, String> {
        let request = self
            .config
            .elasticache_client()
            .describe_snapshots()
            .max_records(PAGE_SIZE);
        let request = if cache.group {
            request.replication_group_id(&cache.name)
        } else {
            request.cache_cluster_id(&cache.name)
        };
        let pages = section(
            "ElastiCache DescribeSnapshots",
            request
                .into_paginator()
                .send()
                .collect::<std::result::Result<Vec<_>, _>>(),
        )
        .await?;
        Ok(pages
            .iter()
            .flat_map(|p| p.snapshots())
            .map(|s| Backup {
                name: text(s.snapshot_name()),
                status: text(s.snapshot_status()),
                source: text(s.snapshot_source()),
                created: crate::time::utc(
                    s.node_snapshots()
                        .iter()
                        .filter_map(|n| n.snapshot_create_time())
                        .min_by_key(|t| t.secs()),
                ),
                shards: s.num_node_groups(),
            })
            .collect())
    }

    /// The VPC and subnets of the subnet group `name`; empty without one.
    async fn subnet_group(&self, name: &str) -> std::result::Result<SubnetGroup, String> {
        if name.is_empty() {
            return Ok(SubnetGroup::default());
        }
        let out = section(
            "ElastiCache DescribeCacheSubnetGroups",
            self.config
                .elasticache_client()
                .describe_cache_subnet_groups()
                .cache_subnet_group_name(name)
                .send(),
        )
        .await?;
        Ok(out
            .cache_subnet_groups()
            .first()
            .map(|g| SubnetGroup {
                vpc_id: text(g.vpc_id()),
                subnet_ids: g
                    .subnets()
                    .iter()
                    .filter_map(|s| s.subnet_identifier().map(str::to_string))
                    .collect(),
            })
            .unwrap_or_default())
    }

    /// The service updates that apply to the cache, every page.
    async fn service_updates(
        &self,
        cache: &Cache,
    ) -> std::result::Result<Vec<ServiceUpdate>, String> {
        let request = self
            .config
            .elasticache_client()
            .describe_update_actions()
            .max_records(PAGE_SIZE);
        let request = if cache.group {
            request.replication_group_ids(&cache.name)
        } else {
            request.cache_cluster_ids(&cache.name)
        };
        let pages = section(
            "ElastiCache DescribeUpdateActions",
            request
                .into_paginator()
                .send()
                .collect::<std::result::Result<Vec<_>, _>>(),
        )
        .await?;
        Ok(pages
            .iter()
            .flat_map(|p| p.update_actions())
            .map(|u| ServiceUpdate {
                name: text(u.service_update_name()),
                status: text(u.update_action_status().map(|s| s.as_str())),
                kind: text(u.service_update_type().map(|t| t.as_str())),
                severity: text(u.service_update_severity().map(|s| s.as_str())),
                released: crate::time::utc(u.service_update_release_date()),
                apply_by: crate::time::utc(u.service_update_recommended_apply_by_date()),
                nodes_updated: text(u.nodes_updated()),
            })
            .collect())
    }

    /// The page of the cache `name`: the cache, read again, and its tags at
    /// once.
    pub async fn cache_details(&self, name: &str, group: bool) -> Result<CacheDetail> {
        let cache = if group {
            let (groups, clusters) = tokio::join!(self.groups(Some(name)), self.clusters(None));
            let clusters = clusters?;
            let by_id: HashMap<String, &CacheCluster> = clusters
                .iter()
                .map(|c| (text(c.cache_cluster_id()), c))
                .collect();
            groups?
                .iter()
                .find(|g| g.replication_group_id() == Some(name))
                .map(|g| self::group(g, &by_id))
        } else {
            self.clusters(Some(name))
                .await?
                .iter()
                .find(|c| c.cache_cluster_id() == Some(name))
                .map(cluster)
        };
        let cache = cache
            .ok_or_else(|| anyhow!("ElastiCache cache not found or not accessible: {name}"))?;
        let call = self
            .config
            .elasticache_client()
            .list_tags_for_resource()
            .resource_name(&cache.arn)
            .send();
        let tags = section("ElastiCache ListTagsForResource", call);
        let tags = tags
            .await
            .map(|out| crate::tags::sorted(out.tag_list().iter().map(|t| (t.key(), t.value()))));
        let (backups, service_updates, subnet_group) = tokio::join!(
            self.backups(&cache),
            self.service_updates(&cache),
            self.subnet_group(&cache.subnet_group)
        );
        Ok(CacheDetail {
            cache,
            tags,
            backups,
            service_updates,
            subnet_group,
        })
    }
}

#[cfg(test)]
mod tests;
