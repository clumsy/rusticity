//! Resource Explorer › Resources: the console Resource search page. The
//! filter line holds the query, which Resource Explorer runs with a view of
//! the tab's Region (its default view until another is chosen); dropdowns in
//! the same line apply a console query template and choose the view.
//! Read-only.
//!
//! The tab searches when it opens (an empty query: everything the view
//! holds). Enter in the filter searches the typed query, Esc puts back the
//! query on screen, and Ctrl+R runs that query again. Enter on a result opens
//! it in its Rusticity view, in a new tab, as a finder result opens; a type
//! with no view only expands its row. A query of filters
//! only is listed past 1,000 resources; one with keywords stops at 1,000.
//! Every search clears the results at once and reads the views again, and a
//! change of the tab's AWS context goes back to the default view and searches
//! again, so no result or view outlives the context it was read in.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    common::{InputFocus, SortDirection},
    console::{component, ConsoleUrl},
    elb::{keys, DetailRead},
    keymap::{Action, Mode},
    sort::SortOrder,
    spec_table::{Spec, Table, Texts},
};
use ratatui::prelude::*;
use rusticity_core::finder::{Resource, ResourceKind};
use rusticity_core::resource_explorer::{self, ExplorerResource, ResourceSearch};

/// The query template dropdown.
pub(crate) const TEMPLATE: &str = "ResourceExplorerTemplate";
/// The view dropdown; its options come from the last read.
pub(crate) const VIEW: &str = "ResourceExplorerView";

/// The console result columns, in console order.
pub(crate) const COLUMNS: Spec<ExplorerResource> = &[
    ("Identifier", |r| r.identifier.clone()),
    ("Service", |r| r.service.clone()),
    ("Resource type", |r| r.resource_type.clone()),
    ("Region", |r| r.region.clone()),
    ("Owner account", |r| r.owner_account.clone()),
    ("Application", |r| r.application.clone()),
    // The number of tags; empty when the view does not include tags.
    ("Tags", |r| {
        r.tags
            .as_ref()
            .map(|t| t.len().to_string())
            .unwrap_or_default()
    }),
];

/// The console query templates, in console order.
pub(crate) const TEMPLATES: &[&str] = &[
    "Tagged resources",
    "All untagged resources",
    "All non-taggable resources",
    "All untagged resources of [type]",
    "Resources not in [application]",
    "All resources in [application]",
    "Amazon EC2 resources that are not instances in [application]",
];

/// The query of each template. One that ends with `:` takes a value: a
/// resource type such as `ec2:volume`, or an application name.
pub(crate) const TEMPLATE_QUERIES: &[&str] = &[
    "tag:all",
    "tag:none",
    "-resourcetype.supports:tags",
    "tag:none resourcetype:",
    "-application:",
    "application:",
    "service:ec2 -resourcetype:ec2:instance application:",
];

/// The resource Enter opens, when its type has a Rusticity view. A bucket or
/// an IAM ARN names no Region; the result does.
fn target(r: &ExplorerResource) -> Option<Resource> {
    let mut resource =
        Resource::from_arn(&r.arn).filter(|found| found.kind != ResourceKind::Reference)?;
    if resource.region.is_empty() {
        resource.region = r.region.clone();
    }
    Some(resource)
}

/// An expanded result: its ARN, where Enter opens it, its report time, then
/// each tag.
fn details(r: &ExplorerResource) -> Vec<String> {
    let mut lines = vec![format!("ARN: {}", r.arn)];
    lines.push(match target(r) {
        Some(resource) => format!(
            "Rusticity view: {}",
            crate::finder::navigation::service(resource.kind).name()
        ),
        None => "Rusticity view: none for this resource type yet".into(),
    });
    if !r.last_reported_at.is_empty() {
        lines.push(format!(
            "Last reported: {}",
            crate::common::format_iso_timestamp(&r.last_reported_at)
        ));
    }
    match &r.tags {
        None => lines.push("Tags: the view does not include tags".into()),
        Some(tags) => lines.extend(tags.iter().map(|(k, v)| {
            format!(
                "Tag: {k}: {}",
                if v.is_empty() { "(empty value)" } else { v }
            )
        })),
    }
    lines
}

/// Embedded at `app.resource_explorer_state`.
pub struct State {
    /// The query of the results on screen; Ctrl+R runs it again.
    pub(crate) query: String,
    /// The chosen view; None is the default view of the Region.
    pub(crate) view: Option<String>,
    /// None until the tab first searches.
    pub(crate) read: Option<DetailRead<ResourceSearch>>,
    /// Its filter text is the query being typed.
    pub(crate) list: Table<ExplorerResource>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            query: String::new(),
            view: None,
            read: None,
            list: Table::new(COLUMNS)
                .querying()
                .with_dropdown(TEMPLATE, "Query template", TEMPLATES)
                .with_dropdown(VIEW, "View", &[])
                .sorted_by(SortOrder::new("Identifier", SortDirection::Asc))
                .detailing(details),
        }
    }
}

impl State {
    pub(crate) fn load_status(&self) -> ReadStatus {
        self.read.as_ref().map_or(ReadStatus::Idle, |r| r.status())
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::ResourceExplorerResources
}

pub(crate) fn scope(app: &App) -> ReadScope {
    let view = app
        .resource_explorer_state
        .view
        .as_deref()
        .unwrap_or("default");
    ReadScope::from_app(app, format!("resource-explorer:{view}"))
}

/// Clear the results and views at once and queue a search for `query`.
fn search(app: &mut App, query: String) {
    let scope = scope(app);
    let state = &mut app.resource_explorer_state;
    state.list.clear();
    state.list.set_dropdown(VIEW, "View".into(), Vec::new(), 0);
    state.list.rows.filter = query.clone();
    state.list.focus = InputFocus::Filter;
    state.query = query;
    state.read = Some(DetailRead::requested(scope));
}

/// The tab runtime asks for a fresh read: the query on screen again.
pub fn request(app: &mut App) {
    let query = app.resource_explorer_state.query.clone();
    search(app, query);
}

/// Esc while searching cancels; otherwise Esc is not ours.
fn cancel(app: &mut App) -> bool {
    let state = &mut app.resource_explorer_state;
    match state.read.as_mut() {
        Some(read) if read.is_busy() => {
            read.cancel();
            state.list.clear();
            true
        }
        _ => false,
    }
}

/// Enter on the template list: put its query in the filter. A template that
/// takes a value waits for it; any other searches at once.
fn apply_template(app: &mut App, index: usize) {
    let query = TEMPLATE_QUERIES[index].to_string();
    if query.ends_with(':') {
        let list = &mut app.resource_explorer_state.list;
        list.rows.filter = query;
        list.focus = InputFocus::Filter;
        return;
    }
    app.mode = Mode::Normal;
    search(app, query);
}

/// Enter on the view list: search the typed query in that view.
fn apply_view(app: &mut App, index: usize) {
    let state = &app.resource_explorer_state;
    let Some(view) = state
        .read
        .as_ref()
        .and_then(|r| r.detail())
        .and_then(|found| choices(found).into_iter().nth(index))
    else {
        return;
    };
    let query = state.list.rows.filter.trim().to_string();
    app.resource_explorer_state.view = Some(view.arn);
    app.mode = Mode::Normal;
    search(app, query);
}

/// The views to choose from: every view of the Region, else the one that
/// answered when the views could not be listed.
fn choices(found: &ResourceSearch) -> Vec<resource_explorer::ExplorerView> {
    if !found.views.is_empty() || found.view_arn.is_empty() {
        return found.views.clone();
    }
    vec![resource_explorer::ExplorerView {
        name: resource_explorer::view_name(&found.view_arn),
        arn: found.view_arn.clone(),
        default: false,
    }]
}

/// The view dropdown after a read: `View: name` of the view that answered,
/// and each view, the default one marked.
fn fill_views(list: &mut Table<ExplorerResource>, found: &ResourceSearch) {
    let views = choices(found);
    let label = if found.view_arn.is_empty() {
        "View".to_string()
    } else {
        format!("View: {}", resource_explorer::view_name(&found.view_arn))
    };
    let options = views
        .iter()
        .map(|v| {
            if v.default {
                format!("{} (default)", v.name)
            } else {
                v.name.clone()
            }
        })
        .collect();
    let current = views
        .iter()
        .position(|v| v.arn == found.view_arn)
        .unwrap_or(0);
    list.set_dropdown(VIEW, label, options, current);
}

/// Enter on a result: hand it to the event loop, which opens it as it opens a
/// finder result. A type with no view expands instead; its details say why.
fn open(app: &mut App) -> bool {
    let list = &mut app.resource_explorer_state.list;
    let rows = list.filtered();
    let Some(found) = list.rows.get_selected(&rows).map(target) else {
        return true;
    };
    match found {
        Some(resource) => app.resource_finder.pending_open = Some(resource),
        None => list.rows.toggle_expand(),
    }
    true
}

/// The key opens the highlighted result, through the event loop.
pub fn opens(app: &App, action: Option<Action>) -> bool {
    active(app) && app.mode == Mode::Normal && action == Some(Action::Select)
}

/// The ARN `y` copies.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    let list = &app.resource_explorer_state.list;
    let rows = list.filtered();
    list.rows.get_selected(&rows).map(|r| r.arn.clone())
}

fn list_input(app: &mut App, action: &Action) -> bool {
    let selected = crate::spec_table::on_yank(action, || selected_arn(app));
    let (state, keys) = keys!(app, resource_explorer_state, selected);
    crate::spec_table::input(&mut state.list, keys, action)
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app)
        || !matches!(
            app.mode,
            Mode::Normal | Mode::FilterInput | Mode::ErrorModal
        )
    {
        return false;
    }
    match app.mode {
        Mode::ErrorModal => {
            if crate::elb::retry_from_error(app, action) {
                request(app);
                return true;
            }
            return false;
        }
        Mode::FilterInput => match action {
            Action::ApplyFilter => {
                let state = &app.resource_explorer_state;
                match state.list.dropdown_choice() {
                    Some((TEMPLATE, index)) => {
                        apply_template(app, index);
                        return true;
                    }
                    Some((_, index)) => {
                        apply_view(app, index);
                        return true;
                    }
                    None => {}
                }
                if state.list.focus == InputFocus::Filter {
                    let query = state.list.rows.filter.trim().to_string();
                    app.mode = Mode::Normal;
                    search(app, query);
                    return true;
                }
            }
            Action::CloseMenu => {
                // Leave the typed query: the filter shows the query on screen.
                let state = &mut app.resource_explorer_state;
                state.list.rows.filter = state.query.clone();
                state.list.focus = InputFocus::Filter;
                app.mode = Mode::Normal;
                return true;
            }
            _ => {}
        },
        _ => match action {
            Action::Refresh => {
                request(app);
                return true;
            }
            Action::GoBack => return cancel(app),
            Action::Select => return open(app),
            Action::OpenColumnSelector => return false,
            _ if crate::elb::global(action) => return false,
            _ => {}
        },
    }
    list_input(app, action)
}

/// Drive the search; called for the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    let scope = scope(app);
    let Some(read) = app.resource_explorer_state.read.as_mut() else {
        return false;
    };
    if !read.matches_scope(&scope) {
        // The profile, Region, account or role moved: search again in it,
        // with its default view, as a view belongs to one Region.
        app.resource_explorer_state.view = None;
        request(app);
        return true;
    }
    let config = app.aws.config.clone();
    let query = app.resource_explorer_state.query.clone();
    let view = app.resource_explorer_state.view.clone();
    let state = &mut app.resource_explorer_state;
    let read = state.read.as_mut().unwrap();
    let (moved, arrived) = read
        .drive(&scope, "Resource search failed", || async move {
            resource_explorer::search(&config, &query, view.as_deref())
                .await
                .map(Box::new)
                .map_err(|e| format!("{e:#}"))
        })
        .await;
    if arrived {
        state.list.clear();
        if let Some(found) = state.read.as_ref().and_then(|r| r.detail()) {
            state.list.rows.items = found.resources.clone().into();
            state.list.partial = !found.complete;
            fill_views(&mut state.list, found);
        }
    }
    moved
}

pub fn breadcrumb() -> Vec<String> {
    vec!["Resource Explorer".into(), "Resources".into()]
}

/// The console search page with the query on screen, in the chosen view:
/// `#/search?query=…&view=…`, as the console writes it. With no view chosen
/// the console searches the default view, as here.
pub fn console_url(app: &App) -> String {
    let region = &app.aws.config.region;
    let state = &app.resource_explorer_state;
    let mut params = Vec::new();
    if !state.query.trim().is_empty() {
        params.push(format!("query={}", component(&state.query)));
    }
    if let Some(view) = &state.view {
        params.push(format!("view={}", component(view)));
    }
    let mut route = "/search".to_string();
    if !params.is_empty() {
        route = format!("{route}?{}", params.join("&"));
    }
    ConsoleUrl::regional(region, "/resource-explorer/home")
        .query("region", region)
        .fragment(route)
        .finish()
}

/// The query on screen as the call that reads it: `list-resources` for a
/// query of filters only, else `search`, in the chosen view.
pub(crate) fn cli_target(app: &App) -> (&'static str, serde_json::Value) {
    let state = &app.resource_explorer_state;
    let (operation, mut input) = if resource_explorer::filter_only(&state.query) {
        let input = if state.query.trim().is_empty() {
            serde_json::json!({})
        } else {
            serde_json::json!({ "Filters": { "FilterString": state.query } })
        };
        ("resource-explorer-2 list-resources", input)
    } else {
        (
            "resource-explorer-2 search",
            serde_json::json!({ "QueryString": state.query }),
        )
    };
    if let Some(view) = &state.view {
        input["ViewArn"] = serde_json::json!(view);
    }
    (operation, input)
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.resource_explorer_state;
    let (status, error) = match &state.read {
        Some(read) => (read.status(), read.error()),
        None => (ReadStatus::Idle, None),
    };
    crate::spec_table::render(
        frame,
        app,
        &state.list,
        Texts {
            title: "Resources",
            placeholder: "Query: keywords and filters, such as service:ec2 tag:none",
            no_items: "No resources match this query.",
        },
        status,
        error,
        |_| Style::default(),
        area,
    );
}

#[cfg(test)]
mod tests;
