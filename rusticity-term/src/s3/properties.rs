//! The Metadata, Properties, Permissions and Management tabs of an entered
//! bucket, as a tab-owned background read of the bucket (see
//! `rusticity_core::s3::BucketProperties`). Showing the first of them clears
//! it and reads it, the others show the same read; leaving them or the
//! bucket drops the read. Esc cancels a
//! running read, Ctrl+R reads again, and a result is accepted only for the
//! bucket and AWS context it was requested for.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    elb::DetailRead,
    keymap::{Action, Mode},
    ui::s3::{ObjectTab, State},
};
use rusticity_core::{s3::BucketProperties, S3Client};

/// The bucket whose Properties, Permissions, Management or Metadata tab is on
/// screen.
fn shown(state: &State) -> Option<String> {
    (state.object_tab != ObjectTab::Objects)
        .then(|| state.current_bucket.clone())
        .flatten()
}

fn scope(app: &App, bucket: &str) -> ReadScope {
    ReadScope::from_app(app, format!("s3:properties:{bucket}"))
}

/// Clear the tab at once and queue a read of the bucket on screen.
pub(crate) fn request(app: &mut App) {
    let Some(bucket) = shown(&app.s3_state) else {
        app.s3_state.properties = None;
        return;
    };
    let scope = scope(app, &bucket);
    let state = &mut app.s3_state;
    state.properties_scroll = 0;
    state.properties = Some(DetailRead::requested(scope));
}

/// The tab changed: read the bucket again unless the tab now on screen
/// shows the read of the one before.
pub(crate) fn switched(app: &mut App) {
    let kept = shown(&app.s3_state).is_some_and(|bucket| {
        let scope = scope(app, &bucket);
        app.s3_state
            .properties
            .as_ref()
            .is_some_and(|read| read.matches_scope(&scope))
    });
    if kept {
        app.s3_state.properties_scroll = 0;
    } else {
        request(app);
    }
}

/// Status of the Properties read, while its tab is on screen.
pub(crate) fn status(state: &State) -> Option<ReadStatus> {
    shown(state)?;
    Some(
        state
            .properties
            .as_ref()
            .map_or(ReadStatus::Idle, DetailRead::status),
    )
}

/// The error of the Properties read.
pub(crate) fn error(state: &State) -> Option<&str> {
    state.properties.as_ref()?.error()
}

/// Esc cancels a running read and Ctrl+R reads again.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !app.service_selected
        || app.current_service != Service::S3Buckets
        || app.mode != Mode::Normal
        || shown(&app.s3_state).is_none()
    {
        return false;
    }
    match action {
        Action::GoBack => match app.s3_state.properties.as_mut() {
            Some(read) if read.is_busy() => {
                read.cancel();
                true
            }
            _ => false,
        },
        Action::Refresh => {
            request(app);
            true
        }
        _ => false,
    }
}

/// Keep the read on the bucket on screen and drive it; called for the owning
/// tab only.
pub async fn poll(app: &mut App) -> bool {
    let Some(bucket) = shown(&app.s3_state) else {
        // Not on the tab: no read and nothing it filled outlives it.
        return app.s3_state.properties.take().is_some();
    };
    let scope = scope(app, &bucket);
    let mut changed = false;
    if !app
        .s3_state
        .properties
        .as_ref()
        .is_some_and(|read| read.matches_scope(&scope))
    {
        // Entered another bucket on this tab, or the AWS context moved.
        request(app);
        changed = true;
    }
    let region = app
        .s3_state
        .buckets
        .items
        .iter()
        .find(|b| b.name == bucket)
        .map(|b| b.region.clone())
        .unwrap_or_default();
    let config = app.aws.config.clone();
    let read = app.s3_state.properties.as_mut().unwrap();
    let (moved, _) = read
        .drive(
            &scope,
            "Bucket properties read failed",
            move || async move {
                S3Client::new(config)
                    .bucket_properties(&bucket, &region)
                    .await
                    .map(Box::new)
                    .map_err(|e| format!("{e:#}"))
            },
        )
        .await;
    changed | moved
}

pub(crate) fn properties(state: &State) -> Option<&BucketProperties> {
    state.properties.as_ref()?.detail()
}

#[cfg(test)]
mod tests;
