//! The Metrics tab of one bucket: its Storage Class Analysis and request
//! metrics configurations. The CloudWatch charts are not read.
use super::{part, Part};
use aws_sdk_s3::operation::{
    list_bucket_analytics_configurations::ListBucketAnalyticsConfigurationsError,
    list_bucket_metrics_configurations::ListBucketMetricsConfigurationsError,
};
use aws_sdk_s3::types::{AnalyticsFilter, MetricsFilter};
use aws_sdk_s3::Client;

/// One Storage Class Analysis configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnalyticsConfig {
    pub name: String,
    /// `Entire bucket`, `Prefix: logs/`, `Tag: k=v` or `Prefix and tags`.
    pub scope: String,
    /// `s3://bucket/prefix` the analysis is exported to; empty without export.
    pub export: String,
}

/// One request metrics configuration (a filter).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RequestMetricsConfig {
    pub name: String,
    pub scope: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metrics {
    pub analytics: Part<Vec<AnalyticsConfig>>,
    pub request_metrics: Part<Vec<RequestMetricsConfig>>,
}

fn analytics_scope(filter: Option<&AnalyticsFilter>) -> String {
    match filter {
        None => "Entire bucket".into(),
        Some(f) => match (f.as_prefix(), f.as_tag(), f.is_and()) {
            (Ok(prefix), ..) => format!("Prefix: {prefix}"),
            (_, Ok(tag), _) => format!("Tag: {}={}", tag.key(), tag.value()),
            (.., true) => "Prefix and tags".into(),
            _ => "Entire bucket".into(),
        },
    }
}

fn metrics_scope(filter: Option<&MetricsFilter>) -> String {
    match filter {
        None => "Entire bucket".into(),
        Some(f) => match (
            f.as_prefix(),
            f.as_tag(),
            f.as_access_point_arn(),
            f.is_and(),
        ) {
            (Ok(prefix), ..) => format!("Prefix: {prefix}"),
            (_, Ok(tag), ..) => format!("Tag: {}={}", tag.key(), tag.value()),
            (_, _, Ok(arn), _) => format!("Access point: {arn}"),
            (.., true) => "Prefix and tags".into(),
            _ => "Entire bucket".into(),
        },
    }
}

pub(super) async fn read(client: &Client, bucket: &str) -> Metrics {
    let analytics = async {
        let mut configs = Vec::new();
        let mut token = None;
        loop {
            let page = client
                .list_bucket_analytics_configurations()
                .bucket(bucket)
                .set_continuation_token(token)
                .send()
                .await?;
            configs.extend(page.analytics_configuration_list().iter().map(|c| {
                let export = c
                    .storage_class_analysis()
                    .and_then(|s| s.data_export())
                    .and_then(|d| d.destination())
                    .and_then(|d| d.s3_bucket_destination())
                    .map(|d| {
                        let name = d.bucket().rsplit(':').next().unwrap_or_default();
                        format!("s3://{name}/{}", d.prefix().unwrap_or_default())
                    })
                    .unwrap_or_default();
                AnalyticsConfig {
                    name: c.id().to_string(),
                    scope: analytics_scope(c.filter()),
                    export,
                }
            }));
            match page.next_continuation_token() {
                Some(next) if page.is_truncated() == Some(true) => token = Some(next.to_string()),
                _ => break,
            }
        }
        Ok::<_, aws_sdk_s3::error::SdkError<ListBucketAnalyticsConfigurationsError>>(configs)
    };
    let analytics = part(&[], Vec::new, analytics, |c| c);
    let request_metrics = async {
        let mut configs = Vec::new();
        let mut token = None;
        loop {
            let page = client
                .list_bucket_metrics_configurations()
                .bucket(bucket)
                .set_continuation_token(token)
                .send()
                .await?;
            configs.extend(page.metrics_configuration_list().iter().map(|c| {
                RequestMetricsConfig {
                    name: c.id().to_string(),
                    scope: metrics_scope(c.filter()),
                }
            }));
            match page.next_continuation_token() {
                Some(next) if page.is_truncated() == Some(true) => token = Some(next.to_string()),
                _ => break,
            }
        }
        Ok::<_, aws_sdk_s3::error::SdkError<ListBucketMetricsConfigurationsError>>(configs)
    };
    let request_metrics = part(&[], Vec::new, request_metrics, |c| c);
    let (analytics, request_metrics) = tokio::join!(analytics, request_metrics);
    Metrics {
        analytics,
        request_metrics,
    }
}
