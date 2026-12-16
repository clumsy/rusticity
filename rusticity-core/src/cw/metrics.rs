//! Read-only CloudWatch metrics, as the console All metrics browser lists
//! them: ListMetrics, at most [`PAGES`] pages, one row per metric and its
//! dimensions; then one metric's statistics over the last three hours with
//! GetMetricStatistics. Nothing is ever put, changed or deleted.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::{capped_pages, Capped};
use crate::text::text;
use anyhow::Result;
use aws_sdk_cloudwatch::types::{Datapoint, Dimension, Statistic};
use aws_smithy_types::DateTime;

/// The pages of ListMetrics read before a list stops: 500 metrics a page.
/// shortcut: the list holds the first 10,000 metrics; upgrade by paging on
/// demand.
const PAGES: usize = 20;
/// The period of a statistics read, in seconds.
pub const PERIOD: i32 = 300;
/// How far back a statistics read goes, in seconds.
pub const WINDOW: i64 = 3 * 3600;

/// One metric, by its namespace, name and dimensions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metric {
    /// `namespace|name|key=value,key=value`: one per metric, see [`key`].
    pub id: String,
    pub namespace: String,
    pub name: String,
    /// In the order the API returns them.
    pub dimensions: Vec<(String, String)>,
}

/// `namespace|name|key=value,key=value`: the one key of a metric.
pub fn key(namespace: &str, name: &str, dimensions: &[(String, String)]) -> String {
    let dimensions: Vec<String> = dimensions.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{namespace}|{name}|{}", dimensions.join(","))
}

impl Metric {
    /// The metric `name` of `namespace` with `dimensions`, keyed.
    pub fn new(namespace: &str, name: &str, dimensions: Vec<(String, String)>) -> Self {
        Self {
            id: key(namespace, name, &dimensions),
            namespace: namespace.to_string(),
            name: name.to_string(),
            dimensions,
        }
    }

    /// The dimensions as the console writes them: `InstanceId: i-1`.
    pub fn dimension_text(&self) -> String {
        let parts: Vec<String> = self
            .dimensions
            .iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect();
        parts.join(", ")
    }
}

/// One datapoint of a metric: every statistic of one period.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Point {
    /// Seconds since the epoch.
    pub time: i64,
    pub average: Option<f64>,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub sum: Option<f64>,
    pub samples: Option<f64>,
    /// `Percent`, `Count`, `Bytes`...; empty when not returned.
    pub unit: String,
}

/// The page of one metric.
#[derive(Debug, Clone, PartialEq)]
pub struct MetricDetail {
    pub metric: Metric,
    /// The last three hours, oldest first; the error alone when the read
    /// failed.
    pub points: std::result::Result<Vec<Point>, String>,
}

fn metric(m: &aws_sdk_cloudwatch::types::Metric) -> Metric {
    let dimensions = m
        .dimensions()
        .iter()
        .map(|d| (text(d.name()), text(d.value())))
        .collect();
    Metric::new(&text(m.namespace()), &text(m.metric_name()), dimensions)
}

fn point(d: &Datapoint) -> Option<Point> {
    Some(Point {
        time: d.timestamp()?.secs(),
        average: d.average(),
        minimum: d.minimum(),
        maximum: d.maximum(),
        sum: d.sum(),
        samples: d.sample_count(),
        unit: text(d.unit().map(|u| u.as_str())),
    })
}

pub struct MetricsClient {
    config: AwsConfig,
}

impl MetricsClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// The metrics of the Region by namespace, name and dimensions, and
    /// whether they are all of them.
    pub async fn list_metrics(&self) -> Result<Capped<Metric>> {
        let client = self.config.cloudwatch_client();
        let what = "CloudWatch ListMetrics";
        let mut read = capped_pages(what, PAGES, anyhow::Error::msg, |token| {
            let call = client.list_metrics().set_next_token(token).send();
            async move {
                let page = bounded(what, call).await?;
                let next = page
                    .next_token()
                    .filter(|t| !t.is_empty())
                    .map(String::from);
                Ok((page.metrics().iter().map(metric).collect(), next))
            }
        })
        .await?;
        read.rows.sort_by(|a, b| {
            (&a.namespace, &a.name, &a.dimensions).cmp(&(&b.namespace, &b.name, &b.dimensions))
        });
        Ok(read)
    }

    /// The page of `metric`: every statistic of each five minutes of the
    /// last three hours ending `now` (seconds since the epoch).
    pub async fn metric_details(&self, metric: &Metric, now: i64) -> Result<MetricDetail> {
        let dimensions: Vec<Dimension> = metric
            .dimensions
            .iter()
            .map(|(k, v)| Dimension::builder().name(k).value(v).build())
            .collect();
        let call = self
            .config
            .cloudwatch_client()
            .get_metric_statistics()
            .namespace(&metric.namespace)
            .metric_name(&metric.name)
            .set_dimensions(Some(dimensions))
            .statistics(Statistic::Average)
            .statistics(Statistic::Minimum)
            .statistics(Statistic::Maximum)
            .statistics(Statistic::Sum)
            .statistics(Statistic::SampleCount)
            .start_time(DateTime::from_secs(now - WINDOW))
            .end_time(DateTime::from_secs(now))
            .period(PERIOD)
            .send();
        let points = section("CloudWatch GetMetricStatistics", call)
            .await
            .map(|out| {
                let mut points: Vec<Point> = out.datapoints().iter().filter_map(point).collect();
                points.sort_by_key(|p| p.time);
                points
            });
        Ok(MetricDetail {
            metric: metric.clone(),
            points,
        })
    }
}

#[cfg(test)]
mod tests;
