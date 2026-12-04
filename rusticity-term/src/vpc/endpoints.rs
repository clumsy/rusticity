//! VPC › Endpoints: the read-only list of VPC endpoints with the service,
//! type and state of each. No detail view; Enter expands a row.
use super::list;
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    elb::keys,
    keymap::Action,
    spec_table::{Spec, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{vpc::VpcEndpoint, VpcClient};

/// The console columns, in console order. Name is not one; the filter
/// matches it, as in the VPC list.
pub(crate) const COLUMNS: Spec<VpcEndpoint> = &[
    ("VPC endpoint ID", |e| e.vpc_endpoint_id.clone()),
    ("VPC ID", |e| e.vpc_id.clone()),
    ("Service name", |e| e.service_name.clone()),
    ("Endpoint type", |e| e.endpoint_type.clone()),
    ("Status", |e| super::state_label(&e.state).0),
    ("Creation time", |e| e.created.clone()),
];

/// Embedded at `app.vpc_endpoints_state`.
pub type State = list::State<VpcEndpoint>;

impl Default for State {
    fn default() -> Self {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::State::new(
            list::table(COLUMNS, &all, "VPC endpoint ID").searching(|e| e.name.clone()),
            |e| &e.vpc_endpoint_id,
        )
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::VpcEndpoints
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:vpc-endpoints")
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    app.vpc_endpoints_state.request(scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.vpc_endpoints_state.inventory.mark_loaded(scope);
}

/// The ARN `y` copies.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    app.vpc_endpoints_state
        .selected()
        .map(|e| e.arn.clone())
        .filter(|arn| !arn.is_empty())
}

fn state(app: &mut App) -> &mut State {
    &mut app.vpc_endpoints_state
}

fn input(app: &mut App, action: &Action) -> bool {
    let selected = crate::spec_table::on_yank(action, || selected_arn(app));
    let (state, keys) = keys!(app, vpc_endpoints_state, selected);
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
    let read = VpcClient::new(app.aws.config.clone());
    app.vpc_endpoints_state
        .drive(&scope, "VPC endpoints read", async move {
            read.list_vpc_endpoints().await
        })
        .await
}

pub fn breadcrumb() -> Vec<String> {
    vec!["VPC".into(), "Endpoints".into()]
}

pub fn console_url(app: &App) -> String {
    super::console_url_list(&app.aws.config.region, "Endpoints:")
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.vpc_endpoints_state;
    crate::spec_table::render(
        frame,
        app,
        &state.list,
        Texts {
            title: "Endpoints",
            placeholder: "Filter endpoints",
            no_items: "No VPC endpoints in this Region.",
        },
        state.inventory.status(),
        state.inventory.error(),
        list::style,
        area,
    );
}
