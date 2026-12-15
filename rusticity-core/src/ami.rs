//! Read-only EC2 AMIs owned by the account, as the console AMIs list and
//! AMI page show them: DescribeImages with `Owners=self`, every page, for
//! the list; then the one AMI by ID for its page, with the accounts it is
//! shared with (DescribeImageAttribute `launchPermission`), which fails on
//! its own. Nothing is copied, shared, deregistered or deleted.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_ec2::types::{BlockDeviceMapping, Image as SdkImage, ImageAttributeName};

/// The most AMIs one DescribeImages call returns.
const PAGE_SIZE: i32 = 1000;

/// One block device mapping of an AMI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageDevice {
    /// `/dev/xvda`.
    pub device: String,
    pub snapshot: String,
    /// GiB.
    pub size: Option<i32>,
    pub volume_type: String,
    pub iops: Option<i32>,
    /// MiB/s.
    pub throughput: Option<i32>,
    pub encrypted: Option<bool>,
    pub kms_key: String,
    pub delete_on_termination: Option<bool>,
    /// `ephemeral0` for an instance store volume.
    pub virtual_name: String,
}

impl ImageDevice {
    fn from_sdk(m: &BlockDeviceMapping) -> Self {
        let ebs = m.ebs();
        Self {
            device: text(m.device_name()),
            snapshot: text(ebs.and_then(|e| e.snapshot_id())),
            size: ebs.and_then(|e| e.volume_size()),
            volume_type: text(ebs.and_then(|e| e.volume_type()).map(|t| t.as_str())),
            iops: ebs.and_then(|e| e.iops()),
            throughput: ebs.and_then(|e| e.throughput()),
            encrypted: ebs.and_then(|e| e.encrypted()),
            kms_key: text(ebs.and_then(|e| e.kms_key_id())),
            delete_on_termination: ebs.and_then(|e| e.delete_on_termination()),
            virtual_name: text(m.virtual_name()),
        }
    }
}

/// One AMI. Enum values keep the API names (`available`, `ebs`); empty
/// strings and `None` are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Image {
    pub id: String,
    /// Its `Name` tag.
    pub name: String,
    /// The AMI name.
    pub image_name: String,
    /// `arn:aws:ec2:us-east-2::image/ami-0abc`, no account in it.
    pub arn: String,
    /// The image location, such as `123456789012/web`.
    pub source: String,
    pub owner: String,
    pub owner_alias: String,
    pub public: Option<bool>,
    /// `available`, `pending`, `failed`, `deregistered`, `disabled`, ...
    pub state: String,
    pub state_reason: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    /// `Linux/UNIX`, `Windows`, ...
    pub platform_details: String,
    /// `windows` for a Windows AMI, else empty.
    pub platform: String,
    pub usage_operation: String,
    /// `ebs` or `instance-store`.
    pub root_device_type: String,
    pub root_device_name: String,
    pub devices: Vec<ImageDevice>,
    /// `hvm` or `paravirtual`.
    pub virtualization: String,
    pub hypervisor: String,
    pub deprecation: String,
    pub boot_mode: String,
    pub architecture: String,
    /// `machine`, `kernel` or `ramdisk`.
    pub image_type: String,
    pub description: String,
    pub kernel: String,
    pub ramdisk: String,
    pub ena_support: Option<bool>,
    pub sriov: String,
    pub tpm_support: String,
    pub imds_support: String,
    pub product_codes: Vec<String>,
    pub deregistration_protection: String,
    pub last_launched: String,
    pub source_image: String,
    pub source_image_region: String,
    pub source_instance: String,
    pub free_tier_eligible: Option<bool>,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

/// One entry of who may launch an AMI, or create a volume from a snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Permission {
    /// `Account ID`, `Group`, `Organization ARN` or `Organizational unit ARN`.
    pub kind: String,
    pub value: String,
}

/// The page of one AMI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageDetail {
    pub image: Image,
    /// The error alone when the permissions read failed.
    pub permissions: std::result::Result<Vec<Permission>, String>,
}

/// `arn:{partition}:ec2:{region}::{resource}`: the ARN of an AMI or a
/// snapshot, which has no account in it.
pub(crate) fn accountless(config: &AwsConfig, resource: &str) -> String {
    if resource.is_empty() {
        return String::new();
    }
    format!(
        "arn:{}:ec2:{}::{resource}",
        crate::arn::partition(config),
        config.region
    )
}

impl Image {
    fn from_sdk(i: &SdkImage, config: &AwsConfig) -> Self {
        let id = text(i.image_id());
        let tags = crate::tags::sorted(i.tags().iter().map(|t| (t.key(), t.value())));
        let name = tags
            .iter()
            .find(|(key, _)| key == "Name")
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        let reason = i.state_reason();
        Self {
            name,
            image_name: text(i.name()),
            arn: accountless(
                config,
                &if id.is_empty() {
                    String::new()
                } else {
                    format!("image/{id}")
                },
            ),
            source: text(i.image_location()),
            owner: text(i.owner_id()),
            owner_alias: text(i.image_owner_alias()),
            public: i.public(),
            state: text(i.state().map(|s| s.as_str())),
            state_reason: reason
                .and_then(|r| r.message().or(r.code()))
                .unwrap_or_default()
                .to_string(),
            created: crate::time::utc_text(i.creation_date().unwrap_or_default()),
            platform_details: text(i.platform_details()),
            platform: text(i.platform().map(|p| p.as_str())),
            usage_operation: text(i.usage_operation()),
            root_device_type: text(i.root_device_type().map(|t| t.as_str())),
            root_device_name: text(i.root_device_name()),
            devices: i
                .block_device_mappings()
                .iter()
                .map(ImageDevice::from_sdk)
                .collect(),
            virtualization: text(i.virtualization_type().map(|t| t.as_str())),
            hypervisor: text(i.hypervisor().map(|t| t.as_str())),
            deprecation: crate::time::utc_text(i.deprecation_time().unwrap_or_default()),
            boot_mode: text(i.boot_mode().map(|m| m.as_str())),
            architecture: text(i.architecture().map(|a| a.as_str())),
            image_type: text(i.image_type().map(|t| t.as_str())),
            description: text(i.description()),
            kernel: text(i.kernel_id()),
            ramdisk: text(i.ramdisk_id()),
            ena_support: i.ena_support(),
            sriov: text(i.sriov_net_support()),
            tpm_support: text(i.tpm_support().map(|t| t.as_str())),
            imds_support: text(i.imds_support().map(|t| t.as_str())),
            product_codes: i
                .product_codes()
                .iter()
                .map(|p| text(p.product_code_id()))
                .collect(),
            deregistration_protection: text(i.deregistration_protection()),
            last_launched: crate::time::utc_text(i.last_launched_time().unwrap_or_default()),
            source_image: text(i.source_image_id()),
            source_image_region: text(i.source_image_region()),
            source_instance: text(i.source_instance_id()),
            free_tier_eligible: i.free_tier_eligible(),
            tags,
            id,
        }
    }
}

pub struct AmiClient {
    config: AwsConfig,
}

impl AmiClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every AMI the account owns in the Region, by name, then ID.
    pub async fn list_images(&self) -> Result<Vec<Image>> {
        let pages = self
            .config
            .ec2_client()
            .describe_images()
            .owners("self")
            .include_deprecated(true)
            .include_disabled(true)
            .max_results(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let mut images: Vec<Image> = bounded("EC2 DescribeImages", pages)
            .await?
            .iter()
            .flat_map(|page| page.images())
            .map(|i| Image::from_sdk(i, &self.config))
            .collect();
        images.sort_by(|a, b| {
            a.name
                .cmp(&b.name)
                .then_with(|| a.image_name.cmp(&b.image_name))
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(images)
    }

    /// The AMI `id`, read fresh.
    pub async fn image(&self, id: &str) -> Result<Image> {
        let call = self
            .config
            .ec2_client()
            .describe_images()
            .image_ids(id)
            .include_deprecated(true)
            .include_disabled(true)
            .send();
        bounded("EC2 DescribeImages", call)
            .await?
            .images()
            .iter()
            .find(|i| i.image_id() == Some(id))
            .map(|i| Image::from_sdk(i, &self.config))
            .ok_or_else(|| anyhow!("AMI not found or not accessible: {id}"))
    }

    /// Who may launch the AMI `id`: one read, failing on its own.
    async fn permissions(&self, id: &str) -> std::result::Result<Vec<Permission>, String> {
        let call = self
            .config
            .ec2_client()
            .describe_image_attribute()
            .image_id(id)
            .attribute(ImageAttributeName::LaunchPermission)
            .send();
        let out = section("EC2 DescribeImageAttribute", call).await?;
        let mut rows = Vec::new();
        for p in out.launch_permissions() {
            let mut add = |kind: &str, value: Option<&str>| {
                if let Some(value) = value {
                    rows.push(Permission {
                        kind: kind.into(),
                        value: value.into(),
                    });
                }
            };
            add("Account ID", p.user_id());
            add("Group", p.group().map(|g| g.as_str()));
            add("Organization ARN", p.organization_arn());
            add("Organizational unit ARN", p.organizational_unit_arn());
        }
        Ok(rows)
    }

    /// The page of the AMI `id`: the AMI, read again, and its launch
    /// permissions at once.
    pub async fn image_details(&self, id: &str) -> Result<ImageDetail> {
        let (image, permissions) = tokio::join!(self.image(id), self.permissions(id));
        Ok(ImageDetail {
            image: image?,
            permissions,
        })
    }
}

#[cfg(test)]
mod tests;
