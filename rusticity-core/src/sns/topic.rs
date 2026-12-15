//! The tabs of an SNS topic page besides Subscriptions: GetTopicAttributes
//! for its details, access policy and encryption, and ListTagsForResource
//! for its tags and GetDataProtectionPolicy for its data protection policy,
//! read at once, each on its own. Read-only.
use super::SnsClient;
use anyhow::Result;
use std::collections::HashMap;

/// What GetTopicAttributes returns that the page shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TopicAttributes {
    pub display_name: String,
    /// The account that owns the topic.
    pub owner: String,
    /// The access policy, as pretty JSON when it parses; empty when the
    /// topic has none.
    pub policy: String,
    /// `KmsMasterKeyId` as set: an alias, a key ID or a key ARN; empty when
    /// the topic is not encrypted.
    pub kms_key: String,
    /// FIFO topics only: whether content-based deduplication is on.
    pub content_based_deduplication: Option<bool>,
    /// The HTTP/S delivery policy as set on the topic (`DeliveryPolicy`), as
    /// pretty JSON when it parses; empty when the topic has none.
    pub delivery_policy: String,
    /// One entry per protocol that has any delivery status logging set.
    pub delivery_logging: Vec<DeliveryLogging>,
}

/// The delivery status logging of one protocol.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeliveryLogging {
    /// The console's name of the protocol, e.g. `HTTP/S`.
    pub protocol: &'static str,
    pub success_role: String,
    /// Percent of successful deliveries logged; empty when not set.
    pub success_sample_rate: String,
    pub failure_role: String,
}

/// The attribute prefix and the console's name of each protocol.
const LOGGING_PROTOCOLS: [(&str, &str); 5] = [
    ("HTTP", "HTTP/S"),
    ("Lambda", "AWS Lambda"),
    ("SQS", "Amazon SQS"),
    ("Application", "Platform application endpoint"),
    ("Firehose", "Amazon Data Firehose"),
];

impl TopicAttributes {
    fn from_map(attributes: &HashMap<String, String>) -> Self {
        let text = |key: &str| attributes.get(key).cloned().unwrap_or_default();
        let fifo = attributes.get("FifoTopic").is_some_and(|v| v == "true");
        Self {
            display_name: text("DisplayName"),
            owner: text("Owner"),
            policy: pretty(&text("Policy")),
            kms_key: text("KmsMasterKeyId"),
            content_based_deduplication: fifo.then(|| {
                attributes
                    .get("ContentBasedDeduplication")
                    .is_some_and(|v| v == "true")
            }),
            delivery_policy: pretty(&text("DeliveryPolicy")),
            delivery_logging: LOGGING_PROTOCOLS
                .iter()
                .map(|(prefix, protocol)| DeliveryLogging {
                    protocol,
                    success_role: text(&format!("{prefix}SuccessFeedbackRoleArn")),
                    success_sample_rate: text(&format!("{prefix}SuccessFeedbackSampleRate")),
                    failure_role: text(&format!("{prefix}FailureFeedbackRoleArn")),
                })
                .filter(|row| {
                    !(row.success_role.is_empty()
                        && row.success_sample_rate.is_empty()
                        && row.failure_role.is_empty())
                })
                .collect(),
        }
    }
}

/// What the page reads: each part on its own, so one failure never empties
/// the other.
#[derive(Debug, Clone)]
pub struct TopicDetail {
    pub attributes: std::result::Result<TopicAttributes, String>,
    pub tags: std::result::Result<Vec<(String, String)>, String>,
    /// The data protection policy as pretty JSON; empty when the topic has
    /// none.
    pub data_protection: std::result::Result<String, String>,
}

/// Both parts read empty: a starting point for fixtures.
impl Default for TopicDetail {
    fn default() -> Self {
        Self {
            attributes: Ok(TopicAttributes::default()),
            tags: Ok(Vec::new()),
            data_protection: Ok(String::new()),
        }
    }
}

/// `document` indented, or as it is when it is not JSON.
fn pretty(document: &str) -> String {
    serde_json::from_str::<serde_json::Value>(document)
        .ok()
        .and_then(|json| serde_json::to_string_pretty(&json).ok())
        .unwrap_or_else(|| document.to_string())
}

impl SnsClient {
    /// The attributes and tags of `topic_arn`, read at once. The ARN is
    /// checked against the active account and Region before any request.
    pub async fn topic_details(&self, topic_arn: &str) -> Result<TopicDetail> {
        self.validate_topic_target(topic_arn)?;
        let client = self.config.sns_client();
        let (attributes, tags, data_protection) = tokio::join!(
            crate::call::section(
                "SNS GetTopicAttributes",
                client.get_topic_attributes().topic_arn(topic_arn).send(),
            ),
            crate::call::section(
                "SNS ListTagsForResource",
                client
                    .list_tags_for_resource()
                    .resource_arn(topic_arn)
                    .send(),
            ),
            crate::call::section(
                "SNS GetDataProtectionPolicy",
                client
                    .get_data_protection_policy()
                    .resource_arn(topic_arn)
                    .send(),
            ),
        );
        Ok(TopicDetail {
            attributes: attributes.map(|out| {
                out.attributes()
                    .map(TopicAttributes::from_map)
                    .unwrap_or_default()
            }),
            tags: tags.map(|out| {
                out.tags()
                    .iter()
                    .map(|tag| (tag.key().to_string(), tag.value().to_string()))
                    .collect()
            }),
            data_protection: data_protection
                .map(|out| pretty(out.data_protection_policy().unwrap_or_default())),
        })
    }
}

#[cfg(test)]
mod tests;
