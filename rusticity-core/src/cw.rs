use anyhow::Result;
use aws_sdk_cloudwatchlogs::Client;
use chrono::DateTime;

use crate::config::AwsConfig;
use crate::types::{LogEvent, LogGroup, LogStream, MetricFilter, SubscriptionFilter};

pub mod dashboards;
pub mod metrics;

/// The most log groups one DescribeLogGroups call returns.
pub const LOG_GROUPS_PAGE: i32 = 50;

pub struct CloudWatchClient {
    client: Client,
    config: AwsConfig,
}

impl CloudWatchClient {
    pub async fn new(config: AwsConfig) -> Result<Self> {
        Ok(Self::from_config(config))
    }

    /// The client for an already resolved `config`; makes no request.
    pub fn from_config(config: AwsConfig) -> Self {
        let client = config.cloudwatch_logs_client();
        Self { client, config }
    }

    pub fn config(&self) -> &AwsConfig {
        &self.config
    }

    pub fn dummy(config: AwsConfig) -> Self {
        let aws_config = aws_config::SdkConfig::builder()
            .behavior_version(aws_config::BehaviorVersion::latest())
            .region(aws_config::Region::new(config.region.clone()))
            .build();
        let client = Client::new(&aws_config);
        Self { client, config }
    }

    pub async fn list_log_groups(&self) -> Result<Vec<LogGroup>> {
        let resp = self.client.describe_log_groups().send().await?;

        Ok(resp.log_groups().iter().map(log_group).collect())
    }

    /// One DescribeLogGroups page of up to [`LOG_GROUPS_PAGE`] groups, in
    /// name order, from `token` (the first page with none), and the token of
    /// the page after it. A `prefix` keeps the groups whose names start with
    /// it, in its case; an empty one keeps every group.
    pub async fn list_log_groups_page(
        &self,
        prefix: &str,
        token: Option<String>,
    ) -> Result<(Vec<LogGroup>, Option<String>)> {
        let resp = self
            .client
            .describe_log_groups()
            .limit(LOG_GROUPS_PAGE)
            .set_log_group_name_prefix(Some(prefix.to_string()).filter(|p| !p.is_empty()))
            .set_next_token(token)
            .send()
            .await
            .map_err(|error| {
                anyhow::anyhow!(
                    "CloudWatch Logs DescribeLogGroups: {}",
                    aws_sdk_cloudwatchlogs::error::DisplayErrorContext(error)
                )
            })?;
        let next = resp
            .next_token()
            .filter(|token| !token.is_empty())
            .map(str::to_string);
        Ok((resp.log_groups().iter().map(log_group).collect(), next))
    }

    /// Resolve a known name without depending on the first inventory page.
    /// Identifiers are exact names and retain all DescribeLogGroups metadata.
    pub async fn get_log_group(&self, name: &str) -> Result<Option<LogGroup>> {
        anyhow::ensure!(!name.is_empty(), "Log group name must not be empty");
        let response = self
            .client
            .describe_log_groups()
            .log_group_identifiers(name)
            .send()
            .await?;
        Ok(response
            .log_groups()
            .iter()
            .find(|group| group.log_group_name() == Some(name))
            .map(log_group))
    }

    pub async fn list_log_streams(&self, log_group: &str) -> Result<Vec<LogStream>> {
        let mut streams = Vec::new();
        let mut pages = self
            .client
            .describe_log_streams()
            .log_group_name(log_group)
            .order_by(aws_sdk_cloudwatchlogs::types::OrderBy::LastEventTime)
            .descending(true)
            .into_paginator()
            .send();

        while let Some(resp) = pages.next().await {
            let resp = resp?;
            streams.extend(resp.log_streams().iter().map(|s| {
                LogStream {
                    name: s.log_stream_name().unwrap_or("").to_string(),
                    creation_time: s
                        .creation_time()
                        .map(|t| DateTime::from_timestamp_millis(t).unwrap_or_default()),
                    last_event_time: s
                        .last_event_timestamp()
                        .map(|t| DateTime::from_timestamp_millis(t).unwrap_or_default()),
                    first_event_time: s
                        .first_event_timestamp()
                        .and_then(DateTime::from_timestamp_millis),
                    last_ingestion_time: s
                        .last_ingestion_time()
                        .and_then(DateTime::from_timestamp_millis),
                    arn: s.arn().map(str::to_owned),
                    upload_sequence_token: s.upload_sequence_token().map(str::to_owned),
                }
            }));

            // Preserve the existing bounded, page-granular load.
            if streams.len() >= 100 {
                break;
            }
        }

        Ok(streams)
    }

    /// Every metric filter of the group, over all DescribeMetricFilters pages.
    pub async fn list_metric_filters(&self, log_group: &str) -> Result<Vec<MetricFilter>> {
        let mut pages = self
            .client
            .describe_metric_filters()
            .log_group_name(log_group)
            .into_paginator()
            .send();
        let mut filters = Vec::new();
        while let Some(page) = pages.next().await {
            let page = page.map_err(|error| {
                anyhow::anyhow!(
                    "CloudWatch Logs DescribeMetricFilters: {}",
                    aws_sdk_cloudwatchlogs::error::DisplayErrorContext(error)
                )
            })?;
            filters.extend(page.metric_filters().iter().map(|filter| {
                let join = |read: &dyn Fn(
                    &aws_sdk_cloudwatchlogs::types::MetricTransformation,
                ) -> String| {
                    filter
                        .metric_transformations()
                        .iter()
                        .map(read)
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                MetricFilter {
                    name: filter.filter_name().unwrap_or_default().into(),
                    pattern: filter.filter_pattern().unwrap_or_default().into(),
                    metric_namespace: join(&|t| t.metric_namespace().into()),
                    metric_name: join(&|t| t.metric_name().into()),
                    metric_value: join(&|t| t.metric_value().into()),
                    default_value: filter
                        .metric_transformations()
                        .iter()
                        .find_map(|t| t.default_value())
                        .map(|value| value.to_string()),
                    unit: join(&|t| t.unit().map(|u| u.as_str().into()).unwrap_or_default()),
                    dimensions: join(&|t| {
                        let mut pairs: Vec<_> = t
                            .dimensions()
                            .map(|d| d.iter().map(|(k, v)| format!("{k}={v}")).collect())
                            .unwrap_or_default();
                        pairs.sort();
                        pairs.join(" ")
                    }),
                    created: filter
                        .creation_time()
                        .and_then(DateTime::from_timestamp_millis),
                }
            }));
        }
        filters.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(filters)
    }

    /// Every subscription filter of the group, over all pages.
    pub async fn list_subscription_filters(
        &self,
        log_group: &str,
    ) -> Result<Vec<SubscriptionFilter>> {
        let mut pages = self
            .client
            .describe_subscription_filters()
            .log_group_name(log_group)
            .into_paginator()
            .send();
        let mut filters = Vec::new();
        while let Some(page) = pages.next().await {
            let page = page.map_err(|error| {
                anyhow::anyhow!(
                    "CloudWatch Logs DescribeSubscriptionFilters: {}",
                    aws_sdk_cloudwatchlogs::error::DisplayErrorContext(error)
                )
            })?;
            filters.extend(page.subscription_filters().iter().map(|filter| {
                SubscriptionFilter {
                    name: filter.filter_name().unwrap_or_default().into(),
                    destination_arn: filter.destination_arn().unwrap_or_default().into(),
                    role_arn: filter.role_arn().unwrap_or_default().into(),
                    pattern: filter.filter_pattern().unwrap_or_default().into(),
                    distribution: filter
                        .distribution()
                        .map(|d| d.as_str().into())
                        .unwrap_or_default(),
                    created: filter
                        .creation_time()
                        .and_then(DateTime::from_timestamp_millis),
                }
            }));
        }
        filters.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(filters)
    }

    pub async fn get_log_events(
        &self,
        log_group: &str,
        log_stream: &str,
        backward_token: Option<String>,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<(Vec<LogEvent>, bool, Option<String>)> {
        let prev_token = backward_token.clone();
        let mut request = self
            .client
            .get_log_events()
            .log_group_name(log_group)
            .log_stream_name(log_stream)
            .set_start_from_head(Some(false))
            .set_limit(Some(25));

        if let Some(start) = start_time {
            request = request.set_start_time(Some(start));
        }

        if let Some(end) = end_time {
            request = request.set_end_time(Some(end));
        }

        if let Some(token) = backward_token {
            request = request.set_next_token(Some(token));
        }

        let resp = request.send().await?;

        let mut events: Vec<LogEvent> = resp
            .events()
            .iter()
            .map(|e| LogEvent {
                timestamp: DateTime::from_timestamp_millis(e.timestamp().unwrap_or(0))
                    .unwrap_or_default(),
                message: e.message().unwrap_or("").to_string(),
                ingestion_time: e.ingestion_time().and_then(DateTime::from_timestamp_millis),
            })
            .collect();

        events.sort_by_key(|e| std::cmp::Reverse(e.timestamp));

        let next_backward_token = resp.next_backward_token().map(|s| s.to_string());
        let has_more = next_backward_token.is_some()
            && next_backward_token != prev_token
            && !events.is_empty();

        Ok((events, has_more, next_backward_token))
    }

    pub async fn start_query(
        &self,
        log_group_names: Vec<String>,
        query_string: String,
        start_time: i64,
        end_time: i64,
    ) -> Result<String> {
        let resp = self
            .client
            .start_query()
            .set_log_group_names(Some(log_group_names))
            .query_string(query_string)
            .start_time(start_time / 1000)
            .end_time(end_time / 1000)
            .send()
            .await?;

        Ok(resp.query_id().unwrap_or("").to_string())
    }

    pub async fn get_query_results(
        &self,
        query_id: &str,
    ) -> Result<(String, Vec<Vec<(String, String)>>)> {
        let resp = self
            .client
            .get_query_results()
            .query_id(query_id)
            .send()
            .await?;

        let status = resp
            .status()
            .map(|s| s.as_str())
            .unwrap_or("Unknown")
            .to_string();

        let results: Vec<Vec<(String, String)>> = resp
            .results()
            .iter()
            .map(|result_row| {
                result_row
                    .iter()
                    .map(|field| {
                        (
                            field.field().unwrap_or("").to_string(),
                            field.value().unwrap_or("").to_string(),
                        )
                    })
                    .collect()
            })
            .collect();

        Ok((status, results))
    }

    pub async fn list_tags_for_log_group(
        &self,
        log_group_arn: &str,
    ) -> Result<Vec<(String, String)>> {
        let resp = self
            .client
            .list_tags_for_resource()
            .resource_arn(log_group_arn)
            .send()
            .await?;

        let tags = if let Some(tag_map) = resp.tags() {
            tag_map
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        } else {
            Vec::new()
        };

        Ok(tags)
    }
}

fn log_group(group: &aws_sdk_cloudwatchlogs::types::LogGroup) -> LogGroup {
    LogGroup {
        name: group.log_group_name().unwrap_or_default().into(),
        creation_time: group
            .creation_time()
            .map(|time| DateTime::from_timestamp_millis(time).unwrap_or_default()),
        stored_bytes: group.stored_bytes(),
        retention_days: group.retention_in_days(),
        log_class: group.log_group_class().map(|class| class.as_str().into()),
        arn: group.arn().map(str::to_owned),
        log_group_arn: group.log_group_arn().map(str::to_owned),
        deletion_protection_enabled: group.deletion_protection_enabled(),
        kms_key_id: group.kms_key_id().map(str::to_owned),
        metric_filter_count: group.metric_filter_count(),
        data_protection_status: group
            .data_protection_status()
            .map(|status| status.as_str().into()),
        bearer_token_authentication_enabled: group.bearer_token_authentication_enabled(),
        retention_policy_name: group.retention_policy_name().map(str::to_owned),
        inherited_properties: group
            .inherited_properties()
            .iter()
            .map(|property| property.as_str().into())
            .collect(),
    }
}

#[cfg(test)]
mod tests;
