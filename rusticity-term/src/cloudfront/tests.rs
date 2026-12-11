//! App-level tests for CloudFront › Distributions: registration, the
//! console columns, filter, fresh-only refresh and failure, Esc, console, CLI
//! and the row expansion. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::Distribution;

fn distribution(id: &str) -> Distribution {
    Distribution {
        id: id.into(),
        arn: format!("arn:aws:cloudfront::123456789012:distribution/{id}"),
        domain_name: format!("{}.cloudfront.net", id.to_lowercase()),
        origins: vec!["origin.example.com".into()],
        status: "Deployed".into(),
        enabled: true,
        last_modified: "2026-12-01 10:00:00 (UTC)".into(),
        price_class: "PriceClass_All".into(),
        http_version: "http2".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::CloudFrontDistributions;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.cloudfront_state.list.rows.items = vec![
        Distribution {
            comment: "Web site".into(),
            aliases: vec!["www.example.com".into(), "example.com".into()],
            origins: vec![
                "site.s3.us-east-1.amazonaws.com".into(),
                "api.example.com".into(),
            ],
            status: "InProgress".into(),
            price_class: "PriceClass_100".into(),
            http_version: "http2and3".into(),
            ipv6: true,
            certificate: "arn:aws:acm:us-east-1:123456789012:certificate/c1".into(),
            web_acl: "arn:aws:wafv2:us-east-1:123456789012:global/webacl/web/1".into(),
            ..distribution("E2WEB")
        },
        Distribution {
            enabled: false,
            staging: true,
            ..distribution("E1STG")
        },
    ]
    .into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 30)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn ids(app: &App) -> Vec<String> {
    app.cloudfront_state
        .list
        .filtered()
        .iter()
        .map(|d| d.id.clone())
        .collect()
}

fn cell(column: &str, distribution: &Distribution) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(distribution))
}

#[test]
fn the_list_follows_cloudformation_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("CloudFront › Distributions"),
        at("CloudFormation › Stacks") + 1
    );
    assert_eq!(
        Service::CloudFrontDistributions.name(),
        "CloudFront › Distributions"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "distributions".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::CloudFrontDistributions);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    assert!(matches!(
        crate::tab_runtime::status_for(&app, id),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(app.breadcrumbs(), "CloudFront > Distributions");
}

#[test]
fn distributions_show_the_console_columns_by_id() {
    let app = app();
    let columns: Vec<_> =
        crate::preferences::bindings::model_for(&app, Service::CloudFrontDistributions)
            .columns()
            .map(|c| c.id.to_string())
            .collect();
    assert_eq!(
        columns,
        [
            "ID",
            "Description",
            "Domain name",
            "Alternate domain names",
            "Origins",
            "Status",
            "Last modified",
            "ARN",
            "Price class",
            "HTTP version",
            "IPv6",
            "Custom SSL certificate",
            "Web ACL",
            "Staging",
        ],
        "every column, the console seven first"
    );
    assert_eq!(
        app.cloudfront_state.list.visible, SHOWN,
        "the console seven"
    );
    assert_eq!(ids(&app), ["E1STG", "E2WEB"]);
    let text = screen(&app);
    assert!(
        text.contains("Distributions (2)") && text.contains("ID ↑"),
        "{text}"
    );
    assert!(text.contains("www.example.com, example.com"), "{text}");
    assert!(!text.contains("PriceClass"), "price class is hidden");

    let web = &app.cloudfront_state.list.rows.items[0];
    let staging = &app.cloudfront_state.list.rows.items[1];
    for (column, distribution, expected) in [
        ("Status", web, "Enabled"),
        ("Status", staging, "Disabled"),
        ("Last modified", web, "Deploying"),
        ("Last modified", staging, "2026-12-01 10:00:00 (UTC)"),
        (
            "Origins",
            web,
            "site.s3.us-east-1.amazonaws.com, api.example.com",
        ),
        ("Alternate domain names", staging, "-"),
        ("Description", staging, "-"),
        ("Price class", web, "Use only North America and Europe"),
        (
            "Price class",
            staging,
            "Use all edge locations (best performance)",
        ),
        ("HTTP version", web, "HTTP/2 and HTTP/3"),
        ("HTTP version", staging, "HTTP/2"),
        ("IPv6", web, "Enabled"),
        ("IPv6", staging, "Disabled"),
        (
            "Custom SSL certificate",
            web,
            "arn:aws:acm:us-east-1:123456789012:certificate/c1",
        ),
        ("Custom SSL certificate", staging, "-"),
        ("Staging", web, "No"),
        ("Staging", staging, "Yes"),
    ] {
        assert_eq!(
            cell(column, distribution),
            expected,
            "{column} of {}",
            distribution.id
        );
    }
    let unread = Distribution::default();
    for column in ["Status", "IPv6", "Staging", "Last modified", "Price class"] {
        assert_eq!(cell(column, &unread), "-", "{column} not read");
    }
    assert_eq!(style("Enabled").fg, Some(Color::Green));
    assert_eq!(style("Deploying").fg, Some(Color::Yellow));
    assert_eq!(style("Disabled").fg, Some(Color::Yellow));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    press(&mut app, KeyCode::Char('i'));
    for c in "deploying".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert_eq!(ids(&app), ["E2WEB"]);
    app.cloudfront_state.list.rows.filter = "webacl".into();
    assert_eq!(ids(&app), ["E2WEB"], "hidden columns match too");
    app.cloudfront_state.list.rows.filter = "status:disabled".into();
    assert_eq!(ids(&app), ["E1STG"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.cloudfront_state.list.rows.items.is_empty());
    assert!(matches!(
        app.cloudfront_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let scope = scope(&app);
    let state = &mut app.cloudfront_state;
    state
        .drive(&scope, "CloudFront distributions read", async {
            Err(anyhow::anyhow!(
                "AccessDenied: cloudfront:ListDistributions"
            ))
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(
            &scope,
            "CloudFront distributions read",
            std::future::pending(),
        )
        .await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("cloudfront:ListDistributions") && !text.contains("E2WEB"),
        "{text}"
    );
}

#[test]
fn esc_cancels_a_running_read() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.cloudfront_state.load_status(), ReadStatus::Failed);
    assert!(app
        .cloudfront_state
        .inventory
        .error()
        .unwrap()
        .contains("Cancelled"));
}

#[test]
fn right_expands_a_row_and_distributions_are_not_bookmarkable() {
    let mut app = app();
    press(&mut app, KeyCode::Right);
    assert_eq!(app.cloudfront_state.list.rows.expanded_item, Some(0));
    assert!(screen(&app).contains("Staging: Yes"));
    assert!(crate::finder::related::selected(&app).is_none());
    assert!(!crate::bookmarks::available(&app));
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list_and_name_no_region() {
    let mut app = app();
    assert_eq!(
        app.get_console_url(),
        "https://console.aws.amazon.com/cloudfront/v4/home#/distributions"
    );
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:cloudfront::123456789012:distribution/E1STG")
    );
    press(&mut app, KeyCode::Down);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws cloudfront list-distributions "),
        "{line}"
    );
    assert!(!line.contains("--region"), "global: {line}");
    assert!(!line.contains("E2WEB"), "never the highlighted row: {line}");
}
