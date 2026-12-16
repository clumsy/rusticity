//! App-level tests for CloudWatch › Dashboards: registration, the console
//! columns, the page with its Details from the fresh read only, the
//! Widgets and Source tabs, a failed body section or page read, console
//! and CLI. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const ARN: &str = "arn:aws:cloudwatch::123456789012:dashboard/web";
const ALARM: &str = "arn:aws:cloudwatch:us-east-2:123456789012:alarm:hot";

fn web() -> Dashboard {
    Dashboard {
        name: "web".into(),
        arn: ARN.into(),
        last_modified: "2026-12-01 10:00:00 (UTC)".into(),
        size: Some(512),
    }
}

fn api() -> Dashboard {
    Dashboard {
        name: "api".into(),
        arn: "arn:aws:cloudwatch::123456789012:dashboard/api".into(),
        ..Default::default()
    }
}

fn cpu() -> Widget {
    Widget {
        kind: "metric".into(),
        title: "CPU".into(),
        region: "us-east-2".into(),
        metrics: vec!["CPUUtilization".into(), "NetworkIn".into()],
        log_groups: vec![],
        alarms: vec![ALARM.into()],
    }
}

fn detail() -> DashboardDetail {
    DashboardDetail {
        dashboard: web(),
        body: r#"{"periodOverride":"auto","widgets":[{"type":"metric"}]}"#.into(),
        widgets: Ok(vec![cpu()]),
        default_region: "us-east-2".into(),
        period_override: "auto".into(),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::CloudWatchDashboards;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.cw_dashboards_state.list.rows.items = vec![web(), api()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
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

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<DashboardDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    // `api` is first by name.
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "cloudwatch:dashboard:web");
    let view = app
        .cw_dashboards_state
        .view
        .as_mut()
        .expect("Enter opens it");
    let what = "CloudWatch dashboard read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = view.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await);
    app
}

#[test]
fn the_list_follows_alarms_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("CloudWatch › Dashboards"), at("CloudWatch › Alarms") + 1);
    assert_eq!(
        Service::CloudWatchDashboards.name(),
        "CloudWatch › Dashboards"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "dashboards".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::CloudWatchDashboards);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "CloudWatch > Dashboards");
}

#[test]
fn dashboards_show_the_console_columns_and_keep_the_arn_in_preferences() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::CloudWatchDashboards);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.cw_dashboards_state.list.visible, SHOWN);
    let text = screen(&app);
    assert!(
        text.contains("Dashboards (2)") && text.contains("Name ↑"),
        "{text}"
    );
    for cell in [
        "Last updated",
        "Size",
        "2026-12-01 10:00:00 (UTC)",
        "512 bytes",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(!text.contains(ARN), "the ARN is hidden: {text}");
    assert_eq!((COLUMNS[2].1)(&api()), "", "no size, no cell");
}

#[test]
fn a_dashboard_is_its_name_and_its_arn_has_no_region() {
    use page::Page;
    assert_eq!(Tables::id(&web()), "web");
    assert_eq!(Tables::arn(&web()), ARN);
    assert_eq!(ARN.split(':').nth(3), Some(""));
}

#[test]
fn the_filter_matches_the_name() {
    let mut app = app();
    app.cw_dashboards_state.list.rows.filter = "ap".into();
    let rows = app.cw_dashboards_state.list.filtered();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "api");
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.cw_dashboards_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.cw_dashboards_state;
    let what = "CloudWatch dashboards read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: cloudwatch:ListDashboards")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("cloudwatch:ListDashboards") && !text.contains("2026-12-01"),
        "{text}"
    );
}

#[tokio::test]
async fn the_details_and_tabs_show_the_fresh_read() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(app.breadcrumbs(), "CloudWatch > Dashboards > web");
    let text = screen(&app);
    for field in [
        "Name: web",
        "Widgets: 1",
        "Default Region: us-east-2",
        "Period override: auto",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(text.contains("Widgets (1) ⋮ Source"), "{text}");
    for cell in ["metric", "CPU", "CPUUtilization, NetworkIn"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("periodOverride") && text.contains("\"widgets\""),
        "{text}"
    );
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Name: web"), "{text}");
    assert!(text.contains("Widgets: …"), "nothing from the row: {text}");
    assert!(!text.contains("Last updated: 2026"), "{text}");
}

#[tokio::test]
async fn a_body_that_is_not_json_fails_the_widgets_tab_and_a_failed_read_fails_the_page() {
    let app = entered(Ok(DashboardDetail {
        widgets: Err("The dashboard body is not valid JSON: eof".into()),
        body: "{".into(),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("not valid JSON"), "{text}");
    assert!(text.contains("Default Region: us-east-2"), "details stay");

    let app = entered(Err("AccessDenied: cloudwatch:GetDashboard".into())).await;
    let text = screen(&app);
    assert!(text.contains("Widgets: unavailable"), "{text}");
    assert!(!text.contains("CPUUtilization"), "{text}");
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_follow_the_list_and_the_entered_dashboard() {
    let mut app = Box::new(app());
    let list =
        "https://us-east-2.console.aws.amazon.com/cloudwatch/home?region=us-east-2#dashboards:";
    assert_eq!(app.get_console_url(), list);
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    assert!(
        line(&app).starts_with("aws cloudwatch list-dashboards "),
        "{}",
        line(&app)
    );
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let url = "https://us-east-2.console.aws.amazon.com/cloudwatch/home?region=us-east-2#dashboards/dashboard/web";
    assert_eq!(app.get_console_url(), url);
    let text = line(&app);
    assert!(
        text.starts_with("aws cloudwatch get-dashboard ")
            && text.contains(r#""DashboardName":"web""#),
        "{text}"
    );
    assert_eq!(selected_arn(&app).as_deref(), Some(ARN));
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn dashboards_are_bookmarkable_targets_of_event_history() {
    let mut list = Box::new(app());
    press(&mut list, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, id, name, names) in [
        (&list, "web", "web", ["web", ARN]),
        (&page, "web", "web", ["web", ARN]),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::CloudWatchDashboard, id, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, found, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(found, names);
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn ctrl_l_reads_what_the_dashboard_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, id) in [(list, "api"), (page, "web")] {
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
fn a_dashboard_found_by_its_arn_copies_its_describe_call() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws cloudwatch get-dashboard ")
            && line.contains(r#""DashboardName":"web""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn a_dashboard_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(ARN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::CloudWatchDashboard, "web")
    );
    let mut app = Box::new(App::new_without_client(
        "beta".into(),
        Some("eu-west-1".into()),
    ));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::CloudWatchDashboards);
    assert_eq!(
        app.aws.config.region, "eu-west-1",
        "its ARN names no Region, so the app's stays"
    );
    assert_eq!(app.cw_dashboards_state.pending.as_deref(), Some("web"));
    let scope = scope(&app);
    let state = &mut app.cw_dashboards_state;
    let what = "CloudWatch dashboards read";
    state
        .drive(&scope, what, async { Ok(vec![web(), api()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.cw_dashboards_state.view.as_ref().expect("its page");
    assert_eq!(<Tables as crate::vpc::page::Page>::id(&view.source), "web");
    assert_eq!(app.breadcrumbs(), "CloudWatch > Dashboards > web");
}
