//! Systems Manager › Parameter Store: the read-only list of the parameters of
//! the Region on the shared spec table, filled by one tab-owned read, bounded
//! by 30s. Metadata only: no parameter value is ever read. No parameter page
//! yet: Enter and Right expand a row, so parameters are not bookmarkable.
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
use rusticity_core::{ssm::SsmParameter, SsmClient};

/// The console columns: the four it shows first, then those its preferences
/// add.
pub(crate) const COLUMNS: Spec<SsmParameter> = &[
    ("Name", |p| p.name.clone()),
    ("Tier", |p| p.tier.clone()),
    ("Type", |p| p.parameter_type.clone()),
    ("Last modified", |p| p.last_modified.clone()),
    ("Description", |p| p.description.clone()),
    ("Version", |p| version(p.version)),
    ("Last modified user", |p| p.last_modified_user.clone()),
    ("Data type", |p| p.data_type.clone()),
    ("KMS key ID", |p| p.key_id.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &["Name", "Tier", "Type", "Last modified"];

/// Every parameter has version 1 or later; 0 is a version not read.
fn version(version: i64) -> String {
    if version > 0 {
        version.to_string()
    } else {
        String::new()
    }
}

/// Embedded at `app.ssm_state`.
pub type State = list::State<SsmParameter>;

impl Default for State {
    fn default() -> Self {
        list::State::new(
            list::table(COLUMNS, SHOWN, "Name")
                // Version 10 comes after version 9.
                .sorting("Version", |p| format!("{:020}", p.version)),
            |p| &p.name,
        )
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::SsmParameters
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:ssm-parameters")
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    app.ssm_state.request(scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.ssm_state.inventory.mark_loaded(scope);
}

/// The ARN `y` copies.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    app.ssm_state
        .selected()
        .map(|p| p.arn.clone())
        .filter(|arn| !arn.is_empty())
}

fn state(app: &mut App) -> &mut State {
    &mut app.ssm_state
}

fn input(app: &mut App, action: &Action) -> bool {
    let selected = crate::spec_table::on_yank(action, || selected_arn(app));
    let (state, keys) = keys!(app, ssm_state, selected);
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
    let read = SsmClient::new(app.aws.config.clone());
    app.ssm_state
        .drive(&scope, "SSM parameters read", async move {
            read.list_parameters().await
        })
        .await
}

pub fn breadcrumb() -> Vec<String> {
    vec!["Systems Manager".into(), "Parameter Store".into()]
}

/// The console My parameters page.
pub fn console_url(app: &App) -> String {
    let region = &app.aws.config.region;
    ConsoleUrl::regional(region, "/systems-manager/parameters")
        .query("region", region)
        .finish()
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.ssm_state;
    crate::spec_table::render(
        frame,
        app,
        &state.list,
        Texts {
            title: "My parameters",
            placeholder: "Filter parameters",
            no_items: "No parameters in this Region.",
        },
        state.inventory.status(),
        state.inventory.error(),
        list::style,
        area,
    );
}

#[cfg(test)]
mod tests;
