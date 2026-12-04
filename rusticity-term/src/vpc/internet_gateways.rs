//! VPC › Internet gateways: the read-only list with the attachment of each
//! gateway. No detail view; Enter expands a row.
use super::list;
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    elb::keys,
    keymap::Action,
    spec_table::{Spec, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{vpc::InternetGateway, VpcClient};

/// The console columns, in console order. Name is not one; the filter
/// matches it, as in the VPC list.
pub(crate) const COLUMNS: Spec<InternetGateway> = &[
    ("Internet gateway ID", |g| g.internet_gateway_id.clone()),
    ("State", |g| super::attachment_label(&g.state)),
    ("VPC ID", |g| g.vpc_id.clone()),
    ("Owner", |g| g.owner_id.clone()),
];

/// Embedded at `app.internet_gateways_state`.
pub type State = list::State<InternetGateway>;

impl Default for State {
    fn default() -> Self {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::State::new(
            list::table(COLUMNS, &all, "Internet gateway ID").searching(|g| g.name.clone()),
            |g| &g.internet_gateway_id,
        )
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::VpcInternetGateways
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:vpc-internet-gateways")
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    app.internet_gateways_state.request(scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.internet_gateways_state.inventory.mark_loaded(scope);
}

/// The ARN `y` copies.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    app.internet_gateways_state
        .selected()
        .map(|g| g.arn.clone())
        .filter(|arn| !arn.is_empty())
}

fn state(app: &mut App) -> &mut State {
    &mut app.internet_gateways_state
}

fn input(app: &mut App, action: &Action) -> bool {
    let selected = crate::spec_table::on_yank(action, || selected_arn(app));
    let (state, keys) = keys!(app, internet_gateways_state, selected);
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
    app.internet_gateways_state
        .drive(&scope, "Internet gateways read", async move {
            read.list_internet_gateways().await
        })
        .await
}

pub fn breadcrumb() -> Vec<String> {
    vec!["VPC".into(), "Internet gateways".into()]
}

pub fn console_url(app: &App) -> String {
    super::console_url_list(&app.aws.config.region, "igws:")
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.internet_gateways_state;
    crate::spec_table::render(
        frame,
        app,
        &state.list,
        Texts {
            title: "Internet gateways",
            placeholder: "Filter internet gateways",
            no_items: "No internet gateways in this Region.",
        },
        state.inventory.status(),
        state.inventory.error(),
        list::style,
        area,
    );
}
