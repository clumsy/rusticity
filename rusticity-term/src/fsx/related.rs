//! The Data repository, Storage virtual machines and Volumes tabs of an
//! entered FSx file system, each a background read owned by its tab, one table
//! of rows of text (the columns are in `rusticity_core::fsx`). Showing the tab
//! clears it and reads it; leaving the tab or
//! the file system drops the read with its rows. Esc cancels a running read,
//! Ctrl+R reads the list and the tab on screen again, and a result is
//! accepted only for the file system and AWS context it was requested for.
use crate::{
    app::App,
    async_read::{ReadScope, ReadStatus},
    elb::DetailRead,
    ui::fsx::{DetailTab, State},
};
use rusticity_core::FsxClient;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    DataRepository,
    Svms,
    Volumes,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::DataRepository => "data repository associations",
            Self::Svms => "storage virtual machines",
            Self::Volumes => "volumes",
        }
    }
}

/// The file system whose related-resource tab is on screen, and which.
fn shown(state: &State) -> Option<(String, Kind)> {
    let kind = match state.detail_tab {
        DetailTab::DataRepository => Kind::DataRepository,
        DetailTab::StorageVirtualMachines => Kind::Svms,
        DetailTab::Volumes => Kind::Volumes,
        _ => return None,
    };
    Some((state.current_file_system.clone()?, kind))
}

fn scope(app: &App, id: &str, kind: Kind) -> ReadScope {
    ReadScope::from_app(app, format!("fsx:{id}:{kind:?}"))
}

/// Why a tab has no rows: what the tab is for.
pub(crate) fn empty_text(tab: DetailTab) -> &'static str {
    match tab {
        DetailTab::DataRepository => {
            "No data repository associations. They apply to Lustre file systems."
        }
        DetailTab::StorageVirtualMachines => {
            "No storage virtual machines. They apply to ONTAP file systems."
        }
        _ => "No volumes. They apply to ONTAP and OpenZFS file systems.",
    }
}

fn clear(state: &mut State) {
    state.related_read = None;
    state.related.items.clear();
    state.related.reset();
}

/// Clear the tab and queue a read of the file system on screen.
/// Input-handler safe: the tab changed or the page was entered.
pub(crate) fn show(app: &mut App) {
    request(app);
}

pub(crate) fn request(app: &mut App) {
    clear(&mut app.fsx_state);
    if let Some((id, kind)) = shown(&app.fsx_state) {
        let scope = scope(app, &id, kind);
        app.fsx_state.related_read = Some(DetailRead::requested(scope));
    }
}

/// Status of the read of the tab on screen, if it has one.
pub(crate) fn status(state: &State) -> Option<ReadStatus> {
    shown(state)?;
    Some(
        state
            .related_read
            .as_ref()
            .map_or(ReadStatus::Idle, DetailRead::status),
    )
}

pub(crate) fn error(state: &State) -> Option<&str> {
    state.related_read.as_ref()?.error()
}

/// Keep the read on the tab on screen and drive it; called for the owning
/// tab only.
pub async fn poll(app: &mut App) -> bool {
    let Some((id, kind)) = shown(&app.fsx_state) else {
        // Not on one of the tabs: no read and nothing it filled outlives it.
        if app.fsx_state.related_read.is_some() {
            clear(&mut app.fsx_state);
            return true;
        }
        return false;
    };
    let scope = scope(app, &id, kind);
    let mut changed = false;
    if !app
        .fsx_state
        .related_read
        .as_ref()
        .is_some_and(|read| read.matches_scope(&scope))
    {
        // Another tab or file system, or the AWS context moved.
        request(app);
        changed = true;
    }
    let config = app.aws.config.clone();
    let file_system_type = app
        .fsx_state
        .file_systems
        .items
        .iter()
        .find(|f| f.file_system_id == id)
        .map(|f| f.file_system_type.clone())
        .unwrap_or_default();
    let read = app.fsx_state.related_read.as_mut().unwrap();
    let (moved, arrived) = read
        .drive(&scope, "File system read failed", move || async move {
            let client = FsxClient::new(config);
            let what = async {
                match kind {
                    Kind::DataRepository => {
                        client
                            .describe_data_repository_associations(&id, &file_system_type)
                            .await
                    }
                    Kind::Svms => {
                        client
                            .describe_storage_virtual_machines(&id, &file_system_type)
                            .await
                    }
                    Kind::Volumes => client.describe_volumes(&id, &file_system_type).await,
                }
            };
            match tokio::time::timeout(TIMEOUT, what).await {
                Ok(result) => result.map(Box::new).map_err(|e| format!("{e:#}")),
                Err(_) => Err(format!(
                    "Read of {} timed out after {}s",
                    kind.label(),
                    TIMEOUT.as_secs()
                )),
            }
        })
        .await;
    if arrived {
        let rows: Vec<Vec<String>> = app
            .fsx_state
            .related_read
            .as_ref()
            .and_then(DetailRead::detail)
            .cloned()
            .unwrap_or_default();
        app.fsx_state.related.items = rows.into();
    }
    changed | moved
}

#[cfg(test)]
mod tests;
