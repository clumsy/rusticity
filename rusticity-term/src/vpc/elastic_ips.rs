//! VPC › Elastic IPs: the read-only list of Elastic IP addresses with the
//! association and reverse DNS record of each. No detail view; Enter expands
//! a row.
use super::list;
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    elb::keys,
    keymap::Action,
    spec_table::{Spec, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{vpc::ElasticIp, VpcClient};

/// The console columns, in console order. Name is not one; the filter
/// matches it, as in the VPC list.
pub(crate) const COLUMNS: Spec<ElasticIp> = &[
    ("Allocated IPv4 address", |a| a.public_ip.clone()),
    ("Allocation ID", |a| a.allocation_id.clone()),
    ("Reverse DNS record", |a| a.reverse_dns.clone()),
    ("Associated instance ID", |a| a.instance_id.clone()),
    ("Private IP address", |a| a.private_ip.clone()),
    ("Association ID", |a| a.association_id.clone()),
    ("Network interface owner account ID", |a| {
        a.network_interface_owner_id.clone()
    }),
    ("Network border group", |a| a.network_border_group.clone()),
];

/// Embedded at `app.elastic_ips_state`.
pub type State = list::State<ElasticIp>;

impl Default for State {
    fn default() -> Self {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::State::new(
            list::table(COLUMNS, &all, "Allocated IPv4 address").searching(|a| a.name.clone()),
            |a| &a.allocation_id,
        )
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::VpcElasticIps
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:vpc-elastic-ips")
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    app.elastic_ips_state.request(scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.elastic_ips_state.inventory.mark_loaded(scope);
}

/// The ARN `y` copies.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    app.elastic_ips_state
        .selected()
        .map(|a| a.arn.clone())
        .filter(|arn| !arn.is_empty())
}

fn state(app: &mut App) -> &mut State {
    &mut app.elastic_ips_state
}

fn input(app: &mut App, action: &Action) -> bool {
    let selected = selected_arn(app);
    let (state, keys) = keys!(app, elastic_ips_state, selected);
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
    app.elastic_ips_state
        .drive(&scope, "Elastic IP addresses read", async move {
            read.list_elastic_ips().await
        })
        .await
}

pub fn breadcrumb() -> Vec<String> {
    vec!["VPC".into(), "Elastic IPs".into()]
}

pub fn console_url(app: &App) -> String {
    super::console_url_list(&app.aws.config.region, "Addresses:")
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.elastic_ips_state;
    crate::spec_table::render(
        frame,
        app,
        &state.list,
        Texts {
            title: "Elastic IP addresses",
            placeholder: "Filter Elastic IP addresses",
            no_items: "No Elastic IP addresses in this Region.",
        },
        state.inventory.status(),
        state.inventory.error(),
        list::style,
        area,
    );
}
