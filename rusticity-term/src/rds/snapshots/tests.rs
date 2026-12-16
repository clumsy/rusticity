//! App-level tests for RDS › Snapshots: registration, the console columns,
//! states, filter, fresh-only refresh and failure, console and CLI; then the
//! snapshot page: Details from the fresh read only, the Tags tab, a failed
//! read, bookmarks, Event history, related resources and an ARN open. No
//! test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const DAILY_ARN: &str = "arn:aws:rds:us-east-2:999999999999:snapshot:rds:orders-2026-12-01";
const SHOP_ARN: &str = "arn:aws:rds:us-east-2:999999999999:cluster-snapshot:shop-final";

fn daily() -> RdsSnapshot {
    RdsSnapshot {
        id: "rds:orders-2026-12-01".into(),
        arn: DAILY_ARN.into(),
        source: "orders".into(),
        created: "2026-12-01 04:00:00 (UTC)".into(),
        engine: "mysql".into(),
        engine_version: "8.0.39".into(),
        status: "available".into(),
        progress: Some(100),
        kind: "automated".into(),
        storage_gib: Some(100),
        encrypted: Some(true),
        zone: "us-east-2a".into(),
        kms_key: "arn:aws:kms:us-east-2:999999999999:key/k-1".into(),
        ..Default::default()
    }
}

fn shop() -> RdsSnapshot {
    RdsSnapshot {
        id: "shop-final".into(),
        arn: SHOP_ARN.into(),
        cluster: true,
        source: "shop".into(),
        created: "2026-11-30 10:00:00 (UTC)".into(),
        engine: "aurora-postgresql".into(),
        engine_version: "16.4".into(),
        status: "creating".into(),
        progress: Some(40),
        kind: "manual".into(),
        storage_gib: Some(8),
        encrypted: Some(false),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::RdsSnapshots;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.rds_snapshots_state.list.rows.items = vec![shop(), daily()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(260, 50)).unwrap();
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
    let list = &app.rds_snapshots_state.list;
    list.filtered().iter().map(|s| s.id.clone()).collect()
}

#[test]
fn the_list_follows_rds_databases_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("RDS › Snapshots"), at("RDS › Databases") + 1);
    assert_eq!(Service::RdsSnapshots.name(), "RDS › Snapshots");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "rds › snap".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::RdsSnapshots);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "RDS > Snapshots");
}

#[test]
fn snapshots_show_the_console_columns_by_name_with_their_states() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::RdsSnapshots);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.rds_snapshots_state.list.visible, SHOWN);
    assert_eq!(
        ids(&app),
        ["rds:orders-2026-12-01", "shop-final"],
        "by name"
    );
    let text = screen(&app);
    assert!(
        text.contains("Snapshots (2)") && text.contains("Snapshot name ↑"),
        "{text}"
    );
    for cell in [
        "orders",
        "aurora-postgresql",
        "8.0.39",
        "Available",
        "Creating",
        "40%",
        "Automated",
        "Manual",
        "100 GiB",
        "Yes",
        "us-east-2a",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(
        !text.contains("key/k-1"),
        "the key is in Preferences: {text}"
    );
    use ratatui::style::Color;
    assert_eq!(STATES.style("Available").fg, Some(Color::Green));
    assert_eq!(STATES.style("Creating").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Failed").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.rds_snapshots_state.list.rows.filter = "aurora".into();
    assert_eq!(ids(&app), ["shop-final"]);
    app.rds_snapshots_state.list.rows.filter = "key/k-1".into();
    assert_eq!(
        ids(&app),
        ["rds:orders-2026-12-01"],
        "hidden columns match too"
    );
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.rds_snapshots_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.rds_snapshots_state;
    let what = "RDS snapshots read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: rds:DescribeDBSnapshots")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("rds:DescribeDBSnapshots") && !text.contains("shop-final"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/rds/home?region=us-east-2#snapshots-list:";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(DAILY_ARN));
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws rds describe-db-snapshots ") && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of the cluster snapshot: fresh values the row lacks.
fn detail() -> RdsSnapshot {
    RdsSnapshot {
        vpc: "vpc-1".into(),
        port: Some(5432),
        license: "postgresql-license".into(),
        iam_auth: Some(true),
        original_created: "2026-11-01 10:00:00 (UTC)".into(),
        tags: vec![("team".into(), "shop".into())],
        ..shop()
    }
}

/// The page of `shop-final`, its read finished with `result`. Boxed: the
/// app is large, and a test future holding several overflows the stack.
async fn entered(result: Result<RdsSnapshot, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "rds:snapshot:shop-final");
    let view = app
        .rds_snapshots_state
        .view
        .as_mut()
        .expect("Enter opens it");
    assert_eq!(view.source.id, "shop-final");
    let what = "RDS snapshot read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = view.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await);
    app
}

#[tokio::test]
async fn the_details_and_tags_show_the_fresh_read() {
    let app = entered(Ok(detail())).await;
    assert_eq!(app.breadcrumbs(), "RDS > Snapshots > shop-final");
    let text = screen(&app);
    for field in [
        "Snapshot name: shop-final",
        "DB instance or cluster: shop",
        "Snapshot type: Manual",
        "Status: Creating",
        "Progress: 40%",
        "Engine: aurora-postgresql",
        "Port: 5432",
        "VPC: vpc-1",
        "License model: postgresql-license",
        "Encrypted: No",
        "IAM DB authentication: Enabled",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Snapshot name: shop-final"), "{text}");
    assert!(text.contains("Engine: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn a_failed_read_fails_the_page() {
    let app = entered(Err("AccessDenied: rds:DescribeDBClusterSnapshots".into())).await;
    let text = screen(&app);
    assert!(text.contains("Engine: unavailable"), "{text}");
    assert!(!text.contains("team"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_snapshot() {
    let app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/rds/home?region=us-east-2#db-snapshot:engine=aurora-postgresql;id=shop-final";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(SHOP_ARN));
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws rds describe-db-cluster-snapshots ")
            && line.contains(r#""DBClusterSnapshotIdentifier":"shop-final""#),
        "{line}"
    );
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn snapshots_are_bookmarkable_targets_of_event_history() {
    let mut list = Box::new(app());
    press(&mut list, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, id, name, names) in [
        (&list, "shop-final", "shop-final", ["shop-final", SHOP_ARN]),
        (&page, "shop-final", "shop-final", ["shop-final", SHOP_ARN]),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::RdsSnapshot, id, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, found, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(found, names);
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn ctrl_l_reads_what_the_snapshot_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, id) in [(list, "rds:orders-2026-12-01"), (page, "shop-final")] {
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
fn a_snapshot_found_by_its_arn_copies_its_describe_call() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(SHOP_ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws rds describe-db-cluster-snapshots ")
            && line.contains(r#""DBClusterSnapshotIdentifier":"shop-final""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn a_snapshot_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(SHOP_ARN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::RdsSnapshot, "shop-final")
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
    assert_eq!(app.current_service, Service::RdsSnapshots);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(
        app.rds_snapshots_state.pending.as_deref(),
        Some("shop-final")
    );
    let scope = scope(&app);
    let state = &mut app.rds_snapshots_state;
    let what = "RDS snapshots read";
    state
        .drive(&scope, what, async { Ok(vec![shop(), daily()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.rds_snapshots_state.view.as_ref().expect("its page");
    assert_eq!(
        <Tables as crate::vpc::page::Page>::id(&view.source),
        "shop-final"
    );
    assert_eq!(app.breadcrumbs(), "RDS > Snapshots > shop-final");
}

#[test]
fn a_db_snapshot_found_by_its_arn_copies_describe_db_snapshots() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(DAILY_ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws rds describe-db-snapshots ")
            && line.contains(r#""DBSnapshotIdentifier":"rds:orders-2026-12-01""#),
        "{line}"
    );
}
