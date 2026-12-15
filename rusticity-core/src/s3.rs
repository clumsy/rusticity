use crate::config::AwsConfig;
use anyhow::Result;

pub mod object;
pub mod object_properties;
pub mod properties;
pub mod versions;
pub use properties::{BucketEncryption, BucketProperties};

/// ListBuckets page size, the largest the API takes. A request with a page
/// size is paginated, and only a paginated ListBuckets returns each
/// bucket Region; an account with no more buckets than this reads in one
/// call, as an unpaginated request does.
pub const MAX_BUCKETS: i32 = 10_000;

pub struct S3Client {
    config: AwsConfig,
}

impl S3Client {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every bucket of the account as (name, Region, creation date).
    pub async fn list_buckets(&self) -> Result<Vec<(String, String, String)>> {
        let client = self.config.s3_client();
        let mut stream = client
            .list_buckets()
            .max_buckets(MAX_BUCKETS)
            .into_paginator()
            .items()
            .send();
        let mut buckets = Vec::new();
        while let Some(bucket) = stream.next().await {
            let bucket = bucket?;
            let Some(name) = bucket.name() else {
                continue;
            };
            let date = bucket
                .creation_date()
                .map(|d| d.to_string())
                .unwrap_or_default();
            // Empty when the API left the Region out.
            let region = bucket.bucket_region().unwrap_or_default().to_string();
            buckets.push((name.to_string(), region, date));
        }
        Ok(buckets)
    }

    pub async fn get_bucket_location(&self, bucket: &str) -> Result<String> {
        let client = self.config.s3_client();
        let region = match client.get_bucket_location().bucket(bucket).send().await {
            Ok(resp) => match resp.location_constraint() {
                Some(loc) => {
                    let loc_str = loc.as_str();
                    if loc_str.is_empty() || loc_str == "null" {
                        "us-east-1".to_string()
                    } else {
                        loc_str.to_string()
                    }
                }
                None => "us-east-1".to_string(),
            },
            Err(_) => "us-east-1".to_string(),
        };

        Ok(region)
    }

    pub async fn list_objects(
        &self,
        bucket: &str,
        bucket_region: &str,
        prefix: &str,
    ) -> Result<Vec<(String, i64, String, bool, String)>> {
        let client = self.config.s3_client_with_region(bucket_region).await;
        let mut req = client.list_objects_v2().bucket(bucket).delimiter("/");

        if !prefix.is_empty() {
            req = req.prefix(prefix);
        }

        let resp = req.send().await?;

        let mut objects = Vec::new();

        for prefix in resp.common_prefixes() {
            if let Some(p) = prefix.prefix() {
                objects.push((p.to_string(), 0, String::new(), true, String::new()));
            }
        }

        for obj in resp.contents() {
            if let Some(key) = obj.key() {
                let size = obj.size().unwrap_or(0);
                let modified = obj
                    .last_modified()
                    .map(|d| d.to_string())
                    .unwrap_or_default();
                let storage_class = obj
                    .storage_class()
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_else(|| "STANDARD".to_string());
                objects.push((key.to_string(), size, modified, false, storage_class));
            }
        }

        Ok(objects)
    }
}
