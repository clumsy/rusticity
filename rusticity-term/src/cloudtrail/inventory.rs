//! CloudTrail Event history as a tab-owned background read, one LookupEvents
//! page at a time (see `crate::inventory_read::PagedInventory`). Moving past
//! the last page read reads the next one; applying the event name filter or
//! Ctrl+R reads again from the first page.
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    cloudtrail::{history::EventLookup, CloudTrailEvent},
    inventory_read::Page,
    keymap::{Action, Mode},
};
use rusticity_core::cloudtrail::{Lookup, ResourceHistory, PAGE};
use rusticity_core::CloudTrailClient;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);

fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:cloudtrail-events")
}

pub fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::CloudTrailEvents
        && app.cloudtrail_state.current_event.is_none()
}

/// Clear the events and queue a read of the first page.
pub fn request(app: &mut App) {
    let scope = scope(app);
    let state = &mut app.cloudtrail_state;
    state.inventory.request(&mut state.table, scope);
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) {
        return false;
    }
    match (app.mode, action) {
        (Mode::Normal, Action::GoBack) => {
            let state = &mut app.cloudtrail_state;
            state.inventory.cancel(&mut state.table)
        }
        (Mode::Normal, Action::Refresh) | (Mode::ErrorModal, Action::RetryLoad) => {
            crate::inventory::dismiss_error(app);
            request(app);
            true
        }
        _ => false,
    }
}

/// Rows of a LookupEvents page.
fn event_rows(events: Vec<rusticity_core::cloudtrail::EventRow>) -> Vec<CloudTrailEvent> {
    events
        .into_iter()
        .map(
            |(
                event_name,
                event_time,
                username,
                event_source,
                resource_type,
                resource_name,
                read_only,
                aws_region,
                event_id,
                access_key_id,
                source_ip_address,
                error_code,
                request_id,
                event_type,
                cloud_trail_event_json,
            )| CloudTrailEvent {
                event_name,
                event_time,
                username,
                event_source,
                resource_type,
                resource_name,
                read_only,
                aws_region,
                event_id,
                access_key_id,
                source_ip_address,
                error_code,
                request_id,
                event_type,
                cloud_trail_event_json,
            },
        )
        .collect()
}

/// Queue the next page once the cursor is past the events read.
fn queue_more(app: &mut App) -> bool {
    let scope = scope(app);
    let state = &mut app.cloudtrail_state;
    state.current_event.is_none()
        && state.table.selected >= state.table.items.len()
        && state.inventory.more(&state.table, scope)
}

/// The page after a resource history page: the merge keeps its own place.
const MORE: &str = "more";

/// Read the next page once the cursor moves past the events read, then
/// drive the read.
pub async fn poll(app: &mut App) -> bool {
    let changed = queue_more(app);
    let scope = scope(app);
    let config = app.aws.config.clone();
    let state = &mut app.cloudtrail_state;
    let lookup = state.lookup.clone();
    let history = state.history.0.clone();
    let fetch = move |token: Option<String>| async move {
        let client = CloudTrailClient::new(config);
        match lookup {
            Some(EventLookup::Resource { names, .. }) => {
                // The first page starts the merge over; the next ones go on.
                let mut merge = history.lock().await;
                if token.is_none() {
                    *merge = Some(ResourceHistory::new(&names));
                }
                let Some(merge) = merge.as_mut() else {
                    return Ok(Page {
                        rows: Vec::new(),
                        next: None,
                    });
                };
                let (events, more) = merge.page(&client, PAGE).await?;
                Ok(Page {
                    rows: event_rows(events),
                    next: more.then(|| MORE.to_string()),
                })
            }
            lookup => {
                let lookup = match lookup {
                    Some(EventLookup::EventName(name)) => Some(Lookup::EventName(name)),
                    _ => None,
                };
                let (events, next) = client.lookup_events(None, token, lookup).await?;
                Ok(Page {
                    rows: event_rows(events),
                    next,
                })
            }
        }
    };
    match state
        .inventory
        .poll(
            &mut state.table,
            &scope,
            "CloudTrail events",
            TIMEOUT,
            fetch,
        )
        .await
    {
        Some(moved) => changed | moved,
        None => {
            // AWS context changed: no opened event may outlive its rows.
            state.current_event = None;
            true
        }
    }
}

#[cfg(test)]
mod tests;
