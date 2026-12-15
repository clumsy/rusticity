//! The tabs of an entered EFS file system that need their own read
//! (Monitoring, File system policy, Access points, Network and Replication),
//! each a background read owned by its tab. Metered size and Tags show the
//! fresh list row.
//!
//! Showing such a tab clears it and reads it; leaving the tab or the file
//! system drops the read with what it filled. Esc cancels a running read,
//! Ctrl+R reads the list and the tab on screen again, and a result is
//! accepted only for the file system, the tab and the AWS context it was
//! requested for.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    elb::DetailRead,
    keymap::{Action, Mode},
    ui::efs::{DetailTab, State},
};
use rusticity_core::{
    efs::{EfsAccessPoint, EfsLifecycle, EfsMonitoringData, EfsMountTarget},
    EfsClient,
};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Metrics,
    Policy,
    AccessPoints,
    MountTargets,
    Replication,
    Lifecycle,
}

/// What one tab read returned.
#[derive(Debug)]
pub(crate) enum TabData {
    Metrics(Box<EfsMonitoringData>),
    /// `None`: no policy is attached.
    Policy(Option<String>),
    AccessPoints(Vec<EfsAccessPoint>),
    MountTargets(Vec<EfsMountTarget>),
    /// `None`: the file system is not replicated.
    Replication(Option<String>),
    Lifecycle(EfsLifecycle),
}

/// The file system and the read of the tab on screen, if it has one.
fn shown(state: &State) -> Option<(String, Kind)> {
    let id = state.current_file_system.clone()?;
    let kind = match state.detail_tab {
        DetailTab::Monitoring => Kind::Metrics,
        DetailTab::FileSystemPolicy => Kind::Policy,
        DetailTab::AccessPoints => Kind::AccessPoints,
        DetailTab::Network => Kind::MountTargets,
        DetailTab::Replication => Kind::Replication,
        DetailTab::LifecycleManagement => Kind::Lifecycle,
        DetailTab::MeteredSize | DetailTab::Tags => return None,
    };
    Some((id, kind))
}

fn scope(app: &App, id: &str, kind: Kind) -> ReadScope {
    ReadScope::from_app(app, format!("efs:{id}:{kind:?}"))
}

pub fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::EfsFileSystems
        && app.efs_state.current_file_system.is_some()
}

/// Drop every tab read and what it filled.
fn clear(state: &mut State) {
    state.tab_read = None;
    state.access_points.items.clear();
    state.access_points.reset();
    state.mount_targets.items.clear();
    state.mount_targets.reset();
    state.policy_document.clear();
    state.policy_scroll = 0;
    state.replication_document.clear();
    state.lifecycle = None;
    state.clear_metrics();
    state.monitoring_scroll = 0;
}

/// Clear the tab on screen and queue its read. Input-handler safe: the
/// tab changed, the page was entered, or what the read covers changed.
pub(crate) fn show(app: &mut App) {
    request(app);
}

fn request(app: &mut App) {
    clear(&mut app.efs_state);
    if let Some((id, kind)) = shown(&app.efs_state) {
        let scope = scope(app, &id, kind);
        app.efs_state.tab_read = Some(DetailRead::requested(scope));
    }
}

/// Status of the read of the tab on screen, if it has one.
pub(crate) fn tab_status(state: &State) -> Option<ReadStatus> {
    shown(state)?;
    Some(
        state
            .tab_read
            .as_ref()
            .map_or(ReadStatus::Idle, DetailRead::status),
    )
}

pub(crate) fn tab_error(state: &State) -> Option<&str> {
    state.tab_read.as_ref()?.error()
}

/// Status bar label of the tab read.
pub(crate) fn label(state: &State) -> &'static str {
    match shown(state).map(|(_, kind)| kind) {
        Some(Kind::Metrics) => "metrics",
        Some(Kind::Policy) => "file system policy",
        Some(Kind::AccessPoints) => "access points",
        Some(Kind::MountTargets) => "mount targets",
        Some(Kind::Replication) => "replication",
        Some(Kind::Lifecycle) => "lifecycle management",
        None => "file systems",
    }
}

/// A Monitoring read is queued or running.
pub(crate) fn metrics_busy(state: &State) -> bool {
    matches!(shown(state), Some((_, Kind::Metrics)))
        && state.tab_read.as_ref().is_some_and(DetailRead::is_busy)
}

/// Esc cancels a running read on the page (the tab, else the list read
/// again by Ctrl+R); with nothing to cancel it goes back. Ctrl+R reads the
/// list and the tab on screen again.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) || app.mode != Mode::Normal {
        return false;
    }
    match action {
        Action::GoBack => {
            let state = &mut app.efs_state;
            let on_tab = shown(state).is_some();
            match state.tab_read.as_mut() {
                Some(read) if on_tab && read.is_busy() => {
                    read.cancel();
                    true
                }
                _ => state.inventory.cancel(&mut state.file_systems),
            }
        }
        Action::Refresh => {
            crate::efs::inventory::request(app);
            request(app);
            true
        }
        _ => false,
    }
}

/// Keep the read on the tab on screen and drive it; called for the owning
/// tab only.
pub async fn poll(app: &mut App) -> bool {
    let Some((id, kind)) = shown(&app.efs_state) else {
        // No tab read on screen: nothing it filled outlives it.
        if app.efs_state.tab_read.is_some() {
            clear(&mut app.efs_state);
            return true;
        }
        return false;
    };
    let scope = scope(app, &id, kind);
    let mut changed = false;
    if !app
        .efs_state
        .tab_read
        .as_ref()
        .is_some_and(|read| read.matches_scope(&scope))
    {
        // Another tab or file system on this page, or the AWS context moved.
        request(app);
        changed = true;
    }
    let config = app.aws.config.clone();
    let read = app.efs_state.tab_read.as_mut().unwrap();
    let (moved, arrived) = read
        .drive(&scope, "File system read failed", move || async move {
            match tokio::time::timeout(TIMEOUT, read_tab(EfsClient::new(config), id, kind)).await {
                Ok(result) => result.map(Box::new).map_err(|e| format!("{e:#}")),
                Err(_) => Err(format!(
                    "File system read timed out after {}s",
                    TIMEOUT.as_secs()
                )),
            }
        })
        .await;
    if arrived {
        fill(&mut app.efs_state);
    }
    changed | moved
}

async fn read_tab(client: EfsClient, id: String, kind: Kind) -> anyhow::Result<TabData> {
    Ok(match kind {
        Kind::Metrics => TabData::Metrics(Box::new(client.get_monitoring_metrics(&id).await?)),
        Kind::Policy => TabData::Policy(client.get_file_system_policy(&id).await?),
        Kind::AccessPoints => TabData::AccessPoints(client.describe_access_points(&id).await?),
        Kind::MountTargets => TabData::MountTargets(client.describe_mount_targets(&id).await?),
        Kind::Replication => TabData::Replication(client.get_replication(&id).await?),
        Kind::Lifecycle => TabData::Lifecycle(client.get_lifecycle(&id).await?),
    })
}

/// Put a fresh result where its tab shows it.
fn fill(state: &mut State) {
    let Some(data) = state.tab_read.as_ref().and_then(DetailRead::detail) else {
        return;
    };
    match data {
        TabData::Metrics(m) => {
            let m = (**m).clone();
            state.metric_throughput_utilization = m.throughput_utilization;
            state.metric_iops_data_write = m.iops_data_write;
            state.metric_iops_data_read = m.iops_data_read;
            state.metric_iops_metadata = m.iops_metadata;
            state.metric_throughput_data_write = m.throughput_data_write;
            state.metric_throughput_data_read = m.throughput_data_read;
            state.metric_throughput_metadata = m.throughput_metadata;
            state.metric_iops_utilization = m.iops_utilization;
            state.metric_client_connections = m.client_connections;
            state.metric_storage_standard = m.storage_standard;
            state.metric_storage_ia = m.storage_ia;
            state.metric_storage_archive = m.storage_archive;
        }
        TabData::Policy(policy) => state.policy_document = policy.clone().unwrap_or_default(),
        TabData::AccessPoints(rows) => state.access_points.items = rows.clone().into(),
        TabData::MountTargets(rows) => state.mount_targets.items = rows.clone().into(),
        TabData::Replication(doc) => state.replication_document = doc.clone().unwrap_or_default(),
        TabData::Lifecycle(rules) => state.lifecycle = Some(rules.clone()),
    }
}

/// The tab on screen as a finished read returned `data`.
#[cfg(test)]
pub(crate) fn seed(app: &mut App, data: TabData) {
    let (id, kind) = shown(&app.efs_state).expect("a tab with a read");
    let scope = scope(app, &id, kind);
    app.efs_state.tab_read = Some(DetailRead::ready(scope, data));
    fill(&mut app.efs_state);
}

#[cfg(test)]
mod tests;
