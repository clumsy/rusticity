//! VPC › NAT gateways: the read-only list, zonal and regional, with the
//! primary address of each gateway. No detail view; Enter expands a row.
use super::list;
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    elb::{keys, words},
    keymap::Action,
    spec_table::{Spec, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{vpc::NatGateway, VpcClient};

/// The console columns, in console order. Name is not one; the filter
/// matches it, as in the VPC list.
pub(crate) const COLUMNS: Spec<NatGateway> = &[
    ("NAT gateway ID", |n| n.nat_gateway_id.clone()),
    ("Connectivity type", |n| words(&n.connectivity_type)),
    ("Availability mode", |n| words(&n.availability_mode)),
    ("State", |n| super::state_label(&n.state).0),
    ("State message", |n| n.state_message.clone()),
    ("Primary public IPv4 address", |n| {
        n.primary_public_ip.clone()
    }),
    ("Primary private IPv4 address", |n| {
        n.primary_private_ip.clone()
    }),
    ("Primary network interface ID", |n| {
        n.primary_network_interface.clone()
    }),
    ("VPC", |n| n.vpc_id.clone()),
    ("Subnet", |n| n.subnet_id.clone()),
    ("Created", |n| n.created.clone()),
    ("Deleted", |n| n.deleted.clone()),
];

/// Embedded at `app.nat_gateways_state`.
pub type State = list::State<NatGateway>;

impl Default for State {
    fn default() -> Self {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::State::new(list::table(COLUMNS, &all, "NAT gateway ID").searching(|n| n.name.clone()))
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::VpcNatGateways
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:vpc-nat-gateways")
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    app.nat_gateways_state.request(scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.nat_gateways_state.inventory.mark_loaded(scope);
}

/// The ARN `y` copies.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    app.nat_gateways_state
        .selected()
        .map(|n| n.arn.clone())
        .filter(|arn| !arn.is_empty())
}

fn state(app: &mut App) -> &mut State {
    &mut app.nat_gateways_state
}

fn input(app: &mut App, action: &Action) -> bool {
    let selected = selected_arn(app);
    let (state, keys) = keys!(app, nat_gateways_state, selected);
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
    app.nat_gateways_state
        .drive(&scope, "NAT gateways read", async move {
            read.list_nat_gateways().await
        })
        .await
}

pub fn breadcrumb() -> Vec<String> {
    vec!["VPC".into(), "NAT gateways".into()]
}

pub fn console_url(app: &App) -> String {
    super::console_url_list(&app.aws.config.region, "NatGateways:")
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.nat_gateways_state;
    crate::spec_table::render(
        frame,
        app,
        &state.list,
        Texts {
            title: "NAT gateways",
            placeholder: "Filter NAT gateways",
            no_items: "No NAT gateways in this Region.",
        },
        state.inventory.status(),
        state.inventory.error(),
        list::style,
        area,
    );
}
