//! The tabs of an SNS topic page besides Subscriptions: GetTopicAttributes
//! for its details, access policy and encryption, and ListTagsForResource
//! for its tags, read at once, each on its own. Read-only.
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
}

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
        }
    }
}

/// What the page reads: each part on its own, so one failure never empties
/// the other.
#[derive(Debug, Clone)]
pub struct TopicDetail {
    pub attributes: std::result::Result<TopicAttributes, String>,
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

/// Both parts read empty: a starting point for fixtures.
impl Default for TopicDetail {
    fn default() -> Self {
        Self {
            attributes: Ok(TopicAttributes::default()),
            tags: Ok(Vec::new()),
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
        let (attributes, tags) = tokio::join!(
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
        })
    }
}

#[cfg(test)]
mod tests;
