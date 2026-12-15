use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LogGroup {
    pub name: String,
    pub creation_time: Option<DateTime<Utc>>,
    pub stored_bytes: Option<i64>,
    pub retention_days: Option<i32>,
    pub log_class: Option<String>,
    pub arn: Option<String>,
    pub log_group_arn: Option<String>,
    pub deletion_protection_enabled: Option<bool>,
    /// The KMS key that encrypts the log data, if one is set.
    #[serde(default)]
    pub kms_key_id: Option<String>,
    #[serde(default)]
    pub metric_filter_count: Option<i32>,
    /// The data protection status, as the API names it (`ACTIVATED`).
    #[serde(default)]
    pub data_protection_status: Option<String>,
    #[serde(default)]
    pub bearer_token_authentication_enabled: Option<bool>,
    #[serde(default)]
    pub retention_policy_name: Option<String>,
    /// Properties inherited from account-level policies, as the API names them.
    #[serde(default)]
    pub inherited_properties: Vec<String>,
}

/// One metric filter of a log group, as the Metric filters tab shows it.
/// A filter with several metric transformations joins them with `, `.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetricFilter {
    pub name: String,
    pub pattern: String,
    pub metric_namespace: String,
    pub metric_name: String,
    pub metric_value: String,
    pub default_value: Option<String>,
    pub unit: String,
    /// `name=value`, joined with `, `.
    pub dimensions: String,
    pub created: Option<DateTime<Utc>>,
}

/// One subscription filter of a log group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubscriptionFilter {
    pub name: String,
    pub destination_arn: String,
    pub role_arn: String,
    pub pattern: String,
    /// `Random` or `ByLogStream`, as the API names it.
    pub distribution: String,
    pub created: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LogStream {
    pub name: String,
    pub creation_time: Option<DateTime<Utc>>,
    pub last_event_time: Option<DateTime<Utc>>,
    #[serde(default)]
    pub first_event_time: Option<DateTime<Utc>>,
    #[serde(default)]
    pub last_ingestion_time: Option<DateTime<Utc>>,
    #[serde(default)]
    pub arn: Option<String>,
    #[serde(default)]
    pub upload_sequence_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEvent {
    pub timestamp: DateTime<Utc>,
    pub message: String,
    pub ingestion_time: Option<DateTime<Utc>>,
}
