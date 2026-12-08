//! SQS queues root inventory as a tab-owned background read, one ListQueues
//! page at a time (see `crate::inventory_read::PagedInventory`). A page holds
//! as many queues as the table page size, and only those queues get a
//! GetQueueAttributes call. Moving past the last page read reads the next
//! one; applying the name prefix filter or Ctrl+R reads again from the first
//! page.
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    inventory_read::Page,
    keymap::{Action, Mode},
};
use rusticity_core::SqsClient;
use std::time::Duration;

/// One page is ListQueues plus a GetQueueAttributes call per queue on it;
/// a hung read still ends as a visible error, never a spinner.
const TIMEOUT: Duration = Duration::from_secs(60);

fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:sqs")
}

pub fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::SqsQueues
        && app.sqs_state.current_queue.is_none()
}

/// Clear the queues and queue a read of the first page.
pub fn request(app: &mut App) {
    let scope = scope(app);
    let state = &mut app.sqs_state;
    state.inventory.request(&mut state.queues, scope);
}

/// Enter in the filter: the prefix goes to ListQueues and the list is read
/// again from the first page.
pub(crate) fn apply_prefix(app: &mut App) {
    app.sqs_state.queue_prefix = crate::ui::sqs::queue_prefix(&app.sqs_state.queues.filter);
    request(app);
}

/// Rows were loaded in-line by a finder or bookmark open.
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    let state = &mut app.sqs_state;
    state.inventory.mark_loaded(&mut state.queues, scope);
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) {
        return false;
    }
    match (app.mode, action) {
        (Mode::Normal, Action::GoBack) => {
            let state = &mut app.sqs_state;
            state.inventory.cancel(&mut state.queues)
        }
        (Mode::Normal, Action::Refresh) | (Mode::ErrorModal, Action::RetryLoad) => {
            crate::inventory::dismiss_error(app);
            request(app);
            true
        }
        _ => false,
    }
}

/// Queue the next page once the cursor is past the queues shown.
fn queue_more(app: &mut App) -> bool {
    if !active(app) {
        return false;
    }
    let shown = crate::ui::sqs::visible_queues(app).len();
    let scope = scope(app);
    let state = &mut app.sqs_state;
    state.queues.selected >= shown && state.inventory.more(&state.queues, scope)
}

pub async fn poll(app: &mut App) -> bool {
    let changed = queue_more(app);
    let scope = scope(app);
    let config = app.aws.config.clone();
    let state = &mut app.sqs_state;
    let prefix = state.queue_prefix.clone();
    let page_size = state.queues.page_size.value() as i32;
    let fetch = move |token: Option<String>| async move {
        let (queues, next) = SqsClient::new(config)
            .list_queues_page(&prefix, page_size, token)
            .await?;
        Ok(Page {
            rows: crate::ui::sqs::queue_rows(queues),
            next,
        })
    };
    match state
        .inventory
        .poll(&mut state.queues, &scope, "SQS queues", TIMEOUT, fetch)
        .await
    {
        Some(moved) => changed | moved,
        None => {
            // AWS context changed: no entered queue may outlive its rows.
            state.current_queue = None;
            true
        }
    }
}

/// Move the cursor onto the first row of the next page when the rows shown
/// end on this page and ListQueues has more: the next poll reads that page.
/// Returns false when there is no page to move to.
pub(crate) fn step_past_end(app: &mut App) -> bool {
    let shown = crate::ui::sqs::visible_queues(app).len();
    let state = &mut app.sqs_state;
    if state.current_queue.is_some()
        || state.queues.next_token.is_none()
        || state.inventory.is_busy()
    {
        return false;
    }
    state.queues.selected = shown;
    state.queues.snap_to_page();
    true
}

#[cfg(test)]
mod tests;
