//! The Backups tab of an entered FSx file system, as a background read owned
//! by its tab. Showing the tab clears it and reads it; leaving the tab or
//! the file system drops the read with its rows. Esc cancels a running read,
//! Ctrl+R reads the list and the tab on screen again (it also routes the
//! related-resource tabs of `crate::fsx::related`), and a result is
//! accepted only for the file system and AWS context it was requested for.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    elb::DetailRead,
    keymap::{Action, Mode},
    ui::fsx::{DetailTab, State},
};
use rusticity_core::{fsx::FsxBackup, FsxClient};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);

/// The file system whose Backups tab is on screen.
fn shown(state: &State) -> Option<String> {
    (state.detail_tab == DetailTab::Backups)
        .then(|| state.current_file_system.clone())
        .flatten()
}

fn scope(app: &App, id: &str) -> ReadScope {
    ReadScope::from_app(app, format!("fsx:{id}:backups"))
}

pub fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::FsxFileSystems
        && app.fsx_state.current_file_system.is_some()
}

fn clear(state: &mut State) {
    state.backups_read = None;
    state.backups.items.clear();
    state.backups.reset();
}

/// Clear the tab and queue a read of the file system on screen.
/// Input-handler safe: the tab changed or the page was entered.
pub(crate) fn show(app: &mut App) {
    request(app);
}

fn request(app: &mut App) {
    clear(&mut app.fsx_state);
    if let Some(id) = shown(&app.fsx_state) {
        let scope = scope(app, &id);
        app.fsx_state.backups_read = Some(DetailRead::requested(scope));
    }
}

/// Status of the Backups read, while its tab is on screen.
pub(crate) fn status(state: &State) -> Option<ReadStatus> {
    shown(state)?;
    Some(
        state
            .backups_read
            .as_ref()
            .map_or(ReadStatus::Idle, DetailRead::status),
    )
}

pub(crate) fn error(state: &State) -> Option<&str> {
    state.backups_read.as_ref()?.error()
}

/// Esc cancels a running read on the page (the Backups tab, else the list
/// read again by Ctrl+R); with nothing to cancel it goes back. Ctrl+R reads
/// the list and the tab on screen again.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) || app.mode != Mode::Normal {
        return false;
    }
    match action {
        Action::GoBack => {
            let state = &mut app.fsx_state;
            let on_tab = shown(state).is_some();
            let on_related = crate::fsx::related::status(state).is_some();
            match (state.backups_read.as_mut(), state.related_read.as_mut()) {
                (Some(read), _) if on_tab && read.is_busy() => {
                    read.cancel();
                    true
                }
                (_, Some(read)) if on_related && read.is_busy() => {
                    read.cancel();
                    true
                }
                _ => state.inventory.cancel(&mut state.file_systems),
            }
        }
        Action::Refresh => {
            crate::fsx::inventory::request(app);
            request(app);
            crate::fsx::related::request(app);
            true
        }
        _ => false,
    }
}

/// Keep the read on the tab on screen and drive it; called for the owning
/// tab only.
pub async fn poll(app: &mut App) -> bool {
    let Some(id) = shown(&app.fsx_state) else {
        // Not on the tab: no read and nothing it filled outlives it.
        if app.fsx_state.backups_read.is_some() {
            clear(&mut app.fsx_state);
            return true;
        }
        return false;
    };
    let scope = scope(app, &id);
    let mut changed = false;
    if !app
        .fsx_state
        .backups_read
        .as_ref()
        .is_some_and(|read| read.matches_scope(&scope))
    {
        // Another file system on this tab, or the AWS context moved.
        request(app);
        changed = true;
    }
    let config = app.aws.config.clone();
    let read = app.fsx_state.backups_read.as_mut().unwrap();
    let (moved, arrived) = read
        .drive(&scope, "Backups read failed", move || async move {
            match tokio::time::timeout(TIMEOUT, async {
                FsxClient::new(config).describe_backups(&id).await
            })
            .await
            {
                Ok(result) => result.map(Box::new).map_err(|e| format!("{e:#}")),
                Err(_) => Err(format!(
                    "Backups read timed out after {}s",
                    TIMEOUT.as_secs()
                )),
            }
        })
        .await;
    if arrived {
        let rows: Vec<FsxBackup> = app
            .fsx_state
            .backups_read
            .as_ref()
            .and_then(DetailRead::detail)
            .cloned()
            .unwrap_or_default();
        app.fsx_state.backups.items = rows.into();
    }
    changed | moved
}

#[cfg(test)]
mod tests;
