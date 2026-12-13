//! Read-only Amazon Data Firehose streams, as the console Firehose streams
//! list and stream page show them: ListDeliveryStreams, every page, then
//! DescribeDeliveryStream for each, eight at a time; a stream page reads
//! its stream again, with its tags (ListTagsForDeliveryStream), which fail
//! on their own. No record is ever read, and no token, password or
//! endpoint key leaves the read.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::Pagination;
use anyhow::{anyhow, Result};
use aws_sdk_firehose::types::{DeliveryStreamDescription, DestinationDescription};
use futures::stream::{self, StreamExt, TryStreamExt};

/// The most names one ListDeliveryStreams call returns.
const PAGE_SIZE: i32 = 10000;
/// The pages read before a list stops.
const PAGES: usize = 100;
/// The streams described at once.
const CONCURRENCY: usize = 8;

/// One destination of a stream.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Destination {
    pub id: String,
    /// `Amazon S3`, `Amazon Redshift`, `HTTP endpoint`, ...
    pub kind: String,
    /// The bucket, domain or cluster ARN, or the endpoint, without a key.
    pub target: String,
    /// The IAM role it writes with.
    pub role_arn: String,
}

/// One Firehose stream. Enum values keep the API names (`ACTIVE`,
/// `DirectPut`); empty strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FirehoseStream {
    pub name: String,
    pub arn: String,
    /// `CREATING`, `ACTIVE`, `DELETING`, `CREATING_FAILED`, ...
    pub status: String,
    /// `DirectPut`, `KinesisStreamAsSource`, `MSKAsSource`, ...
    pub stream_type: String,
    /// The Kinesis stream or MSK cluster it reads, by ARN; empty for Direct
    /// PUT.
    pub source: String,
    pub destinations: Vec<Destination>,
    /// `AWS_OWNED_CMK` or `CUSTOMER_MANAGED_CMK`; empty when off.
    pub encryption: String,
    pub kms_key: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub updated: String,
    /// Why it failed, when it did.
    pub failure: String,
}

/// The page of one stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirehoseDetail {
    pub stream: FirehoseStream,
    /// Sorted by key; the error alone when the read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

fn text(value: Option<&str>) -> String {
    value.unwrap_or_default().to_string()
}

/// `https://hooks.example.com/ingest` of `https://hooks.example.com/ingest?key=…`.
fn without_query(url: &str) -> String {
    url.split(['?', '#']).next().unwrap_or_default().to_string()
}

impl Destination {
    fn from_sdk(d: &DestinationDescription) -> Self {
        let (kind, target, role) = if let Some(s) = d.extended_s3_destination_description() {
            (
                "Amazon S3",
                text(Some(s.bucket_arn())),
                text(Some(s.role_arn())),
            )
        } else if let Some(s) = d.s3_destination_description() {
            (
                "Amazon S3",
                text(Some(s.bucket_arn())),
                text(Some(s.role_arn())),
            )
        } else if let Some(r) = d.redshift_destination_description() {
            (
                "Amazon Redshift",
                text(Some(r.cluster_jdbcurl())),
                text(Some(r.role_arn())),
            )
        } else if let Some(o) = d.amazonopensearchservice_destination_description() {
            let target = o.domain_arn().or(o.cluster_endpoint());
            (
                "Amazon OpenSearch Service",
                text(target),
                text(o.role_arn()),
            )
        } else if let Some(o) = d.elasticsearch_destination_description() {
            let target = o.domain_arn().or(o.cluster_endpoint());
            (
                "Amazon OpenSearch Service",
                text(target),
                text(o.role_arn()),
            )
        } else if let Some(o) = d.amazon_open_search_serverless_destination_description() {
            let target = text(o.collection_endpoint());
            ("Amazon OpenSearch Serverless", target, text(o.role_arn()))
        } else if let Some(s) = d.splunk_destination_description() {
            // Never the HEC token.
            (
                "Splunk",
                without_query(s.hec_endpoint().unwrap_or_default()),
                String::new(),
            )
        } else if let Some(h) = d.http_endpoint_destination_description() {
            // Never the access key; the name, else the URL without a query.
            let endpoint = h.endpoint_configuration();
            let target = endpoint
                .and_then(|e| e.name())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    without_query(endpoint.and_then(|e| e.url()).unwrap_or_default())
                });
            ("HTTP endpoint", target, text(h.role_arn()))
        } else if let Some(s) = d.snowflake_destination_description() {
            let table = [s.database(), s.schema(), s.table()]
                .iter()
                .flatten()
                .copied()
                .collect::<Vec<_>>()
                .join(".");
            ("Snowflake", table, text(s.role_arn()))
        } else if let Some(i) = d.iceberg_destination_description() {
            ("Apache Iceberg Tables", String::new(), text(i.role_arn()))
        } else {
            ("", String::new(), String::new())
        };
        Self {
            id: d.destination_id().to_string(),
            kind: kind.to_string(),
            target,
            role_arn: role,
        }
    }
}

impl FirehoseStream {
    fn from_sdk(d: &DeliveryStreamDescription) -> Self {
        let source = d.source();
        let source = source
            .and_then(|s| s.kinesis_stream_source_description())
            .and_then(|k| k.kinesis_stream_arn())
            .or_else(|| {
                source
                    .and_then(|s| s.msk_source_description())
                    .and_then(|m| m.msk_cluster_arn())
            });
        let encryption = d.delivery_stream_encryption_configuration();
        let on = encryption.and_then(|e| e.status()).map(|s| s.as_str()) == Some("ENABLED");
        Self {
            name: d.delivery_stream_name().to_string(),
            arn: d.delivery_stream_arn().to_string(),
            status: d.delivery_stream_status().as_str().to_string(),
            stream_type: d.delivery_stream_type().as_str().to_string(),
            source: text(source),
            destinations: d.destinations().iter().map(Destination::from_sdk).collect(),
            encryption: if on {
                text(encryption.and_then(|e| e.key_type()).map(|k| k.as_str()))
            } else {
                String::new()
            },
            kms_key: text(encryption.and_then(|e| e.key_arn())),
            created: crate::ec2::utc(d.create_timestamp()),
            updated: crate::ec2::utc(d.last_update_timestamp()),
            failure: text(d.failure_description().map(|f| f.details())),
        }
    }
}

pub struct FirehoseClient {
    config: AwsConfig,
}

impl FirehoseClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// The stream `name`, read fresh.
    pub async fn stream(&self, name: &str) -> Result<FirehoseStream> {
        let call = self
            .config
            .firehose_client()
            .describe_delivery_stream()
            .delivery_stream_name(name)
            .send();
        let out = bounded("Firehose DescribeDeliveryStream", call).await?;
        // The SDK fills in a description the response left out: one
        // without a name is none.
        out.delivery_stream_description()
            .filter(|d| !d.delivery_stream_name().is_empty())
            .map(FirehoseStream::from_sdk)
            .ok_or_else(|| anyhow!("Firehose stream not found or not accessible: {name}"))
    }

    /// Every stream of the Region, by name.
    pub async fn list_streams(&self) -> Result<Vec<FirehoseStream>> {
        let client = self.config.firehose_client();
        let mut pagination = Pagination::new(PAGES);
        let mut names: Vec<String> = Vec::new();
        let mut after: Option<String> = None;
        loop {
            let call = client
                .list_delivery_streams()
                .limit(PAGE_SIZE)
                .set_exclusive_start_delivery_stream_name(after.clone())
                .send();
            let page = bounded("Firehose ListDeliveryStreams", call).await?;
            names.extend(page.delivery_stream_names().iter().cloned());
            let next = page
                .has_more_delivery_streams()
                .then(|| names.last().cloned())
                .flatten();
            match pagination.advance(next) {
                Ok(Some(next)) => after = Some(next),
                Ok(None) => break,
                Err(_) => anyhow::bail!("Firehose ListDeliveryStreams: the pages did not end"),
            }
        }
        let mut streams: Vec<FirehoseStream> = stream::iter(names)
            .map(|name| async move { self.stream(&name).await })
            .buffer_unordered(CONCURRENCY)
            .try_collect()
            .await?;
        streams.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(streams)
    }

    async fn tags(&self, name: &str) -> std::result::Result<Vec<(String, String)>, String> {
        let client = self.config.firehose_client();
        let mut pagination = Pagination::new(PAGES);
        let mut tags = Vec::new();
        let mut after: Option<String> = None;
        loop {
            let call = client
                .list_tags_for_delivery_stream()
                .delivery_stream_name(name)
                .set_exclusive_start_tag_key(after.clone())
                .send();
            let page = section("Firehose ListTagsForDeliveryStream", call).await?;
            tags.extend(page.tags().iter().map(|t| {
                (
                    t.key().to_string(),
                    t.value().unwrap_or_default().to_string(),
                )
            }));
            let next = page
                .has_more_tags()
                .then(|| tags.last().map(|(key, _)| key.clone()))
                .flatten();
            match pagination.advance(next) {
                Ok(Some(next)) => after = Some(next),
                Ok(None) => break,
                Err(_) => {
                    return Err("Firehose ListTagsForDeliveryStream: the pages did not end".into())
                }
            }
        }
        Ok(crate::tags::sorted(tags.iter().map(|(k, v)| (k, v))))
    }

    /// The page of the stream `name`: the stream, read again, and its tags
    /// at once.
    pub async fn stream_details(&self, name: &str) -> Result<FirehoseDetail> {
        let (stream, tags) = tokio::join!(self.stream(name), self.tags(name));
        Ok(FirehoseDetail {
            stream: stream?,
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
