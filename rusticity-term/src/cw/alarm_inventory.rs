//! CloudWatch alarms as tab-owned background reads (see
//! `crate::inventory_read`): the alarm list, and the chart of an entered
//! alarm. A read clears what it replaces the moment it starts, Esc cancels a
//! running read, and a result is accepted only for the tab, the alarm and the
//! AWS context it was requested for.
use crate::{
    app::{App, CloudWatchAlarmsState, Service},
    async_read::{ReadScope, ReadStatus},
    cw::Alarm,
    elb::DetailRead,
    keymap::{Action, Mode},
};
use rusticity_core::{AlarmData, AlarmsClient, MetricStatsRequest};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);
/// The time the chart covers.
const WINDOW_HOURS: i64 = 72;
/// GetMetricStatistics returns at most this many datapoints.
const MAX_DATAPOINTS: f64 = 1440.0;

fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:cw-alarms")
}

fn metrics_scope(app: &App, alarm: &str) -> ReadScope {
    ReadScope::from_app(app, format!("cw:alarm-metrics:{alarm}"))
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::CloudWatchAlarms
}

/// Clear the list (and any chart of an entered alarm) and queue a read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    let state = &mut app.alarms_state;
    state.inventory.request(&mut state.table, scope);
    state.metrics = None;
}

/// Rows were loaded in-line by a finder open.
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.alarms_state.inventory.mark_loaded(scope);
}

/// The alarm on screen was just entered: its chart starts loading now.
pub(crate) fn enter(app: &mut App) {
    let Some(name) = app.alarms_state.current_alarm.clone() else {
        return;
    };
    let scope = metrics_scope(app, &name);
    app.alarms_state.metrics = Some(DetailRead::requested(scope));
}

/// List rows of a DescribeAlarms read, by name.
pub(crate) fn alarm_rows(data: Vec<AlarmData>) -> Vec<Alarm> {
    let mut rows: Vec<Alarm> = data
        .into_iter()
        .map(|d| Alarm {
            name: d.name,
            state: d.state,
            state_updated_timestamp: d.state_updated,
            description: d.description,
            metric_name: d.metric_name,
            namespace: d.namespace,
            statistic: d.statistic,
            period: d.period,
            comparison_operator: d.comparison,
            threshold: d.threshold,
            actions_enabled: d.actions_enabled,
            state_reason: d.state_reason,
            resource: d.resource,
            dimensions: d.dimensions,
            expression: d.expression,
            alarm_type: d.alarm_type,
            cross_account: d.cross_account,
            alarm_arn: d.alarm_arn,
            datapoints_to_alarm: d.datapoints_to_alarm,
            evaluation_periods: d.evaluation_periods,
            treat_missing_data: d.treat_missing_data,
            evaluate_low_sample_percentile: d.evaluate_low_sample_percentile,
            sub_metrics: d.sub_metrics,
            state_transitioned: d.state_transitioned,
            configuration_updated: d.configuration_updated,
            evaluation_state: d.evaluation_state,
            unit: d.unit,
            threshold_metric_id: d.threshold_metric_id,
            evaluation_interval: d.evaluation_interval,
            alarm_actions: d.alarm_actions,
            ok_actions: d.ok_actions,
            insufficient_data_actions: d.insufficient_data_actions,
            alarm_rule: d.alarm_rule,
            actions_suppressor: d.actions_suppressor,
            actions_suppressor_wait_period: d.actions_suppressor_wait_period,
            actions_suppressor_extension_period: d.actions_suppressor_extension_period,
            actions_suppressed_by: d.actions_suppressed_by,
            actions_suppressed_reason: d.actions_suppressed_reason,
        })
        .collect();
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    rows
}

impl CloudWatchAlarmsState {
    /// The list read, or the chart read of an entered alarm once its row is
    /// on hand.
    pub(crate) fn load_status(&self) -> ReadStatus {
        let list = self.inventory.status(&self.table);
        match (&self.current_alarm, &self.metrics) {
            (Some(_), Some(metrics)) if list.is_ready() => metrics.status(),
            _ => list,
        }
    }
}

/// Status of the chart read of the entered alarm.
pub(crate) fn metrics_status(state: &CloudWatchAlarmsState) -> ReadStatus {
    state
        .metrics
        .as_ref()
        .map_or(ReadStatus::Idle, DetailRead::status)
}

pub(crate) fn metrics_error(state: &CloudWatchAlarmsState) -> Option<&str> {
    state.metrics.as_ref()?.error()
}

/// The chart datapoints of the entered alarm, once read.
pub(crate) fn metric_data(state: &CloudWatchAlarmsState) -> Option<&[(i64, f64)]> {
    state.metrics.as_ref()?.detail().map(|data| data.as_slice())
}

/// Ctrl+R reads the list again (and then the chart of an entered alarm). Esc
/// cancels a running read; with nothing to cancel it goes back.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) {
        return false;
    }
    match (app.mode, action) {
        (Mode::Normal, Action::GoBack) => {
            let state = &mut app.alarms_state;
            if state.inventory.cancel(&mut state.table) {
                return true;
            }
            match state.metrics.as_mut() {
                Some(read) if state.current_alarm.is_some() && read.is_busy() => {
                    read.cancel();
                    true
                }
                _ => false,
            }
        }
        (Mode::Normal, Action::Refresh) | (Mode::ErrorModal, Action::RetryLoad) => {
            crate::inventory::dismiss_error(app);
            request(app);
            true
        }
        _ => false,
    }
}

/// Drive the list read, then the chart read of an entered alarm.
pub async fn poll(app: &mut App) -> bool {
    let list = poll_list(app).await;
    poll_metrics(app).await || list
}

async fn poll_list(app: &mut App) -> bool {
    let scope = scope(app);
    let config = app.aws.config.clone();
    let state = &mut app.alarms_state;
    let fetch = move || async move {
        AlarmsClient::new(config)
            .list_alarms()
            .await
            .map(alarm_rows)
    };
    match state
        .inventory
        .poll(
            &mut state.table,
            &scope,
            "CloudWatch alarms",
            TIMEOUT,
            fetch,
        )
        .await
    {
        Some(changed) => changed,
        None => {
            // AWS context changed: no entered alarm may outlive its rows.
            state.current_alarm = None;
            state.metrics = None;
            state.tabs.clear();
            true
        }
    }
}

/// Keep the chart read on the entered alarm. Returns whether that changed
/// the page, and the alarm row and scope to drive the read for.
fn track_metrics(app: &mut App) -> (bool, Option<(ReadScope, Alarm)>) {
    let state = &mut app.alarms_state;
    let Some(name) = state.current_alarm.clone() else {
        // No alarm entered: no chart outlives it.
        return (state.metrics.take().is_some(), None);
    };
    let Some(alarm) = state.table.items.iter().find(|a| a.name == name).cloned() else {
        // The list is reading again or no longer has the alarm: the chart
        // waits for a fresh row.
        return (state.metrics.take().is_some(), None);
    };
    let scope = metrics_scope(app, &name);
    let state = &mut app.alarms_state;
    if state
        .metrics
        .as_ref()
        .is_some_and(|read| read.matches_scope(&scope))
    {
        return (false, Some((scope, alarm)));
    }
    // Entered another alarm on this tab, or the list was read again.
    state.metrics = Some(DetailRead::requested(scope.clone()));
    (true, Some((scope, alarm)))
}

async fn poll_metrics(app: &mut App) -> bool {
    let (changed, target) = track_metrics(app);
    let Some((scope, alarm)) = target else {
        return changed;
    };
    let config = app.aws.config.clone();
    let read = app.alarms_state.metrics.as_mut().unwrap();
    let (moved, _) = read
        .drive(&scope, "Alarm metrics read failed", move || async move {
            match tokio::time::timeout(TIMEOUT, read_metrics(AlarmsClient::new(config), alarm))
                .await
            {
                Ok(result) => result.map(Box::new).map_err(|e| format!("{e:#}")),
                Err(_) => Err(format!(
                    "Alarm metrics read timed out after {}s",
                    TIMEOUT.as_secs()
                )),
            }
        })
        .await;
    changed | moved
}

/// The datapoints of the alarm metric over the chart window: GetMetricData
/// for a metric math alarm, GetMetricStatistics for a single metric. An
/// alarm with neither has nothing to chart.
async fn read_metrics(client: AlarmsClient, alarm: Alarm) -> anyhow::Result<Vec<(i64, f64)>> {
    let end_time = chrono::Utc::now();
    let start_time = end_time - chrono::TimeDelta::hours(WINDOW_HOURS);
    if !alarm.sub_metrics.is_empty() {
        return client
            .get_metric_math_data(&alarm.sub_metrics, start_time, end_time)
            .await;
    }
    if alarm.statistic.is_empty() || alarm.metric_name.is_empty() || alarm.namespace.is_empty() {
        return Ok(Vec::new());
    }
    let dimensions = dimensions(&alarm.dimensions);
    client
        .get_metric_statistics(MetricStatsRequest {
            namespace: &alarm.namespace,
            metric_name: &alarm.metric_name,
            statistic: &alarm.statistic,
            period: chart_period(alarm.period),
            dimensions: &dimensions,
            start_time,
            end_time,
        })
        .await
}

/// `Key=Value, Key2=Value2` as the list shows dimensions, back to pairs.
fn dimensions(text: &str) -> Vec<(String, String)> {
    text.split(',')
        .filter_map(|pair| {
            let (key, value) = pair.trim().split_once('=')?;
            let key = key.trim();
            (!key.is_empty()).then(|| (key.to_string(), value.trim().to_string()))
        })
        .collect()
}

/// The smallest standard period that keeps the window within the datapoint
/// limit, and never finer than the alarm period.
fn chart_period(alarm_period: u32) -> i32 {
    let window = (WINDOW_HOURS * 3600) as f64;
    let min_period = (window / MAX_DATAPOINTS).ceil() as u32;
    [60u32, 300, 900, 3600, 86400]
        .into_iter()
        .find(|&p| p >= min_period)
        .unwrap_or(3600)
        .max(alarm_period) as i32
}

#[cfg(test)]
mod tests;
