//! Read-only EBS volumes, as the console Volumes list and volume page show
//! them: DescribeVolumes, every page, for the list; then the one volume by
//! ID for its page, with its health from DescribeVolumeStatus, which fails
//! on its own. No snapshot is taken and no data is read.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_ec2::types::Volume as SdkVolume;

/// The most volumes one DescribeVolumes call returns.
const PAGE_SIZE: i32 = 500;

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

fn text(value: Option<&str>) -> String {
    value.unwrap_or_default().to_string()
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
            created: crate::ec2::utc(v.create_time()),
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
                    attached: crate::ec2::utc(a.attach_time()),
                    delete_on_termination: a.delete_on_termination(),
                })
                .collect(),
            tags,
            id,
        }
    }
}

pub struct EbsClient {
    config: AwsConfig,
}

impl EbsClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every volume of the Region, by name, then ID.
    pub async fn list_volumes(&self) -> Result<Vec<Volume>> {
        let pages = self
            .config
            .ec2_client()
            .describe_volumes()
            .max_results(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = bounded("EC2 DescribeVolumes", pages).await?;
        let mut volumes: Vec<Volume> = pages
            .iter()
            .flat_map(|page| page.volumes())
            .map(|v| Volume::from_sdk(v, &self.config))
            .collect();
        volumes.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(volumes)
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
