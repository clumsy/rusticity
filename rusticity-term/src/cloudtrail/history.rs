//! The CloudTrail Event history of the selected resource: Ctrl+T on any list
//! or page with a selected resource opens Event history in a new tab, in the
//! Region that records it, reading the events that name the resource by any
//! of the names its service API takes (see
//! `rusticity_core::cloudtrail::history_names`).
use crate::app::{App, Service};
use crate::keymap::{Action, Mode};
use rusticity_core::cloudtrail::{history_names, history_region, ResourceHistory};
use rusticity_core::finder::{Resource, ResourceKind};
use std::sync::Arc;

/// What the event read looks up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventLookup {
    /// An event name typed in the filter and applied with Enter.
    EventName(String),
    /// The history of one resource: the events naming any of `names`.
    Resource { label: String, names: Vec<String> },
}

/// The merge of a resource history read in progress, shared with the read
/// in flight. A clone starts over: a cloned state never inherits a read.
#[derive(Debug, Default)]
pub(crate) struct HistoryRead(pub(crate) Arc<tokio::sync::Mutex<Option<ResourceHistory>>>);

impl Clone for HistoryRead {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// The selected resource, a bucket in its own Region: an entered bucket
/// stands in this tab's Region, and its own, once read, is where S3 records
/// its events and AWS Config its configuration.
pub(crate) fn selected(app: &App) -> Option<Resource> {
    let mut resource = crate::finder::related::selected(app)?;
    if resource.kind == ResourceKind::Bucket {
        resource.region = app
            .s3_state
            .buckets
            .items
            .iter()
            .find(|bucket| bucket.name == resource.id)
            .map(|bucket| bucket.region.clone())
            .unwrap_or_default();
    }
    Some(resource)
}

/// The history Ctrl+T opens here: its label, the names it looks up and the
/// Region that records it. None with no resource selected, or none whose
/// names were read.
pub(crate) fn target(app: &App) -> Option<(String, Vec<String>, String)> {
    let resource = selected(app)?;
    let names = history_names(&resource, &app.aws.config.account_id);
    if names.is_empty() {
        return None;
    }
    let region = history_region(&resource, &app.aws.config.region)?.to_string();
    Some((label(&resource), names, region))
}

/// Ctrl+T reads something here: the status bar says so only then.
pub fn available(app: &App) -> bool {
    app.mode == Mode::Normal && target(app).is_some()
}

/// `Role Admin`, `Instance i-0abc (web)`: the kind and the name people know
/// it by, with its Name tag or alias.
pub(crate) fn label(resource: &Resource) -> String {
    let known = if resource.kind == ResourceKind::Function
        || (resource.id.starts_with("arn:") && !resource.name.is_empty())
    {
        &resource.name
    } else {
        &resource.id
    };
    let mut label = format!("{} {known}", resource.kind.label());
    if !resource.name.is_empty() && resource.name != *known {
        label.push_str(&format!(" ({})", resource.name));
    }
    label
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if *action != Action::OpenEventHistory {
        return false;
    }
    if let Some((label, names, region)) = target(app) {
        let other = (region != app.aws.config.region).then(|| app.aws.in_region(&region));
        crate::finder::navigation::start_view(app, Service::CloudTrailEvents, other);
        app.cloudtrail_state.lookup = Some(EventLookup::Resource { label, names });
        crate::cloudtrail::inventory::request(app);
    }
    true
}

#[cfg(test)]
mod tests;
