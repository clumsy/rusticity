//! The AWS Config timeline of the selected resource: Ctrl+G on any list or
//! page with a selected resource AWS Config can record opens its
//! configuration events in a new tab, in the Region whose Config records it
//! (see `rusticity_core::configservice`). The events read a page at a time,
//! newest first, on the shared spec table; moving past the last one read
//! reads more. Each event shows what changed since the one before it.
//! Compliance and CloudTrail events need reads of their own, so they are not
//! shown here; Ctrl+T opens the CloudTrail Event history of a resource.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    console::{component, ConsoleUrl},
    elb::keys,
    inventory_read::{Page, PagedInventory},
    keymap::{Action, Mode},
    spec_table::{AnyTable, Spec, Table, Texts},
};
use ratatui::prelude::*;
use rusticity_core::configservice::{
    config_region, config_target, Change, ConfigResource, ConfigServiceClient, ConfigTarget, Event,
    RelationshipChange, Timeline,
};
use std::sync::Arc;
use std::time::Duration;

/// Bound on one read of events.
const TIMEOUT: Duration = Duration::from_secs(60);
/// A read returns what it has once it spent this long, keeping its place.
const BUDGET: Duration = Duration::from_secs(10);
/// The token of the events after a page: the merge keeps its own place.
const MORE: &str = "more";

/// The console timeline columns, in console order.
pub(crate) const COLUMNS: Spec<Event> = &[
    ("Capture time", |e| {
        e.item
            .capture_time
            .as_ref()
            .map(crate::common::format_timestamp)
            .unwrap_or_default()
    }),
    ("Event", |e| event_name(&e.item.status)),
    ("Configuration changes", |e| {
        e.changes
            .as_ref()
            .map(|c| c.configuration.len().to_string())
            .unwrap_or_default()
    }),
    ("Relationship changes", |e| {
        e.changes
            .as_ref()
            .map(|c| c.relationships.len().to_string())
            .unwrap_or_default()
    }),
];

/// An item as the timeline names it, by its configuration item status.
pub(crate) fn event_name(status: &str) -> String {
    match status {
        "OK" => "Configuration change",
        "ResourceDiscovered" => "Resource discovered",
        "ResourceNotRecorded" => "Resource not recorded",
        "ResourceDeleted" => "Resource deleted",
        "ResourceDeletedNotRecorded" => "Resource deleted, not recorded",
        other => other,
    }
    .into()
}

/// What an expanded event shows after its columns: each change of its
/// configuration item since the one before, then of its relationships.
fn changes(event: &Event) -> Vec<String> {
    let Some(changes) = &event.changes else {
        return Vec::new();
    };
    let configuration = changes.configuration.iter().map(|change| match change {
        Change::Changed {
            path,
            previous,
            updated,
        } => format!("{path}: {previous} → {updated}"),
        Change::Added { path, value } => format!("{path}: added {value}"),
        Change::Removed { path, value } => format!("{path}: removed {value}"),
    });
    let relationships = changes.relationships.iter().map(|change| {
        let (word, r) = match change {
            RelationshipChange::Added(r) => ("added", r),
            RelationshipChange::Removed(r) => ("removed", r),
        };
        let id = if r.resource_id.is_empty() {
            &r.resource_name
        } else {
            &r.resource_id
        };
        format!("Relationship: {word} {} {id}", r.name)
    });
    configuration.chain(relationships).collect()
}

/// The resource a timeline tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    /// Such as `Security group sg-0abc (web)`.
    pub(crate) label: String,
    pub(crate) find: ConfigTarget,
}

/// What the last read found in AWS Config.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Found {
    #[default]
    Unread,
    /// Config has no record of the resource in the Region: no item of it.
    NotRecorded,
    Recorded(ConfigResource),
}

/// The merge of a timeline read in progress, shared with the read in
/// flight. A clone starts over: a cloned state never inherits a read.
#[derive(Debug, Default)]
pub(crate) struct TimelineRead(Arc<tokio::sync::Mutex<Option<Option<Timeline>>>>);

impl Clone for TimelineRead {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// Embedded at `app.config_timeline_state`, one per tab.
pub struct State {
    pub(crate) target: Option<Target>,
    pub(crate) table: Table<Event>,
    pub(crate) inventory: PagedInventory<Event>,
    timeline: TimelineRead,
    pub(crate) found: Found,
}

impl Default for State {
    fn default() -> Self {
        Self {
            target: None,
            table: Table::new(COLUMNS)
                .sorted_by(crate::sort::SortOrder::new(
                    "Capture time",
                    crate::common::SortDirection::Desc,
                ))
                .detailing(changes),
            inventory: PagedInventory::default(),
            timeline: TimelineRead::default(),
            found: Found::Unread,
        }
    }
}

impl State {
    pub(crate) fn load_status(&self) -> ReadStatus {
        self.inventory.status(&self.table.rows)
    }

    /// Tests: what the read in flight found, as its merge holds it.
    #[cfg(test)]
    pub(crate) fn found_for_test(&self, timeline: Option<Timeline>) {
        *self.timeline.0.try_lock().expect("no read in flight") = Some(timeline);
    }
}

/// The timeline Ctrl+G opens here, and the Region whose Config records it.
/// None with no resource selected, or one of a kind AWS Config never records.
pub(crate) fn target(app: &App) -> Option<(Target, String)> {
    let resource = crate::cloudtrail::history::selected(app)?;
    let find = config_target(&resource, &app.aws.config.account_id)?;
    let region = config_region(&resource, &app.aws.config.region)?.to_string();
    let label = crate::cloudtrail::history::label(&resource);
    Some((Target { label, find }, region))
}

/// Ctrl+G reads something here: the status bar says so only then.
pub fn available(app: &App) -> bool {
    app.mode == Mode::Normal && target(app).is_some()
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::ConfigTimeline
}

fn scope(app: &App) -> ReadScope {
    let label = app
        .config_timeline_state
        .target
        .as_ref()
        .map(|t| t.label.as_str())
        .unwrap_or_default();
    ReadScope::from_app(app, format!("configservice:timeline:{label}"))
}

/// Clear the events and queue a read from the newest; nothing to read with
/// no resource. Input-handler safe.
pub fn request(app: &mut App) {
    if app.config_timeline_state.target.is_none() {
        return;
    }
    let scope = scope(app);
    let state = &mut app.config_timeline_state;
    state.found = Found::Unread;
    state.inventory.request(&mut state.table.rows, scope);
}

/// Open the timeline of `target` in a new tab of `region`.
fn open(app: &mut App, target: Target, region: String) {
    let other = (region != app.aws.config.region).then(|| app.aws.in_region(&region));
    crate::finder::navigation::start_view(app, Service::ConfigTimeline, other);
    app.config_timeline_state.target = Some(target);
    request(app);
    app.update_current_tab_breadcrumb();
}

/// Ctrl+G anywhere, then the keys of the timeline on screen.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if *action == Action::OpenConfigTimeline {
        if app.mode == Mode::Normal {
            if let Some((target, region)) = target(app) {
                open(app, target, region);
            }
        }
        return true;
    }
    if !active(app) {
        return false;
    }
    match app.mode {
        Mode::ErrorModal => {
            if crate::elb::retry_from_error(app, action) {
                request(app);
                return true;
            }
            false
        }
        Mode::Normal | Mode::FilterInput => {
            if app.mode == Mode::Normal {
                match action {
                    Action::Refresh => {
                        request(app);
                        return true;
                    }
                    Action::GoBack => {
                        let state = &mut app.config_timeline_state;
                        return state.inventory.cancel(&mut state.table.rows);
                    }
                    Action::OpenColumnSelector => return false,
                    _ if crate::elb::global(action) => return false,
                    _ => {}
                }
            }
            let mode = app.mode;
            if crate::spec_table::step_past_end(&mut app.config_timeline_state.table, mode, action)
            {
                let scope = scope(app);
                let state = &mut app.config_timeline_state;
                state.inventory.more(&state.table.rows, scope);
                return true;
            }
            let selected = crate::spec_table::on_yank(action, || selected_arn(app));
            let (state, keys) = keys!(app, config_timeline_state, selected);
            crate::spec_table::input(&mut state.table, keys, action)
        }
        _ => false,
    }
}

/// The ARN `y` copies: of the resource, as its event records it.
fn selected_arn(app: &App) -> Option<String> {
    let table = &app.config_timeline_state.table;
    table
        .filtered()
        .get(table.rows.selected)
        .map(|event| event.item.arn.clone())
        .filter(|arn| !arn.is_empty())
}

/// A read with no events to show while more remain goes on at once, so a
/// quiet stretch of history never stops the timeline on an empty page.
fn queue_more(app: &mut App) -> bool {
    let scope = scope(app);
    let state = &mut app.config_timeline_state;
    state.table.rows.items.is_empty() && state.inventory.more(&state.table.rows, scope)
}

/// Drive the read; called for the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    let changed = queue_more(app);
    let Some(target) = app.config_timeline_state.target.clone() else {
        return changed;
    };
    let scope = scope(app);
    let config = app.aws.config.clone();
    let state = &mut app.config_timeline_state;
    let limit = state.table.rows.page_size.value();
    let merge = state.timeline.0.clone();
    let fetch = move |token: Option<String>| async move {
        let client = ConfigServiceClient::new(config);
        let mut merge = merge.lock().await;
        // The first page finds the resource; the next ones go on.
        if token.is_none() {
            *merge = Some(client.find(&target.find).await?.map(Timeline::new));
        }
        let Some(Some(timeline)) = merge.as_mut() else {
            return Ok(Page {
                rows: Vec::new(),
                next: None,
            });
        };
        let (events, more) = timeline.page(&client, limit, BUDGET).await?;
        Ok(Page {
            rows: events,
            next: more.then(|| MORE.to_string()),
        })
    };
    let moved = state
        .inventory
        .poll(
            &mut state.table.rows,
            &scope,
            "AWS Config timeline",
            TIMEOUT,
            fetch,
        )
        .await;
    let Some(moved) = moved else {
        // AWS context changed: what was found was found there.
        state.found = Found::Unread;
        return true;
    };
    if moved && !state.inventory.is_busy() {
        // The read is in: what it found, for the console link, the CLI
        // command and the empty table.
        state.found = match state.timeline.0.try_lock().ok().as_deref() {
            _ if state.inventory.error().is_some() => Found::Unread,
            Some(Some(Some(timeline))) => Found::Recorded(timeline.resource.clone()),
            Some(Some(None)) => Found::NotRecorded,
            _ => Found::Unread,
        };
        // A read past the last event that brought none: back on the last.
        let shown = state.table.filtered_len();
        let rows = &mut state.table.rows;
        if shown > 0 && rows.selected >= shown {
            rows.selected = shown - 1;
            rows.snap_to_page();
        }
    }
    changed | moved
}

pub fn breadcrumb(app: &App) -> Vec<String> {
    let mut parts = vec!["Config".to_string(), "Resource timeline".to_string()];
    if let Some(target) = &app.config_timeline_state.target {
        parts.push(target.label.clone());
    }
    parts
}

/// The console Resource timeline of the resource once found, else the
/// console Resources page of the Region.
pub fn console_url(app: &App) -> String {
    let region = &app.aws.config.region;
    let url = ConsoleUrl::regional(region, "/config/home").query("region", region);
    match &app.config_timeline_state.found {
        Found::Recorded(resource) => url
            .fragment(format!(
                "/timeline/{}/{}",
                component(&resource.resource_type),
                component(&resource.resource_id)
            ))
            .finish(),
        _ => url.fragment("/resources").finish(),
    }
}

/// The table on screen, for preferences and sort.
pub(crate) fn table(app: &App) -> &dyn AnyTable {
    &app.config_timeline_state.table
}

pub(crate) fn table_mut(app: &mut App) -> &mut dyn AnyTable {
    &mut app.config_timeline_state.table
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.config_timeline_state;
    let Some(target) = &state.target else {
        // The tab moved to another AWS context: its resource was there.
        frame.render_widget(
            ratatui::widgets::Paragraph::new(
                "Ctrl+G on a resource opens its AWS Config timeline in a new tab.",
            )
            .block(crate::ui::titled_block("Configuration events")),
            area,
        );
        return;
    };
    let title = format!("Configuration events of {}", target.label);
    let no_items = match state.found {
        Found::NotRecorded => "AWS Config has no record of this resource in this Region.",
        _ => "No configuration items of this resource in this Region.",
    };
    crate::spec_table::render(
        frame,
        app,
        &state.table,
        Texts {
            title: &title,
            placeholder: "Filter configuration events",
            no_items,
        },
        state.load_status(),
        state.inventory.error(),
        crate::vpc::list::style,
        area,
    );
}

#[cfg(test)]
mod tests;
