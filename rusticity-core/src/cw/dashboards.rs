//! Read-only CloudWatch dashboards, as the console Dashboards list and a
//! dashboard page show them: ListDashboards, every page; then one
//! dashboard's body with GetDashboard, read as the widgets it holds. Only
//! the body JSON is read for what a widget shows (metric names, log groups
//! of a query, alarm ARNs); nothing is ever put, changed or deleted.
use crate::call::bounded;
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};
use serde_json::Value;

/// The pages read before a list stops.
const PAGES: usize = 100;

/// One dashboard, as ListDashboards returns it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dashboard {
    pub name: String,
    /// `arn:aws:cloudwatch::123456789012:dashboard/name`, with no Region.
    pub arn: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub last_modified: String,
    /// The size of the body in bytes; None when not returned.
    pub size: Option<i64>,
}

/// One widget of a dashboard body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Widget {
    /// `metric`, `log`, `alarm`, `text`, `explorer`...
    pub kind: String,
    pub title: String,
    pub region: String,
    /// The metric names, each once, in order; an expression as written.
    pub metrics: Vec<String>,
    /// The log groups a log query reads (`SOURCE '…'`).
    pub log_groups: Vec<String>,
    /// The alarm ARNs of an alarm widget or a metric widget annotation.
    pub alarms: Vec<String>,
}

impl Widget {
    /// What the widget shows: its metric names, log groups and alarm ARNs.
    pub fn shows(&self) -> String {
        let all = self
            .metrics
            .iter()
            .chain(&self.log_groups)
            .chain(&self.alarms);
        all.map(String::as_str).collect::<Vec<_>>().join(", ")
    }
}

/// The page of one dashboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DashboardDetail {
    pub dashboard: Dashboard,
    /// The body as the API returns it.
    pub body: String,
    /// The widgets in body order; the error alone when the body is not a
    /// JSON object.
    pub widgets: std::result::Result<Vec<Widget>, String>,
    /// The Region every widget that names one agrees on; empty when none
    /// names one or they differ.
    pub default_region: String,
    /// `periodOverride` of the body: `auto` or `inherit`; empty when unset.
    pub period_override: String,
}

fn str_of(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn push_new(into: &mut Vec<String>, name: String) {
    if !name.is_empty() && !into.contains(&name) {
        into.push(name);
    }
}

/// The metric names of a `metrics` array: element 1 of each row, `.` taking
/// the name of the row before; a row that starts with an expression
/// object shows that expression.
fn metric_names(rows: &[Value]) -> Vec<String> {
    let mut names = Vec::new();
    let mut previous = String::new();
    for row in rows.iter().filter_map(Value::as_array) {
        let name = match row.first() {
            Some(Value::Object(object)) => str_of(object.get("expression")),
            _ => match row.get(1).and_then(Value::as_str) {
                Some("." | "...") => previous.clone(),
                Some(name) => name.to_string(),
                None => String::new(),
            },
        };
        previous = name.clone();
        push_new(&mut names, name);
    }
    names
}

/// The names after each `SOURCE` of a Logs Insights query, quoted with `'`
/// or `"`.
fn log_groups(query: &str) -> Vec<String> {
    let mut groups = Vec::new();
    let mut rest = query;
    while let Some(at) = rest.find("SOURCE") {
        rest = &rest[at + "SOURCE".len()..];
        let after = rest.trim_start();
        let Some(quote) = after.chars().next().filter(|c| matches!(c, '\'' | '"')) else {
            continue;
        };
        let inner = &after[1..];
        if let Some(end) = inner.find(quote) {
            push_new(&mut groups, inner[..end].to_string());
            rest = &inner[end + 1..];
        }
    }
    groups
}

fn widget(value: &Value) -> Widget {
    let properties = value.get("properties");
    let property = |key: &str| properties.and_then(|p| p.get(key));
    let mut alarms = Vec::new();
    let annotated = property("annotations").and_then(|a| a.get("alarms"));
    for list in [property("alarms"), annotated] {
        for alarm in list.and_then(Value::as_array).into_iter().flatten() {
            push_new(&mut alarms, str_of(Some(alarm)));
        }
    }
    Widget {
        kind: str_of(value.get("type")),
        title: str_of(property("title")),
        region: str_of(property("region")),
        metrics: property("metrics")
            .and_then(Value::as_array)
            .map(|rows| metric_names(rows))
            .unwrap_or_default(),
        log_groups: log_groups(&str_of(property("query"))),
        alarms,
    }
}

/// The widgets of a dashboard body, in order.
pub fn widgets(body: &str) -> std::result::Result<Vec<Widget>, String> {
    let json: Value = serde_json::from_str(body)
        .map_err(|e| format!("The dashboard body is not valid JSON: {e}"))?;
    if !json.is_object() {
        return Err("The dashboard body is not a JSON object".into());
    }
    Ok(json
        .get("widgets")
        .and_then(Value::as_array)
        .map(|list| list.iter().map(widget).collect())
        .unwrap_or_default())
}

fn entry(d: &aws_sdk_cloudwatch::types::DashboardEntry) -> Dashboard {
    Dashboard {
        name: text(d.dashboard_name()),
        arn: text(d.dashboard_arn()),
        last_modified: utc(d.last_modified()),
        size: d.size(),
    }
}

/// CloudWatch dashboards.
pub struct DashboardsClient {
    config: AwsConfig,
}

impl DashboardsClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every dashboard, by name.
    pub async fn list_dashboards(&self) -> Result<Vec<Dashboard>> {
        let client = self.config.cloudwatch_client();
        let what = "CloudWatch ListDashboards";
        let mut rows = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client.list_dashboards().set_next_token(token).send();
            async move {
                let page = bounded(what, call).await?;
                let next = page
                    .next_token()
                    .filter(|t| !t.is_empty())
                    .map(String::from);
                Ok((page.dashboard_entries().iter().map(entry).collect(), next))
            }
        })
        .await?;
        rows.sort_by(|a: &Dashboard, b| a.name.cmp(&b.name));
        Ok(rows)
    }

    /// What the widgets of the dashboard `name` show, by ARN: their alarms,
    /// then the log groups of their queries in the widget's Region. Only the
    /// body is read.
    pub async fn references(&self, name: &str) -> Result<Vec<String>> {
        let source = Dashboard {
            name: name.to_string(),
            ..Default::default()
        };
        let detail = self.dashboard_details(&source).await?;
        let config = &self.config;
        let mut arns = Vec::new();
        for widget in detail.widgets.iter().flatten() {
            arns.extend(widget.alarms.iter().cloned());
            let region = if widget.region.is_empty() {
                config.region.as_str()
            } else {
                widget.region.as_str()
            };
            for group in &widget.log_groups {
                arns.push(if group.starts_with("arn:") {
                    group.clone()
                } else {
                    crate::arn::format(config, "logs", region, &format!("log-group:{group}"))
                });
            }
        }
        let mut seen = std::collections::HashSet::new();
        arns.retain(|a| seen.insert(a.clone()));
        Ok(arns)
    }

    /// The page of the dashboard `source`: its body, read fresh. Its list
    /// fields (last update, size) are kept from the list row.
    pub async fn dashboard_details(&self, source: &Dashboard) -> Result<DashboardDetail> {
        let call = self
            .config
            .cloudwatch_client()
            .get_dashboard()
            .dashboard_name(&source.name)
            .send();
        let out = bounded("CloudWatch GetDashboard", call).await?;
        let body = text(out.dashboard_body());
        if body.is_empty() {
            return Err(anyhow!(
                "CloudWatch dashboard not found or not accessible: {}",
                source.name
            ));
        }
        let mut dashboard = source.clone();
        if let Some(arn) = out.dashboard_arn() {
            dashboard.arn = arn.to_string();
        }
        let widgets = widgets(&body);
        let mut regions: Vec<&str> = widgets
            .iter()
            .flatten()
            .map(|w| w.region.as_str())
            .filter(|r| !r.is_empty())
            .collect();
        regions.sort_unstable();
        regions.dedup();
        let default_region = match regions.as_slice() {
            [one] => one.to_string(),
            _ => String::new(),
        };
        let period_override = serde_json::from_str::<Value>(&body)
            .ok()
            .map(|b| str_of(b.get("periodOverride")))
            .unwrap_or_default();
        Ok(DashboardDetail {
            dashboard,
            body,
            widgets,
            default_region,
            period_override,
        })
    }
}

#[cfg(test)]
mod tests;
