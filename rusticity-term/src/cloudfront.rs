//! CloudFront › Distributions: the read-only list of the distributions of
//! the account on the shared spec table, filled by one tab-owned read,
//! bounded by 30s. CloudFront is global: every Region lists the same
//! distributions, and the console links and CLI commands name no Region. No
//! distribution page yet: Enter and Right expand a row, so distributions are
//! not bookmarkable.
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    console::ConsoleUrl,
    elb::keys,
    keymap::Action,
    spec_table::{Spec, Texts},
    vpc::list::{self, yes_no},
};
use ratatui::prelude::*;
use rusticity_core::{CloudFrontClient, Distribution};

/// The console columns: those it shows first, then more from the summary.
pub(crate) const COLUMNS: Spec<Distribution> = &[
    ("ID", |d| d.id.clone()),
    ("Description", |d| d.comment.clone()),
    ("Domain name", |d| d.domain_name.clone()),
    ("Alternate domain names", |d| d.aliases.join(", ")),
    ("Origins", |d| d.origins.join(", ")),
    ("Status", status),
    ("Last modified", last_modified),
    ("ARN", |d| d.arn.clone()),
    ("Price class", |d| price_class(&d.price_class)),
    ("HTTP version", |d| http_version(&d.http_version)),
    ("IPv6", |d| on_off(d.ipv6, &d.id)),
    ("Custom SSL certificate", |d| d.certificate.clone()),
    ("Web ACL", |d| d.web_acl.clone()),
    ("Staging", |d| {
        yes_no((!d.id.is_empty()).then_some(d.staging))
    }),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "ID",
    "Description",
    "Domain name",
    "Alternate domain names",
    "Origins",
    "Status",
    "Last modified",
];

/// Whether it takes requests; nothing for a row not read.
fn status(d: &Distribution) -> String {
    on_off(d.enabled, &d.id)
}

fn on_off(on: bool, id: &str) -> String {
    match (id.is_empty(), on) {
        (true, _) => String::new(),
        (false, true) => "Enabled".into(),
        (false, false) => "Disabled".into(),
    }
}

/// Deploying while a change goes out to the edge, as the console shows it.
fn last_modified(d: &Distribution) -> String {
    if d.status == "InProgress" {
        "Deploying".into()
    } else {
        d.last_modified.clone()
    }
}

/// The console names of the price classes.
fn price_class(raw: &str) -> String {
    match raw {
        "PriceClass_All" => "Use all edge locations (best performance)".into(),
        "PriceClass_200" => "Use North America, Europe, Asia, Middle East, and Africa".into(),
        "PriceClass_100" => "Use only North America and Europe".into(),
        _ => raw.into(),
    }
}

fn http_version(raw: &str) -> String {
    match raw {
        "http1.1" => "HTTP/1.1".into(),
        "http2" => "HTTP/2".into(),
        "http3" => "HTTP/3".into(),
        "http2and3" => "HTTP/2 and HTTP/3".into(),
        _ => raw.into(),
    }
}

/// Enabled green; Disabled and Deploying yellow.
fn style(text: &str) -> Style {
    match text {
        "Enabled" => Style::default().fg(Color::Green),
        "Disabled" | "Deploying" => Style::default().fg(Color::Yellow),
        _ => Style::default(),
    }
}

/// Embedded at `app.cloudfront_state`.
pub type State = list::State<Distribution>;

impl Default for State {
    fn default() -> Self {
        list::State::new(list::table(COLUMNS, SHOWN, "ID"), |d| &d.id)
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::CloudFrontDistributions
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:cloudfront-distributions")
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    app.cloudfront_state.request(scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.cloudfront_state.inventory.mark_loaded(scope);
}

/// The ARN `y` copies.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    app.cloudfront_state
        .selected()
        .map(|d| d.arn.clone())
        .filter(|arn| !arn.is_empty())
}

fn state(app: &mut App) -> &mut State {
    &mut app.cloudfront_state
}

fn input(app: &mut App, action: &Action) -> bool {
    let selected = crate::spec_table::on_yank(action, || selected_arn(app));
    let (state, keys) = keys!(app, cloudfront_state, selected);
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
    let read = CloudFrontClient::new(app.aws.config.clone());
    app.cloudfront_state
        .drive(&scope, "CloudFront distributions read", async move {
            read.list_distributions().await
        })
        .await
}

pub fn breadcrumb() -> Vec<String> {
    vec!["CloudFront".into(), "Distributions".into()]
}

/// The console Distributions page, which is global: no Region in it.
pub fn console_url(app: &App) -> String {
    ConsoleUrl::global(&app.aws.config.region, "/cloudfront/v4/home")
        .fragment("/distributions")
        .finish()
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.cloudfront_state;
    crate::spec_table::render(
        frame,
        app,
        &state.list,
        Texts {
            title: "Distributions",
            placeholder: "Search all distributions",
            no_items: "No distributions in this account.",
        },
        state.inventory.status(),
        state.inventory.error(),
        style,
        area,
    );
}

#[cfg(test)]
mod tests;
