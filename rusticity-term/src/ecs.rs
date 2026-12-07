//! ECS › Clusters: the read-only cluster list on the shared spec table,
//! filled by one tab-owned read, bounded by 30s per call. No cluster page
//! yet: Enter and Right expand a row, so clusters are not bookmarkable.
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    console::ConsoleUrl,
    elb::keys,
    keymap::Action,
    spec_table::{Spec, Texts},
    vpc::list,
};
use ratatui::prelude::*;
use rusticity_core::{ecs::EcsCluster, EcsClient};

/// The console columns, in console order.
pub(crate) const COLUMNS: Spec<EcsCluster> = &[
    ("Cluster", |c| c.name.clone()),
    ("Services", |c| c.active_services.to_string()),
    ("Tasks", |c| {
        format!("{} Pending | {} Running", c.pending_tasks, c.running_tasks)
    }),
    ("Container instances", |c| c.container_instances.to_string()),
    ("CloudWatch monitoring", |c| {
        monitoring(&c.container_insights)
    }),
    ("Capacity provider strategy", |c| {
        if c.capacity_providers.is_empty() {
            "No default found".into()
        } else {
            c.capacity_providers.join(", ")
        }
    }),
];

/// The `containerInsights` setting as the console names it; a cluster with
/// no setting says nothing.
fn monitoring(setting: &str) -> String {
    match setting {
        "" => String::new(),
        "enabled" => "Container Insights".into(),
        "enhanced" => "Container Insights with enhanced observability".into(),
        "disabled" => "Default".into(),
        other => other.into(),
    }
}

/// Embedded at `app.ecs_state`.
pub type State = list::State<EcsCluster>;

impl Default for State {
    fn default() -> Self {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::State::new(list::table(COLUMNS, &all, "Cluster"), |c| &c.name)
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::EcsClusters
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:ecs-clusters")
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    app.ecs_state.request(scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.ecs_state.inventory.mark_loaded(scope);
}

/// The ARN `y` copies.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    app.ecs_state
        .selected()
        .map(|c| c.arn.clone())
        .filter(|arn| !arn.is_empty())
}

fn state(app: &mut App) -> &mut State {
    &mut app.ecs_state
}

fn input(app: &mut App, action: &Action) -> bool {
    let selected = crate::spec_table::on_yank(action, || selected_arn(app));
    let (state, keys) = keys!(app, ecs_state, selected);
    crate::spec_table::input(&mut state.list, keys, action)
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    active(app)
        && list::handle_action(
            app,
            list::Service {
                state,
                request,
                input,
            },
            action,
        )
}

/// Drive the list read; called for the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    let scope = scope(app);
    let read = EcsClient::new(app.aws.config.clone());
    app.ecs_state
        .drive(&scope, "ECS clusters read", async move {
            read.list_clusters().await
        })
        .await
}

pub fn breadcrumb() -> Vec<String> {
    vec!["ECS".into(), "Clusters".into()]
}

/// The console Clusters page.
pub fn console_url(app: &App) -> String {
    let region = &app.aws.config.region;
    ConsoleUrl::regional(region, "/ecs/v2/clusters")
        .query("region", region)
        .finish()
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.ecs_state;
    crate::spec_table::render(
        frame,
        app,
        &state.list,
        Texts {
            title: "Clusters",
            placeholder: "Filter clusters",
            no_items: "No clusters in this Region.",
        },
        state.inventory.status(),
        state.inventory.error(),
        list::style,
        area,
    );
}

#[cfg(test)]
mod tests;
