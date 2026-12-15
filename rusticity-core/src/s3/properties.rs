//! The Properties, Permissions, Management and Metadata tabs of one bucket:
//! each section from its own read-only call, in the bucket Region. A configuration the bucket does not have is
//! read as off or none (the API answers it with a not-found code); any
//! other failure marks only its section unavailable. Never a mutating call.
use super::S3Client;
use anyhow::Result;
use aws_sdk_s3::error::{ProvideErrorMetadata, SdkError};
use aws_sdk_s3::operation::list_bucket_intelligent_tiering_configurations::ListBucketIntelligentTieringConfigurationsError;
pub use management::{InventoryConfig, LifecycleRule, Management, ReplicationRule};
pub use metadata::{Metadata, MetadataTable};
pub use metrics::{AnalyticsConfig, Metrics, RequestMetricsConfig};
pub(crate) use permissions::grantee;
pub use permissions::{AclGrant, CorsRule, Permissions, PublicAccess};
use std::time::Duration;

mod management;
mod metadata;
mod metrics;
mod permissions;

const TIMEOUT: Duration = Duration::from_secs(30);

/// One section: its value, or why it is unavailable.
pub type Part<T> = Result<T, String>;

/// Default encryption of the bucket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BucketEncryption {
    /// `AES256`, `aws:kms` or `aws:kms:dsse`.
    pub algorithm: String,
    /// The KMS key, for `aws:kms`; empty otherwise.
    pub kms_key: String,
    pub bucket_key: Option<bool>,
}

/// Versioning of the bucket.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Versioning {
    /// `Enabled` or `Suspended`; `None` when never turned on.
    pub status: Option<String>,
    /// `Enabled` or `Disabled`; `None` when the API leaves it out.
    pub mfa_delete: Option<String>,
}

/// One Intelligent-Tiering archive configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TieringConfig {
    pub name: String,
    pub enabled: bool,
    /// The prefix it covers; empty for the entire bucket.
    pub prefix: String,
    pub archive_days: Option<i32>,
    pub deep_archive_days: Option<i32>,
}

/// One event notification destination.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationRule {
    pub name: String,
    pub events: Vec<String>,
    /// `prefix: logs/`, `suffix: .jpg`.
    pub filters: Vec<String>,
    /// `SNS topic`, `SQS queue` or `Lambda function`.
    pub kind: String,
    pub destination: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notifications {
    pub eventbridge: bool,
    pub rules: Vec<NotificationRule>,
}

/// Object Lock of the bucket.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectLock {
    pub enabled: bool,
    /// The default retention: `GOVERNANCE` or `COMPLIANCE`; empty without one.
    pub mode: String,
    pub days: Option<i32>,
    pub years: Option<i32>,
}

/// Static website hosting.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Website {
    pub index: String,
    pub error: String,
    /// The host requests are redirected to; empty when the bucket hosts.
    pub redirect_host: String,
    pub redirect_protocol: String,
    /// Each routing rule on one line: `404 -> docs/`.
    pub rules: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BucketProperties {
    /// The Region every section was read in.
    pub region: String,
    pub arn: String,
    /// Sorted by key.
    pub tags: Part<Vec<(String, String)>>,
    /// `None`: the bucket has no default encryption configuration.
    pub encryption: Part<Option<BucketEncryption>>,
    /// The target bucket and prefix; `None` when logging is off.
    pub logging: Part<Option<String>>,
    pub versioning: Part<Versioning>,
    pub tiering: Part<Vec<TieringConfig>>,
    pub notifications: Part<Notifications>,
    /// `Enabled` or `Suspended`; `None` when never turned on.
    pub acceleration: Part<Option<String>>,
    pub object_lock: Part<ObjectLock>,
    pub requester_pays: Part<bool>,
    /// `None` when website hosting is off.
    pub website: Part<Option<Website>>,
    pub permissions: Permissions,
    pub management: Management,
    pub metrics: Metrics,
    /// `None` when the bucket has no S3 Metadata configuration.
    pub metadata: Part<Option<Metadata>>,
}

/// The value of one read, `absent` when the API says the configuration does
/// not exist (one of `codes`), or the error.
async fn part<T, O, E>(
    codes: &[&str],
    absent: impl FnOnce() -> T,
    read: impl std::future::Future<Output = Result<O, SdkError<E>>>,
    value: impl FnOnce(O) -> T,
) -> Part<T>
where
    E: ProvideErrorMetadata + std::error::Error + Send + Sync + 'static,
{
    match tokio::time::timeout(TIMEOUT, read).await {
        Err(_) => Err(format!("read timed out after {}s", TIMEOUT.as_secs())),
        Ok(Ok(out)) => Ok(value(out)),
        Ok(Err(error)) if error.code().is_some_and(|code| codes.contains(&code)) => Ok(absent()),
        Ok(Err(error)) => Err(format!("{}", aws_sdk_s3::error::DisplayErrorContext(error))),
    }
}

impl S3Client {
    /// Read the Properties sections of `bucket` in `region` (empty: look the
    /// Region up first).
    pub async fn bucket_properties(&self, bucket: &str, region: &str) -> Result<BucketProperties> {
        let region = if region.is_empty() {
            self.get_bucket_location(bucket).await?
        } else {
            region.to_string()
        };
        let client = self.config.s3_client_with_region(&region).await;
        let tags = part(
            &["NoSuchTagSet"],
            Vec::new,
            client.get_bucket_tagging().bucket(bucket).send(),
            |out| crate::tags::sorted(out.tag_set().iter().map(|t| (t.key(), t.value()))),
        );
        let encryption = part(
            &["ServerSideEncryptionConfigurationNotFoundError"],
            || None,
            client.get_bucket_encryption().bucket(bucket).send(),
            |out| {
                let rule = out
                    .server_side_encryption_configuration()
                    .and_then(|c| c.rules().first())?;
                let default = rule.apply_server_side_encryption_by_default()?;
                Some(BucketEncryption {
                    algorithm: default.sse_algorithm().as_str().to_string(),
                    kms_key: default.kms_master_key_id().unwrap_or_default().to_string(),
                    bucket_key: rule.bucket_key_enabled(),
                })
            },
        );
        let logging = part(
            &[],
            || None,
            client.get_bucket_logging().bucket(bucket).send(),
            |out| {
                out.logging_enabled()
                    .map(|l| format!("s3://{}/{}", l.target_bucket(), l.target_prefix()))
            },
        );
        let versioning = part(
            &[],
            Versioning::default,
            client.get_bucket_versioning().bucket(bucket).send(),
            |out| Versioning {
                status: out.status().map(|s| s.as_str().to_string()),
                mfa_delete: out.mfa_delete().map(|m| m.as_str().to_string()),
            },
        );
        let tiering = async {
            let mut configs = Vec::new();
            let mut token = None;
            loop {
                let page = client
                    .list_bucket_intelligent_tiering_configurations()
                    .bucket(bucket)
                    .set_continuation_token(token)
                    .send()
                    .await?;
                configs.extend(
                    page.intelligent_tiering_configuration_list()
                        .iter()
                        .map(|c| {
                            let days = |tier: &str| {
                                c.tierings()
                                    .iter()
                                    .find(|t| t.access_tier().as_str() == tier)
                                    .map(|t| t.days())
                            };
                            TieringConfig {
                                name: c.id().to_string(),
                                enabled: c.status().as_str() == "Enabled",
                                prefix: c
                                    .filter()
                                    .and_then(|f| f.prefix().or(f.and().and_then(|a| a.prefix())))
                                    .unwrap_or_default()
                                    .to_string(),
                                archive_days: days("ARCHIVE_ACCESS"),
                                deep_archive_days: days("DEEP_ARCHIVE_ACCESS"),
                            }
                        }),
                );
                match page.next_continuation_token() {
                    Some(next) if page.is_truncated() == Some(true) => {
                        token = Some(next.to_string())
                    }
                    _ => break,
                }
            }
            Ok::<_, SdkError<ListBucketIntelligentTieringConfigurationsError>>(configs)
        };
        let tiering = part(&[], Vec::new, tiering, |configs| configs);
        let notifications = part(
            &[],
            Notifications::default,
            client
                .get_bucket_notification_configuration()
                .bucket(bucket)
                .send(),
            |out| {
                let filters = |f: Option<&aws_sdk_s3::types::NotificationConfigurationFilter>| {
                    f.and_then(|f| f.key())
                        .map(|k| {
                            k.filter_rules()
                                .iter()
                                .map(|r| {
                                    let name = r.name().map(|n| n.as_str()).unwrap_or_default();
                                    format!("{name}: {}", r.value().unwrap_or_default())
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let events = |e: &[aws_sdk_s3::types::Event]| {
                    e.iter().map(|e| e.as_str().to_string()).collect()
                };
                let topics = out.topic_configurations().iter().map(|c| NotificationRule {
                    name: c.id().unwrap_or_default().to_string(),
                    events: events(c.events()),
                    filters: filters(c.filter()),
                    kind: "SNS topic".into(),
                    destination: c.topic_arn().to_string(),
                });
                let queues = out.queue_configurations().iter().map(|c| NotificationRule {
                    name: c.id().unwrap_or_default().to_string(),
                    events: events(c.events()),
                    filters: filters(c.filter()),
                    kind: "SQS queue".into(),
                    destination: c.queue_arn().to_string(),
                });
                let lambdas =
                    out.lambda_function_configurations()
                        .iter()
                        .map(|c| NotificationRule {
                            name: c.id().unwrap_or_default().to_string(),
                            events: events(c.events()),
                            filters: filters(c.filter()),
                            kind: "Lambda function".into(),
                            destination: c.lambda_function_arn().to_string(),
                        });
                Notifications {
                    eventbridge: out.event_bridge_configuration().is_some(),
                    rules: topics.chain(queues).chain(lambdas).collect(),
                }
            },
        );
        let acceleration = part(
            &[],
            || None,
            client
                .get_bucket_accelerate_configuration()
                .bucket(bucket)
                .send(),
            |out| out.status().map(|s| s.as_str().to_string()),
        );
        let object_lock = part(
            &["ObjectLockConfigurationNotFoundError"],
            ObjectLock::default,
            client.get_object_lock_configuration().bucket(bucket).send(),
            |out| {
                let config = out.object_lock_configuration();
                let retention = config
                    .and_then(|c| c.rule())
                    .and_then(|r| r.default_retention());
                ObjectLock {
                    enabled: config
                        .and_then(|c| c.object_lock_enabled())
                        .is_some_and(|e| e.as_str() == "Enabled"),
                    mode: retention
                        .and_then(|r| r.mode())
                        .map(|m| m.as_str().to_string())
                        .unwrap_or_default(),
                    days: retention.and_then(|r| r.days()),
                    years: retention.and_then(|r| r.years()),
                }
            },
        );
        let requester_pays = part(
            &[],
            || false,
            client.get_bucket_request_payment().bucket(bucket).send(),
            |out| out.payer().is_some_and(|p| p.as_str() == "Requester"),
        );
        let website = part(
            &["NoSuchWebsiteConfiguration"],
            || None,
            client.get_bucket_website().bucket(bucket).send(),
            |out| {
                let rules = out
                    .routing_rules()
                    .iter()
                    .map(|r| {
                        let condition = r.condition();
                        let redirect = r.redirect();
                        let when = condition
                            .and_then(|c| c.http_error_code_returned_equals())
                            .map(|c| format!("error {c}"))
                            .or_else(|| {
                                condition
                                    .and_then(|c| c.key_prefix_equals())
                                    .map(|p| format!("prefix {p}"))
                            })
                            .unwrap_or_else(|| "every request".into());
                        let to = redirect
                            .and_then(|r| r.replace_key_with())
                            .or(redirect.and_then(|r| r.replace_key_prefix_with()))
                            .or(redirect.and_then(|r| r.host_name()))
                            .unwrap_or_default();
                        format!("{when} -> {to}")
                    })
                    .collect();
                let redirect = out.redirect_all_requests_to();
                Some(Website {
                    index: out
                        .index_document()
                        .map(|d| d.suffix().to_string())
                        .unwrap_or_default(),
                    error: out
                        .error_document()
                        .map(|d| d.key().to_string())
                        .unwrap_or_default(),
                    redirect_host: redirect
                        .map(|r| r.host_name().to_string())
                        .unwrap_or_default(),
                    redirect_protocol: redirect
                        .and_then(|r| r.protocol())
                        .map(|p| p.as_str().to_string())
                        .unwrap_or_default(),
                    rules,
                })
            },
        );
        let (
            tags,
            encryption,
            logging,
            versioning,
            tiering,
            notifications,
            acceleration,
            object_lock,
            requester_pays,
            website,
            permissions,
            management,
            metrics,
            metadata,
        ) = tokio::join!(
            tags,
            encryption,
            logging,
            versioning,
            tiering,
            notifications,
            acceleration,
            object_lock,
            requester_pays,
            website,
            permissions::read(&client, bucket),
            management::read(&client, bucket),
            metrics::read(&client, bucket),
            metadata::read(&client, bucket)
        );
        Ok(BucketProperties {
            arn: format!(
                "arn:{}:s3:::{bucket}",
                crate::arn::partition_for_region(&region)
            ),
            region,
            tags,
            encryption,
            logging,
            versioning,
            tiering,
            notifications,
            acceleration,
            object_lock,
            requester_pays,
            website,
            permissions,
            management,
            metrics,
            metadata,
        })
    }
}

#[cfg(test)]
mod tests;
