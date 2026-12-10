//! The CloudWatch Logs log groups list as a tab-owned background read (see
//! `crate::inventory_read`), bounded by 30s. A read clears the list the
//! moment it starts, Esc cancels a running read, and a result is accepted
//! only for the tab and AWS context it was requested for. An entered log
//! group keeps its inline loaders: its log streams, tags and log events.
use crate::{
    app::{App, Service, ViewMode},
    async_read::ReadScope,
    keymap::{Action, Mode},
};
use rusticity_core::{AwsConfig, CloudWatchClient, LogGroup};
use std::time::Duration;

/// One DescribeLogGroups call; bounded so a hung read surfaces.
const TIMEOUT: Duration = Duration::from_secs(30);

fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:cw-log-groups")
}

/// The list is on screen: no log group is entered.
pub fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::CloudWatchLogGroups
        && app.view_mode == ViewMode::List
}

/// The groups of one DescribeLogGroups read, as the list shows them.
pub(crate) async fn fetch(config: AwsConfig) -> anyhow::Result<Vec<LogGroup>> {
    CloudWatchClient::from_config(config)
        .list_log_groups()
        .await
}

/// Clear the list and queue its read. No entered log group outlives the
/// rows it was entered from. Input-handler safe: no request is sent here.
pub fn request(app: &mut App) {
    let scope = scope(app);
    close_group(app);
    let state = &mut app.log_groups_state;
    state.inventory.request(&mut state.log_groups, scope);
}

/// Back to the list, with nothing of an entered group left.
fn close_group(app: &mut App) {
    app.view_mode = ViewMode::List;
    let state = &mut app.log_groups_state;
    state.log_streams.clear();
    state.log_events.clear();
    state.tags.items.clear();
    state.tags.reset();
}

/// The rows were read in-line by a finder open.
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.log_groups_state.inventory.mark_loaded(scope);
}

/// Why the last list read failed.
pub(crate) fn error(app: &App) -> Option<&str> {
    app.log_groups_state.inventory.error()
}

/// Esc cancels a running read; Ctrl+R and Retry read the list again.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) {
        return false;
    }
    match (app.mode, action) {
        (Mode::Normal, Action::GoBack) => {
            let state = &mut app.log_groups_state;
            state.inventory.cancel(&mut state.log_groups)
        }
        (Mode::Normal, Action::Refresh) | (Mode::ErrorModal, Action::RetryLoad) => {
            crate::inventory::dismiss_error(app);
            request(app);
            true
        }
        _ => false,
    }
}

/// Drive the list read; called for the owning tab only, visible or parked.
pub async fn poll(app: &mut App) -> bool {
    let scope = scope(app);
    let config = app.aws.config.clone();
    let state = &mut app.log_groups_state;
    match state
        .inventory
        .poll(
            &mut state.log_groups,
            &scope,
            "Log groups",
            TIMEOUT,
            move || fetch(config),
        )
        .await
    {
        Some(changed) => changed,
        None => {
            // AWS context changed: nothing entered may outlive its rows.
            close_group(app);
            true
        }
    }
}

#[cfg(test)]
mod tests;
