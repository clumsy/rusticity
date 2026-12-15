//! Reads of an entered Lambda function: its configuration (the Code and
//! Configuration tabs and the application), and the Versions and Aliases
//! tables and the Monitor charts, each a background read owned by its tab.
//!
//! Entering a function, version or alias queues a fresh configuration read
//! for it. Showing a table or the charts (entering its tab, or going back to
//! it from a version or an alias) drops the table and chart reads with their
//! rows and queues a fresh one. Esc cancels a busy read, Ctrl+R reads the
//! page again, and a result is accepted only for the function, version and
//! AWS context it was requested for. Nothing older is shown while a read
//! runs or after it fails.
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
use rusticity_core::{
    lambda::{LambdaFunctionDetail, Statistic},
    LambdaClient,
};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);

/// The reads of the entered function; embedded at `app.lambda_state.detail`.
#[derive(Default)]
pub struct Reads {
    /// The configuration of the function, version or alias on screen.
    config: Option<DetailRead<LambdaFunctionDetail>>,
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

/// The version or alias on screen; `None` is the function (`$LATEST`).
fn qualifier(state: &State) -> Option<&str> {
    state
        .current_alias
        .as_deref()
        .or(state.current_version.as_deref())
}

fn config_scope(app: &App) -> ReadScope {
    let state = &app.lambda_state;
    let function = state.current_function.as_deref().unwrap_or_default();
    let qualifier = qualifier(state).unwrap_or("$LATEST");
    ReadScope::from_app(app, format!("lambda:{function}:config:{qualifier}"))
}

/// The fresh configuration of the function, version or alias on screen.
pub(crate) fn config(state: &State) -> Option<&LambdaFunctionDetail> {
    state.detail.config.as_ref()?.detail()
}

/// Status and error of the configuration read.
pub(crate) fn config_status(state: &State) -> (ReadStatus, Option<&str>) {
    match &state.detail.config {
        Some(read) => (read.status(), read.error()),
        None => (ReadStatus::Idle, None),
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
    clear_tabs(state);
}

fn clear_tabs(state: &mut State) {
    clear(&mut state.version_table);
    clear(&mut state.alias_table);
    state.clear_metrics();
    state.layer_selected = 0;
    state.config_scroll = 0;
    state.layer_expanded = None;
}

/// The open tab changed: drop the table and chart reads and queue the one
/// it shows. The configuration read stays.
pub(crate) fn show(app: &mut App) {
    let state = &mut app.lambda_state;
    let config = state.detail.config.take();
    close(state);
    app.lambda_state.detail.config = config;
    if let Some(kind) = shown(&app.lambda_state) {
        request(app, kind);
    }
}

/// A function, version or alias was entered or left for another: queue a
/// fresh read of its configuration, with nothing older on screen.
pub(crate) fn enter(app: &mut App) {
    let scope = config_scope(app);
    let state = &mut app.lambda_state;
    state.layer_selected = 0;
    state.config_scroll = 0;
    state.layer_expanded = None;
    state.detail.config = Some(DetailRead::requested(scope));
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

/// Status of the table or chart read the open tab shows, if it shows one.
pub(crate) fn tab_status(state: &State) -> Option<ReadStatus> {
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

/// Tab indicator status of an entered function: loading while any of its
/// reads on screen runs, failed when one failed, else ready.
pub(crate) fn status(state: &State) -> Option<ReadStatus> {
    state.current_function.as_ref()?;
    let config = config_status(state).0;
    let reads = [Some(config), tab_status(state)];
    let reads = reads.iter().flatten();
    if let Some(loading) = reads
        .clone()
        .find(|s| matches!(s, ReadStatus::Loading { .. }))
    {
        return Some(*loading);
    }
    if reads.clone().any(|s| *s == ReadStatus::Failed) {
        return Some(ReadStatus::Failed);
    }
    Some(tab_status(state).unwrap_or(config))
}

/// Error of the table or chart read the open tab shows.
pub(crate) fn error(state: &State) -> Option<&str> {
    match shown(state)? {
        Kind::Versions => state.detail.versions.error(),
        Kind::Aliases => state.detail.aliases.error(),
        Kind::Metrics => state.detail.metrics.as_ref()?.error(),
    }
}

/// Status bar label of the read the open view shows.
pub(crate) fn label(state: &State) -> &'static str {
    let tab_busy = tab_status(state).is_some_and(|s| matches!(s, ReadStatus::Loading { .. }));
    match shown(state) {
        Some(Kind::Versions) if tab_busy => "versions",
        Some(Kind::Aliases) if tab_busy => "aliases",
        Some(Kind::Metrics) if tab_busy => "metrics",
        _ if state.current_function.is_some() => "function configuration",
        _ => "Lambda functions",
    }
}

pub(crate) fn metrics_busy(state: &State) -> bool {
    state
        .detail
        .metrics
        .as_ref()
        .is_some_and(DetailRead::is_busy)
}

/// Esc cancels a busy read on screen and Ctrl+R reads the page again: its
/// configuration and the table or charts of its tab. Everything else is
/// left to the function view.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) || app.mode != Mode::Normal {
        return false;
    }
    let kind = shown(&app.lambda_state);
    match action {
        Action::GoBack => {
            let state = &mut app.lambda_state;
            let tab = kind.is_some_and(|kind| cancel(state, kind));
            let config = match state.detail.config.as_mut() {
                Some(read) if read.is_busy() => {
                    read.cancel();
                    true
                }
                _ => false,
            };
            tab || config
        }
        Action::Refresh => {
            enter(app);
            if let Some(kind) = kind {
                request(app, kind);
            }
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

/// Drive the configuration read of the page on screen.
async fn poll_config(app: &mut App) -> bool {
    let scope = config_scope(app);
    let state = &app.lambda_state;
    let Some(function) = state.current_function.clone() else {
        return false;
    };
    let Some(read) = state.detail.config.as_ref() else {
        return false;
    };
    if !read.matches_scope(&scope) {
        // Another function, version, alias or AWS context: never shown.
        app.lambda_state.detail.config = None;
        return true;
    }
    let arn = state
        .table
        .items
        .iter()
        .find(|f| f.name == function)
        .map(|f| f.arn.clone())
        .unwrap_or_default();
    let qualifier = qualifier(state).map(str::to_owned);
    let alias = state.current_alias.is_some();
    let config = app.aws.config.clone();
    let read = app.lambda_state.detail.config.as_mut().unwrap();
    let (moved, _) = read
        .drive(&scope, "Function read failed", move || async move {
            LambdaClient::new(config)
                .function_details(&function, &arn, qualifier.as_deref(), alias)
                .await
                .map(Box::new)
                .map_err(|e| format!("{e:#}"))
        })
        .await;
    moved
}

/// Drive the reads of the entered function; called by the tab runtime for
/// the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    let Some(function) = app.lambda_state.current_function.clone() else {
        return false;
    };
    let mut changed = poll_config(app).await;
    let version = app.lambda_state.current_version.clone();
    let config = app.aws.config.clone();
    let versions = scope(app, Kind::Versions);
    let aliases = scope(app, Kind::Aliases);
    let metrics = scope(app, Kind::Metrics);
    let state = &mut app.lambda_state;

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
            runtime: v.runtime,
            code_size: v.code_size,
            code_sha256: v.code_sha256,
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
            arn: a.arn,
            revision_id: a.revision_id,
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
