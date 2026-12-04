//! ACM › Certificates: the read-only certificate list on the shared spec
//! table, filled by one tab-owned read, bounded by 30s. The table opens no
//! detail view, so certificates are not bookmarkable and Ctrl+O always opens
//! the list page.
pub mod columns;

use crate::{
    app::{App, Service},
    async_read::ReadScope,
    console::ConsoleUrl,
    elb::keys,
    keymap::Action,
    spec_table::Texts,
    vpc::list,
};
use ratatui::prelude::*;
use rusticity_core::{AcmClient, Certificate};
use std::collections::HashMap;

pub fn init(i18n: &mut HashMap<String, String>) {
    for (name, key) in columns::LABELS {
        i18n.entry(key.to_string())
            .or_insert_with(|| name.to_string());
    }
}

/// Embedded at `app.acm_state`.
pub type State = list::State<Certificate>;

impl Default for State {
    fn default() -> Self {
        list::State::new(
            list::table(columns::COLUMNS, columns::VISIBLE, "Domain name")
                .searching(|c| c.arn.clone())
                .labeled(columns::LABELS),
            |c| &c.arn,
        )
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::AcmCertificates
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:acm")
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    app.acm_state.request(scope);
}

/// The ARN `y` copies.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    app.acm_state
        .selected()
        .map(|c| c.arn.clone())
        .filter(|arn| !arn.is_empty())
}

fn state(app: &mut App) -> &mut State {
    &mut app.acm_state
}

fn input(app: &mut App, action: &Action) -> bool {
    let selected = crate::spec_table::on_yank(action, || selected_arn(app));
    let (state, keys) = keys!(app, acm_state, selected);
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

/// Drive the list read; called for the owning tab only. Rows come in
/// domain order, then by ARN, so equal cells keep that order.
pub async fn poll(app: &mut App) -> bool {
    let scope = scope(app);
    let read = AcmClient::new(app.aws.config.clone());
    app.acm_state
        .drive(&scope, "ACM certificates read", async move {
            read.list_certificates().await.map(ordered)
        })
        .await
}

/// By domain, then ARN: the order equal cells keep under any sort.
fn ordered(mut rows: Vec<Certificate>) -> Vec<Certificate> {
    rows.sort_by(|a, b| {
        a.domain_name
            .cmp(&b.domain_name)
            .then_with(|| a.arn.cmp(&b.arn))
    });
    rows
}

pub fn breadcrumb() -> Vec<String> {
    vec!["ACM".into(), "Certificates".into()]
}

/// The certificate list page, regardless of the highlighted row.
pub fn console_url(app: &App) -> String {
    let region = &app.aws.config.region;
    ConsoleUrl::regional(region, "/acm/home")
        .query("region", region)
        .fragment("/certificates/list")
        .finish()
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.acm_state;
    crate::spec_table::render(
        frame,
        app,
        &state.list,
        Texts {
            title: "Certificates",
            placeholder: "Search by domain, certificate ID, status, type, or date",
            no_items: "No certificates in this Region.",
        },
        state.inventory.status(),
        state.inventory.error(),
        columns::style,
        area,
    );
}

#[cfg(test)]
mod tests;
