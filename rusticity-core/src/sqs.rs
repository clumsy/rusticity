use crate::config::AwsConfig;
use crate::metrics::{MetricQuery, MetricReader};
use anyhow::Result;
use aws_sdk_cloudwatch::types::Statistic;

#[derive(Clone, Debug)]
pub struct SqsQueue {
    pub name: String,
    pub url: String,
    pub queue_type: String,
    pub created_timestamp: String,
    pub messages_available: String,
    pub messages_in_flight: String,
    pub encryption: String,
    pub content_based_deduplication: String,
    pub last_modified_timestamp: String,
    pub visibility_timeout: String,
    pub message_retention_period: String,
    pub maximum_message_size: String,
    pub delivery_delay: String,
    pub receive_message_wait_time: String,
    pub high_throughput_fifo: String,
    pub deduplication_scope: String,
    pub fifo_throughput_limit: String,
    pub dead_letter_queue: String,
    pub messages_delayed: String,
    pub redrive_allow_policy: String,
    pub redrive_policy: String,
    /// The access policy JSON; empty when the queue has none.
    pub policy: String,
    /// `KmsDataKeyReusePeriodSeconds`, in seconds; empty when not returned.
    pub kms_data_key_reuse_period: String,
}

#[derive(Clone, Debug)]
pub struct LambdaTrigger {
    pub uuid: String,
    pub arn: String,
    pub status: String,
    pub last_modified: String,
}

#[derive(Clone, Debug)]
pub struct EventBridgePipe {
    pub name: String,
    pub status: String,
    pub target: String,
    pub last_modified: String,
}

#[derive(Clone, Debug)]
pub struct QueueTag {
    pub key: String,
    pub value: String,
}

/// An epoch time in seconds or milliseconds (the API example uses
/// milliseconds) as `YYYY-MM-DD HH:MM:SS (UTC)`; empty when unset.
fn epoch_time(value: i64) -> String {
    let time = if value > 100_000_000_000 {
        chrono::DateTime::from_timestamp_millis(value)
    } else {
        chrono::DateTime::from_timestamp(value, 0)
    };
    time.filter(|_| value > 0)
        .map(|dt| format!("{} (UTC)", dt.format("%Y-%m-%d %H:%M:%S")))
        .unwrap_or_default()
}

/// One message move (dead-letter queue redrive) task.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MessageMoveTask {
    pub task_handle: String,
    pub started: String,
    pub status: String,
    /// Empty when the API gives no total to move.
    pub percent: String,
    pub destination: String,
    pub messages_moved: i64,
    /// `None` when the API gives no total to move.
    pub messages_to_move: Option<i64>,
    pub failure_reason: String,
}

/// An SNS subscription that delivers to a queue.
#[derive(Clone, Debug, PartialEq)]
pub struct QueueSubscription {
    pub subscription_arn: String,
    pub topic_arn: String,
}

pub struct SqsClient {
    config: AwsConfig,
}

impl SqsClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    pub async fn list_lambda_triggers(&self, queue_arn: &str) -> Result<Vec<LambdaTrigger>> {
        let lambda_client = self.config.lambda_client();

        let response = lambda_client
            .list_event_source_mappings()
            .event_source_arn(queue_arn)
            .send()
            .await?;

        let mut triggers = Vec::new();
        if let Some(mappings) = response.event_source_mappings {
            for mapping in mappings {
                triggers.push(LambdaTrigger {
                    uuid: mapping.uuid.unwrap_or_default(),
                    arn: mapping.function_arn.unwrap_or_default(),
                    status: mapping
                        .state
                        .map(|s| s.as_str().to_string())
                        .unwrap_or_else(|| "Unknown".to_string()),
                    last_modified: mapping
                        .last_modified
                        .map(|dt| dt.secs().to_string())
                        .unwrap_or_default(),
                });
            }
        }

        Ok(triggers)
    }

    /// Every queue whose name starts with `prefix`, over all ListQueues
    /// pages, with its attributes.
    pub async fn list_queues(&self, prefix: &str) -> Result<Vec<SqsQueue>> {
        let mut queues = Vec::new();
        let mut token = None;
        loop {
            let (page, next) = self.list_queues_page(prefix, 1000, token).await?;
            queues.extend(page);
            match next {
                Some(next) => token = Some(next),
                None => break,
            }
        }
        queues.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(queues)
    }

    /// One ListQueues page of at most `max_results` queues whose name starts
    /// with `prefix`, from `next_token` (none: the first page), with the
    /// attributes of those queues only, and the token of the next page.
    pub async fn list_queues_page(
        &self,
        prefix: &str,
        max_results: i32,
        next_token: Option<String>,
    ) -> Result<(Vec<SqsQueue>, Option<String>)> {
        let client = self.config.sqs_client();

        let mut request = client
            .list_queues()
            .max_results(max_results.clamp(1, 1000))
            .set_next_token(next_token);
        if !prefix.is_empty() {
            request = request.queue_name_prefix(prefix);
        }

        let response = request.send().await?;
        let next = response.next_token.clone().filter(|t| !t.is_empty());
        let mut queues = Vec::new();

        if let Some(urls) = response.queue_urls {
            for url in urls {
                let attrs_response = client
                    .get_queue_attributes()
                    .queue_url(&url)
                    .attribute_names(aws_sdk_sqs::types::QueueAttributeName::All)
                    .send()
                    .await?;

                let attrs = attrs_response.attributes.unwrap_or_default();

                let name = url.split('/').next_back().unwrap_or(&url).to_string();
                let queue_type = if name.ends_with(".fifo") {
                    "FIFO".to_string()
                } else {
                    "Standard".to_string()
                };

                queues.push(SqsQueue {
                    name,
                    url: url.clone(),
                    queue_type,
                    created_timestamp: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::CreatedTimestamp)
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    messages_available: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::ApproximateNumberOfMessages)
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "0".to_string()),
                    messages_in_flight: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::ApproximateNumberOfMessagesNotVisible)
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "0".to_string()),
                    encryption: if let Some(kms_key) = attrs.get(&aws_sdk_sqs::types::QueueAttributeName::KmsMasterKeyId) {
                        if kms_key.is_empty() {
                            "SSE-SQS".to_string()
                        } else {
                            "SSE-KMS".to_string()
                        }
                    } else if attrs.contains_key(&aws_sdk_sqs::types::QueueAttributeName::SqsManagedSseEnabled) {
                        "SSE-SQS".to_string()
                    } else {
                        "-".to_string()
                    },
                    content_based_deduplication: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::ContentBasedDeduplication)
                        .map(|v| if v == "true" { "Enabled" } else { "Disabled" })
                        .unwrap_or("Disabled")
                        .to_string(),
                    last_modified_timestamp: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::LastModifiedTimestamp)
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    visibility_timeout: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::VisibilityTimeout)
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    message_retention_period: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::MessageRetentionPeriod)
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    maximum_message_size: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::MaximumMessageSize)
                        .map(|v| format!("{} bytes", v))
                        .unwrap_or_default(),
                    delivery_delay: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::DelaySeconds)
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    receive_message_wait_time: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::ReceiveMessageWaitTimeSeconds)
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    high_throughput_fifo: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::FifoThroughputLimit)
                        .map(|v| if v == "perMessageGroupId" { "Disabled" } else { "Enabled" })
                        .unwrap_or("-")
                        .to_string(),
                    deduplication_scope: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::DeduplicationScope)
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "-".to_string()),
                    fifo_throughput_limit: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::FifoThroughputLimit)
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "-".to_string()),
                    dead_letter_queue: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::RedrivePolicy)
                        .and_then(|policy| {
                            // Parse JSON to extract deadLetterTargetArn
                            serde_json::from_str::<serde_json::Value>(policy)
                                .ok()
                                .and_then(|v| v.get("deadLetterTargetArn").and_then(|arn| arn.as_str()).map(|s| {
                                    // Extract queue name from ARN
                                    s.split(':').next_back().unwrap_or(s).to_string()
                                }))
                        })
                        .unwrap_or_else(|| "-".to_string()),
                    messages_delayed: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::ApproximateNumberOfMessagesDelayed)
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "0".to_string()),
                    redrive_allow_policy: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::RedriveAllowPolicy)
                        .map(|policy| {
                            // Parse JSON to extract redrivePermission
                            serde_json::from_str::<serde_json::Value>(policy)
                                .ok()
                                .and_then(|v| v.get("redrivePermission").and_then(|p| p.as_str()).map(String::from))
                                .unwrap_or_else(|| policy.to_string())
                        })
                        .unwrap_or_else(|| "-".to_string()),
                    redrive_policy: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::RedrivePolicy)
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "".to_string()),
                    policy: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::Policy)
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    kms_data_key_reuse_period: attrs
                        .get(&aws_sdk_sqs::types::QueueAttributeName::KmsDataKeyReusePeriodSeconds)
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                });
            }
        }

        queues.sort_by(|a, b| a.name.cmp(&b.name));
        Ok((queues, next))
    }

    /// The most recent message move tasks (up to 10, newest first) whose
    /// source is the queue `queue_arn`. A failed read is an error, never an
    /// empty list.
    pub async fn list_message_move_tasks(&self, queue_arn: &str) -> Result<Vec<MessageMoveTask>> {
        let response = self
            .config
            .sqs_client()
            .list_message_move_tasks()
            .source_arn(queue_arn)
            .max_results(10)
            .send()
            .await?;
        Ok(response
            .results()
            .iter()
            .map(|task| {
                let moved = task.approximate_number_of_messages_moved();
                let percent = task
                    .approximate_number_of_messages_to_move()
                    .filter(|total| *total > 0)
                    .map(|total| format!("{}%", moved * 100 / total))
                    .unwrap_or_default();
                MessageMoveTask {
                    task_handle: task.task_handle().unwrap_or_default().to_string(),
                    started: epoch_time(task.started_timestamp()),
                    status: task.status().unwrap_or_default().to_string(),
                    percent,
                    destination: task.destination_arn().unwrap_or_default().to_string(),
                    messages_moved: moved,
                    messages_to_move: task.approximate_number_of_messages_to_move(),
                    failure_reason: task.failure_reason().unwrap_or_default().to_string(),
                }
            })
            .collect())
    }

    /// The SNS subscriptions in `region` that deliver to the queue
    /// `queue_arn`, over every ListSubscriptions page.
    pub async fn list_queue_subscriptions(
        &self,
        queue_arn: &str,
        region: &str,
    ) -> Result<Vec<QueueSubscription>> {
        let client = self.config.in_region(region).sns_client();
        let mut pages = client.list_subscriptions().into_paginator().send();
        let mut rows = Vec::new();
        while let Some(page) = pages.next().await {
            rows.extend(
                page?
                    .subscriptions()
                    .iter()
                    .filter(|s| s.protocol() == Some("sqs") && s.endpoint() == Some(queue_arn))
                    .map(|s| QueueSubscription {
                        subscription_arn: s.subscription_arn().unwrap_or_default().to_string(),
                        topic_arn: s.topic_arn().unwrap_or_default().to_string(),
                    }),
            );
        }
        rows.sort_by(|a, b| a.subscription_arn.cmp(&b.subscription_arn));
        Ok(rows)
    }

    pub async fn get_queue_arn(&self, queue_url: &str) -> Result<String> {
        let client = self.config.sqs_client();

        let response = client
            .get_queue_attributes()
            .queue_url(queue_url)
            .attribute_names(aws_sdk_sqs::types::QueueAttributeName::QueueArn)
            .send()
            .await?;

        let arn = response
            .attributes()
            .and_then(|attrs| attrs.get(&aws_sdk_sqs::types::QueueAttributeName::QueueArn))
            .map(|v| v.to_string())
            .unwrap_or_default();

        Ok(arn)
    }

    pub async fn list_pipes(&self, queue_arn: &str) -> Result<Vec<EventBridgePipe>> {
        let pipes_client = self.config.pipes_client();

        let response = pipes_client
            .list_pipes()
            .source_prefix(queue_arn)
            .send()
            .await?;

        let mut pipes = Vec::new();
        if let Some(pipe_list) = response.pipes {
            for pipe in pipe_list {
                pipes.push(EventBridgePipe {
                    name: pipe.name.unwrap_or_default(),
                    status: pipe
                        .current_state
                        .map(|s| s.as_str().to_string())
                        .unwrap_or_default(),
                    target: pipe.target.unwrap_or_default(),
                    last_modified: pipe
                        .last_modified_time
                        .map(|dt| dt.secs().to_string())
                        .unwrap_or_default(),
                });
            }
        }

        Ok(pipes)
    }

    pub async fn list_tags(&self, queue_arn: &str) -> Result<Vec<QueueTag>> {
        let client = self.config.sqs_client();

        let response = client.list_queue_tags().queue_url(queue_arn).send().await?;

        let mut tags = Vec::new();
        if let Some(tag_map) = response.tags {
            for (key, value) in tag_map {
                tags.push(QueueTag { key, value });
            }
        }

        Ok(tags)
    }

    pub async fn get_queue_metrics(&self, queue_name: &str) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new(
            "AWS/SQS",
            "ApproximateAgeOfOldestMessage",
            Statistic::Maximum,
        )
        .dimension("QueueName", queue_name);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 60)
            .await
    }

    pub async fn get_queue_delayed_metrics(&self, queue_name: &str) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new(
            "AWS/SQS",
            "ApproximateNumberOfMessagesDelayed",
            Statistic::Average,
        )
        .dimension("QueueName", queue_name);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 60)
            .await
    }

    pub async fn get_queue_not_visible_metrics(&self, queue_name: &str) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new(
            "AWS/SQS",
            "ApproximateNumberOfMessagesNotVisible",
            Statistic::Average,
        )
        .dimension("QueueName", queue_name);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 60)
            .await
    }

    pub async fn get_queue_visible_metrics(&self, queue_name: &str) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new(
            "AWS/SQS",
            "ApproximateNumberOfMessagesVisible",
            Statistic::Average,
        )
        .dimension("QueueName", queue_name);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 60)
            .await
    }

    pub async fn get_queue_empty_receives_metrics(
        &self,
        queue_name: &str,
    ) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new("AWS/SQS", "NumberOfEmptyReceives", Statistic::Sum)
            .dimension("QueueName", queue_name);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 60)
            .await
    }

    pub async fn get_queue_messages_deleted_metrics(
        &self,
        queue_name: &str,
    ) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new("AWS/SQS", "NumberOfMessagesDeleted", Statistic::Sum)
            .dimension("QueueName", queue_name);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 60)
            .await
    }

    pub async fn get_queue_messages_received_metrics(
        &self,
        queue_name: &str,
    ) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new("AWS/SQS", "NumberOfMessagesReceived", Statistic::Sum)
            .dimension("QueueName", queue_name);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 60)
            .await
    }

    pub async fn get_queue_messages_sent_metrics(
        &self,
        queue_name: &str,
    ) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new("AWS/SQS", "NumberOfMessagesSent", Statistic::Sum)
            .dimension("QueueName", queue_name);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 60)
            .await
    }

    pub async fn get_queue_sent_message_size_metrics(
        &self,
        queue_name: &str,
    ) -> Result<Vec<(i64, f64)>> {
        let query = MetricQuery::new("AWS/SQS", "SentMessageSize", Statistic::Average)
            .dimension("QueueName", queue_name);
        MetricReader::new(self.config.cloudwatch_client())
            .recent(query, 60)
            .await
    }
}

#[cfg(test)]
mod tests;
