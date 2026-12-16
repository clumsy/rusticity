//! App-level tests for Amazon MQ › Brokers: registration, the console
//! columns, states, filter, fresh-only refresh and failure, console and CLI;
//! then the broker page: Details from the fresh read only, the Users,
//! Configurations and Tags tabs, a failed section or page read, bookmarks,
//! Event history, related resources and an ARN open. No test makes an AWS
//! request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const WEB_ID: &str = "b-1234a5b6-78cd-901e-2fgh-3i45j6k178l9";
const EVENTS_ID: &str = "b-9999a5b6-78cd-901e-2fgh-3i45j6k178l9";
const WEB_ARN: &str =
    "arn:aws:mq:us-east-2:999999999999:broker:web:b-1234a5b6-78cd-901e-2fgh-3i45j6k178l9";

fn web() -> Broker {
    Broker {
        name: "web".into(),
        id: WEB_ID.into(),
        arn: format!("arn:aws:mq:us-east-2:999999999999:broker:web:{WEB_ID}"),
        state: "RUNNING".into(),
        engine_type: "ACTIVEMQ".into(),
        deployment_mode: "ACTIVE_STANDBY_MULTI_AZ".into(),
        instance_type: "mq.m5.large".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
    }
}

fn events() -> Broker {
    Broker {
        name: "events".into(),
        id: EVENTS_ID.into(),
        arn: format!("arn:aws:mq:us-east-2:999999999999:broker:events:{EVENTS_ID}"),
        state: "REBOOT_IN_PROGRESS".into(),
        engine_type: "RABBITMQ".into(),
        deployment_mode: "SINGLE_INSTANCE".into(),
        created: "2026-12-02 10:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::MqBrokers;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.mq_state.list.rows.items = vec![web(), events()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(240, 60)).unwrap();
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
    let list = &app.mq_state.list;
    list.filtered().iter().map(|r| r.name.clone()).collect()
}

#[test]
fn the_list_follows_acm_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("Amazon MQ › Brokers"), at("ACM › Certificates") + 1);
    assert_eq!(Service::MqBrokers.name(), "Amazon MQ › Brokers");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "amazon mq ›".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::MqBrokers);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "Amazon MQ > Brokers");
}

#[test]
fn brokers_show_the_console_columns_by_name_with_their_states() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::MqBrokers);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.mq_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["events", "web"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Brokers (2)") && text.contains("Broker name ↑"),
        "{text}"
    );
    for cell in [
        "Running",
        "Reboot in progress",
        "ActiveMQ",
        "RabbitMQ",
        "Active standby multi az",
        "mq.m5.large",
        "2026-12-01 10:00:00 (UTC)",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(!text.contains("arn:aws:mq"), "the ARN is hidden: {text}");
    assert_eq!(STATES.color("Running"), Some(Color::Green));
    for busy in ["Creation in progress", "Reboot in progress"] {
        assert_eq!(STATES.color(busy), Some(Color::Yellow), "{busy}");
    }
    for bad in ["Creation failed", "Deletion in progress"] {
        assert_eq!(STATES.color(bad), Some(Color::Red), "{bad}");
    }
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.mq_state.list.rows.filter = "rabbit".into();
    assert_eq!(names(&app), ["events"]);
    app.mq_state.list.rows.filter = "broker:web".into();
    assert_eq!(names(&app), ["web"], "hidden columns match too");
    app.mq_state.list.rows.filter = "instance type:m5".into();
    assert_eq!(names(&app), ["web"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.mq_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.mq_state;
    let what = "Amazon MQ brokers read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: mq:ListBrokers")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("mq:ListBrokers") && !text.contains("mq.m5.large"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/amazon-mq/home?region=us-east-2#/brokers";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws mq list-brokers ") && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of `web`: fresh values the row does not have.
fn detail() -> BrokerDetail {
    BrokerDetail {
        broker: web(),
        engine_version: "5.17.6".into(),
        pending_engine_version: String::new(),
        console_urls: vec!["https://b-1.mq.us-east-2.amazonaws.com:8162".into()],
        endpoints: vec!["ssl://b-1.mq.us-east-2.amazonaws.com:61617".into()],
        authentication_strategy: "SIMPLE".into(),
        publicly_accessible: Some(false),
        kms_key: "k-1".into(),
        aws_owned_key: Some(false),
        maintenance_window: "MONDAY 03:00 UTC".into(),
        auto_minor_version_upgrade: Some(true),
        storage_type: "EFS".into(),
        general_logs: Some(true),
        general_log_group: "/aws/amazonmq/broker/b-1/general".into(),
        audit_logs: Some(false),
        audit_log_group: String::new(),
        subnets: vec!["subnet-a".into(), "subnet-b".into()],
        security_groups: vec!["sg-1".into()],
        configuration_id: "c-1".into(),
        configuration_revision: Some(2),
        tags: vec![("team".into(), "web".into())],
        users: Ok(vec![User {
            username: "admin".into(),
            pending_change: "UPDATE".into(),
        }]),
        revisions: Ok(vec![Revision {
            revision: Some(2),
            created: "2026-12-01 10:00:00 (UTC)".into(),
            description: "second".into(),
        }]),
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<BrokerDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let key = format!("mq:broker:{WEB_ID}");
    let scope = crate::async_read::ReadScope::from_app(&app, &key);
    let view = app.mq_state.view.as_mut().expect("Enter opens it");
    let what = "Amazon MQ broker read failed";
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
    assert_eq!(app.breadcrumbs(), "Amazon MQ > Brokers > web");
    let text = screen(&app);
    for field in [
        "Broker name: web",
        "Engine version: 5.17.6",
        "Storage type: EFS",
        "Authentication strategy: Simple",
        "Publicly accessible: No",
        "KMS key: k-1",
        "Maintenance window start time: MONDAY 03:00 UTC",
        "Auto minor version upgrade: Enabled",
        "General logs: Enabled",
        "Audit logs: Disabled",
        "Subnets: subnet-a, subnet-b",
        "Configuration revision: 2",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Users (1) ⋮ Configurations (1) ⋮ Tags (1)"),
        "{text}"
    );
    assert!(text.contains("admin") && text.contains("Update"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Configurations (1)") && text.contains("second"),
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
    assert!(text.contains("Broker name: web"), "{text}");
    assert!(
        text.contains("Engine version: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(BrokerDetail {
        users: Err("Amazon MQ ListUsers: ForbiddenException".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListUsers"), "{text}");
    assert!(text.contains("Storage type: EFS"), "the details stay");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("second"), "{text}");

    let app = entered(Err("AccessDenied: mq:DescribeBroker".into())).await;
    let text = screen(&app);
    assert!(text.contains("Engine version: unavailable"), "{text}");
    assert!(!text.contains("admin"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_broker() {
    let mut app = entered(Ok(detail())).await;
    let url = format!("https://us-east-2.console.aws.amazon.com/amazon-mq/home?region=us-east-2#/brokers/{WEB_ID}");
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(web().arn.as_str()));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("list-users", WEB_ID),
        ("list-configuration-revisions", "c-1"),
        ("list-tags", WEB_ID),
    ] {
        let text = line(&app);
        let start = format!("aws mq {operation} ");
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
async fn brokers_are_bookmarkable_targets_of_event_history() {
    let mut list = Box::new(app());
    press(&mut list, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, id, name, names) in [
        (&list, WEB_ID, "web", [WEB_ID, WEB_ARN]),
        (&page, WEB_ID, "web", [WEB_ID, WEB_ARN]),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::MqBroker, id, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, found, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(found, names);
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn ctrl_l_reads_what_the_broker_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, id) in [(list, EVENTS_ID), (page, WEB_ID)] {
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
fn a_broker_found_by_its_arn_copies_its_describe_call() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(WEB_ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws mq describe-broker ")
            && line.contains(&format!(r#""BrokerId":"{WEB_ID}""#))
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn a_broker_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WEB_ARN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::MqBroker, WEB_ID)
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
    assert_eq!(app.current_service, Service::MqBrokers);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.mq_state.pending.as_deref(), Some(WEB_ID));
    let scope = scope(&app);
    let state = &mut app.mq_state;
    let what = "Amazon MQ brokers read";
    state
        .drive(&scope, what, async { Ok(vec![web(), events()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.mq_state.view.as_ref().expect("its page");
    assert_eq!(<Tables as crate::vpc::page::Page>::id(&view.source), WEB_ID);
    assert_eq!(app.breadcrumbs(), "Amazon MQ > Brokers > web");
}
