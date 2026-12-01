//! VPC › Network ACLs: the read-only list with the subnets and rule counts
//! of each ACL. No detail view; Enter expands a row.
use super::list;
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    elb::keys,
    keymap::Action,
    spec_table::{Spec, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{vpc::NetworkAcl, VpcClient};

/// `subnet-1`, or `3 Subnets` as the console counts several.
fn associated(ids: &[String]) -> String {
    match ids {
        [] => String::new(),
        [one] => one.clone(),
        many => format!("{} Subnets", many.len()),
    }
}

fn rules(count: usize, direction: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {direction} rule{plural}")
}

/// The console columns, in console order. Name is not one; the filter
/// matches it, as in the VPC list.
pub(crate) const COLUMNS: Spec<NetworkAcl> = &[
    ("Network ACL ID", |a| a.network_acl_id.clone()),
    ("Associated with", |a| associated(&a.subnets)),
    ("Default", |a| list::yes_no(a.is_default)),
    ("VPC ID", |a| a.vpc_id.clone()),
    ("Inbound rules count", |a| rules(a.inbound_rules, "Inbound")),
    ("Outbound rules count", |a| {
        rules(a.outbound_rules, "Outbound")
    }),
    ("Owner", |a| a.owner_id.clone()),
];

/// Embedded at `app.network_acls_state`.
pub type State = list::State<NetworkAcl>;

impl Default for State {
    fn default() -> Self {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::State::new(list::table(COLUMNS, &all, "Network ACL ID").searching(|a| a.name.clone()))
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::VpcNetworkAcls
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:vpc-network-acls")
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    app.network_acls_state.request(scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.network_acls_state.inventory.mark_loaded(scope);
}

/// The ARN `y` copies.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    app.network_acls_state
        .selected()
        .map(|a| a.arn.clone())
        .filter(|arn| !arn.is_empty())
}

fn state(app: &mut App) -> &mut State {
    &mut app.network_acls_state
}

fn input(app: &mut App, action: &Action) -> bool {
    let selected = selected_arn(app);
    let (state, keys) = keys!(app, network_acls_state, selected);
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
    app.network_acls_state
        .drive(&scope, "Network ACLs read", async move {
            read.list_network_acls().await
        })
        .await
}

pub fn breadcrumb() -> Vec<String> {
    vec!["VPC".into(), "Network ACLs".into()]
}

pub fn console_url(app: &App) -> String {
    super::console_url_list(&app.aws.config.region, "acls:")
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.network_acls_state;
    crate::spec_table::render(
        frame,
        app,
        &state.list,
        Texts {
            title: "Network ACLs",
            placeholder: "Filter network ACLs",
            no_items: "No network ACLs in this Region.",
        },
        state.inventory.status(),
        state.inventory.error(),
        list::style,
        area,
    );
}
