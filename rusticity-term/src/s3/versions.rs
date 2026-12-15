//! "Show versions" on the Objects tab: `v` swaps the objects table for the
//! versions and delete markers of the folder on screen, one row each, as
//! a tab-owned background read (see `rusticity_core::s3::versions`). Enter
//! opens a folder or the page of an object, Esc cancels a running read, and
//! Ctrl+R reads again. Folders and the AWS context are tracked by the read's
//! scope: a change reads the new folder.
use crate::{
    app::App,
    async_read::{ReadScope, ReadStatus},
    elb::DetailRead,
    keymap::Action,
    ui::{self, s3::ObjectTab},
};
use ratatui::{prelude::*, widgets::*};
use rusticity_core::{
    s3::versions::{VersionEntry, VersionListing},
    S3Client,
};

/// The versions view of the entered bucket.
#[derive(Default)]
pub struct State {
    pub on: bool,
    pub selected: usize,
    pub(crate) read: Option<DetailRead<VersionListing>>,
}

fn prefix(app: &App) -> String {
    app.s3_state
        .prefix_stack
        .last()
        .cloned()
        .unwrap_or_default()
}

fn scope(app: &App) -> ReadScope {
    let bucket = app.s3_state.current_bucket.clone().unwrap_or_default();
    ReadScope::from_app(app, format!("s3:versions:{bucket}:{}", prefix(app)))
}

fn request(app: &mut App) {
    let scope = scope(app);
    let state = &mut app.s3_state.versions;
    state.selected = 0;
    state.read = Some(DetailRead::requested(scope));
}

/// The rows the filter keeps, as the table shows them.
pub(crate) fn rows(app: &App) -> Vec<&VersionEntry> {
    let Some(listing) = app
        .s3_state
        .versions
        .read
        .as_ref()
        .and_then(DetailRead::detail)
    else {
        return Vec::new();
    };
    let folder = prefix(app);
    let filter = app.s3_state.object_filter.to_lowercase();
    listing
        .entries
        .iter()
        .filter(|e| filter.is_empty() || name(e, &folder).to_lowercase().contains(&filter))
        .collect()
}

fn name<'a>(entry: &'a VersionEntry, folder: &str) -> &'a str {
    entry.key.strip_prefix(folder).unwrap_or(&entry.key)
}

/// Status of the read while the view is on.
pub(crate) fn status(state: &ui::s3::State) -> Option<ReadStatus> {
    Some(
        state
            .versions
            .read
            .as_ref()
            .filter(|_| state.versions.on)?
            .status(),
    )
}

/// What the view does with `action`: true when it took it.
pub(crate) fn handle_action(app: &mut App, action: &Action) -> bool {
    if *action == Action::ToggleVersions {
        if app.s3_state.versions.on {
            app.s3_state.versions = State::default();
        } else {
            app.s3_state.versions.on = true;
            request(app);
        }
        return true;
    }
    if !app.s3_state.versions.on {
        return false;
    }
    let count = rows(app).len();
    match action {
        Action::NextItem => {
            let state = &mut app.s3_state.versions;
            state.selected = (state.selected + 1).min(count.saturating_sub(1));
        }
        Action::PrevItem => {
            let state = &mut app.s3_state.versions;
            state.selected = state.selected.saturating_sub(1);
        }
        Action::PageDown => {
            let state = &mut app.s3_state.versions;
            state.selected = (state.selected + 20).min(count.saturating_sub(1));
        }
        Action::PageUp => {
            let state = &mut app.s3_state.versions;
            state.selected = state.selected.saturating_sub(20);
        }
        Action::Refresh => request(app),
        Action::GoBack
            if app
                .s3_state
                .versions
                .read
                .as_ref()
                .is_some_and(DetailRead::is_busy) =>
        {
            if let Some(read) = app.s3_state.versions.read.as_mut() {
                read.cancel();
            }
        }
        Action::Select => {
            let Some(entry) = rows(app).get(app.s3_state.versions.selected).copied() else {
                return true;
            };
            let (key, folder) = (entry.key.clone(), entry.folder);
            if folder {
                app.s3_state.prefix_stack.push(key);
                crate::s3::tree::entered(&mut app.s3_state);
                request(app);
            } else {
                crate::s3::object_page::open(app, key);
            }
        }
        _ => return false,
    }
    true
}

/// Drive the read of the folder on screen; the view closes with the bucket or
/// the tab.
pub(crate) async fn poll(app: &mut App) -> bool {
    if !app.s3_state.versions.on {
        return false;
    }
    if app.s3_state.object_tab != ObjectTab::Objects || app.s3_state.current_bucket.is_none() {
        app.s3_state.versions = State::default();
        return true;
    }
    let scope = scope(app);
    let mut changed = false;
    if !app
        .s3_state
        .versions
        .read
        .as_ref()
        .is_some_and(|read| read.matches_scope(&scope))
    {
        request(app);
        changed = true;
    }
    let bucket = app.s3_state.current_bucket.clone().unwrap_or_default();
    let region = app
        .s3_state
        .buckets
        .items
        .iter()
        .find(|b| b.name == bucket)
        .map(|b| b.region.clone())
        .unwrap_or_default();
    let folder = prefix(app);
    let config = app.aws.config.clone();
    let Some(read) = app.s3_state.versions.read.as_mut() else {
        return changed;
    };
    let (moved, _) = read
        .drive(&scope, "Versions read failed", move || async move {
            S3Client::new(config)
                .list_versions(&bucket, &region, &folder)
                .await
                .map(Box::new)
                .map_err(|e| format!("{e:#}"))
        })
        .await;
    changed | moved
}

/// The versions table in place of the objects table.
pub(crate) fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.s3_state.versions;
    let list = rows(app);
    let truncated = state
        .read
        .as_ref()
        .and_then(DetailRead::detail)
        .is_some_and(|l| l.truncated);
    let title = if state.read.as_ref().and_then(DetailRead::detail).is_some() {
        format!(
            "Versions ({}{})",
            list.len(),
            if truncated { "+" } else { "" }
        )
    } else {
        "Versions (_)".to_string()
    };
    let block = ui::rounded_block()
        .title(ui::format_title(&title))
        .border_style(ui::active_border());
    let inner = block.inner(area);
    if state.read.as_ref().and_then(DetailRead::detail).is_none() {
        frame.render_widget(block, area);
        let status = state
            .read
            .as_ref()
            .map_or(ReadStatus::Idle, DetailRead::status);
        let error = state.read.as_ref().and_then(DetailRead::error);
        ui::loading::render(frame, inner, status, "versions", error);
        return;
    }
    let folder = prefix(app);
    let visible = inner.height.saturating_sub(1) as usize;
    let selected = state.selected.min(list.len().saturating_sub(1));
    let first = selected.saturating_sub(visible.saturating_sub(1));
    let header = Row::new(
        [
            "Name",
            "Type",
            "Version ID",
            "Last modified",
            "Size",
            "Storage class",
        ]
        .map(|h| {
            Cell::from(Span::styled(
                h,
                Style::default().add_modifier(Modifier::BOLD),
            ))
        }),
    );
    let body: Vec<Row> = list
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .map(|(i, e)| {
            let object = crate::s3::Object {
                key: e.key.clone(),
                size: 0,
                last_modified: String::new(),
                is_prefix: e.folder,
                storage_class: String::new(),
            };
            let kind = if e.delete_marker {
                "Delete marker".to_string()
            } else {
                object.kind()
            };
            let version = if e.latest {
                format!("{} (Current version)", e.version_id)
            } else {
                e.version_id.clone()
            };
            let icon = if e.folder { "📁" } else { "📄" };
            let cells = [
                format!("{icon} {}", crate::elb::clean(name(e, &folder))),
                kind,
                version,
                e.last_modified.clone(),
                e.size.map(crate::common::format_bytes).unwrap_or_default(),
                ui::words::sentence(&e.storage_class),
            ];
            let row = Row::new(cells.map(|c| if c.is_empty() { "-".into() } else { c }));
            if i == selected {
                row.style(Style::default().bg(Color::DarkGray))
            } else {
                row
            }
        })
        .collect();
    let table = Table::new(
        body,
        [
            Constraint::Min(30),
            Constraint::Length(14),
            Constraint::Length(44),
            Constraint::Length(26),
            Constraint::Length(10),
            Constraint::Length(18),
        ],
    )
    .header(header)
    .block(block);
    frame.render_widget(table, area);
    if list.is_empty() {
        frame.render_widget(
            Paragraph::new("No versions in this folder."),
            Rect {
                y: inner.y + 1,
                height: 1,
                ..inner
            },
        );
    }
    if list.len() > visible {
        crate::common::render_scrollbar(
            frame,
            area.inner(Margin {
                vertical: 1,
                horizontal: 0,
            }),
            list.len(),
            selected,
        );
    }
}

#[cfg(test)]
mod tests;
