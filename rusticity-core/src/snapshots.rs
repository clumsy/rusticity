//! Read-only EBS snapshots owned by the account, as the console Snapshots
//! list and snapshot page show them: DescribeSnapshots with
//! `OwnerIds=self`, every page, for the list; then the one snapshot by ID
//! for its page, with who may create a volume from it
//! (DescribeSnapshotAttribute `createVolumePermission`), which fails on its
//! own. Nothing is copied, shared or deleted.
use crate::ami::{accountless, Permission};
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_ec2::types::{Snapshot as SdkSnapshot, SnapshotAttributeName};

/// The most snapshots one DescribeSnapshots call returns.
const PAGE_SIZE: i32 = 1000;

/// One snapshot. Enum values keep the API names (`completed`, `standard`);
/// empty strings and `None` are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub id: String,
    /// Its `Name` tag.
    pub name: String,
    /// `arn:aws:ec2:us-east-2::snapshot/snap-0abc`, no account in it.
    pub arn: String,
    /// Bytes.
    pub full_size: Option<i64>,
    /// GiB.
    pub volume_size: Option<i32>,
    pub description: String,
    /// `standard` or `archive`.
    pub tier: String,
    /// `pending`, `completed`, `error`, `recoverable`, `recovering`.
    pub state: String,
    pub state_message: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub started: String,
    /// `100%`.
    pub progress: String,
    pub encrypted: Option<bool>,
    pub kms_key: String,
    pub owner: String,
    pub owner_alias: String,
    pub volume: String,
    pub outpost_arn: String,
    pub restore_expiry: String,
    pub completed: String,
    pub transfer_type: String,
    pub sse_type: String,
    pub data_encryption_key: String,
    pub zone: String,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

/// The page of one snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotDetail {
    pub snapshot: Snapshot,
    /// The error alone when the permissions read failed.
    pub permissions: std::result::Result<Vec<Permission>, String>,
}

impl Snapshot {
    fn from_sdk(s: &SdkSnapshot, config: &AwsConfig) -> Self {
        let id = text(s.snapshot_id());
        let tags = crate::tags::sorted(s.tags().iter().map(|t| (t.key(), t.value())));
        let name = tags
            .iter()
            .find(|(key, _)| key == "Name")
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        let arn = if id.is_empty() {
            String::new()
        } else {
            accountless(config, &format!("snapshot/{id}"))
        };
        Self {
            name,
            arn,
            full_size: s.full_snapshot_size_in_bytes(),
            volume_size: s.volume_size(),
            description: text(s.description()),
            tier: text(s.storage_tier().map(|t| t.as_str())),
            state: text(s.state().map(|t| t.as_str())),
            state_message: text(s.state_message()),
            started: crate::time::utc(s.start_time()),
            progress: text(s.progress()),
            encrypted: s.encrypted(),
            kms_key: text(s.kms_key_id()),
            owner: text(s.owner_id()),
            owner_alias: text(s.owner_alias()),
            volume: text(s.volume_id()),
            outpost_arn: text(s.outpost_arn()),
            restore_expiry: crate::time::utc(s.restore_expiry_time()),
            completed: crate::time::utc(s.completion_time()),
            transfer_type: text(s.transfer_type().map(|t| t.as_str())),
            sse_type: text(s.sse_type().map(|t| t.as_str())),
            data_encryption_key: text(s.data_encryption_key_id()),
            zone: text(s.availability_zone()),
            tags,
            id,
        }
    }
}

pub struct SnapshotClient {
    config: AwsConfig,
}

impl SnapshotClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every snapshot the account owns in the Region, by name, then ID.
    pub async fn list_snapshots(&self) -> Result<Vec<Snapshot>> {
        let pages = self
            .config
            .ec2_client()
            .describe_snapshots()
            .owner_ids("self")
            .max_results(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let mut snapshots: Vec<Snapshot> = bounded("EC2 DescribeSnapshots", pages)
            .await?
            .iter()
            .flat_map(|page| page.snapshots())
            .map(|s| Snapshot::from_sdk(s, &self.config))
            .collect();
        snapshots.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(snapshots)
    }

    /// The snapshot `id`, read fresh.
    pub async fn snapshot(&self, id: &str) -> Result<Snapshot> {
        let call = self
            .config
            .ec2_client()
            .describe_snapshots()
            .snapshot_ids(id)
            .send();
        bounded("EC2 DescribeSnapshots", call)
            .await?
            .snapshots()
            .iter()
            .find(|s| s.snapshot_id() == Some(id))
            .map(|s| Snapshot::from_sdk(s, &self.config))
            .ok_or_else(|| anyhow!("EBS snapshot not found or not accessible: {id}"))
    }

    /// Who may create a volume from the snapshot `id`: one read, failing on
    /// its own.
    async fn permissions(&self, id: &str) -> std::result::Result<Vec<Permission>, String> {
        let call = self
            .config
            .ec2_client()
            .describe_snapshot_attribute()
            .snapshot_id(id)
            .attribute(SnapshotAttributeName::CreateVolumePermission)
            .send();
        let out = section("EC2 DescribeSnapshotAttribute", call).await?;
        let mut rows = Vec::new();
        for p in out.create_volume_permissions() {
            if let Some(user) = p.user_id() {
                rows.push(Permission {
                    kind: "Account ID".into(),
                    value: user.into(),
                });
            }
            if let Some(group) = p.group() {
                rows.push(Permission {
                    kind: "Group".into(),
                    value: group.as_str().into(),
                });
            }
        }
        Ok(rows)
    }

    /// The page of the snapshot `id`: the snapshot, read again, and its
    /// permissions at once.
    pub async fn snapshot_details(&self, id: &str) -> Result<SnapshotDetail> {
        let (snapshot, permissions) = tokio::join!(self.snapshot(id), self.permissions(id));
        Ok(SnapshotDetail {
            snapshot: snapshot?,
            permissions,
        })
    }
}

#[cfg(test)]
mod tests;
