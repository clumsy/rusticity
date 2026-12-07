use super::*;
use crate::app::Tab;
use crate::async_read::ReadStatus;
use crate::tab_runtime::{self, TabId};
use tokio::sync::oneshot;

type Reply = oneshot::Sender<Result<Page<CloudTrailEvent>, String>>;

fn event(name: &str) -> CloudTrailEvent {
    CloudTrailEvent {
        event_time: "2026-11-30 10:00:00 (UTC)".into(),
        event_name: name.into(),
        username: "alice".into(),
        event_source: "ec2.amazonaws.com".into(),
        resource_type: String::new(),
        resource_name: String::new(),
        read_only: "true".into(),
        aws_region: "us-east-1".into(),
        event_id: format!("id-{name}"),
        access_key_id: String::new(),
        source_ip_address: String::new(),
        error_code: String::new(),
        request_id: String::new(),
        event_type: "AwsApiCall".into(),
        cloud_trail_event_json: "{}".into(),
    }
}

fn page(names: &[&str], next: Option<&str>) -> Page<CloudTrailEvent> {
    Page {
        rows: names.iter().map(|n| event(n)).collect(),
        next: next.map(str::to_string),
    }
}

/// A new Event history tab; its first read is queued by the tab runtime.
fn opened() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.tabs.push(Tab {
        id: TabId::new(),
        service: Service::CloudTrailEvents,
        title: "CloudTrail › Event History".into(),
        breadcrumb: "CloudTrail › Event History".into(),
    });
    app.current_tab = 0;
    app.current_service = Service::CloudTrailEvents;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    request(&mut app);
    app
}

fn start(app: &mut App) -> Reply {
    let (tx, rx) = oneshot::channel();
    assert!(app
        .cloudtrail_state
        .inventory
        .start_for_test(async move { rx.await.unwrap() }));
    tx
}

async fn settle(app: &mut App) -> bool {
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(app).await
}

fn status(app: &App) -> ReadStatus {
    let state = &app.cloudtrail_state;
    state.inventory.status(&state.table)
}

fn names(app: &App) -> Vec<String> {
    app.cloudtrail_state
        .table
        .items
        .iter()
        .map(|e| e.event_name.clone())
        .collect()
}

fn screen(app: &App) -> String {
    use ratatui::{backend::TestBackend, Terminal};
    let mut terminal = Terminal::new(TestBackend::new(200, 30)).unwrap();
    terminal
        .draw(|frame| crate::ui::render(frame, app))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

#[tokio::test]
async fn the_first_page_reads_in_the_background() {
    let mut app = opened();
    assert!(matches!(status(&app), ReadStatus::Loading { .. }));
    assert!(tab_runtime::has_background_work(&app));
    let text = screen(&app);
    assert!(text.contains("Loading…") && text.contains("Loading CloudTrail events"));

    let tx = start(&mut app);
    tx.send(Ok(page(&["RunInstances", "StopInstances"], Some("t2"))))
        .unwrap();
    assert!(settle(&mut app).await);
    assert!(status(&app).is_ready());
    assert_eq!(names(&app), ["RunInstances", "StopInstances"]);
    assert_eq!(app.cloudtrail_state.table.next_token.as_deref(), Some("t2"));
    assert!(screen(&app).contains("RunInstances"));
}

#[tokio::test]
async fn moving_past_the_last_page_reads_the_next_one_and_appends() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(&["A", "B"], Some("t2")))).unwrap();
    settle(&mut app).await;
    assert!(
        !queue_more(&mut app),
        "the cursor is still on the rows read"
    );

    app.cloudtrail_state.table.selected = 2;
    assert!(queue_more(&mut app));
    assert!(!queue_more(&mut app), "one read at a time");
    assert!(matches!(status(&app), ReadStatus::Loading { .. }));
    let tx = start(&mut app);
    tx.send(Ok(page(&["C"], None))).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(names(&app), ["A", "B", "C"]);
    assert_eq!(app.cloudtrail_state.table.selected, 2, "the cursor stays");
    assert!(app.cloudtrail_state.table.next_token.is_none());

    app.cloudtrail_state.table.selected = 3;
    assert!(!queue_more(&mut app), "no page after the last one");
}

#[tokio::test]
async fn a_failed_next_page_shows_its_error_and_no_rows() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(&["A"], Some("t2")))).unwrap();
    settle(&mut app).await;
    app.cloudtrail_state.table.selected = 1;
    assert!(queue_more(&mut app));
    let tx = start(&mut app);
    tx.send(Err("ThrottlingException".into())).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(status(&app), ReadStatus::Failed);
    assert!(names(&app).is_empty());
    assert!(app.cloudtrail_state.table.next_token.is_none());
    assert!(screen(&app).contains("ThrottlingException"));
}

#[tokio::test]
async fn applying_the_filter_reads_again_from_the_first_page() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(&["A"], Some("t2")))).unwrap();
    settle(&mut app).await;

    app.mode = Mode::FilterInput;
    app.cloudtrail_state.table.filter = "RunInstances".into();
    app.handle_action(Action::ApplyFilter);
    assert_eq!(
        app.cloudtrail_state.lookup,
        Some(crate::cloudtrail::history::EventLookup::EventName(
            "RunInstances".into()
        ))
    );
    assert!(names(&app).is_empty());
    assert!(app.cloudtrail_state.table.next_token.is_none());
    assert!(matches!(status(&app), ReadStatus::Loading { .. }));
}

#[tokio::test]
async fn esc_cancels_and_refresh_clears() {
    let mut app = opened();
    let _tx = start(&mut app);
    app.handle_action(Action::GoBack);
    assert_eq!(status(&app), ReadStatus::Failed);
    assert!(screen(&app).contains("Cancelled"));

    app.cloudtrail_state.table.items = vec![event("Stale")].into();
    app.handle_action(Action::Refresh);
    assert!(names(&app).is_empty());
    assert!(matches!(status(&app), ReadStatus::Loading { .. }));
}

#[tokio::test]
async fn an_aws_context_change_drops_rows_and_the_opened_event() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(&["A"], Some("t2")))).unwrap();
    settle(&mut app).await;
    app.cloudtrail_state.current_event = Some(event("A"));
    app.aws.config.region = "eu-west-1".into();
    assert!(poll(&mut app).await);
    assert!(app.cloudtrail_state.current_event.is_none());
    assert!(names(&app).is_empty());
    assert!(app.cloudtrail_state.table.next_token.is_none());
}

#[tokio::test]
async fn a_next_page_never_continues_rows_of_another_context() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(&["A"], Some("t2")))).unwrap();
    settle(&mut app).await;
    app.cloudtrail_state.table.selected = 1;
    app.aws.config.region = "eu-west-1".into();
    assert!(!queue_more(&mut app));
    assert!(poll(&mut app).await);
    assert!(names(&app).is_empty());
    assert!(app.cloudtrail_state.table.next_token.is_none());
}
