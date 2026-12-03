//! The bucket list tree, its folders and the objects table of the entered
//! bucket and folder, each listing a tab-owned background read. An expanded
//! row shows a loading row under it while the user keeps moving, switches the
//! tab or opens another one; a parked tab finishes its reads on its own.
//!
//! A result lands only for the AWS context it was requested in. Collapsing a
//! row or leaving a bucket or folder drops its read, so nothing it returns is
//! shown. Entering a bucket or folder clears the objects table at once; Esc
//! cancels its running read and Ctrl+R reads it again. Read-only.
use super::Object;
use crate::{
    app::{App, Service},
    async_read::{AsyncRead, ReadScope, ReadStatus},
    keymap::{Action, Mode},
    ui::s3::{ObjectTab, State},
};
use rusticity_core::{AwsConfig, S3Client};
use std::{collections::HashMap, time::Duration};

const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// What one read lists.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Node {
    /// The top level of a bucket expanded in the bucket list.
    Bucket(String),
    /// A folder expanded in the bucket list or in the objects table.
    Folder { bucket: String, prefix: String },
    /// The objects table of the entered bucket and folder.
    Objects { bucket: String, prefix: String },
}

impl Node {
    fn resource(&self) -> String {
        match self {
            Node::Bucket(bucket) => format!("s3:tree:{bucket}"),
            Node::Folder { bucket, prefix } => format!("s3:tree:{bucket}/{prefix}"),
            Node::Objects { bucket, prefix } => format!("s3:objects:{bucket}/{prefix}"),
        }
    }

    fn target(&self) -> (&str, &str) {
        match self {
            Node::Bucket(bucket) => (bucket, ""),
            Node::Folder { bucket, prefix } | Node::Objects { bucket, prefix } => (bucket, prefix),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Listing {
    /// The bucket Region the listing was read in.
    region: String,
    objects: Vec<Object>,
}

/// The running and queued listing reads of one tab.
#[derive(Default)]
pub(crate) struct Reads(HashMap<Node, AsyncRead<Listing>>);

impl Reads {
    fn busy(&self, node: &Node) -> bool {
        self.0.get(node).is_some_and(AsyncRead::is_busy)
    }

    /// Drop every read; a running one is aborted.
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}

/// The entered bucket and folder.
fn location(state: &State) -> Option<(String, String)> {
    let bucket = state.current_bucket.clone()?;
    Some((
        bucket,
        state.prefix_stack.last().cloned().unwrap_or_default(),
    ))
}

/// A bucket expanded in the bucket list is being listed.
pub(crate) fn bucket_loading(state: &State, bucket: &str) -> bool {
    state.tree.busy(&Node::Bucket(bucket.to_string()))
}

/// An expanded folder is being listed.
pub(crate) fn folder_loading(state: &State, prefix: &str) -> bool {
    state.tree.0.iter().any(|(node, read)| {
        matches!(node, Node::Folder { prefix: p, .. } if p == prefix) && read.is_busy()
    })
}

/// A bucket or folder of the tab is being listed.
pub(crate) fn any_loading(state: &State) -> bool {
    state
        .tree
        .0
        .iter()
        .any(|(node, read)| !matches!(node, Node::Objects { .. }) && read.is_busy())
}

/// State of the objects table of the entered bucket and folder.
pub(crate) fn objects_status(state: &State) -> Option<ReadStatus> {
    let (bucket, prefix) = location(state)?;
    let shown = state.objects_for.as_ref() == Some(&(bucket.clone(), prefix.clone()));
    let node = Node::Objects { bucket, prefix };
    if let Some(read) = state.tree.0.get(&node).filter(|read| read.is_busy()) {
        return Some(read.status());
    }
    if state.objects_error.is_some() {
        return Some(ReadStatus::Failed);
    }
    if !shown && state.sync_pending {
        // Entered just now: the read is queued on the next poll.
        return Some(ReadStatus::Loading {
            started: std::time::Instant::now(),
        });
    }
    Some(ReadStatus::Ready {
        at: state.objects_read_at.filter(|_| shown),
    })
}

/// A running or failed listing of the tab, else the objects table on screen,
/// for its status.
pub(crate) fn status(state: &State) -> Option<ReadStatus> {
    let objects = (state.object_tab == ObjectTab::Objects)
        .then(|| objects_status(state))
        .flatten();
    if let Some(status) = objects.filter(|s| !s.is_ready()) {
        return Some(status);
    }
    state
        .tree
        .0
        .values()
        .find(|read| read.is_busy())
        .map(AsyncRead::status)
        .or(objects)
}

/// The entered bucket or folder changed: drop the objects of the old one at
/// once and queue the listing of the new one.
pub(crate) fn entered(state: &mut State) {
    state.objects.clear();
    state.objects_for = None;
    state.objects_read_at = None;
    state.objects_error = None;
    state.selected_object = 0;
    state.object_scroll_offset = 0;
    state.sync_pending = true;
}

/// The objects listing of the entered bucket and folder came from an in-line
/// read (finder open): no background read may replace it.
pub(crate) fn mark_loaded(state: &mut State) {
    if let Some((bucket, prefix)) = location(state) {
        state.tree.0.remove(&Node::Objects {
            bucket: bucket.clone(),
            prefix: prefix.clone(),
        });
        state.objects_for = Some((bucket, prefix));
        state.objects_read_at = Some(chrono::Utc::now());
        state.objects_error = None;
    }
}

/// Ctrl+R on the objects table: read it and its expanded folders again, with
/// nothing older shown meanwhile.
fn refresh(state: &mut State) {
    state
        .tree
        .0
        .retain(|node, _| matches!(node, Node::Bucket(_)));
    state.prefix_preview.clear();
    state.prefix_errors.clear();
    entered(state);
}

/// Esc cancels a running objects listing and Ctrl+R reads it again.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !app.service_selected
        || app.current_service != Service::S3Buckets
        || app.mode != Mode::Normal
        || app.s3_state.object_tab != ObjectTab::Objects
    {
        return false;
    }
    let state = &mut app.s3_state;
    let Some((bucket, prefix)) = location(state) else {
        return false;
    };
    let node = Node::Objects { bucket, prefix };
    match action {
        Action::GoBack if state.tree.busy(&node) => {
            state.tree.0.remove(&node);
            state.objects_error = Some("Cancelled — Ctrl+R to retry".into());
            true
        }
        Action::Refresh => {
            refresh(state);
            true
        }
        _ => false,
    }
}

/// Expanded folders under `objects` with no listing yet, at any depth.
fn missing_folders(objects: &[Object], state: &State, out: &mut Vec<String>) {
    for object in objects
        .iter()
        .filter(|o| o.is_prefix && state.expanded_prefixes.contains(&o.key))
    {
        match state.prefix_preview.get(&object.key) {
            // A child key always extends its folder key, so this ends.
            Some(children) => missing_folders(children, state, out),
            None if !state.prefix_errors.contains_key(&object.key) => out.push(object.key.clone()),
            None => {}
        }
    }
}

/// Every listing the open rows of the view still need.
fn wanted(state: &State) -> Vec<Node> {
    let mut nodes = Vec::new();
    match location(state) {
        None => {
            for bucket in &state.buckets.items {
                if !state.expanded_prefixes.contains(&bucket.name)
                    || state.bucket_errors.contains_key(&bucket.name)
                {
                    continue;
                }
                let Some(preview) = state.bucket_preview.get(&bucket.name) else {
                    nodes.push(Node::Bucket(bucket.name.clone()));
                    continue;
                };
                let mut folders = Vec::new();
                missing_folders(preview, state, &mut folders);
                nodes.extend(folders.into_iter().map(|prefix| Node::Folder {
                    bucket: bucket.name.clone(),
                    prefix,
                }));
            }
        }
        Some((bucket, prefix)) => {
            let shown = state.objects_for.as_ref() == Some(&(bucket.clone(), prefix.clone()));
            if !shown && state.objects_error.is_none() {
                nodes.push(Node::Objects {
                    bucket: bucket.clone(),
                    prefix,
                });
            }
            let mut folders = Vec::new();
            missing_folders(&state.objects, state, &mut folders);
            nodes.extend(folders.into_iter().map(|prefix| Node::Folder {
                bucket: bucket.clone(),
                prefix,
            }));
        }
    }
    nodes
}

/// The row of a running read is still open on screen.
fn is_open(state: &State, node: &Node) -> bool {
    match node {
        Node::Bucket(bucket) => state.expanded_prefixes.contains(bucket),
        Node::Folder { prefix, .. } => state.expanded_prefixes.contains(prefix),
        Node::Objects { bucket, prefix } => {
            location(state).is_some_and(|(b, p)| &b == bucket && &p == prefix)
        }
    }
}

fn queue(app: &mut App, node: Node) {
    if app.s3_state.tree.busy(&node) {
        return;
    }
    let scope = ReadScope::from_app(app, node.resource());
    let state = &mut app.s3_state;
    if matches!(node, Node::Objects { .. }) {
        state.objects.clear();
        state.objects_error = None;
        state.selected_object = 0;
        state.object_scroll_offset = 0;
    }
    state.tree.0.insert(node, AsyncRead::requested(scope));
}

async fn fetch(
    config: AwsConfig,
    bucket: String,
    region: String,
    prefix: String,
) -> Result<Listing, String> {
    let read = async move {
        let client = S3Client::new(config);
        let region = if region.is_empty() {
            client.get_bucket_location(&bucket).await?
        } else {
            region
        };
        let objects = client
            .list_objects(&bucket, &region, &prefix)
            .await?
            .into_iter()
            .map(
                |(key, size, last_modified, is_prefix, storage_class)| Object {
                    key,
                    size,
                    last_modified,
                    is_prefix,
                    storage_class,
                },
            )
            .collect();
        anyhow::Ok(Listing { region, objects })
    };
    match tokio::time::timeout(READ_TIMEOUT, read).await {
        Ok(result) => result.map_err(|e| format!("{e:#}")),
        Err(_) => Err(format!(
            "Listing read timed out after {}s",
            READ_TIMEOUT.as_secs()
        )),
    }
}

/// Identities of the selectable bucket list rows, in screen order. A loading
/// or error row takes no selection.
fn bucket_rows(state: &State) -> Vec<String> {
    fn append(bucket: &str, objects: &[Object], state: &State, rows: &mut Vec<String>) {
        for object in objects {
            rows.push(format!("{bucket}/{}", object.key));
            if object.is_prefix && state.expanded_prefixes.contains(&object.key) {
                if let Some(children) = state.prefix_preview.get(&object.key) {
                    append(bucket, children, state, rows);
                }
            }
        }
    }
    let mut rows = Vec::new();
    for bucket in crate::ui::s3::filtered_buckets(&state.buckets.items, &state.buckets.filter) {
        rows.push(bucket.name.clone());
        if !state.expanded_prefixes.contains(&bucket.name)
            || state.bucket_errors.contains_key(&bucket.name)
        {
            continue;
        }
        if let Some(preview) = state.bucket_preview.get(&bucket.name) {
            append(&bucket.name, preview, state, &mut rows);
        }
    }
    rows
}

/// The selected row, as an identity that survives rows landing above it.
fn selected(state: &State) -> Option<String> {
    if state.current_bucket.is_none() {
        bucket_rows(state).get(state.selected_row).cloned()
    } else {
        super::object::visible_objects(state)
            .get(state.selected_object)
            .map(|o| o.key.clone())
    }
}

fn keep_visible(row: usize, offset: &mut usize, visible: usize) {
    if row < *offset {
        *offset = row;
    } else if visible > 0 && row >= *offset + visible {
        *offset = row + 1 - visible;
    }
}

/// Keep the cursor on the row it was on before new rows landed.
fn reselect(state: &mut State, identity: Option<String>) {
    let Some(identity) = identity else {
        return;
    };
    if state.current_bucket.is_none() {
        if let Some(row) = bucket_rows(state).iter().position(|r| *r == identity) {
            state.selected_row = row;
            let visible = state.bucket_visible_rows.get();
            keep_visible(row, &mut state.bucket_scroll_offset, visible);
        }
    } else if let Some(row) = super::object::visible_objects(state)
        .iter()
        .position(|o| o.key == identity)
    {
        state.selected_object = row;
        let visible = state.object_visible_rows.get();
        keep_visible(row, &mut state.object_scroll_offset, visible);
    }
}

/// Put a finished listing where its row shows it.
fn apply(app: &mut App, node: Node, result: Result<Listing, String>) {
    let state = &mut app.s3_state;
    let cursor = selected(state);
    let result = result.map(|listing| {
        let (bucket, _) = node.target();
        if let Some(b) = state
            .buckets
            .items
            .iter_mut()
            .find(|b| b.name == bucket && b.region.is_empty())
        {
            b.region = listing.region;
        }
        listing.objects
    });
    let result = result.map_err(|e| crate::elb::clean(&e));
    match node {
        Node::Bucket(bucket) => match result {
            Ok(objects) => {
                state.bucket_errors.remove(&bucket);
                state.bucket_preview.insert(bucket.clone(), objects);
                reselect(state, cursor);
                app.after_bucket_preview_loaded(&bucket);
            }
            Err(error) => {
                state.bucket_errors.insert(bucket, error);
            }
        },
        Node::Folder { bucket, prefix } => match result {
            Ok(objects) => {
                let has_rows = !objects.is_empty();
                state.prefix_errors.remove(&prefix);
                state.prefix_preview.insert(prefix.clone(), objects);
                let on_folder = cursor.as_deref()
                    == Some(if state.current_bucket.is_none() {
                        format!("{bucket}/{prefix}")
                    } else {
                        prefix.clone()
                    })
                    .as_deref();
                reselect(state, cursor);
                // Still on the folder that was opened: land on its first row.
                if on_folder && has_rows {
                    if state.current_bucket.is_none() {
                        state.selected_row += 1;
                        let visible = state.bucket_visible_rows.get();
                        keep_visible(state.selected_row, &mut state.bucket_scroll_offset, visible);
                    } else {
                        state.selected_object += 1;
                        let visible = state.object_visible_rows.get();
                        keep_visible(
                            state.selected_object,
                            &mut state.object_scroll_offset,
                            visible,
                        );
                    }
                }
            }
            Err(error) => {
                state.prefix_errors.insert(prefix, error);
            }
        },
        Node::Objects { bucket, prefix } => match result {
            Ok(objects) => {
                state.objects = objects;
                state.objects_for = Some((bucket, prefix));
                state.objects_read_at = Some(chrono::Utc::now());
                state.objects_error = None;
                state.selected_object = 0;
                state.object_scroll_offset = 0;
            }
            Err(error) => state.objects_error = Some(error),
        },
    }
    // Expanded folders under the new rows are listed next.
    app.s3_state.sync_pending = true;
}

/// Drop the reads of closed rows and queue what the open rows need.
fn queue_wanted(app: &mut App) -> bool {
    let mut changed = false;
    let state = &mut app.s3_state;
    let closed: Vec<Node> = state
        .tree
        .0
        .keys()
        .filter(|node| !is_open(state, node))
        .cloned()
        .collect();
    for node in closed {
        state.tree.0.remove(&node);
        changed = true;
    }
    if std::mem::take(&mut app.s3_state.sync_pending) {
        for node in wanted(&app.s3_state) {
            queue(app, node);
        }
        changed = true;
    }
    changed
}

/// Queue what the open rows need, start queued reads and take finished ones.
/// Called for the owning tab only, visible or parked.
pub async fn poll(app: &mut App) -> bool {
    let mut changed = queue_wanted(app);
    let nodes: Vec<Node> = app.s3_state.tree.0.keys().cloned().collect();
    for node in nodes {
        let scope = ReadScope::from_app(app, node.resource());
        let config = app.aws.config.clone();
        let (bucket, prefix) = node.target();
        let (bucket, prefix) = (bucket.to_string(), prefix.to_string());
        let region = app
            .s3_state
            .buckets
            .items
            .iter()
            .find(|b| b.name == bucket)
            .map(|b| b.region.clone())
            .unwrap_or_default();
        let Some(read) = app.s3_state.tree.0.get_mut(&node) else {
            continue;
        };
        if read.is_pending() {
            changed |= read.start(fetch(config, bucket, region, prefix));
        }
        match read.take_ready(&scope).await {
            Some(result) => {
                app.s3_state.tree.0.remove(&node);
                let result = result.map_err(|e| e.into_message("Listing read failed"));
                apply(app, node, result);
                changed = true;
            }
            // The AWS context moved: the read was dropped.
            None if !read.is_busy() => {
                app.s3_state.tree.0.remove(&node);
                changed = true;
            }
            None => {}
        }
    }
    changed
}

#[cfg(test)]
mod tests;
