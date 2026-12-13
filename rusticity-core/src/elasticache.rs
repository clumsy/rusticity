//! Read-only ElastiCache caches, as the console lists node-based caches:
//! every replication group (a Valkey or Redis OSS cache) and every cluster
//! outside one (a Memcached cache), from DescribeReplicationGroups and
//! DescribeCacheClusters, every page. A cache page reads its cache again
//! and its tags with ListTagsForResource, which fails on its own. No data
//! is ever read from a cache.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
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
}

/// The page of one cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheDetail {
    pub cache: Cache,
    /// Sorted by key; the error alone when the tags read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

fn text(value: Option<&str>) -> String {
    value.unwrap_or_default().to_string()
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
                CacheNode {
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
        nodes,
        cluster_mode: text(g.cluster_mode().map(|m| m.as_str())),
        multi_az: text(g.multi_az().map(|m| m.as_str())),
        automatic_failover: text(g.automatic_failover().map(|a| a.as_str())),
        transit_encryption: g.transit_encryption_enabled(),
        at_rest_encryption: g.at_rest_encryption_enabled(),
        description: text(g.description()),
        endpoint: endpoint(g.configuration_endpoint().or(primary)),
        created: crate::ec2::utc(g.replication_group_create_time()),
        kms_key: text(g.kms_key_id()),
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
                ..Default::default()
            })
            .collect(),
        transit_encryption: c.transit_encryption_enabled(),
        at_rest_encryption: c.at_rest_encryption_enabled(),
        endpoint: endpoint(c.configuration_endpoint()),
        created: crate::ec2::utc(c.cache_cluster_create_time()),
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
        let tags = section("ElastiCache ListTagsForResource", call)
            .await
            .map(|out| {
                let mut tags: Vec<(String, String)> = out
                    .tag_list()
                    .iter()
                    .map(|t| (text(t.key()), text(t.value())))
                    .collect();
                tags.sort();
                tags
            });
        Ok(CacheDetail { cache, tags })
    }
}

#[cfg(test)]
mod tests;
