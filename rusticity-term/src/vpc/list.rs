//! The shared parts of the read-only VPC lists: one spec table filled by one
//! tab-owned read, bounded by 30s. The lists and their pages share
//! `super::page`. See `crate::list_read` for the freshness rules.
use crate::{
    async_read::ReadScope,
    list_read::ListRead,
    spec_table::{Spec, Table},
};
use ratatui::style::{Color, Style};
use rusticity_core::pagination::Capped;
use std::{future::Future, time::Duration};

const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// A finder or bookmark open, once the list is in: only the row `target`
/// names stays, selected and unfiltered. Without exactly one, the read
/// fails and says so; false then.
pub(crate) fn isolate<T: Send + 'static>(
    inventory: &mut ListRead<T>,
    list: &mut Table<T>,
    target: &str,
    id: fn(&T) -> &str,
) -> bool {
    list.rows.items.retain(|row| id(row) == target);
    if list.rows.items.len() != 1 {
        inventory.fail(
            &mut list.rows,
            format!("Resource not found or not accessible: {target}"),
        );
        return false;
    }
    list.rows.filter.clear();
    list.rows.reset();
    true
}

/// Start a queued read and take a finished one, bounded by 30s.
pub(crate) async fn drive<T: Send + 'static, F>(
    inventory: &mut ListRead<T>,
    list: &mut Table<T>,
    scope: &ReadScope,
    what: &str,
    read: F,
) -> bool
where
    F: Future<Output = anyhow::Result<Vec<T>>> + Send + 'static,
{
    drive_capped(inventory, list, scope, what, async move {
        read.await.map(Capped::complete)
    })
    .await
}

/// Like `drive`, for a read that may stop at a cap: the table is marked
/// partial, so its title shows `+`.
pub(crate) async fn drive_capped<T: Send + 'static, F>(
    inventory: &mut ListRead<T>,
    list: &mut Table<T>,
    scope: &ReadScope,
    what: &str,
    read: F,
) -> bool
where
    F: Future<Output = anyhow::Result<Capped<T>>> + Send + 'static,
{
    let timeout = format!("{what} timed out after {READ_TIMEOUT:?}");
    let failed = format!("{what} failed");
    let changed = inventory
        .drive_capped(&mut list.rows, scope, &failed, || async move {
            match tokio::time::timeout(READ_TIMEOUT, read).await {
                Ok(result) => result.map_err(|e| format!("{e:#}")),
                Err(_) => Err(timeout),
            }
        })
        .await;
    list.partial = inventory.partial();
    changed
}

/// A list that opens on the given columns, ordered by `column` ascending.
pub(crate) fn table<T>(spec: Spec<T>, visible: &[&'static str], column: &'static str) -> Table<T> {
    Table::new(spec)
        .showing(visible)
        .sorted_by(crate::sort::SortOrder::new(
            column,
            crate::common::SortDirection::Asc,
        ))
}

/// Colors of the shared VPC labels: see `crate::vpc::state_label`.
pub(crate) fn style(text: &str) -> Style {
    let color = if text.starts_with('✅') {
        Some(Color::Green)
    } else if text.starts_with('⏳') || text == "Unavailable" || text == "Partial" {
        Some(Color::Yellow)
    } else if text.starts_with("failed") || matches!(text, "Failed" | "Rejected" | "unavailable") {
        Some(Color::Red)
    } else {
        None
    };
    color.map_or_else(Style::default, |c| Style::default().fg(c))
}
