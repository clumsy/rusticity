//! App-level tests for Systems Manager › Parameter Store: registration, the
//! console columns, filter, fresh-only refresh and failure, Esc, console, CLI
//! and the row expansion. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::ssm::SsmParameter;

fn parameter(name: &str) -> SsmParameter {
    SsmParameter {
        name: name.into(),
        arn: format!("arn:aws:ssm:us-east-2:123456789012:parameter{name}"),
        parameter_type: "String".into(),
        tier: "Standard".into(),
        data_type: "text".into(),
        version: 1,
        last_modified: "2026-12-01 10:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::SsmParameters;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.ssm_state.list.rows.items = vec![
        SsmParameter {
            description: "Database URL".into(),
            version: 10,
            last_modified_user: "arn:aws:iam::123456789012:user/alice".into(),
            ..parameter("/app/db/url")
        },
        SsmParameter {
            parameter_type: "SecureString".into(),
            tier: "Advanced".into(),
            version: 9,
            key_id: "alias/aws/ssm".into(),
            last_modified: "2026-12-02 11:30:00 (UTC)".into(),
            ..parameter("/app/api/key")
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

fn names(app: &App) -> Vec<String> {
    app.ssm_state
        .list
        .filtered()
        .iter()
        .map(|p| p.name.clone())
        .collect()
}

fn cell(column: &str, parameter: &SsmParameter) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(parameter))
}

#[test]
fn the_list_follows_sqs_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("Systems Manager › Parameter Store"),
        at("SQS › Queues") + 1
    );
    assert_eq!(
        at("VPC › VPCs"),
        at("Systems Manager › Parameter Store") + 1
    );
    assert_eq!(
        Service::SsmParameters.name(),
        "Systems Manager › Parameter Store"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "parameter".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::SsmParameters);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    assert!(matches!(
        crate::tab_runtime::status_for(&app, id),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(app.breadcrumbs(), "Systems Manager > Parameter Store");
}

#[test]
fn parameters_show_the_console_columns_by_name() {
    let app = app();
    let columns: Vec<_> = crate::preferences::bindings::model_for(&app, Service::SsmParameters)
        .columns()
        .map(|c| c.id.to_string())
        .collect();
    assert_eq!(
        columns,
        [
            "Name",
            "Tier",
            "Type",
            "Last modified",
            "Description",
            "Version",
            "Last modified user",
            "Data type",
            "KMS key ID",
        ],
        "every column, the console four first"
    );
    assert_eq!(
        app.ssm_state.list.visible,
        ["Name", "Tier", "Type", "Last modified"],
        "the console four shown"
    );
    assert_eq!(names(&app), ["/app/api/key", "/app/db/url"]);
    let text = screen(&app);
    assert!(
        text.contains("My parameters (2)") && text.contains("Name ↑"),
        "{text}"
    );
    assert!(text.contains("SecureString") && text.contains("Advanced"));
    assert!(!text.contains("Database URL"), "description is hidden");

    let url = &app.ssm_state.list.rows.items[0];
    let key = &app.ssm_state.list.rows.items[1];
    for (column, parameter, expected) in [
        ("Version", url, "10"),
        (
            "Last modified user",
            url,
            "arn:aws:iam::123456789012:user/alice",
        ),
        ("KMS key ID", url, "-"),
        ("KMS key ID", key, "alias/aws/ssm"),
        ("Data type", key, "text"),
        ("Last modified", key, "2026-12-02 11:30:00 (UTC)"),
    ] {
        assert_eq!(
            cell(column, parameter),
            expected,
            "{column} of {}",
            parameter.name
        );
    }
    let unread = SsmParameter::default();
    assert_eq!(cell("Version", &unread), "-", "a version not read");
}

#[test]
fn versions_sort_as_numbers() {
    let mut app = app();
    // Sort by offers the columns shown.
    app.ssm_state.list.visible.push("Version");
    let by_version = |app: &mut App| {
        assert!(crate::sort::tables::choose(
            app,
            Service::SsmParameters,
            "Version"
        ));
        names(app)
    };
    assert_eq!(
        by_version(&mut app),
        ["/app/api/key", "/app/db/url"],
        "9, 10"
    );
    assert_eq!(
        by_version(&mut app),
        ["/app/db/url", "/app/api/key"],
        "10, 9"
    );
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    press(&mut app, KeyCode::Char('i'));
    for c in "secure".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert_eq!(names(&app), ["/app/api/key"]);
    app.ssm_state.list.rows.filter = "database".into();
    assert_eq!(names(&app), ["/app/db/url"], "hidden columns match too");
    app.ssm_state.list.rows.filter = "tier:standard".into();
    assert_eq!(names(&app), ["/app/db/url"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.ssm_state.list.rows.items.is_empty());
    assert!(matches!(
        app.ssm_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let scope = scope(&app);
    let state = &mut app.ssm_state;
    state
        .drive(&scope, "SSM parameters read", async {
            Err(anyhow::anyhow!(
                "AccessDeniedException: ssm:DescribeParameters"
            ))
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(&scope, "SSM parameters read", std::future::pending())
        .await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("ssm:DescribeParameters") && !text.contains("/app/db/url"),
        "{text}"
    );
}

#[test]
fn esc_cancels_a_running_read() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.ssm_state.load_status(), ReadStatus::Failed);
    assert!(app
        .ssm_state
        .inventory
        .error()
        .unwrap()
        .contains("Cancelled"));
}

#[test]
fn right_expands_a_row_and_parameters_are_not_bookmarkable() {
    let mut app = app();
    press(&mut app, KeyCode::Right);
    assert_eq!(app.ssm_state.list.rows.expanded_item, Some(0));
    assert!(screen(&app).contains("KMS key ID: alias/aws/ssm"));
    assert!(crate::finder::related::selected(&app).is_none());
    assert!(!crate::bookmarks::available(&app));
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let mut app = app();
    assert_eq!(
        app.get_console_url(),
        "https://us-east-2.console.aws.amazon.com/systems-manager/parameters?region=us-east-2"
    );
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:ssm:us-east-2:123456789012:parameter/app/api/key")
    );
    press(&mut app, KeyCode::Down);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws ssm describe-parameters "), "{line}");
    assert!(
        !line.contains("/app/db/url"),
        "never the highlighted row: {line}"
    );
    assert!(!line.contains("get-parameter"), "never a value: {line}");
}
