//! App-level tests for Systems Manager › Parameter Store: registration, the
//! console columns, filter, fresh-only refresh and failure, Esc, console, CLI
//! and the row expansion, then the parameter page: the Overview from the
//! fresh read only and never a value, the Tags, a failed tags or page read,
//! Esc, console, CLI, bookmarks, Event history and an ARN open. No test
//! makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};
use rusticity_core::ssm::{SsmParameter, SsmParameterDetail};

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

fn db_url() -> SsmParameter {
    SsmParameter {
        description: "Database URL".into(),
        version: 10,
        last_modified_user: "arn:aws:iam::123456789012:user/alice".into(),
        ..parameter("/app/db/url")
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::SsmParameters;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.ssm_state.list.rows.items = vec![
        db_url(),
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
fn the_list_follows_managed_nodes_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("Systems Manager › Managed nodes"),
        at("SQS › Queues") + 1
    );
    assert_eq!(
        at("Systems Manager › Parameter Store"),
        at("Systems Manager › Managed nodes") + 1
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
fn right_expands_a_row_and_enter_opens_its_page() {
    let mut app = app();
    press(&mut app, KeyCode::Right);
    assert_eq!(app.ssm_state.list.rows.expanded_item, Some(0));
    assert!(screen(&app).contains("KMS key ID: alias/aws/ssm"));
    press(&mut app, KeyCode::Enter);
    let view = app.ssm_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "/app/api/key");
    assert!(matches!(
        app.ssm_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(
        app.breadcrumbs(),
        "Systems Manager > Parameter Store > /app/api/key"
    );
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

/// The page read of `/app/db/url`, with its pattern, a policy and tags.
fn detail() -> SsmParameterDetail {
    SsmParameterDetail {
        parameter: SsmParameter {
            allowed_pattern: "^postgres://.*".into(),
            policies: vec![
                ("Expiration".into(), "Pending".into()),
                ("NoChangeNotification".into(), String::new()),
            ],
            ..db_url()
        },
        tags: Ok(vec![
            ("env".into(), "prod".into()),
            ("team".into(), "web".into()),
        ]),
    }
}

/// The page of `/app/db/url`, its read finished with `result`.
async fn entered(result: Result<SsmParameterDetail, String>) -> App {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "ssm:parameter:/app/db/url");
    let view = app.ssm_state.view.as_mut().unwrap();
    let (started, _) = view
        .read
        .drive(&scope, "SSM parameter read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(poll(&mut app).await);
    app
}

#[tokio::test]
async fn the_overview_shows_the_fresh_read_and_never_a_value() {
    let app = entered(Ok(detail())).await;
    let source = &app.ssm_state.view.as_ref().unwrap().source;
    let ready = ReadStatus::Ready { at: None };
    let fields = fields(source, Some(&detail()), ready);
    let labels: Vec<&str> = fields.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        labels,
        [
            "Name",
            "Description",
            "Tier",
            "Type",
            "Data type",
            "KMS key ID",
            "Version",
            "Last modified",
            "Last modified user",
            "ARN",
            "Allowed pattern",
            "Policies",
        ],
        "no Value: it is never read"
    );
    let text = screen(&app);
    for field in [
        "Name: /app/db/url",
        "Description: Database URL",
        "Tier: Standard",
        "Type: String",
        "KMS key ID: -",
        "Version: 10",
        "Last modified user: arn:aws:iam::123456789012:user/alice",
        "Allowed pattern: ^postgres://.*",
        "Policies: Expiration (Pending), NoChangeNotification",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    // One table, so no ribbon: the tags fill it.
    assert!(text.contains("Tags (2)") && text.contains("team") && text.contains("prod"));
    assert!(!text.contains("History"), "History holds values: {text}");
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Name: /app/api/key"), "{text}");
    assert!(
        text.contains("Tier: …"),
        "nothing from the list row: {text}"
    );
}

#[tokio::test]
async fn failed_tags_leave_the_overview() {
    let app = entered(Ok(SsmParameterDetail {
        tags: Err("SSM ListTagsForResource: AccessDeniedException".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListTagsForResource"), "{text}");
    assert!(text.contains("Version: 10"), "the overview stays: {text}");
    assert!(!text.contains("team"));
}

#[tokio::test]
async fn a_failed_page_read_shows_its_error_and_no_rows() {
    let app = entered(Err("AccessDeniedException: ssm:DescribeParameters".into())).await;
    let text = screen(&app);
    assert!(text.contains("ssm:DescribeParameters"), "{text}");
    assert!(text.contains("Tier: unavailable"), "{text}");
    assert!(!text.contains("team"));
}

#[tokio::test]
async fn ctrl_r_reads_the_page_again_and_esc_goes_back() {
    let mut app = entered(Ok(detail())).await;
    app.handle_action(Action::Refresh);
    let view = app.ssm_state.view.as_ref().unwrap();
    assert!(view.tags.rows.items.is_empty(), "nothing older shows");
    assert!(matches!(
        app.ssm_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    press(&mut app, KeyCode::Esc);
    assert!(app.ssm_state.view.is_some(), "Esc cancels the read first");
    press(&mut app, KeyCode::Esc);
    assert!(app.ssm_state.view.is_none());
    assert_eq!(
        names(&app),
        ["/app/api/key", "/app/db/url"],
        "the list stays"
    );
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_parameter() {
    let app = entered(Ok(detail())).await;
    assert_eq!(
        app.get_console_url(),
        "https://us-east-2.console.aws.amazon.com/systems-manager/parameters/%252Fapp%252Fdb%252Furl/description?region=us-east-2&tab=Table"
    );
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:ssm:us-east-2:123456789012:parameter/app/db/url")
    );
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws ssm describe-parameters ")
            && line.contains(r#""Key":"Name""#)
            && line.contains(r#""Option":"Equals""#)
            && line.contains(r#""Values":["/app/db/url"]"#),
        "{line}"
    );
    assert!(!line.contains("get-parameter"), "never a value: {line}");
}

#[tokio::test]
async fn parameters_are_bookmarkable_targets_of_event_history_not_config() {
    let app = self::app();
    assert!(crate::bookmarks::available(&app), "a selected parameter");
    let selected = crate::finder::related::selected(&app).unwrap();
    assert_eq!(
        (
            selected.kind,
            selected.id.as_str(),
            selected.region.as_str()
        ),
        (ResourceKind::Parameter, "/app/api/key", "us-east-2")
    );
    let (label, names, region) = crate::cloudtrail::history::target(&app).unwrap();
    assert_eq!(label, "Parameter /app/api/key");
    assert_eq!(
        names,
        [
            "/app/api/key",
            "arn:aws:ssm:us-east-2:123456789012:parameter/app/api/key"
        ]
    );
    assert_eq!(region, "us-east-2");
    // AWS Config does not record parameters.
    assert!(!crate::config_timeline::available(&app));
    let text = screen(&app);
    assert!(text.contains("^t") && !text.contains("^g"), "{text}");

    let page = entered(Ok(detail())).await;
    assert!(crate::bookmarks::available(&page), "the entered parameter");
    assert_eq!(
        crate::finder::related::selected(&page).unwrap().id,
        "/app/db/url"
    );
}

/// Ctrl+L starts the related read from the parameter on screen.
fn ctrl_l_reads_from(mut app: App, name: &str) {
    let selected = crate::finder::related::selected(&app).unwrap();
    assert_eq!(selected.id, name);
    assert!(crate::finder::State::related_available(&app));
    assert!(
        screen(&app).contains("^l related"),
        "the status bar says so"
    );
    let ctrl_l = KeyEvent::new(KeyCode::Char('l'), KeyModifiers::CONTROL);
    app.handle_action(handle_key(ctrl_l, app.mode).unwrap());
    assert_eq!(app.mode, Mode::ResourceFinder);
    assert_eq!(app.resource_finder.related_source.as_ref(), Some(&selected));
}

#[test]
fn ctrl_l_reads_what_the_selected_parameter_names() {
    ctrl_l_reads_from(app(), "/app/api/key");
}

#[tokio::test]
async fn ctrl_l_reads_what_the_entered_parameter_names() {
    ctrl_l_reads_from(entered(Ok(detail())).await, "/app/db/url");
}

#[tokio::test]
async fn a_parameter_arn_opens_its_page_once_the_list_is_in() {
    let arn = "arn:aws:ssm:us-east-2:123456789012:parameter/app/db/url";
    let target = Resource::from_arn(arn).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::Parameter, "/app/db/url")
    );
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::SsmParameters);
    assert_eq!(app.ssm_state.pending.as_deref(), Some("/app/db/url"));
    let scope = scope(&app);
    let state = &mut app.ssm_state;
    state
        .drive(&scope, "SSM parameters read", async {
            Ok(vec![parameter("/app/api/key"), parameter("/app/db/url")])
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(&scope, "SSM parameters read", std::future::pending())
        .await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.ssm_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "/app/db/url");
    assert_eq!(app.ssm_state.list.rows.items.len(), 1, "only its row");
}
