//! Read-only Amazon Data Firehose streams, as the console Firehose streams
//! list and stream page show them: ListDeliveryStreams, every page, then
//! DescribeDeliveryStream for each, eight at a time; a stream page reads
//! its stream again, with its tags (ListTagsForDeliveryStream), which fail
//! on their own. No record is ever read, and no token, password or
//! endpoint key leaves the read.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_firehose::types::{
    CloudWatchLoggingOptions, DeliveryStreamDescription, DestinationDescription,
    ProcessingConfiguration,
};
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
    /// Destination settings, as the console shows them. `None` or empty is
    /// not returned (or not a setting of this destination).
    pub prefix: String,
    pub error_output_prefix: String,
    pub buffer_size_mib: Option<i32>,
    pub buffer_interval_seconds: Option<i32>,
    /// `UNCOMPRESSED`, `GZIP`, `ZIP`, `Snappy` or `HADOOP_SNAPPY`.
    pub compression: String,
    pub file_extension: String,
    /// The KMS key ARN of the S3 encryption, `-` for none.
    pub s3_encryption: String,
    pub dynamic_partitioning: Option<bool>,
    pub record_format_conversion: Option<bool>,
    /// Source record backup mode: `Disabled`, `Enabled`, `FailedDocumentsOnly`, ...
    pub backup_mode: String,
    pub retry_seconds: Option<i32>,
    pub index_name: String,
    pub index_rotation: String,
    pub error_logging: Option<bool>,
    pub transformation: Option<bool>,
    pub lambda_function: String,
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

/// `https://hooks.example.com/ingest` of `https://hooks.example.com/ingest?key=…`.
fn without_query(url: &str) -> String {
    url.split(['?', '#']).next().unwrap_or_default().to_string()
}

impl Destination {
    fn processing(&mut self, p: Option<&ProcessingConfiguration>) {
        let Some(p) = p else { return };
        self.transformation = p.enabled();
        self.lambda_function = p
            .processors()
            .iter()
            .flat_map(|processor| processor.parameters())
            .find(|param| param.parameter_name().as_str() == "LambdaArn")
            .map(|param| param.parameter_value().to_string())
            .unwrap_or_default();
    }

    fn logging(&mut self, l: Option<&CloudWatchLoggingOptions>) {
        self.error_logging = l.and_then(|l| l.enabled());
    }

    /// The settings every destination kind has in its own types.
    fn settings(&mut self, d: &DestinationDescription) {
        if let Some(s) = d.extended_s3_destination_description() {
            self.s3(
                s.prefix(),
                s.error_output_prefix(),
                s.buffering_hints()
                    .map(|b| (b.size_in_mbs(), b.interval_in_seconds())),
                s.compression_format().as_str(),
                s.encryption_configuration(),
            );
            self.file_extension = text(s.file_extension());
            self.dynamic_partitioning = s
                .dynamic_partitioning_configuration()
                .and_then(|c| c.enabled());
            self.record_format_conversion = s
                .data_format_conversion_configuration()
                .and_then(|c| c.enabled());
            self.backup_mode = text(s.s3_backup_mode().map(|m| m.as_str()));
            self.processing(s.processing_configuration());
            self.logging(s.cloud_watch_logging_options());
        } else if let Some(s) = d.s3_destination_description() {
            self.s3(
                s.prefix(),
                s.error_output_prefix(),
                s.buffering_hints()
                    .map(|b| (b.size_in_mbs(), b.interval_in_seconds())),
                s.compression_format().as_str(),
                s.encryption_configuration(),
            );
            self.logging(s.cloud_watch_logging_options());
        } else if let Some(r) = d.redshift_destination_description() {
            self.retry_seconds = r.retry_options().and_then(|o| o.duration_in_seconds());
            self.backup_mode = text(r.s3_backup_mode().map(|m| m.as_str()));
            self.processing(r.processing_configuration());
            self.logging(r.cloud_watch_logging_options());
        } else if let Some(o) = d.amazonopensearchservice_destination_description() {
            self.buffer(
                o.buffering_hints()
                    .map(|b| (b.size_in_mbs(), b.interval_in_seconds())),
            );
            self.retry_seconds = o.retry_options().and_then(|r| r.duration_in_seconds());
            self.index_name = text(o.index_name());
            self.index_rotation = text(o.index_rotation_period().map(|p| p.as_str()));
            self.backup_mode = text(o.s3_backup_mode().map(|m| m.as_str()));
            self.processing(o.processing_configuration());
            self.logging(o.cloud_watch_logging_options());
        } else if let Some(o) = d.elasticsearch_destination_description() {
            self.buffer(
                o.buffering_hints()
                    .map(|b| (b.size_in_mbs(), b.interval_in_seconds())),
            );
            self.retry_seconds = o.retry_options().and_then(|r| r.duration_in_seconds());
            self.index_name = text(o.index_name());
            self.index_rotation = text(o.index_rotation_period().map(|p| p.as_str()));
            self.backup_mode = text(o.s3_backup_mode().map(|m| m.as_str()));
            self.processing(o.processing_configuration());
            self.logging(o.cloud_watch_logging_options());
        } else if let Some(s) = d.splunk_destination_description() {
            self.buffer(
                s.buffering_hints()
                    .map(|b| (b.size_in_mbs(), b.interval_in_seconds())),
            );
            self.retry_seconds = s.retry_options().and_then(|r| r.duration_in_seconds());
            self.backup_mode = text(s.s3_backup_mode().map(|m| m.as_str()));
            self.processing(s.processing_configuration());
            self.logging(s.cloud_watch_logging_options());
        } else if let Some(h) = d.http_endpoint_destination_description() {
            self.buffer(
                h.buffering_hints()
                    .map(|b| (b.size_in_mbs(), b.interval_in_seconds())),
            );
            self.retry_seconds = h.retry_options().and_then(|r| r.duration_in_seconds());
            self.backup_mode = text(h.s3_backup_mode().map(|m| m.as_str()));
            self.processing(h.processing_configuration());
            self.logging(h.cloud_watch_logging_options());
        }
    }

    fn buffer(&mut self, hints: Option<(Option<i32>, Option<i32>)>) {
        if let Some((size, interval)) = hints {
            self.buffer_size_mib = size;
            self.buffer_interval_seconds = interval;
        }
    }

    fn s3(
        &mut self,
        prefix: Option<&str>,
        error_prefix: Option<&str>,
        hints: Option<(Option<i32>, Option<i32>)>,
        compression: &str,
        encryption: Option<&aws_sdk_firehose::types::EncryptionConfiguration>,
    ) {
        self.prefix = text(prefix);
        self.error_output_prefix = text(error_prefix);
        self.buffer(hints);
        self.compression = compression.to_string();
        self.s3_encryption = match encryption {
            Some(e) => e
                .kms_encryption_config()
                .map(|k| k.awskms_key_arn().to_string())
                .unwrap_or_else(|| "-".into()),
            None => String::new(),
        };
    }

    fn from_sdk(d: &DestinationDescription) -> Self {
        let mut out = Self::kind_from_sdk(d);
        out.settings(d);
        out
    }

    fn kind_from_sdk(d: &DestinationDescription) -> Self {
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
            ..Self::default()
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
            created: crate::time::utc(d.create_timestamp()),
            updated: crate::time::utc(d.last_update_timestamp()),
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
        let what = "Firehose ListDeliveryStreams";
        // A later page starts after the last name of the one before.
        let names: Vec<String> = every_page(what, PAGES, anyhow::Error::msg, |after| {
            let call = client
                .list_delivery_streams()
                .limit(PAGE_SIZE)
                .set_exclusive_start_delivery_stream_name(after)
                .send();
            async move {
                let page = bounded(what, call).await?;
                let names = page.delivery_stream_names().to_vec();
                let next = page
                    .has_more_delivery_streams()
                    .then(|| names.last().cloned())
                    .flatten();
                Ok((names, next))
            }
        })
        .await?;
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
        let what = "Firehose ListTagsForDeliveryStream";
        // A later page starts after the last key of the one before.
        let tags: Vec<(String, String)> = every_page(what, PAGES, String::from, |after| {
            let call = client
                .list_tags_for_delivery_stream()
                .delivery_stream_name(name)
                .set_exclusive_start_tag_key(after)
                .send();
            async move {
                let page = section(what, call).await?;
                let tags: Vec<(String, String)> = page
                    .tags()
                    .iter()
                    .map(|t| {
                        (
                            t.key().to_string(),
                            t.value().unwrap_or_default().to_string(),
                        )
                    })
                    .collect();
                let next = page
                    .has_more_tags()
                    .then(|| tags.last().map(|(key, _)| key.clone()))
                    .flatten();
                Ok((tags, next))
            }
        })
        .await?;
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
