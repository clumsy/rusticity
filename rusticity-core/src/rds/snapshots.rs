//! Read-only RDS snapshots the account owns in the Region, as the console
//! Snapshots list shows them: DescribeDBSnapshots and
//! DescribeDBClusterSnapshots, every page, as one row type. The page of one
//! snapshot reads that snapshot again by identifier; its tags come with it.
//! Nothing is restored, copied, shared or deleted.
use crate::call::bounded;
use crate::config::AwsConfig;
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_rds::types::{DbClusterSnapshot, DbSnapshot};

/// The most snapshots one call returns.
const PAGE_SIZE: i32 = 100;

/// One DB snapshot or DB cluster snapshot. Values keep the API words
/// (`available`, `manual`); empty strings and `None` are fields the API did
/// not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RdsSnapshot {
    /// The snapshot identifier.
    pub id: String,
    pub arn: String,
    /// A DB cluster snapshot, not a DB instance snapshot.
    pub cluster: bool,
    /// The DB instance or DB cluster it was taken from.
    pub source: String,
    pub created: String,
    pub engine: String,
    pub engine_version: String,
    pub status: String,
    /// Percent.
    pub progress: Option<i32>,
    /// `manual`, `automated`, `shared`, `public`, `awsbackup`.
    pub kind: String,
    /// GiB.
    pub storage_gib: Option<i32>,
    pub encrypted: Option<bool>,
    pub zone: String,
    pub kms_key: String,
    pub vpc: String,
    pub port: Option<i32>,
    pub license: String,
    pub iam_auth: Option<bool>,
    pub option_group: String,
    /// When the source DB instance or cluster was first snapshotted.
    pub original_created: String,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

fn tags(list: &[aws_sdk_rds::types::Tag]) -> Vec<(String, String)> {
    crate::tags::sorted(list.iter().map(|t| (t.key(), t.value())))
}

impl RdsSnapshot {
    pub(crate) fn from_instance(s: &DbSnapshot) -> Self {
        Self {
            id: text(s.db_snapshot_identifier()),
            arn: text(s.db_snapshot_arn()),
            cluster: false,
            source: text(s.db_instance_identifier()),
            created: crate::time::utc(s.snapshot_create_time()),
            engine: text(s.engine()),
            engine_version: text(s.engine_version()),
            status: text(s.status()),
            progress: s.percent_progress(),
            kind: text(s.snapshot_type()),
            storage_gib: s.allocated_storage(),
            encrypted: s.encrypted(),
            zone: text(s.availability_zone()),
            kms_key: text(s.kms_key_id()),
            vpc: text(s.vpc_id()),
            port: s.port(),
            license: text(s.license_model()),
            iam_auth: s.iam_database_authentication_enabled(),
            option_group: text(s.option_group_name()),
            original_created: crate::time::utc(s.original_snapshot_create_time()),
            tags: tags(s.tag_list()),
        }
    }

    pub(crate) fn from_cluster(s: &DbClusterSnapshot) -> Self {
        Self {
            id: text(s.db_cluster_snapshot_identifier()),
            arn: text(s.db_cluster_snapshot_arn()),
            cluster: true,
            source: text(s.db_cluster_identifier()),
            created: crate::time::utc(s.snapshot_create_time()),
            engine: text(s.engine()),
            engine_version: text(s.engine_version()),
            status: text(s.status()),
            progress: s.percent_progress(),
            kind: text(s.snapshot_type()),
            storage_gib: s.allocated_storage(),
            encrypted: s.storage_encrypted(),
            zone: s.availability_zones().join(", "),
            kms_key: text(s.kms_key_id()),
            vpc: text(s.vpc_id()),
            port: s.port(),
            license: text(s.license_model()),
            iam_auth: s.iam_database_authentication_enabled(),
            option_group: String::new(),
            original_created: String::new(),
            tags: tags(s.tag_list()),
        }
    }
}

pub struct RdsSnapshotClient {
    config: AwsConfig,
}

impl RdsSnapshotClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    async fn instance_snapshots(&self) -> Result<Vec<RdsSnapshot>> {
        let pages = self
            .config
            .rds_client()
            .describe_db_snapshots()
            .max_records(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        Ok(bounded("RDS DescribeDBSnapshots", pages)
            .await?
            .iter()
            .flat_map(|page| page.db_snapshots())
            .map(RdsSnapshot::from_instance)
            .collect())
    }

    async fn cluster_snapshots(&self) -> Result<Vec<RdsSnapshot>> {
        let pages = self
            .config
            .rds_client()
            .describe_db_cluster_snapshots()
            .max_records(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        Ok(bounded("RDS DescribeDBClusterSnapshots", pages)
            .await?
            .iter()
            .flat_map(|page| page.db_cluster_snapshots())
            .map(RdsSnapshot::from_cluster)
            .collect())
    }

    /// Every DB snapshot and DB cluster snapshot the account owns in the
    /// Region, by identifier. Either read failing fails the list.
    pub async fn list_snapshots(&self) -> Result<Vec<RdsSnapshot>> {
        let (instances, clusters) =
            tokio::join!(self.instance_snapshots(), self.cluster_snapshots());
        let mut rows = instances?;
        rows.extend(clusters?);
        rows.sort_by(|a, b| a.id.cmp(&b.id).then(a.cluster.cmp(&b.cluster)));
        Ok(rows)
    }

    /// The snapshot `id` of the given kind, read fresh.
    pub async fn snapshot(&self, id: &str, cluster: bool) -> Result<RdsSnapshot> {
        let found = if cluster {
            let call = self
                .config
                .rds_client()
                .describe_db_cluster_snapshots()
                .db_cluster_snapshot_identifier(id)
                .send();
            bounded("RDS DescribeDBClusterSnapshots", call)
                .await?
                .db_cluster_snapshots()
                .iter()
                .find(|s| s.db_cluster_snapshot_identifier() == Some(id))
                .map(RdsSnapshot::from_cluster)
        } else {
            let call = self
                .config
                .rds_client()
                .describe_db_snapshots()
                .db_snapshot_identifier(id)
                .send();
            bounded("RDS DescribeDBSnapshots", call)
                .await?
                .db_snapshots()
                .iter()
                .find(|s| s.db_snapshot_identifier() == Some(id))
                .map(RdsSnapshot::from_instance)
        };
        found.ok_or_else(|| anyhow!("RDS snapshot not found or not accessible: {id}"))
    }
}

#[cfg(test)]
mod tests;
