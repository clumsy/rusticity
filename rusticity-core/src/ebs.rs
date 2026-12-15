//! Read-only EBS volumes, as the console Volumes list and volume page show
//! them: DescribeVolumes, every page, for the list, with the status of
//! every volume (DescribeVolumeStatus) and the aliases of their keys (KMS
//! ListAliases), each of which only leaves its columns empty when it
//! fails; then the one volume by ID for its page, with its health from
//! DescribeVolumeStatus, which fails on its own. No snapshot is taken and
//! no data is read.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_ec2::types::Volume as SdkVolume;

/// The most volumes one DescribeVolumes call returns.
const PAGE_SIZE: i32 = 500;
/// The most statuses one DescribeVolumeStatus call returns.
const STATUS_PAGE_SIZE: i32 = 1000;

/// Where a volume is attached.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VolumeAttachment {
    pub instance: String,
    /// `/dev/xvda`.
    pub device: String,
    /// `attached`, `attaching`, `detaching`, ...
    pub state: String,
    pub attached: String,
    pub delete_on_termination: Option<bool>,
}

/// One volume. Enum values keep the API names (`gp3`, `in-use`); empty
/// strings and `None` are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Volume {
    pub id: String,
    /// Its `Name` tag.
    pub name: String,
    pub arn: String,
    /// `gp3`, `io2`, `st1`, ...
    pub volume_type: String,
    /// GiB.
    pub size: Option<i32>,
    pub iops: Option<i32>,
    /// MiB/s.
    pub throughput: Option<i32>,
    /// `creating`, `available`, `in-use`, `deleting`, `error`, ...
    pub state: String,
    pub zone: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub encrypted: Option<bool>,
    pub kms_key: String,
    pub snapshot: String,
    pub multi_attach: Option<bool>,
    pub attachments: Vec<VolumeAttachment>,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
    pub outpost_arn: String,
    pub owner: String,
    /// The volume it was copied from.
    pub source_volume: String,
    /// `multi-az-1`, or empty for a volume in one Availability Zone.
    pub configuration: String,
    /// Where a Multi-AZ volume keeps its standby replica.
    pub standby_zones: Vec<String>,
    /// `enabled` or `disabled`.
    pub trim_on_attach: String,
    pub fast_restored: Option<bool>,
    /// Whether a service manages it, and which one.
    pub managed: Option<bool>,
    pub operator: String,
    /// The list only, from DescribeVolumeStatus: `ok`, `impaired`,
    /// `warning` or `insufficient-data`.
    pub status: String,
    /// The list only: how far it is initialized, 0 to 100.
    pub initialized: Option<i64>,
    /// The list only: `in-sync`, `catching-up`, `out-of-sync`, ...
    pub replication: String,
    /// The list only: `ready`, `not-ready` or `insufficient-data`.
    pub failover: String,
    /// The list only: the alias of its KMS key, without `alias/`.
    pub kms_alias: String,
}

/// The health of a volume, as its Status checks show it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VolumeHealth {
    /// `ok`, `impaired`, `warning` or `insufficient-data`.
    pub status: String,
    /// Each check by name: `io-enabled` `passed`, ...
    pub checks: Vec<(String, String)>,
}

/// The page of one volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeDetail {
    pub volume: Volume,
    /// The error alone when the status read failed.
    pub health: std::result::Result<VolumeHealth, String>,
}

impl Volume {
    fn from_sdk(v: &SdkVolume, config: &AwsConfig) -> Self {
        let id = text(v.volume_id());
        let tags = crate::tags::sorted(v.tags().iter().map(|t| (t.key(), t.value())));
        let name = tags
            .iter()
            .find(|(key, _)| key == "Name")
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        let arn = match v.volume_arn() {
            Some(arn) => arn.to_string(),
            None if id.is_empty() => String::new(),
            None => crate::arn::regional(config, "ec2", &format!("volume/{id}")),
        };
        Self {
            name,
            arn,
            volume_type: text(v.volume_type().map(|t| t.as_str())),
            size: v.size(),
            iops: v.iops(),
            throughput: v.throughput(),
            state: text(v.state().map(|s| s.as_str())),
            zone: text(v.availability_zone()),
            created: crate::time::utc(v.create_time()),
            encrypted: v.encrypted(),
            kms_key: text(v.kms_key_id()),
            snapshot: text(v.snapshot_id()),
            multi_attach: v.multi_attach_enabled(),
            attachments: v
                .attachments()
                .iter()
                .map(|a| VolumeAttachment {
                    instance: text(a.instance_id()),
                    device: text(a.device()),
                    state: text(a.state().map(|s| s.as_str())),
                    attached: crate::time::utc(a.attach_time()),
                    delete_on_termination: a.delete_on_termination(),
                })
                .collect(),
            tags,
            outpost_arn: text(v.outpost_arn()),
            owner: text(v.owner_id()),
            source_volume: text(v.source_volume_id()),
            configuration: text(
                v.multi_availability_zone_configuration()
                    .and_then(|c| c.configuration_type())
                    .map(|t| t.as_str()),
            ),
            standby_zones: v
                .multi_availability_zone_configuration()
                .map(|c| c.standby_availability_zones())
                .unwrap_or_default()
                .iter()
                .map(|z| text(z.availability_zone()))
                .collect(),
            trim_on_attach: text(v.trim_on_attach().map(|t| t.as_str())),
            fast_restored: v.fast_restored(),
            managed: v.operator().and_then(|o| o.managed()),
            operator: text(v.operator().and_then(|o| o.principal())),
            id,
            ..Default::default()
        }
    }

    /// The columns only the status of the volume fills.
    fn set_status(&mut self, s: &aws_sdk_ec2::types::VolumeStatusItem) {
        let info = s.volume_status().and_then(|i| i.status());
        self.status = text(info.map(|i| i.as_str()));
        self.initialized = s.initialization_status_details().and_then(|d| d.progress());
        let az = s.multi_availability_zone_status_details();
        self.replication = text(
            az.and_then(|d| d.replication_data_state())
                .map(|r| r.as_str()),
        );
        self.failover = text(az.and_then(|d| d.failover_readiness()).map(|r| r.as_str()));
    }
}

pub struct EbsClient {
    config: AwsConfig,
}

impl EbsClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every volume of the Region, by name, then ID, with its status and
    /// the alias of its key when those reads succeed.
    pub async fn list_volumes(&self) -> Result<Vec<Volume>> {
        let pages = self
            .config
            .ec2_client()
            .describe_volumes()
            .max_results(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let (pages, statuses, aliases) = tokio::join!(
            bounded("EC2 DescribeVolumes", pages),
            self.statuses(),
            self.aliases()
        );
        let mut volumes: Vec<Volume> = pages?
            .iter()
            .flat_map(|page| page.volumes())
            .map(|v| Volume::from_sdk(v, &self.config))
            .collect();
        for volume in &mut volumes {
            if let Some(status) = statuses.iter().find(|s| s.volume_id() == Some(&volume.id)) {
                volume.set_status(status);
            }
            let key = volume.kms_key.rsplit('/').next().unwrap_or_default();
            if let Some((_, alias)) = aliases.iter().find(|(id, _)| !key.is_empty() && id == key) {
                volume.kms_alias = alias.clone();
            }
        }
        volumes.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(volumes)
    }

    /// The status of every volume of the Region; none when the read fails.
    async fn statuses(&self) -> Vec<aws_sdk_ec2::types::VolumeStatusItem> {
        let pages = self
            .config
            .ec2_client()
            .describe_volume_status()
            .max_results(STATUS_PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = section("EC2 DescribeVolumeStatus", pages).await;
        pages
            .unwrap_or_default()
            .into_iter()
            .flat_map(|page| page.volume_statuses.unwrap_or_default())
            .collect()
    }

    /// Each KMS key of the Region with an alias, by key ID, and its first
    /// alias without `alias/`; none when the read fails.
    async fn aliases(&self) -> Vec<(String, String)> {
        let pages = self
            .config
            .kms_client()
            .list_aliases()
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = section("KMS ListAliases", pages).await;
        pages
            .unwrap_or_default()
            .iter()
            .flat_map(|page| page.aliases())
            .filter_map(|a| {
                let name = a.alias_name()?;
                Some((
                    a.target_key_id()?.to_string(),
                    name.trim_start_matches("alias/").to_string(),
                ))
            })
            .collect()
    }

    async fn health(&self, id: &str) -> std::result::Result<VolumeHealth, String> {
        let call = self
            .config
            .ec2_client()
            .describe_volume_status()
            .volume_ids(id)
            .send();
        let out = section("EC2 DescribeVolumeStatus", call).await?;
        let info = out
            .volume_statuses()
            .iter()
            .find(|s| s.volume_id() == Some(id))
            .and_then(|s| s.volume_status());
        Ok(VolumeHealth {
            status: text(info.and_then(|i| i.status()).map(|s| s.as_str())),
            checks: info
                .map(|i| i.details())
                .unwrap_or_default()
                .iter()
                .map(|d| (text(d.name().map(|n| n.as_str())), text(d.status())))
                .collect(),
        })
    }

    /// The volume `id`, read fresh.
    pub async fn volume(&self, id: &str) -> Result<Volume> {
        let call = self
            .config
            .ec2_client()
            .describe_volumes()
            .volume_ids(id)
            .send();
        bounded("EC2 DescribeVolumes", call)
            .await?
            .volumes()
            .iter()
            .find(|v| v.volume_id() == Some(id))
            .map(|v| Volume::from_sdk(v, &self.config))
            .ok_or_else(|| anyhow!("EBS volume not found or not accessible: {id}"))
    }

    /// The page of the volume `id`: the volume, read again, and its health
    /// at once.
    pub async fn volume_details(&self, id: &str) -> Result<VolumeDetail> {
        let (volume, health) = tokio::join!(self.volume(id), self.health(id));
        Ok(VolumeDetail {
            volume: volume?,
            health,
        })
    }
}

#[cfg(test)]
mod tests;
