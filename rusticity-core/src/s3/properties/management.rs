//! The Management tab of one bucket: lifecycle rules, replication rules and
//! inventory configurations, each from its own read.
use super::{part, Part};
use aws_sdk_s3::operation::list_bucket_inventory_configurations::ListBucketInventoryConfigurationsError;
use aws_sdk_s3::types::{LifecycleRuleFilter, ReplicationRuleFilter, TransitionStorageClass};
use aws_sdk_s3::Client;

/// One lifecycle rule, worded as the console columns show it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LifecycleRule {
    pub name: String,
    pub enabled: bool,
    /// `Entire bucket` or `Filtered`.
    pub scope: String,
    /// `Transition to Glacier after 90 days`, `Expire after 365 days`.
    pub current: Vec<String>,
    pub noncurrent: Vec<String>,
    pub expired_delete_markers: bool,
    /// Days after which an incomplete multipart upload is deleted.
    pub abort_multipart_days: Option<i32>,
}

/// One replication rule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReplicationRule {
    pub name: String,
    pub enabled: bool,
    /// The destination bucket name.
    pub destination: String,
    pub priority: Option<i32>,
    /// `Entire bucket` or `Filtered`.
    pub scope: String,
    pub storage_class: String,
    /// `Destination` when the replica owner is the destination bucket owner.
    pub replica_owner: String,
    /// `Enabled` or `Disabled`; empty when not configured.
    pub time_control: String,
    pub kms_objects: String,
    pub replica_modification_sync: String,
}

/// One inventory configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InventoryConfig {
    pub name: String,
    pub enabled: bool,
    /// The prefix it covers; empty for the entire bucket.
    pub prefix: String,
    /// `s3://bucket/prefix`.
    pub destination: String,
    /// `Daily` or `Weekly`.
    pub frequency: String,
    /// `CSV`, `ORC` or `Parquet`.
    pub format: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Management {
    pub lifecycle: Part<Vec<LifecycleRule>>,
    pub replication: Part<Vec<ReplicationRule>>,
    pub inventory: Part<Vec<InventoryConfig>>,
}

fn filtered_lifecycle(filter: Option<&LifecycleRuleFilter>, prefix: Option<&str>) -> bool {
    let filter = filter.is_some_and(|f| {
        f.prefix().is_some_and(|p| !p.is_empty())
            || f.tag().is_some()
            || f.object_size_greater_than().is_some()
            || f.object_size_less_than().is_some()
            || f.and().is_some()
    });
    filter || prefix.is_some_and(|p| !p.is_empty())
}

fn filtered_replication(filter: Option<&ReplicationRuleFilter>, prefix: Option<&str>) -> bool {
    let filter = filter.is_some_and(|f| {
        f.prefix().is_some_and(|p| !p.is_empty()) || f.tag().is_some() || f.and().is_some()
    });
    filter || prefix.is_some_and(|p| !p.is_empty())
}

fn class(c: Option<&TransitionStorageClass>) -> String {
    c.map(|c| c.as_str().to_string()).unwrap_or_default()
}

// Rules written before filters carry their prefix in the deprecated field.
#[allow(deprecated)]
fn lifecycle_rule(r: &aws_sdk_s3::types::LifecycleRule) -> LifecycleRule {
    let mut current: Vec<String> = r
        .transitions()
        .iter()
        .map(|t| {
            let when = match (t.days(), t.date()) {
                (Some(days), _) => format!("after {days} days"),
                (_, Some(date)) => format!("on {}", crate::time::utc(Some(date))),
                _ => String::new(),
            };
            format!("Transition to {} {when}", class(t.storage_class()))
        })
        .collect();
    let expiration = r.expiration();
    if let Some(e) = expiration {
        match (e.days(), e.date()) {
            (Some(days), _) => current.push(format!("Expire after {days} days")),
            (_, Some(date)) => current.push(format!("Expire on {}", crate::time::utc(Some(date)))),
            _ => {}
        }
    }
    let mut noncurrent: Vec<String> = r
        .noncurrent_version_transitions()
        .iter()
        .map(|t| {
            let days = t.noncurrent_days().unwrap_or_default();
            let keep = t
                .newer_noncurrent_versions()
                .map(|n| format!(", keeping {n} newer versions"))
                .unwrap_or_default();
            format!(
                "Transition to {} after {days} days{keep}",
                class(t.storage_class())
            )
        })
        .collect();
    if let Some(e) = r.noncurrent_version_expiration() {
        let keep = e
            .newer_noncurrent_versions()
            .map(|n| format!(", keeping {n} newer versions"))
            .unwrap_or_default();
        noncurrent.push(format!(
            "Permanently delete after {} days{keep}",
            e.noncurrent_days().unwrap_or_default()
        ));
    }
    LifecycleRule {
        name: r.id().unwrap_or_default().to_string(),
        enabled: r.status().as_str() == "Enabled",
        scope: if filtered_lifecycle(r.filter(), r.prefix()) {
            "Filtered"
        } else {
            "Entire bucket"
        }
        .into(),
        current,
        noncurrent,
        expired_delete_markers: expiration
            .and_then(|e| e.expired_object_delete_marker())
            .unwrap_or_default(),
        abort_multipart_days: r
            .abort_incomplete_multipart_upload()
            .and_then(|a| a.days_after_initiation()),
    }
}

// Rules written before filters carry their prefix in the deprecated field.
#[allow(deprecated)]
fn replication_rule(r: &aws_sdk_s3::types::ReplicationRule) -> ReplicationRule {
    let destination = r.destination();
    let criteria = r.source_selection_criteria();
    let status = |s: Option<&str>| s.map(str::to_string).unwrap_or_default();
    ReplicationRule {
        name: r.id().unwrap_or_default().to_string(),
        enabled: r.status().as_str() == "Enabled",
        destination: destination
            .map(|d| {
                d.bucket()
                    .rsplit(':')
                    .next()
                    .unwrap_or_default()
                    .to_string()
            })
            .unwrap_or_default(),
        priority: r.priority(),
        scope: if filtered_replication(r.filter(), r.prefix()) {
            "Filtered"
        } else {
            "Entire bucket"
        }
        .into(),
        storage_class: status(
            destination
                .and_then(|d| d.storage_class())
                .map(|c| c.as_str()),
        ),
        replica_owner: status(
            destination
                .and_then(|d| d.access_control_translation())
                .map(|a| a.owner().as_str()),
        ),
        time_control: status(
            destination
                .and_then(|d| d.replication_time())
                .map(|t| t.status().as_str()),
        ),
        kms_objects: status(
            criteria
                .and_then(|c| c.sse_kms_encrypted_objects())
                .map(|k| k.status().as_str()),
        ),
        replica_modification_sync: status(
            criteria
                .and_then(|c| c.replica_modifications())
                .map(|m| m.status().as_str()),
        ),
    }
}

pub(super) async fn read(client: &Client, bucket: &str) -> Management {
    let lifecycle = part(
        &["NoSuchLifecycleConfiguration"],
        Vec::new,
        client
            .get_bucket_lifecycle_configuration()
            .bucket(bucket)
            .send(),
        |out| out.rules().iter().map(lifecycle_rule).collect(),
    );
    let replication = part(
        &["ReplicationConfigurationNotFoundError"],
        Vec::new,
        client.get_bucket_replication().bucket(bucket).send(),
        |out| {
            out.replication_configuration()
                .map(|c| c.rules().iter().map(replication_rule).collect())
                .unwrap_or_default()
        },
    );
    let inventory = async {
        let mut configs = Vec::new();
        let mut token = None;
        loop {
            let page = client
                .list_bucket_inventory_configurations()
                .bucket(bucket)
                .set_continuation_token(token)
                .send()
                .await?;
            configs.extend(page.inventory_configuration_list().iter().map(|c| {
                let destination = c.destination().and_then(|d| d.s3_bucket_destination());
                let prefix = destination.and_then(|d| d.prefix()).unwrap_or_default();
                InventoryConfig {
                    name: c.id().to_string(),
                    enabled: c.is_enabled(),
                    prefix: c
                        .filter()
                        .map(|f| f.prefix().to_string())
                        .unwrap_or_default(),
                    destination: destination
                        .map(|d| {
                            let name = d.bucket().rsplit(':').next().unwrap_or_default();
                            format!("s3://{name}/{prefix}")
                        })
                        .unwrap_or_default(),
                    frequency: c
                        .schedule()
                        .map(|s| s.frequency().as_str().to_string())
                        .unwrap_or_default(),
                    format: destination
                        .map(|d| d.format().as_str().to_string())
                        .unwrap_or_default(),
                }
            }));
            match page.next_continuation_token() {
                Some(next) if page.is_truncated() == Some(true) => token = Some(next.to_string()),
                _ => break,
            }
        }
        Ok::<_, aws_sdk_s3::error::SdkError<ListBucketInventoryConfigurationsError>>(configs)
    };
    let inventory = part(&[], Vec::new, inventory, |configs| configs);
    let (lifecycle, replication, inventory) = tokio::join!(lifecycle, replication, inventory);
    Management {
        lifecycle,
        replication,
        inventory,
    }
}
