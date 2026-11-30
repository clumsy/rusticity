//! Reads of an entered Lambda function: the Versions and Aliases tables and
//! the Monitor charts, each a background read owned by its tab.
//!
//! Showing one of them (entering its tab, or going back to it from a version
//! or an alias) drops every read of the function with its rows and queues a
//! fresh read. Esc cancels a busy read, Ctrl+R reads again, and a result is
//! accepted only for the function, version and AWS context it was requested
//! for. Nothing older is shown while a read runs or after it fails.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    elb::DetailRead,
    inventory_read::OwnedInventory,
    keymap::{Action, Mode},
    lambda::{Alias, Version},
    table::TableState,
    ui::lambda::{DetailTab, State},
};
use rusticity_core::{lambda::Statistic, LambdaClient};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);

/// The reads of the entered function; embedded at `app.lambda_state.detail`.
#[derive(Default)]
pub struct Reads {
    versions: OwnedInventory<Version>,
    aliases: OwnedInventory<Alias>,
    metrics: Option<DetailRead<Metrics>>,
}

/// Every Monitor chart series of a function or version.
#[derive(Clone, Default)]
pub(crate) struct Metrics {
    invocations: Vec<(i64, f64)>,
    duration_min: Vec<(i64, f64)>,
    duration_avg: Vec<(i64, f64)>,
    duration_max: Vec<(i64, f64)>,
    errors: Vec<(i64, f64)>,
    success_rate: Vec<(i64, f64)>,
    throttles: Vec<(i64, f64)>,
    concurrent_executions: Vec<(i64, f64)>,
    recursive_invocations_dropped: Vec<(i64, f64)>,
    async_event_age_min: Vec<(i64, f64)>,
    async_event_age_avg: Vec<(i64, f64)>,
    async_event_age_max: Vec<(i64, f64)>,
    async_events_received: Vec<(i64, f64)>,
    async_events_dropped: Vec<(i64, f64)>,
    destination_delivery_failures: Vec<(i64, f64)>,
    dead_letter_errors: Vec<(i64, f64)>,
    iterator_age: Vec<(i64, f64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Versions,
    Aliases,
    Metrics,
}

/// The read the open view shows: the Versions or Aliases tab of the
/// function, the Aliases table on the Configuration tab of a version, or the
/// Monitor charts of the function or version. An alias page shows the rows
/// its Aliases tab read and owns no read of its own.
fn shown(state: &State) -> Option<Kind> {
    if state.current_function.is_none() || state.current_alias.is_some() {
        return None;
    }
    let version = state.current_version.is_some();
    match state.detail_tab {
        DetailTab::Monitor => Some(Kind::Metrics),
        DetailTab::Configuration if version => Some(Kind::Aliases),
        DetailTab::Versions if !version => Some(Kind::Versions),
        DetailTab::Aliases if !version => Some(Kind::Aliases),
        _ => None,
    }
}

fn scope(app: &App, kind: Kind) -> ReadScope {
    let state = &app.lambda_state;
    let function = state.current_function.as_deref().unwrap_or_default();
    let resource = match kind {
        Kind::Versions => format!("lambda:{function}:versions"),
        Kind::Aliases => format!("lambda:{function}:aliases"),
        Kind::Metrics => format!(
            "lambda:{function}:metrics:{}",
            state.current_version.as_deref().unwrap_or("$LATEST")
        ),
    };
    ReadScope::from_app(app, resource)
}

/// True on an entered function.
pub fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::LambdaFunctions
        && app.lambda_state.current_function.is_some()
}

/// Drop every read of the function and the rows and charts it filled.
pub(crate) fn close(state: &mut State) {
    state.detail = Reads::default();
    clear(&mut state.version_table);
    clear(&mut state.alias_table);
    state.clear_metrics();
}

/// The open view changed: drop every read and queue the one it shows.
pub(crate) fn show(app: &mut App) {
    close(&mut app.lambda_state);
    if let Some(kind) = shown(&app.lambda_state) {
        request(app, kind);
    }
}

fn request(app: &mut App, kind: Kind) {
    let scope = scope(app, kind);
    let state = &mut app.lambda_state;
    match kind {
        Kind::Versions => state
            .detail
            .versions
            .request(&mut state.version_table, scope),
        Kind::Aliases => state.detail.aliases.request(&mut state.alias_table, scope),
        Kind::Metrics => {
            state.clear_metrics();
            state.detail.metrics = Some(DetailRead::requested(scope));
        }
    }
}

fn clear<T>(table: &mut TableState<T>) {
    table.items.clear();
    table.reset();
}

/// Status of the read the open view shows, if it shows one.
pub(crate) fn status(state: &State) -> Option<ReadStatus> {
    Some(match shown(state)? {
        Kind::Versions => state.detail.versions.status(&state.version_table),
        Kind::Aliases => state.detail.aliases.status(&state.alias_table),
        Kind::Metrics => state
            .detail
            .metrics
            .as_ref()
            .map_or(ReadStatus::Idle, DetailRead::status),
    })
}

/// Error of the read the open view shows.
pub(crate) fn error(state: &State) -> Option<&str> {
    match shown(state)? {
        Kind::Versions => state.detail.versions.error(),
        Kind::Aliases => state.detail.aliases.error(),
        Kind::Metrics => state.detail.metrics.as_ref()?.error(),
    }
}

/// Status bar label of the read the open view shows.
pub(crate) fn label(state: &State) -> &'static str {
    match shown(state) {
        Some(Kind::Versions) => "versions",
        Some(Kind::Aliases) => "aliases",
        Some(Kind::Metrics) => "metrics",
        None => "Lambda functions",
    }
}

pub(crate) fn metrics_busy(state: &State) -> bool {
    state
        .detail
        .metrics
        .as_ref()
        .is_some_and(DetailRead::is_busy)
}

/// Esc cancels the shown read while it is busy and Ctrl+R reads it again.
/// Everything else is left to the function view.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) || app.mode != Mode::Normal {
        return false;
    }
    let Some(kind) = shown(&app.lambda_state) else {
        return false;
    };
    match action {
        Action::GoBack => cancel(&mut app.lambda_state, kind),
        Action::Refresh => {
            request(app, kind);
            true
        }
        _ => false,
    }
}

fn cancel(state: &mut State, kind: Kind) -> bool {
    match kind {
        Kind::Versions => state.detail.versions.cancel(&mut state.version_table),
        Kind::Aliases => state.detail.aliases.cancel(&mut state.alias_table),
        Kind::Metrics => match state.detail.metrics.as_mut() {
            Some(read) if read.is_busy() => {
                read.cancel();
                true
            }
            _ => false,
        },
    }
}

/// Drive the reads of the entered function; called by the tab runtime for
/// the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    let Some(function) = app.lambda_state.current_function.clone() else {
        return false;
    };
    let version = app.lambda_state.current_version.clone();
    let config = app.aws.config.clone();
    let versions = scope(app, Kind::Versions);
    let aliases = scope(app, Kind::Aliases);
    let metrics = scope(app, Kind::Metrics);
    let state = &mut app.lambda_state;
    let mut changed = false;

    let (read_config, name) = (config.clone(), function.clone());
    changed |= state
        .detail
        .versions
        .poll(
            &mut state.version_table,
            &versions,
            "Versions",
            TIMEOUT,
            move || async move {
                LambdaClient::new(read_config)
                    .list_versions(&name)
                    .await
                    .map(version_rows)
            },
        )
        .await
        .unwrap_or(true);

    let (read_config, name) = (config.clone(), function.clone());
    changed |= state
        .detail
        .aliases
        .poll(
            &mut state.alias_table,
            &aliases,
            "Aliases",
            TIMEOUT,
            move || async move {
                LambdaClient::new(read_config)
                    .list_aliases(&name)
                    .await
                    .map(alias_rows)
            },
        )
        .await
        .unwrap_or(true);

    // A read for another function, version or AWS context never shows.
    if state
        .detail
        .metrics
        .as_ref()
        .is_some_and(|read| !read.matches_scope(&metrics))
    {
        state.detail.metrics = None;
        state.clear_metrics();
        changed = true;
    }
    let mut fresh = None;
    if let Some(read) = state.detail.metrics.as_mut() {
        let (moved, arrived) = read
            .drive(&metrics, "Metrics read failed", move || async move {
                match tokio::time::timeout(
                    TIMEOUT,
                    read_metrics(LambdaClient::new(config), &function, version.as_deref()),
                )
                .await
                {
                    Ok(result) => result.map(Box::new).map_err(|e| format!("{e:#}")),
                    Err(_) => Err(format!(
                        "Metrics read timed out after {}s",
                        TIMEOUT.as_secs()
                    )),
                }
            })
            .await;
        changed |= moved;
        if arrived {
            fresh = Some(read.detail().cloned().unwrap_or_default());
        }
    }
    if let Some(metrics) = fresh {
        fill(state, metrics);
    }
    changed
}

/// Newest version first, as the console lists them.
fn version_rows(versions: Vec<rusticity_core::lambda::LambdaVersion>) -> Vec<Version> {
    let mut rows: Vec<Version> = versions
        .into_iter()
        .map(|v| Version {
            version: v.version,
            aliases: v.aliases,
            description: v.description,
            last_modified: v.last_modified,
            architecture: v.architecture,
        })
        .collect();
    rows.sort_by_key(|v| std::cmp::Reverse(v.version.parse::<i32>().unwrap_or(0)));
    rows
}

fn alias_rows(aliases: Vec<rusticity_core::lambda::LambdaAlias>) -> Vec<Alias> {
    let mut rows: Vec<Alias> = aliases
        .into_iter()
        .map(|a| Alias {
            name: a.name,
            versions: a.versions,
            description: a.description,
        })
        .collect();
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    rows
}

/// The Invocations chart of a version reads its `Resource` dimension; the
/// other charts read the function.
async fn read_metrics(
    client: LambdaClient,
    function: &str,
    version: Option<&str>,
) -> anyhow::Result<Metrics> {
    let resource = version.map(|v| format!("{function}:{v}"));
    let invocations = client
        .get_invocations_metric(function, resource.as_deref())
        .await?;
    let errors = client.get_errors_metric(function).await?;
    Ok(Metrics {
        success_rate: success_rate(&invocations, &errors),
        invocations,
        errors,
        duration_min: client
            .get_duration_metric(function, Statistic::Minimum)
            .await?,
        duration_avg: client
            .get_duration_metric(function, Statistic::Average)
            .await?,
        duration_max: client
            .get_duration_metric(function, Statistic::Maximum)
            .await?,
        throttles: client.get_throttles_metric(function).await?,
        concurrent_executions: client.get_concurrent_executions_metric(function).await?,
        recursive_invocations_dropped: client
            .get_recursive_invocations_dropped_metric(function)
            .await?,
        async_event_age_min: client
            .get_async_event_age_metric(function, Statistic::Minimum)
            .await?,
        async_event_age_avg: client
            .get_async_event_age_metric(function, Statistic::Average)
            .await?,
        async_event_age_max: client
            .get_async_event_age_metric(function, Statistic::Maximum)
            .await?,
        async_events_received: client.get_async_events_received_metric(function).await?,
        async_events_dropped: client.get_async_events_dropped_metric(function).await?,
        destination_delivery_failures: client
            .get_destination_delivery_failures_metric(function)
            .await?,
        dead_letter_errors: client.get_dead_letter_errors_metric(function).await?,
        iterator_age: client.get_iterator_age_metric(function).await?,
    })
}

/// Percent of invocations without an error, for each period that has both.
fn success_rate(invocations: &[(i64, f64)], errors: &[(i64, f64)]) -> Vec<(i64, f64)> {
    errors
        .iter()
        .filter_map(|&(timestamp, error_count)| {
            let (_, invocation_count) = invocations.iter().find(|(ts, _)| *ts == timestamp)?;
            let max = error_count.max(*invocation_count);
            (max > 0.0).then_some((timestamp, 100.0 - 100.0 * error_count / max))
        })
        .collect()
}

fn fill(state: &mut State, m: Metrics) {
    state.metric_data_invocations = m.invocations;
    state.metric_data_duration_min = m.duration_min;
    state.metric_data_duration_avg = m.duration_avg;
    state.metric_data_duration_max = m.duration_max;
    state.metric_data_errors = m.errors;
    state.metric_data_success_rate = m.success_rate;
    state.metric_data_throttles = m.throttles;
    state.metric_data_concurrent_executions = m.concurrent_executions;
    state.metric_data_recursive_invocations_dropped = m.recursive_invocations_dropped;
    state.metric_data_async_event_age_min = m.async_event_age_min;
    state.metric_data_async_event_age_avg = m.async_event_age_avg;
    state.metric_data_async_event_age_max = m.async_event_age_max;
    state.metric_data_async_events_received = m.async_events_received;
    state.metric_data_async_events_dropped = m.async_events_dropped;
    state.metric_data_destination_delivery_failures = m.destination_delivery_failures;
    state.metric_data_dead_letter_errors = m.dead_letter_errors;
    state.metric_data_iterator_age = m.iterator_age;
}

#[cfg(test)]
mod tests;
