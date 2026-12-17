//! App-level tests for Kinesis › Data streams: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the stream page: Details from the fresh read only, the Shards, Enhanced
//! fan-out and Tags tabs, a failed section or page read, bookmarks, Event
//! history, Config, related resources and an ARN open. No test makes an AWS
//! request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const ORDERS: &str = "arn:aws:kinesis:us-east-2:123456789012:stream/orders";

fn stream(name: &str, status: &str, mode: &str) -> DataStream {
    DataStream {
        name: name.into(),
        arn: format!("arn:aws:kinesis:us-east-2:123456789012:stream/{name}"),
        status: status.into(),
        mode: mode.into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::KinesisDataStreams;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.kinesis_state.list.rows.items = vec![
        stream("orders", "ACTIVE", "PROVISIONED"),
        stream("clicks", "CREATING", "ON_DEMAND"),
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
    let mut terminal = Terminal::new(TestBackend::new(200, 45)).unwrap();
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

/// The color of the first cell of `text` on screen.
fn color_of(app: &App, text: &str) -> Option<Color> {
    let mut terminal = Terminal::new(TestBackend::new(200, 45)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buffer = terminal.backend().buffer();
    let lines = screen(app);
    let (y, line) = lines.lines().enumerate().find(|(_, l)| l.contains(text))?;
    let x = line[..line.find(text)?].chars().count() as u16;
    Some(buffer[(x, y as u16)].fg)
}

fn names(app: &App) -> Vec<String> {
    let list = &app.kinesis_state.list;
    list.filtered().iter().map(|s| s.name.clone()).collect()
}

fn cell(column: &str, stream: &DataStream) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(stream))
}

#[test]
fn the_list_follows_iam_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("Kinesis › Data streams"), at("IAM › Policies") + 1);
    assert_eq!(Service::KinesisDataStreams.name(), "Kinesis › Data streams");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "kinesis".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::KinesisDataStreams);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "Kinesis > Data streams");
}

#[test]
fn streams_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::KinesisDataStreams);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.kinesis_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["clicks", "orders"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Data streams (2)") && text.contains("Data stream name ↑"),
        "{text}"
    );
    assert!(!text.contains("arn:aws:kinesis"), "the ARN is hidden");
    let (orders, clicks) = (
        stream("orders", "ACTIVE", "PROVISIONED"),
        stream("clicks", "CREATING", "ON_DEMAND"),
    );
    for (column, stream, expected) in [
        ("Status", &orders, "Active"),
        ("Status", &clicks, "Creating"),
        ("Capacity mode", &orders, "Provisioned"),
        ("Capacity mode", &clicks, "On-demand"),
    ] {
        assert_eq!(
            cell(column, stream),
            expected,
            "{column} of {}",
            stream.name
        );
    }
    assert_eq!(STATES.style("Active").fg, Some(Color::Green));
    assert_eq!(STATES.style("Updating").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Deleting").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.kinesis_state.list.rows.filter = "on-demand".into();
    assert_eq!(names(&app), ["clicks"]);
    app.kinesis_state.list.rows.filter = "stream/orders".into();
    assert_eq!(names(&app), ["orders"], "hidden columns match too");
    app.kinesis_state.list.rows.filter = "status:active".into();
    assert_eq!(names(&app), ["orders"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.kinesis_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.kinesis_state;
    let what = "Kinesis data streams read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: kinesis:ListStreams")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("kinesis:ListStreams") && !text.contains("clicks"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url =
        "https://us-east-2.console.aws.amazon.com/kinesis/home?region=us-east-2#/streams/list";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws kinesis list-streams "), "{line}");
}

fn shard(id: &str, end: &str) -> StreamShard {
    StreamShard {
        id: id.into(),
        starting_hash_key: "0".into(),
        ending_hash_key: "340282366920938463463374607431768211455".into(),
        starting_sequence: "4959".into(),
        ending_sequence: end.into(),
        ..Default::default()
    }
}

/// The page read of `orders`: fresh values the row does not have.
fn detail() -> StreamDetail {
    StreamDetail {
        stream: stream("orders", "UPDATING", "PROVISIONED"),
        retention_hours: 168,
        open_shards: 1,
        consumer_count: Some(1),
        encryption: "KMS".into(),
        kms_key: "alias/aws/kinesis".into(),
        shard_metrics: vec!["IncomingBytes".into()],
        max_record_size_kib: Some(1024),
        stream_id: "abc-123".into(),
        warm_throughput: Some((Some(10), Some(20))),
        sharing: Some(Ok(vec![Statement {
            sid: "share".into(),
            effect: "Allow".into(),
            principal: "AWS: 210987654321".into(),
            action: "kinesis:GetRecords".into(),
            resource: "*".into(),
            condition: String::new(),
        }])),
        shards: Some(Ok(vec![
            shard("shardId-000000000000", "4960"),
            StreamShard {
                parent: "shardId-000000000000".into(),
                ..shard("shardId-000000000001", "")
            },
        ])),
        consumers: Some(Ok(vec![StreamConsumer {
            name: "analytics".into(),
            arn: format!("{ORDERS}/consumer/analytics:1"),
            status: "ACTIVE".into(),
            created: "2026-12-02 10:00:00 (UTC)".into(),
        }])),
        tags: Some(Ok(vec![("team".into(), "orders".into())])),
    }
}

/// The page of `orders`, its read finished with `result`. Boxed: the app
/// is large, and a test future holding several overflows the stack.
async fn entered(result: Result<StreamDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "kinesis:stream:orders");
    let view = app.kinesis_state.view.as_mut().expect("Enter opens it");
    let what = "Kinesis data stream read failed";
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
    assert_eq!(app.breadcrumbs(), "Kinesis > Data streams > orders");
    let text = screen(&app);
    for field in [
        "Data stream name: orders",
        "Status: Updating",
        "Capacity mode: Provisioned",
        "Open shards: 1",
        "Data retention period: 7 days",
        "Server-side encryption: Enabled",
        "KMS key: alias/aws/kinesis",
        "Enhanced (shard-level) metrics: IncomingBytes",
        "Consumers with enhanced fan-out: 1",
        "Maximum record size: 1024 KiB",
        "Stream ID: abc-123",
        "Warm throughput: 10 MiB/s (target 20 MiB/s)",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Shards ⋮ Enhanced fan-out ⋮ Data stream sharing ⋮ Tags")
            && text.contains("Shards (2)"),
        "{text}"
    );
    assert!(text.contains("Closed") && text.contains("Open"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Enhanced fan-out consumers (1)") && text.contains("analytics"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Data stream sharing (1)") && text.contains("kinesis:GetRecords"),
        "{text}"
    );
    assert!(!text.contains("Condition"), "in Preferences: {text}");
    assert_eq!(color_of(&app, "● Allow"), Some(Color::Green), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[test]
fn retention_reads_in_days_when_whole() {
    assert_eq!(retention(24), "1 day");
    assert_eq!(retention(8760), "365 days");
    assert_eq!(retention(36), "36 hours");
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Data stream name: orders"), "{text}");
    assert!(
        text.contains("Capacity mode: …"),
        "nothing from the row: {text}"
    );
    let mut terminal = Terminal::new(TestBackend::new(200, 45)).unwrap();
    terminal.draw(|f| crate::ui::render(f, &app)).unwrap();
    let buffer = terminal.backend().buffer();
    let (x, y) = (0..buffer.area.height)
        .find_map(|y| {
            let row: String = (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            let at = row.find("Capacity mode: …")?;
            let x = row[..at].chars().count() + "Capacity mode: ".len();
            Some((x as u16, y))
        })
        .unwrap();
    assert_eq!(buffer[(x, y)].symbol(), "…");
    let dim = buffer[(x, y)].modifier.contains(Modifier::DIM);
    assert!(dim, "a value still loading is dim");
}

#[tokio::test]
async fn a_failed_section_leaves_the_page_and_a_failed_read_fails_it() {
    let app = entered(Ok(StreamDetail {
        shards: Some(Err("Kinesis ListShards: AccessDenied".into())),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListShards"), "{text}");
    assert!(text.contains("Open shards: 1"), "the details stay");

    let denied = "AccessDenied: kinesis:DescribeStreamSummary";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Open shards: unavailable"), "{text}");
    assert!(!text.contains("shardId-000000000001"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_stream() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/kinesis/home?region=us-east-2#/streams/details/orders/monitoring";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(ORDERS));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, key) in [
        ("list-shards", "StreamARN"),
        ("list-stream-consumers", "StreamARN"),
        ("get-resource-policy", "ResourceARN"),
        ("list-tags-for-resource", "ResourceARN"),
    ] {
        let text = line(&app);
        let start = format!("aws kinesis {operation} ");
        let arn = format!(r#""{key}":"{ORDERS}""#);
        assert!(text.starts_with(&start) && text.contains(&arn), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn streams_are_bookmarkable_targets_of_event_history_and_config() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    let clicks = "arn:aws:kinesis:us-east-2:123456789012:stream/clicks";
    for (app, name, arn) in [(&list, "clicks", clicks), (&page, "orders", ORDERS)] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.arn.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::DataStream, name, arn, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [name, arn]);
        assert_eq!(region, "us-east-2");
        assert!(
            crate::config_timeline::available(app),
            "Config records them"
        );
    }
}

#[tokio::test]
async fn a_stream_or_consumer_arn_opens_the_stream_once_the_list_is_in() {
    for arn in [ORDERS.to_string(), format!("{ORDERS}/consumer/analytics:1")] {
        let target = Resource::from_arn(&arn).unwrap();
        assert_eq!(
            (target.kind, target.id.as_str()),
            (ResourceKind::DataStream, "orders")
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
        assert_eq!(app.current_service, Service::KinesisDataStreams);
        assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
        assert_eq!(app.kinesis_state.pending.as_deref(), Some("orders"));
        let scope = scope(&app);
        let state = &mut app.kinesis_state;
        let what = "Kinesis data streams read";
        let streams = vec![
            stream("clicks", "ACTIVE", "ON_DEMAND"),
            stream("orders", "ACTIVE", "PROVISIONED"),
        ];
        state.drive(&scope, what, async { Ok(streams) }).await;
        tokio::task::yield_now().await;
        state.drive(&scope, what, std::future::pending()).await;
        crate::vpc::page::open_pending::<Tables>(&mut app);
        let view = app.kinesis_state.view.as_ref().expect("its page");
        assert_eq!(view.source.name, "orders");
        assert_eq!(app.kinesis_state.list.rows.items.len(), 1, "only its row");
    }
}

#[tokio::test]
async fn ctrl_l_reads_what_the_stream_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, name) in [(list, "clicks"), (page, "orders")] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(selected.id, name, "the entered page, else the selected row");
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
