//! App-level tests for Firehose › Streams: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the stream page: Details from the fresh read only, the Destinations and
//! Tags tabs, a failed tags or page read, bookmarks, Event history,
//! Config, related resources and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const ORDERS: &str = "arn:aws:firehose:us-east-2:123456789012:deliverystream/orders-to-s3";

fn s3(id: &str, bucket: &str) -> Destination {
    Destination {
        id: id.into(),
        kind: "Amazon S3".into(),
        target: format!("arn:aws:s3:::{bucket}"),
        role_arn: "arn:aws:iam::123456789012:role/write".into(),
        prefix: "orders/".into(),
        buffer_size_mib: Some(5),
        compression: "GZIP".into(),
        transformation: Some(true),
        ..Default::default()
    }
}

fn orders() -> FirehoseStream {
    FirehoseStream {
        name: "orders-to-s3".into(),
        arn: ORDERS.into(),
        status: "ACTIVE".into(),
        stream_type: "KinesisStreamAsSource".into(),
        source: "arn:aws:kinesis:us-east-2:123456789012:stream/orders".into(),
        destinations: vec![s3("destinationId-000000000001", "orders-archive")],
        created: "2026-12-01 10:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn clicks() -> FirehoseStream {
    FirehoseStream {
        name: "clicks-to-http".into(),
        arn: "arn:aws:firehose:us-east-2:123456789012:deliverystream/clicks-to-http".into(),
        status: "CREATING_FAILED".into(),
        stream_type: "DirectPut".into(),
        destinations: vec![Destination {
            id: "destinationId-000000000001".into(),
            kind: "HTTP endpoint".into(),
            target: "https://hooks.example.com/ingest".into(),
            ..Default::default()
        }],
        created: "2026-12-02 10:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::FirehoseStreams;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.firehose_state.list.rows.items = vec![orders(), clicks()].into();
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

fn names(app: &App) -> Vec<String> {
    let list = &app.firehose_state.list;
    list.filtered().iter().map(|s| s.name.clone()).collect()
}

fn cell(column: &str, stream: &FirehoseStream) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(stream))
}

#[test]
fn the_list_follows_efs_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("Firehose › Streams"), at("EFS › File Systems") + 1);
    assert_eq!(Service::FirehoseStreams.name(), "Firehose › Streams");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "firehose".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::FirehoseStreams);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "Firehose > Streams");
}

#[test]
fn streams_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::FirehoseStreams);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.firehose_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["clicks-to-http", "orders-to-s3"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Firehose streams (2)") && text.contains("Firehose stream name ↑"),
        "{text}"
    );
    let (orders, clicks) = (orders(), clicks());
    for (column, stream, expected) in [
        ("Status", &orders, "Active"),
        ("Status", &clicks, "Creating failed"),
        ("Source", &orders, "Amazon Kinesis Data Streams"),
        ("Source", &clicks, "Direct PUT"),
        ("Destination", &orders, "Amazon S3"),
        ("Destination", &clicks, "HTTP endpoint"),
        ("Encryption", &orders, "Disabled"),
    ] {
        assert_eq!(
            cell(column, stream),
            expected,
            "{column} of {}",
            stream.name
        );
    }
    assert_eq!(STATES.style("Active").fg, Some(Color::Green));
    assert_eq!(STATES.style("Creating").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Creating failed").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.firehose_state.list.rows.filter = "direct put".into();
    assert_eq!(names(&app), ["clicks-to-http"]);
    app.firehose_state.list.rows.filter = "deliverystream/orders".into();
    assert_eq!(names(&app), ["orders-to-s3"], "hidden columns match too");
    app.firehose_state.list.rows.filter = "destination:s3".into();
    assert_eq!(names(&app), ["orders-to-s3"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.firehose_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.firehose_state;
    let what = "Firehose streams read";
    let denied = async {
        Err(anyhow::anyhow!(
            "AccessDenied: firehose:ListDeliveryStreams"
        ))
    };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("firehose:ListDeliveryStreams") && !text.contains("clicks-to-http"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/firehose/home?region=us-east-2#/streams";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws firehose list-delivery-streams "),
        "{line}"
    );
}

/// The page read of `orders-to-s3`: fresh values the row does not have.
fn detail() -> FirehoseDetail {
    FirehoseDetail {
        stream: FirehoseStream {
            encryption: "CUSTOMER_MANAGED_CMK".into(),
            kms_key: "arn:aws:kms:us-east-2:123456789012:key/k1".into(),
            destinations: vec![
                s3("destinationId-000000000002", "orders-copy"),
                s3("destinationId-000000000001", "orders-archive"),
            ],
            ..orders()
        },
        tags: Some(Ok(vec![("team".into(), "data".into())])),
    }
}

/// The page of `orders-to-s3`, its read finished with `result`. Boxed: the
/// app is large, and a test future holding several overflows the stack.
async fn entered(result: Result<FirehoseDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "firehose:stream:orders-to-s3");
    let view = app.firehose_state.view.as_mut().expect("Enter opens it");
    let what = "Firehose stream read failed";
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
    assert_eq!(app.breadcrumbs(), "Firehose > Streams > orders-to-s3");
    let text = screen(&app);
    for field in [
        "Firehose stream name: orders-to-s3",
        "Status: Active",
        "Source: Amazon Kinesis Data Streams",
        "Source stream: arn:aws:kinesis:us-east-2:123456789012:stream/orders",
        "Destination: Amazon S3",
        "Server-side encryption: Customer managed key",
        "KMS key: arn:aws:kms:us-east-2:123456789012:key/k1",
        "Failure: -",
        "Data transformation: Enabled",
        "Record format conversion: -",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Destinations ⋮ Tags") && text.contains("Destinations (2)"),
        "{text}"
    );
    let view = app.firehose_state.view.as_ref().unwrap();
    let order: Vec<_> = view
        .destinations
        .filtered()
        .iter()
        .map(|d| d.target.clone())
        .collect();
    assert_eq!(
        order,
        ["arn:aws:s3:::orders-archive", "arn:aws:s3:::orders-copy"],
        "by destination ID"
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
    assert!(
        text.contains("Firehose stream name: orders-to-s3"),
        "{text}"
    );
    assert!(text.contains("Source: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn failed_tags_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(FirehoseDetail {
        tags: Some(Err(
            "Firehose ListTagsForDeliveryStream: AccessDenied".into()
        )),
        ..detail()
    }))
    .await;
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("ListTagsForDeliveryStream"), "{text}");
    assert!(text.contains("Status: Active"), "the details stay");

    let denied = "AccessDenied: firehose:DescribeDeliveryStream";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Source: unavailable"), "{text}");
    assert!(!text.contains("orders-archive"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_stream() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/firehose/home?region=us-east-2#/details/orders-to-s3/monitoring";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(ORDERS));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for operation in ["describe-delivery-stream", "list-tags-for-delivery-stream"] {
        let text = line(&app);
        let start = format!("aws firehose {operation} ");
        let name = r#""DeliveryStreamName":"orders-to-s3""#;
        assert!(text.starts_with(&start) && text.contains(name), "{text}");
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
    let clicks = "arn:aws:firehose:us-east-2:123456789012:deliverystream/clicks-to-http";
    for (app, name, arn) in [
        (&list, "clicks-to-http", clicks),
        (&page, "orders-to-s3", ORDERS),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.arn.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::DeliveryStream, name, arn, "us-east-2"),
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
async fn a_stream_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(ORDERS).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::DeliveryStream, "orders-to-s3")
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
    assert_eq!(app.current_service, Service::FirehoseStreams);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.firehose_state.pending.as_deref(), Some("orders-to-s3"));
    let scope = scope(&app);
    let state = &mut app.firehose_state;
    let what = "Firehose streams read";
    state
        .drive(&scope, what, async { Ok(vec![clicks(), orders()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.firehose_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "orders-to-s3");
    assert_eq!(app.firehose_state.list.rows.items.len(), 1, "only its row");
}

#[tokio::test]
async fn ctrl_l_reads_what_the_stream_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, name) in [(list, "clicks-to-http"), (page, "orders-to-s3")] {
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

#[test]
fn a_destination_shows_its_settings_in_preferences_columns() {
    let destination = s3("destinationId-000000000001", "orders-archive");
    let cell = |name: &str| {
        let column = DESTINATION_COLUMNS.iter().find(|(n, _)| *n == name);
        (column.unwrap().1)(&destination)
    };
    assert_eq!(cell("S3 bucket prefix"), "orders/");
    assert_eq!(cell("Buffer size"), "5 MiB");
    assert_eq!(cell("Compression for data records"), "GZIP");
    assert_eq!(cell("Data transformation"), "Enabled");
    assert_eq!(cell("Retry duration"), "");
    let table = <Tables as page::Page>::new();
    assert_eq!(table.destinations.visible, DESTINATION_SHOWN);
}
