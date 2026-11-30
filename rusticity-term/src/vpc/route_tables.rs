//! VPC › Route tables: the read-only list with each table's explicit subnet
//! and edge associations. No detail view; Enter expands a row.
use super::list;
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    elb::keys,
    keymap::Action,
    spec_table::{Spec, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{vpc::RouteTable, VpcClient};

/// The subnet of one explicit association, else how many there are.
fn subnets(ids: &[String]) -> String {
    match ids {
        [] => String::new(),
        [one] => one.clone(),
        many => format!("{} subnets", many.len()),
    }
}

/// The console columns, in console order. Name is not one; the filter
/// matches it, as in the VPC list.
pub(crate) const COLUMNS: Spec<RouteTable> = &[
    ("Route table ID", |r| r.route_table_id.clone()),
    ("Explicit subnet associations", |r| {
        subnets(&r.explicit_subnets)
    }),
    ("Edge associations", |r| r.edge_gateways.join(", ")),
    ("Main", |r| list::yes_no(Some(r.main))),
    ("VPC", |r| r.vpc_id.clone()),
    ("Owner ID", |r| r.owner_id.clone()),
];

/// Embedded at `app.route_tables_state`.
pub type State = list::State<RouteTable>;

impl Default for State {
    fn default() -> Self {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::State::new(list::table(COLUMNS, &all, "Route table ID").searching(|r| r.name.clone()))
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::VpcRouteTables
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:vpc-route-tables")
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    app.route_tables_state.request(scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.route_tables_state.inventory.mark_loaded(scope);
}

/// The ARN `y` copies.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    app.route_tables_state
        .selected()
        .map(|r| r.arn.clone())
        .filter(|arn| !arn.is_empty())
}

fn state(app: &mut App) -> &mut State {
    &mut app.route_tables_state
}

fn input(app: &mut App, action: &Action) -> bool {
    let selected = selected_arn(app);
    let (state, keys) = keys!(app, route_tables_state, selected);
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
    app.route_tables_state
        .drive(&scope, "Route tables read", async move {
            read.list_route_tables().await
        })
        .await
}

pub fn breadcrumb() -> Vec<String> {
    vec!["VPC".into(), "Route tables".into()]
}

pub fn console_url(app: &App) -> String {
    super::console_url_list(&app.aws.config.region, "RouteTables:")
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.route_tables_state;
    crate::spec_table::render(
        frame,
        app,
        &state.list,
        Texts {
            title: "Route tables",
            placeholder: "Filter route tables",
            no_items: "No route tables in this Region.",
        },
        state.inventory.status(),
        state.inventory.error(),
        list::style,
        area,
    );
}
