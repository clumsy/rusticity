//! App-level tests for App Runner › Services: registration, the console
//! columns, states, filter, fresh-only refresh and failure, console and
//! CLI; then the service page: Details from the fresh read only, the
//! Operations, Custom domains and Tags tabs, and a failed section or page
//! read. Then bookmarks, Event history, related resources and an
//! ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const WEB_ARN: &str = "arn:aws:apprunner:us-east-2:999999999999:service/web/abc123";
const API_ARN: &str = "arn:aws:apprunner:us-east-2:999999999999:service/api/def456";

fn web() -> AppService {
    AppService {
        name: "web".into(),
        id: "abc123".into(),
        arn: WEB_ARN.into(),
        status: "RUNNING".into(),
        domain: "abc123.us-east-2.awsapprunner.com".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
        updated: "2026-12-02 10:00:00 (UTC)".into(),
    }
}

fn api() -> AppService {
    AppService {
        name: "api".into(),
        id: "def456".into(),
        arn: API_ARN.into(),
        status: "OPERATION_IN_PROGRESS".into(),
        domain: "def456.us-east-2.awsapprunner.com".into(),
        created: "2026-12-03 10:00:00 (UTC)".into(),
        updated: "2026-12-04 10:00:00 (UTC)".into(),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::AppRunnerServices;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.apprunner_state.list.rows.items = vec![web(), api()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(240, 80)).unwrap();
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
    let list = &app.apprunner_state.list;
    list.filtered().iter().map(|r| r.name.clone()).collect()
}

#[test]
fn the_list_follows_api_gateway_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("App Runner › Services"), at("API Gateway › APIs") + 1);
    assert_eq!(Service::AppRunnerServices.name(), "App Runner › Services");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "app runner ›".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::AppRunnerServices);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "App Runner > Services");
}

#[test]
fn services_show_the_console_columns_by_name_with_their_states() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::AppRunnerServices);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.apprunner_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["api", "web"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Services (2)") && text.contains("Service name ↑"),
        "{text}"
    );
    for cell in [
        "Running",
        "Operation in progress",
        "abc123.us-east-2.awsapprunner.com",
        "2026-12-01 10:00:00 (UTC)",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(!text.contains(WEB_ARN), "the ARN is hidden: {text}");
    assert_eq!(STATES.color("Running"), Some(Color::Green));
    for busy in ["Operation in progress", "In progress"] {
        assert_eq!(STATES.color(busy), Some(Color::Yellow), "{busy}");
    }
    for bad in ["Create failed", "Delete failed", "Failed"] {
        assert_eq!(STATES.color(bad), Some(Color::Red), "{bad}");
    }
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.apprunner_state.list.rows.filter = "in progress".into();
    assert_eq!(names(&app), ["api"]);
    app.apprunner_state.list.rows.filter = "service/web".into();
    assert_eq!(names(&app), ["web"], "hidden columns match too");
    app.apprunner_state.list.rows.filter = "service id:def".into();
    assert_eq!(names(&app), ["api"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.apprunner_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.apprunner_state;
    let what = "App Runner services read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: apprunner:ListServices")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("apprunner:ListServices") && !text.contains("awsapprunner.com"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/apprunner/home?region=us-east-2#/services";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws apprunner list-services ") && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of `web`: fresh values the row does not have.
fn detail() -> ServiceDetail {
    ServiceDetail {
        service: AppService {
            status: "PAUSED".into(),
            ..web()
        },
        source_type: "Code",
        repository: "https://github.com/acme/web".into(),
        branch: "main".into(),
        source_directory: "app".into(),
        image_repository_type: String::new(),
        configuration_source: "API".into(),
        runtime: "PYTHON_3".into(),
        build_command: "pip install -r requirements.txt".into(),
        start_command: "python app.py".into(),
        port: "8080".into(),
        auto_deployments: Some(true),
        cpu: "1024".into(),
        memory: "2048".into(),
        instance_role: "arn:aws:iam::999999999999:role/web-instance".into(),
        health_protocol: "HTTP".into(),
        health_path: "/health".into(),
        health_interval: Some(5),
        health_timeout: Some(2),
        healthy_threshold: Some(1),
        unhealthy_threshold: Some(5),
        auto_scaling_name: "DefaultConfiguration".into(),
        auto_scaling_revision: Some(1),
        auto_scaling_arn:
            "arn:aws:apprunner:us-east-2:999999999999:autoscalingconfiguration/default/1/x".into(),
        egress_type: "VPC".into(),
        vpc_connector: "arn:aws:apprunner:us-east-2:999999999999:vpcconnector/vc/1/y".into(),
        publicly_accessible: Some(true),
        ip_address_type: "IPV4".into(),
        observability: Some(true),
        observability_arn: String::new(),
        kms_key: "arn:aws:kms:us-east-2:999999999999:key/k-1".into(),
        connection_arn: "arn:aws:apprunner:us-east-2:999999999999:connection/gh/c1".into(),
        access_role: String::new(),
        environment_variables: vec!["API_URL".into(), "STAGE".into()],
        environment_secrets: vec!["DB_PASSWORD".into()],
        operations: Some(Ok(vec![Operation {
            id: "op-1".into(),
            operation_type: "START_DEPLOYMENT".into(),
            status: "SUCCEEDED".into(),
            started: "2026-12-01 10:00:00 (UTC)".into(),
            ended: "2026-12-01 10:05:00 (UTC)".into(),
        }])),
        domains: Some(Ok(vec![CustomDomain {
            domain: "www.example.com".into(),
            status: "PENDING_CERTIFICATE_DNS_VALIDATION".into(),
            validation_records: vec!["_a.example.com".into()],
        }])),
        tags: Some(Ok(vec![("team".into(), "web".into())])),
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<ServiceDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let key = format!("apprunner:service:{WEB_ARN}");
    let scope = crate::async_read::ReadScope::from_app(&app, &key);
    let view = app.apprunner_state.view.as_mut().expect("Enter opens it");
    let what = "App Runner service read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = view.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await);
    app
}

#[tokio::test]
async fn the_details_and_tabs_show_the_fresh_read() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(app.breadcrumbs(), "App Runner > Services > web");
    let text = screen(&app);
    for field in [
        "Service name: web",
        "Status: Paused",
        "Source: Source code repository",
        "Repository: https://github.com/acme/web",
        "Branch: main",
        "Runtime: Python 3",
        "Deployment trigger: Automatic",
        "Virtual CPU: 1 vCPU",
        "Memory: 2 GB",
        "Environment variables: API_URL, STAGE",
        "Secrets: DB_PASSWORD",
        "Health check interval: 5s",
        "Incoming network traffic: Public endpoint",
        "Outgoing network traffic: Custom VPC",
        "Tracing: Enabled",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Operations ⋮ Custom domains ⋮ Tags"),
        "{text}"
    );
    assert!(
        text.contains("Start deployment") && text.contains("Succeeded"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("www.example.com") && text.contains("_a.example.com"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Service name: web"), "{text}");
    assert!(
        text.contains("Branch: …"),
        "nothing from the row but its name: {text}"
    );
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(ServiceDetail {
        operations: Some(Err("App Runner ListOperations: AccessDenied".into())),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListOperations"), "{text}");
    assert!(text.contains("Branch: main"), "the details stay");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("www.example.com"), "{text}");

    let app = entered(Err("AccessDenied: apprunner:DescribeService".into())).await;
    let text = screen(&app);
    assert!(text.contains("Branch: unavailable"), "{text}");
    assert!(!text.contains("www.example.com"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_service() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/apprunner/home?region=us-east-2#/services/dashboard?service_arn=arn%3Aaws%3Aapprunner%3Aus-east-2%3A999999999999%3Aservice%2Fweb%2Fabc123";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WEB_ARN));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("list-operations", WEB_ARN),
        ("describe-custom-domains", WEB_ARN),
        ("list-tags-for-resource", WEB_ARN),
    ] {
        let text = line(&app);
        let start = format!("aws apprunner {operation} ");
        assert!(text.starts_with(&start) && text.contains(input), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn services_are_bookmarkable_targets_of_event_history() {
    let mut list = Box::new(app());
    press(&mut list, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, id, name, names) in [
        (&list, WEB_ARN, "web", [WEB_ARN]),
        (&page, WEB_ARN, "web", [WEB_ARN]),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::AppRunnerService, id, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, found, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(found, names);
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn ctrl_l_reads_what_the_service_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, id) in [(list, API_ARN), (page, WEB_ARN)] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(selected.id, id, "the entered page, else the selected row");
        assert!(crate::finder::State::related_available(&app));
        assert!(
            screen(&app).contains("^l related"),
            "the status bar says so"
        );
        press_ctrl(&mut app, 'l');
        assert_eq!(app.mode, Mode::ResourceFinder);
        assert_eq!(app.resource_finder.related_source.as_ref(), Some(&selected));
    }
}

#[test]
fn a_service_found_by_its_arn_copies_its_describe_call() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(WEB_ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws apprunner describe-service ")
            && line.contains(&format!(r#""ServiceArn":"{WEB_ARN}""#))
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn a_service_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WEB_ARN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::AppRunnerService, WEB_ARN)
    );
    let mut app = Box::new(App::new_without_client(
        "beta".into(),
        Some("eu-west-1".into()),
    ));
    app.aws.config.account_id = "999999999999".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::AppRunnerServices);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.apprunner_state.pending.as_deref(), Some(WEB_ARN));
    let scope = scope(&app);
    let state = &mut app.apprunner_state;
    let what = "App Runner services read";
    state
        .drive(&scope, what, async { Ok(vec![web(), api()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.apprunner_state.view.as_ref().expect("its page");
    assert_eq!(
        <Tables as crate::vpc::page::Page>::id(&view.source),
        WEB_ARN
    );
    assert_eq!(app.breadcrumbs(), "App Runner > Services > web");
}
