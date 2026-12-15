use crate::config::AwsConfig;
use crate::metrics::{MetricQuery, MetricReader, MetricWindow};
use anyhow::Result;

pub struct AlarmsClient {
    config: AwsConfig,
}

/// A single entry in an alarm's metric math definition.
#[derive(Debug, Clone)]
pub struct SubMetric {
    pub id: String,
    pub label: String,
    pub expression: Option<String>,
    pub namespace: Option<String>,
    pub metric_name: Option<String>,
    pub dimensions: Vec<(String, String)>,
    pub period: i32,
    pub stat: String,
    pub return_data: bool,
}

/// All alarm fields returned by describe_alarms, ready to be used by the term layer.
#[derive(Debug, Clone, Default)]
pub struct AlarmData {
    pub name: String,
    pub state: String,
    pub state_updated: String,
    pub description: String,
    pub metric_name: String,
    pub namespace: String,
    pub statistic: String,
    pub period: u32,
    pub comparison: String,
    pub threshold: f64,
    pub actions_enabled: bool,
    pub state_reason: String,
    pub resource: String,
    pub dimensions: String,
    pub expression: String,
    pub alarm_type: String,
    pub cross_account: String,
    pub alarm_arn: String,
    pub datapoints_to_alarm: u32,
    pub evaluation_periods: u32,
    pub treat_missing_data: String,
    pub evaluate_low_sample_percentile: String,
    /// Non-empty for metric math alarms; contains the sub-metrics and expression.
    pub sub_metrics: Vec<SubMetric>,
    pub state_transitioned: String,
    pub configuration_updated: String,
    pub evaluation_state: String,
    pub unit: String,
    pub threshold_metric_id: String,
    /// Seconds between evaluations of a high-resolution alarm; 0 when unset.
    pub evaluation_interval: u32,
    pub alarm_actions: Vec<String>,
    pub ok_actions: Vec<String>,
    pub insufficient_data_actions: Vec<String>,
    /// The rule of a composite alarm; empty for a metric alarm.
    pub alarm_rule: String,
    pub actions_suppressor: String,
    pub actions_suppressor_wait_period: Option<i32>,
    pub actions_suppressor_extension_period: Option<i32>,
    pub actions_suppressed_by: String,
    pub actions_suppressed_reason: String,
}

/// One entry of an alarm's history, newest first as the API returns them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlarmHistoryItem {
    /// `2024-01-02 03:04:05 (UTC)`.
    pub timestamp: String,
    /// `ConfigurationUpdate`, `StateUpdate` or `Action`.
    pub item_type: String,
    pub summary: String,
    /// The JSON the API keeps with the entry; empty when none.
    pub data: String,
    /// The contributor of a contributor-insights alarm; empty otherwise.
    pub contributor: String,
}

/// Parameters for a simple GetMetricStatistics call.
pub struct MetricStatsRequest<'a> {
    pub namespace: &'a str,
    pub metric_name: &'a str,
    pub statistic: &'a str,
    pub period: i32,
    pub dimensions: &'a [(String, String)],
    pub start_time: chrono::DateTime<chrono::Utc>,
    pub end_time: chrono::DateTime<chrono::Utc>,
}

impl AlarmsClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// The newest alarm history entries of `alarm`: one DescribeAlarmHistory
    /// page of up to 100.
    // shortcut: the first page only; page on when the console's older
    // history is needed.
    pub async fn alarm_history(&self, alarm: &str) -> Result<Vec<AlarmHistoryItem>> {
        let response = crate::call::bounded(
            "CloudWatch DescribeAlarmHistory",
            self.config
                .cloudwatch_client()
                .describe_alarm_history()
                .alarm_name(alarm)
                .max_records(100)
                .send(),
        )
        .await?;
        Ok(response
            .alarm_history_items()
            .iter()
            .map(|item| AlarmHistoryItem {
                timestamp: crate::time::utc(item.timestamp()),
                item_type: item
                    .history_item_type()
                    .map(|t| t.as_str().to_string())
                    .unwrap_or_default(),
                summary: item.history_summary().unwrap_or("").to_string(),
                data: item.history_data().unwrap_or("").to_string(),
                contributor: item.alarm_contributor_id().unwrap_or("").to_string(),
            })
            .collect())
    }

    /// The tags of the alarm `arn`, by key.
    pub async fn alarm_tags(&self, arn: &str) -> Result<Vec<(String, String)>> {
        let response = crate::call::bounded(
            "CloudWatch ListTagsForResource",
            self.config
                .cloudwatch_client()
                .list_tags_for_resource()
                .resource_arn(arn)
                .send(),
        )
        .await?;
        Ok(crate::tags::sorted(
            response.tags().iter().map(|tag| (tag.key(), tag.value())),
        ))
    }

    /// Every metric and composite alarm of the Region, over all
    /// DescribeAlarms pages.
    pub async fn list_alarms(&self) -> Result<Vec<AlarmData>> {
        let client = self.config.cloudwatch_client();
        let mut pages = client
            .describe_alarms()
            .max_records(100)
            .alarm_types(aws_sdk_cloudwatch::types::AlarmType::MetricAlarm)
            .alarm_types(aws_sdk_cloudwatch::types::AlarmType::CompositeAlarm)
            .into_paginator()
            .send();
        let mut alarms = Vec::new();
        while let Some(page) = pages.next().await {
            let page = page?;
            alarms.extend(page.metric_alarms().iter().map(alarm_data));
            alarms.extend(page.composite_alarms().iter().map(composite_data));
        }
        Ok(alarms)
    }
}

/// A DescribeAlarms time as the list shows it; empty when unreadable.
fn time(time: Option<&aws_smithy_types::DateTime>) -> String {
    time.and_then(|t| chrono::DateTime::from_timestamp(t.secs(), 0))
        .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

fn composite_data(alarm: &aws_sdk_cloudwatch::types::CompositeAlarm) -> AlarmData {
    AlarmData {
        name: alarm.alarm_name().unwrap_or("").into(),
        state: alarm
            .state_value()
            .map_or("INSUFFICIENT_DATA", |s| s.as_str())
            .into(),
        state_updated: time(alarm.state_updated_timestamp()),
        description: alarm.alarm_description().unwrap_or("").into(),
        actions_enabled: alarm.actions_enabled().unwrap_or(false),
        state_reason: alarm.state_reason().unwrap_or("").into(),
        alarm_type: "Composite".into(),
        alarm_arn: alarm.alarm_arn().unwrap_or("").into(),
        state_transitioned: time(alarm.state_transitioned_timestamp()),
        configuration_updated: time(alarm.alarm_configuration_updated_timestamp()),
        alarm_actions: alarm.alarm_actions().to_vec(),
        ok_actions: alarm.ok_actions().to_vec(),
        insufficient_data_actions: alarm.insufficient_data_actions().to_vec(),
        alarm_rule: alarm.alarm_rule().unwrap_or("").into(),
        actions_suppressor: alarm.actions_suppressor().unwrap_or("").into(),
        actions_suppressor_wait_period: alarm.actions_suppressor_wait_period(),
        actions_suppressor_extension_period: alarm.actions_suppressor_extension_period(),
        actions_suppressed_by: alarm
            .actions_suppressed_by()
            .map(|by| by.as_str().into())
            .unwrap_or_default(),
        actions_suppressed_reason: alarm.actions_suppressed_reason().unwrap_or("").into(),
        ..Default::default()
    }
}

fn alarm_data(alarm: &aws_sdk_cloudwatch::types::MetricAlarm) -> AlarmData {
    let name = alarm.alarm_name().unwrap_or("").to_string();
    let state = alarm
        .state_value()
        .map(|s| s.as_str())
        .unwrap_or("INSUFFICIENT_DATA")
        .to_string();
    // The API time itself: an unreadable time stays empty.
    let state_updated = alarm
        .state_updated_timestamp()
        .and_then(|t| chrono::DateTime::from_timestamp(t.secs(), 0))
        .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default();
    let description = alarm.alarm_description().unwrap_or("").to_string();
    let metric_name = alarm.metric_name().unwrap_or("").to_string();
    let namespace = alarm.namespace().unwrap_or("").to_string();
    // A percentile (`p99`) is the alarm's statistic when no standard one is set.
    let statistic = alarm
        .statistic()
        .map(|s| s.as_str())
        .or(alarm.extended_statistic())
        .unwrap_or("")
        .to_string();
    let period = alarm.period().unwrap_or(0) as u32;
    let comparison = alarm
        .comparison_operator()
        .map(|c| c.as_str())
        .unwrap_or("")
        .to_string();
    let threshold = alarm.threshold().unwrap_or(0.0);
    let actions_enabled = alarm.actions_enabled().unwrap_or(false);
    let state_reason = alarm.state_reason().unwrap_or("").to_string();
    let resource = alarm
        .dimensions()
        .iter()
        .map(|d| format!("{}={}", d.name().unwrap_or(""), d.value().unwrap_or("")))
        .collect::<Vec<_>>()
        .join(", ");
    let dimensions = resource.clone();
    let expression = if !alarm.metrics().is_empty() {
        "Expression".to_string()
    } else {
        String::new()
    };
    let alarm_type = if !alarm.metrics().is_empty() {
        "Metric math"
    } else {
        "Metric"
    }
    .to_string();
    let alarm_arn = alarm.alarm_arn().unwrap_or("").to_string();
    let datapoints_to_alarm = alarm.datapoints_to_alarm().unwrap_or(0) as u32;
    let evaluation_periods = alarm.evaluation_periods().unwrap_or(0) as u32;
    let treat_missing_data = alarm
        .treat_missing_data()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let evaluate_low_sample_percentile = alarm
        .evaluate_low_sample_count_percentile()
        .unwrap_or("")
        .to_string();

    // Extract sub-metrics for metric math alarms
    let sub_metrics: Vec<SubMetric> = alarm
        .metrics()
        .iter()
        .map(|mq| {
            let id = mq.id().unwrap_or("").to_string();
            let label = mq.label().unwrap_or("").to_string();
            let expr = mq.expression().map(|s| s.to_string());
            let (ns, mn, dims, period, stat) = if let Some(ms) = mq.metric_stat() {
                let ns = ms
                    .metric()
                    .and_then(|m| m.namespace())
                    .unwrap_or("")
                    .to_string();
                let mn = ms
                    .metric()
                    .and_then(|m| m.metric_name())
                    .unwrap_or("")
                    .to_string();
                let dims: Vec<(String, String)> = ms
                    .metric()
                    .map(|m| {
                        m.dimensions()
                            .iter()
                            .map(|d| {
                                (
                                    d.name().unwrap_or("").to_string(),
                                    d.value().unwrap_or("").to_string(),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let period = ms.period().unwrap_or(60);
                let stat = ms.stat().unwrap_or("Average").to_string();
                (Some(ns), Some(mn), dims, period, stat)
            } else {
                // Expression entry — read period directly from MetricDataQuery if set
                let period = mq.period().unwrap_or(60);
                (None, None, vec![], period, String::new())
            };
            SubMetric {
                id,
                label,
                expression: expr,
                namespace: ns,
                metric_name: mn,
                dimensions: dims,
                period,
                stat,
                return_data: mq.return_data().unwrap_or(false),
            }
        })
        .collect();

    AlarmData {
        name,
        state,
        state_updated,
        description,
        metric_name,
        namespace,
        statistic,
        period,
        comparison,
        threshold,
        actions_enabled,
        state_reason,
        resource,
        dimensions,
        expression,
        alarm_type,
        cross_account: alarm
            .metrics()
            .iter()
            .find_map(|query| query.account_id().filter(|id| !id.is_empty()))
            .unwrap_or_default()
            .to_string(),
        alarm_arn,
        datapoints_to_alarm,
        evaluation_periods,
        treat_missing_data,
        evaluate_low_sample_percentile,
        sub_metrics,
        state_transitioned: time(alarm.state_transitioned_timestamp()),
        configuration_updated: time(alarm.alarm_configuration_updated_timestamp()),
        evaluation_state: alarm
            .evaluation_state()
            .map(|state| state.as_str().into())
            .unwrap_or_default(),
        unit: alarm.unit().map(|u| u.as_str().into()).unwrap_or_default(),
        threshold_metric_id: alarm.threshold_metric_id().unwrap_or("").into(),
        evaluation_interval: alarm.evaluation_interval().unwrap_or(0).max(0) as u32,
        alarm_actions: alarm.alarm_actions().to_vec(),
        ok_actions: alarm.ok_actions().to_vec(),
        insufficient_data_actions: alarm.insufficient_data_actions().to_vec(),
        ..Default::default()
    }
}

impl AlarmsClient {
    /// Fetch the time series for a metric math alarm by calling GetMetricData with the
    /// alarm's sub-metric queries. Returns (timestamps_ms, values) for the visible expression.
    pub async fn get_metric_math_data(
        &self,
        sub_metrics: &[SubMetric],
        start_time: chrono::DateTime<chrono::Utc>,
        end_time: chrono::DateTime<chrono::Utc>,
    ) -> Result<Vec<(i64, f64)>> {
        use aws_sdk_cloudwatch::types::{Dimension, Metric, MetricDataQuery, MetricStat};

        let client = self.config.cloudwatch_client();

        // Find a representative period — prefer raw metric entries, fall back to expression entry period.
        let default_period: Option<i32> = sub_metrics
            .iter()
            .filter(|sm| sm.period > 0)
            .map(|sm| sm.period)
            .next();

        // Determine which entry should return data.
        // If no entry has return_data=true (e.g. single Metrics Insights alarm),
        // force return_data on the first expression entry.
        let visible_id: Option<String> = sub_metrics
            .iter()
            .find(|sm| sm.return_data)
            .map(|sm| sm.id.clone())
            .or_else(|| {
                sub_metrics
                    .iter()
                    .find(|sm| sm.expression.is_some())
                    .map(|sm| sm.id.clone())
            });

        // Build MetricDataQuery list from stored sub_metrics
        let queries: Vec<MetricDataQuery> = sub_metrics
            .iter()
            .filter_map(|sm| {
                let force_return = visible_id.as_deref() == Some(sm.id.as_str());
                let mut b = MetricDataQuery::builder().id(&sm.id);
                b = b.return_data(sm.return_data || force_return);
                if let Some(expr) = &sm.expression {
                    b = b.expression(expr);
                    // Both metric math and Metrics Insights expressions require period.
                    // Use the period stored on this SubMetric (read from describe_alarms),
                    // falling back to default_period from sibling entries, or sensible defaults.
                    let is_insights_query = expr.trim_start().to_uppercase().starts_with("SELECT");
                    let p = if sm.period > 0 {
                        sm.period
                    } else if is_insights_query {
                        default_period.unwrap_or(300)
                    } else {
                        default_period.unwrap_or(60)
                    };
                    b = b.period(p);
                } else if let (Some(ns), Some(mn)) = (&sm.namespace, &sm.metric_name) {
                    if ns.is_empty() || mn.is_empty() {
                        return None;
                    }
                    let mut metric_b = Metric::builder().namespace(ns).metric_name(mn);
                    for (k, v) in &sm.dimensions {
                        metric_b =
                            metric_b.dimensions(Dimension::builder().name(k).value(v).build());
                    }
                    let metric = metric_b.build();
                    let ms = MetricStat::builder()
                        .metric(metric)
                        .period(sm.period)
                        .stat(&sm.stat)
                        .build();
                    b = b.metric_stat(ms);
                } else {
                    return None;
                }
                Some(b.build())
            })
            .collect();

        if queries.is_empty() {
            return Ok(vec![]);
        }

        let mut req = client
            .get_metric_data()
            .start_time(aws_sdk_cloudwatch::primitives::DateTime::from_millis(
                start_time.timestamp_millis(),
            ))
            .end_time(aws_sdk_cloudwatch::primitives::DateTime::from_millis(
                end_time.timestamp_millis(),
            ));
        for q in queries {
            req = req.metric_data_queries(q);
        }

        let resp = req.send().await?;

        // Find the result for the visible entry
        let result = resp
            .metric_data_results()
            .iter()
            .find(|r| visible_id.as_deref() == r.id())
            .or_else(|| {
                resp.metric_data_results().iter().find(|r| {
                    sub_metrics
                        .iter()
                        .any(|sm| sm.return_data && sm.id == r.id().unwrap_or(""))
                })
            })
            .or_else(|| resp.metric_data_results().first());

        let mut data: Vec<(i64, f64)> = match result {
            Some(r) => r
                .timestamps()
                .iter()
                .zip(r.values().iter())
                .map(|(ts, val)| (ts.as_secs_f64() as i64, *val))
                .collect(),
            None => vec![],
        };
        data.sort_by_key(|(ts, _)| *ts);
        Ok(data)
    }

    pub async fn get_metric_statistics(
        &self,
        req: MetricStatsRequest<'_>,
    ) -> Result<Vec<(i64, f64)>> {
        let mut query = MetricQuery::new(
            req.namespace,
            req.metric_name,
            aws_sdk_cloudwatch::types::Statistic::from(req.statistic),
        );
        for (name, value) in req.dimensions {
            query = query.dimension(name, value);
        }
        MetricReader::new(self.config.cloudwatch_client())
            .read(
                query,
                MetricWindow {
                    start: aws_smithy_types::DateTime::from_millis(
                        req.start_time.timestamp_millis(),
                    ),
                    end: aws_smithy_types::DateTime::from_millis(req.end_time.timestamp_millis()),
                    period: req.period,
                },
            )
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_sdk_cloudwatch::types::{CompositeAlarm, MetricAlarm, MetricDataQuery, StateValue};

    #[test]
    fn a_composite_alarm_keeps_its_rule_and_actions() {
        let alarm = CompositeAlarm::builder()
            .alarm_name("roll")
            .alarm_rule("ALARM(a)")
            .state_value(StateValue::Alarm)
            .alarm_actions("arn:sns")
            .actions_suppressor("quiet")
            .actions_suppressor_wait_period(60)
            .build();
        let data = composite_data(&alarm);
        assert_eq!(data.alarm_type, "Composite");
        assert_eq!(data.alarm_rule, "ALARM(a)");
        assert_eq!(data.state, "ALARM");
        assert_eq!(data.alarm_actions, ["arn:sns"]);
        assert_eq!(data.actions_suppressor, "quiet");
        assert_eq!(data.actions_suppressor_wait_period, Some(60));
    }

    #[test]
    fn a_percentile_is_the_statistic_and_a_query_account_is_cross_account() {
        let alarm = MetricAlarm::builder()
            .alarm_name("a")
            .extended_statistic("p99")
            .ok_actions("arn:ok")
            .evaluation_interval(10)
            .metrics(
                MetricDataQuery::builder()
                    .id("m1")
                    .account_id("111122223333")
                    .build(),
            )
            .build();
        let data = alarm_data(&alarm);
        assert_eq!(data.statistic, "p99");
        assert_eq!(data.cross_account, "111122223333");
        assert_eq!(data.ok_actions, ["arn:ok"]);
        assert_eq!(data.evaluation_interval, 10);
    }
}
