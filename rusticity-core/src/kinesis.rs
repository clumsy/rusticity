//! Read-only Kinesis data streams, as the console Data streams list and
//! stream page show them: ListStreams, every page, for the list; then
//! DescribeStreamSummary for one stream, with its shards (ListShards), its
//! enhanced fan-out consumers (ListStreamConsumers) and its tags
//! (ListTagsForResource), each failing on its own. No record is ever read.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::{Pagination, StopReason};
use anyhow::{anyhow, Result};
use aws_sdk_kinesis::types::{Shard as SdkShard, StreamDescriptionSummary, StreamSummary};

/// The most streams one ListStreams call returns.
const PAGE_SIZE: i32 = 100;
/// The most shards one ListShards call returns.
const SHARD_PAGE_SIZE: i32 = 1000;
/// ListShards pages read before the shards read stops.
const SHARD_PAGES: usize = 100;

/// One data stream, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataStream {
    pub name: String,
    pub arn: String,
    /// `ACTIVE`, `CREATING`, `UPDATING` or `DELETING`.
    pub status: String,
    /// `PROVISIONED` or `ON_DEMAND`.
    pub mode: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
}

/// One shard of a stream.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamShard {
    pub id: String,
    pub parent: String,
    pub adjacent_parent: String,
    pub starting_hash_key: String,
    pub ending_hash_key: String,
    pub starting_sequence: String,
    /// Empty while the shard is open.
    pub ending_sequence: String,
}

/// One enhanced fan-out consumer of a stream.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamConsumer {
    pub name: String,
    pub arn: String,
    /// `ACTIVE`, `CREATING` or `DELETING`.
    pub status: String,
    pub created: String,
}

/// The page of one stream. Enum values keep the API names (`KMS`,
/// `IncomingBytes`); `None` is a field the API did not return.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamDetail {
    pub stream: DataStream,
    pub retention_hours: i32,
    pub open_shards: i32,
    pub consumer_count: Option<i32>,
    /// `NONE` or `KMS`.
    pub encryption: String,
    pub kms_key: String,
    /// Shard-level metrics turned on: `IncomingBytes`, ..., or `ALL`.
    pub shard_metrics: Vec<String>,
    pub max_record_size_kib: Option<i32>,
    /// By ID; the error alone when the read failed.
    pub shards: std::result::Result<Vec<StreamShard>, String>,
    /// By name; the error alone when the read failed.
    pub consumers: std::result::Result<Vec<StreamConsumer>, String>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

impl DataStream {
    fn from_list(s: &StreamSummary) -> Self {
        Self {
            name: s.stream_name().to_string(),
            arn: s.stream_arn().to_string(),
            status: s.stream_status().as_str().to_string(),
            mode: s
                .stream_mode_details()
                .map(|m| m.stream_mode().as_str().to_string())
                .unwrap_or_default(),
            created: crate::ec2::utc(s.stream_creation_timestamp()),
        }
    }

    fn from_summary(s: &StreamDescriptionSummary) -> Self {
        Self {
            name: s.stream_name().to_string(),
            arn: s.stream_arn().to_string(),
            status: s.stream_status().as_str().to_string(),
            mode: s
                .stream_mode_details()
                .map(|m| m.stream_mode().as_str().to_string())
                .unwrap_or_default(),
            created: crate::ec2::utc(Some(s.stream_creation_timestamp())),
        }
    }
}

impl StreamShard {
    fn from_sdk(s: &SdkShard) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        let hash = s.hash_key_range();
        let sequence = s.sequence_number_range();
        Self {
            id: s.shard_id().to_string(),
            parent: text(s.parent_shard_id()),
            adjacent_parent: text(s.adjacent_parent_shard_id()),
            starting_hash_key: text(hash.map(|h| h.starting_hash_key())),
            ending_hash_key: text(hash.map(|h| h.ending_hash_key())),
            starting_sequence: text(sequence.map(|r| r.starting_sequence_number())),
            ending_sequence: text(sequence.and_then(|r| r.ending_sequence_number())),
        }
    }
}

impl StreamDetail {
    fn from_sdk(s: &StreamDescriptionSummary) -> Self {
        Self {
            stream: DataStream::from_summary(s),
            retention_hours: s.retention_period_hours(),
            open_shards: s.open_shard_count(),
            consumer_count: s.consumer_count(),
            encryption: s
                .encryption_type()
                .map(|e| e.as_str().to_string())
                .unwrap_or_default(),
            kms_key: s.key_id().unwrap_or_default().to_string(),
            shard_metrics: s
                .enhanced_monitoring()
                .iter()
                .flat_map(|m| m.shard_level_metrics())
                .map(|m| m.as_str().to_string())
                .collect(),
            max_record_size_kib: s.max_record_size_in_kib(),
            shards: Ok(Vec::new()),
            consumers: Ok(Vec::new()),
            tags: Ok(Vec::new()),
        }
    }
}

pub struct KinesisClient {
    config: AwsConfig,
}

impl KinesisClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every data stream of the Region, by name.
    pub async fn list_streams(&self) -> Result<Vec<DataStream>> {
        let pages = self
            .config
            .kinesis_client()
            .list_streams()
            .limit(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = bounded("Kinesis ListStreams", pages).await?;
        let mut streams: Vec<DataStream> = pages
            .iter()
            .flat_map(|page| page.stream_summaries())
            .map(DataStream::from_list)
            .collect();
        streams.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(streams)
    }

    /// Every shard of `arn`, open and closed. A later page goes by its token
    /// alone, as ListShards requires.
    async fn shards(&self, arn: &str) -> std::result::Result<Vec<StreamShard>, String> {
        let client = self.config.kinesis_client();
        let mut pagination = Pagination::new(SHARD_PAGES);
        let mut token: Option<String> = None;
        let mut shards = Vec::new();
        loop {
            let request = match &token {
                Some(token) => client.list_shards().next_token(token),
                None => client
                    .list_shards()
                    .stream_arn(arn)
                    .max_results(SHARD_PAGE_SIZE),
            };
            let page = section("Kinesis ListShards", request.send()).await?;
            shards.extend(page.shards().iter().map(StreamShard::from_sdk));
            match pagination.advance(page.next_token().map(str::to_string)) {
                Ok(Some(next)) => token = Some(next),
                Ok(None) => break,
                Err(StopReason::RepeatedToken) => {
                    return Err("Kinesis ListShards: repeated pagination token".into())
                }
                Err(_) => {
                    return Err(format!(
                        "Kinesis ListShards: stopped after {SHARD_PAGES} pages"
                    ))
                }
            }
        }
        shards.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(shards)
    }

    async fn consumers(&self, arn: &str) -> std::result::Result<Vec<StreamConsumer>, String> {
        let pages = self
            .config
            .kinesis_client()
            .list_stream_consumers()
            .stream_arn(arn)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = section("Kinesis ListStreamConsumers", pages).await?;
        let mut consumers: Vec<StreamConsumer> = pages
            .iter()
            .flat_map(|page| page.consumers())
            .map(|c| StreamConsumer {
                name: c.consumer_name().to_string(),
                arn: c.consumer_arn().to_string(),
                status: c.consumer_status().as_str().to_string(),
                created: crate::ec2::utc(Some(c.consumer_creation_timestamp())),
            })
            .collect();
        consumers.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(consumers)
    }

    async fn tags(&self, arn: &str) -> std::result::Result<Vec<(String, String)>, String> {
        let call = self
            .config
            .kinesis_client()
            .list_tags_for_resource()
            .resource_arn(arn)
            .send();
        let out = section("Kinesis ListTagsForResource", call).await?;
        Ok(crate::tags::sorted(
            out.tags().iter().map(|t| (t.key(), t.value())),
        ))
    }

    /// The page of the stream `arn`: the stream, its shards, consumers and
    /// tags at once.
    pub async fn stream_details(&self, arn: &str) -> Result<StreamDetail> {
        let call = self
            .config
            .kinesis_client()
            .describe_stream_summary()
            .stream_arn(arn)
            .send();
        let (summary, shards, consumers, tags) = tokio::join!(
            bounded("Kinesis DescribeStreamSummary", call),
            self.shards(arn),
            self.consumers(arn),
            self.tags(arn)
        );
        let summary = summary?;
        // The SDK fills in a summary the response left out: one without a
        // name is none.
        let summary = summary
            .stream_description_summary()
            .filter(|s| !s.stream_name().is_empty())
            .ok_or_else(|| anyhow!("Kinesis data stream not found or not accessible: {arn}"))?;
        Ok(StreamDetail {
            shards,
            consumers,
            tags,
            ..StreamDetail::from_sdk(summary)
        })
    }
}

#[cfg(test)]
mod tests;
