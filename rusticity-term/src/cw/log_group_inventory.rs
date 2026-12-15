//! The CloudWatch Logs log groups list as a tab-owned background read, one
//! DescribeLogGroups page of up to 50 groups at a time (see
//! `crate::inventory_read::PagedInventory`), each bounded by 30s. Moving past
//! the last group read reads the next page; Enter in the filter sends its
//! name prefix, and it or Ctrl+R reads again from the first page. A read from the first page clears the list the moment it starts,
//! Esc cancels a running read, and a result is accepted only for the tab and
//! AWS context it was requested for. An entered log group keeps its inline
//! loaders: its log streams, tags and log events.
use crate::{
    app::{filtered_log_groups, App, Service, ViewMode},
    async_read::ReadScope,
    inventory_read::Page,
    keymap::{Action, Mode},
};
use rusticity_core::CloudWatchClient;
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

/// Clear the list and queue a read of the first page. No entered log group
/// outlives the rows it was entered from. Input-handler safe: no request is
/// sent here.
pub fn request(app: &mut App) {
    let scope = scope(app);
    close_group(app);
    let state = &mut app.log_groups_state;
    state.inventory.request(&mut state.log_groups, scope);
}

/// Enter in the filter: its text outside `column:value` terms goes to
/// DescribeLogGroups as the name prefix and the list is read again from the
/// first page; with no such text, every group is.
pub(crate) fn apply_prefix(app: &mut App) {
    let state = &mut app.log_groups_state;
    state.name_prefix = crate::ui::cw::logs::name_prefix(&state.log_groups.filter);
    // A search of its own, no longer the one group a finder opened.
    state.exact_match = false;
    request(app);
}

/// Back to the list, with nothing of an entered group left.
fn close_group(app: &mut App) {
    app.view_mode = ViewMode::List;
    let state = &mut app.log_groups_state;
    state.log_streams.clear();
    state.log_events.clear();
    state.tags.items.clear();
    state.tags.reset();
    state.filters.clear();
}

/// The rows were read in-line by a finder open, with no page after them.
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    let state = &mut app.log_groups_state;
    state.inventory.mark_loaded(&mut state.log_groups, scope);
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

/// Queue the next page once the cursor is past the groups shown.
fn queue_more(app: &mut App) -> bool {
    if !active(app) {
        return false;
    }
    let shown = filtered_log_groups(app).len();
    let scope = scope(app);
    let state = &mut app.log_groups_state;
    state.log_groups.selected >= shown && state.inventory.more(&state.log_groups, scope)
}

/// Move the cursor onto the first row after the groups shown when
/// DescribeLogGroups has another page: the next poll reads it. Returns false
/// when there is no page to move to.
pub(crate) fn step_past_end(app: &mut App) -> bool {
    let shown = filtered_log_groups(app).len();
    let state = &mut app.log_groups_state;
    if app.view_mode != ViewMode::List
        || state.log_groups.next_token.is_none()
        || state.inventory.is_busy()
    {
        return false;
    }
    state.log_groups.selected = shown;
    state.log_groups.expanded_item = None;
    state.log_groups.snap_to_page();
    true
}

/// Read the next page once the cursor moves past the groups read, then
/// drive the read; called for the owning tab only, visible or parked.
pub async fn poll(app: &mut App) -> bool {
    let changed = queue_more(app);
    let scope = scope(app);
    let config = app.aws.config.clone();
    let prefix = app.log_groups_state.name_prefix.clone();
    let fetch = move |token: Option<String>| async move {
        let (rows, next) = CloudWatchClient::from_config(config)
            .list_log_groups_page(&prefix, token)
            .await?;
        Ok(Page { rows, next })
    };
    let state = &mut app.log_groups_state;
    match state
        .inventory
        .poll(&mut state.log_groups, &scope, "Log groups", TIMEOUT, fetch)
        .await
    {
        Some(moved) => changed | moved,
        None => {
            // AWS context changed: nothing entered may outlive its rows.
            close_group(app);
            true
        }
    }
}

#[cfg(test)]
mod tests;
