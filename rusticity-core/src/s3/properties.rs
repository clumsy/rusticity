//! The Properties tab of one bucket: each section from its own read-only
//! call, in the bucket Region. A configuration the bucket does not have is
//! read as off or none (the API answers it with a not-found code); any
//! other failure marks only its section unavailable. Never a mutating call.
use super::S3Client;
use anyhow::Result;
use aws_sdk_s3::error::{ProvideErrorMetadata, SdkError};
use std::time::Duration;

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
    pub eventbridge: Part<bool>,
    /// `Enabled` or `Suspended`; `None` when never turned on.
    pub acceleration: Part<Option<String>>,
    pub object_lock: Part<bool>,
    pub requester_pays: Part<bool>,
    /// The index document; `None` when website hosting is off.
    pub website: Part<Option<String>>,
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
            |out| {
                let mut tags: Vec<(String, String)> = out
                    .tag_set()
                    .iter()
                    .map(|t| (t.key().to_string(), t.value().to_string()))
                    .collect();
                tags.sort();
                tags
            },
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
        let eventbridge = part(
            &[],
            || false,
            client
                .get_bucket_notification_configuration()
                .bucket(bucket)
                .send(),
            |out| out.event_bridge_configuration().is_some(),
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
            || false,
            client.get_object_lock_configuration().bucket(bucket).send(),
            |out| {
                out.object_lock_configuration()
                    .and_then(|c| c.object_lock_enabled())
                    .is_some_and(|e| e.as_str() == "Enabled")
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
                Some(
                    out.index_document()
                        .map(|d| d.suffix().to_string())
                        .or_else(|| {
                            out.redirect_all_requests_to()
                                .map(|r| format!("Redirect to {}", r.host_name()))
                        })
                        .unwrap_or_default(),
                )
            },
        );
        let (
            tags,
            encryption,
            logging,
            eventbridge,
            acceleration,
            object_lock,
            requester_pays,
            website,
        ) = tokio::join!(
            tags,
            encryption,
            logging,
            eventbridge,
            acceleration,
            object_lock,
            requester_pays,
            website
        );
        Ok(BucketProperties {
            arn: format!(
                "arn:{}:s3:::{bucket}",
                crate::vpc::partition_for_region(&region)
            ),
            region,
            tags,
            encryption,
            logging,
            eventbridge,
            acceleration,
            object_lock,
            requester_pays,
            website,
        })
    }
}

#[cfg(test)]
mod tests;
