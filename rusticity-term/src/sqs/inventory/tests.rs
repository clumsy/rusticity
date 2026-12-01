use super::*;
use crate::app::Tab;
use crate::async_read::ReadStatus;
use crate::common::PageSize;
use crate::sqs::Queue;
use crate::tab_runtime::{self, TabId};
use tokio::sync::oneshot;

type Reply = oneshot::Sender<Result<Page<Queue>, String>>;

fn queue(name: &str) -> Queue {
    Queue {
        name: name.into(),
        url: format!("https://sqs.us-east-1.amazonaws.com/123456789012/{name}"),
        ..Default::default()
    }
}

fn page(names: std::ops::Range<usize>, next: Option<&str>) -> Page<Queue> {
    Page {
        rows: names.map(|i| queue(&format!("q{i:03}"))).collect(),
        next: next.map(str::to_string),
    }
}

/// A new SQS tab with a page size of 10; its first read is queued.
fn opened() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.tabs.push(Tab {
        id: TabId::new(),
        service: Service::SqsQueues,
        title: "SQS › Queues".into(),
        breadcrumb: "SQS › Queues".into(),
    });
    app.current_tab = 0;
    app.current_service = Service::SqsQueues;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    app.sqs_state.queues.page_size = PageSize::Ten;
    request(&mut app);
    app
}

fn start(app: &mut App) -> Reply {
    let (tx, rx) = oneshot::channel();
    assert!(app
        .sqs_state
        .inventory
        .start_for_test(async move { rx.await.unwrap() }));
    tx
}

async fn settle(app: &mut App) -> bool {
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(app).await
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
async fn the_first_page_shows_with_a_hint_that_more_queues_exist() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(0..10, Some("t2")))).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(app.sqs_state.queues.items.len(), 10);
    let text = screen(&app);
    assert!(text.contains("Queues (10+)"));
    assert!(text.contains("[1] 2 ..."));
    assert!(
        !queue_more(&mut app),
        "the cursor is still on the rows read"
    );
}

#[tokio::test]
async fn moving_past_the_last_row_reads_the_next_page_and_appends() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(0..10, Some("t2")))).unwrap();
    settle(&mut app).await;

    for _ in 0..9 {
        crate::sqs::actions::next_item(&mut app);
    }
    assert_eq!(app.sqs_state.queues.selected, 9);
    crate::sqs::actions::next_item(&mut app);
    assert_eq!(app.sqs_state.queues.selected, 10, "onto the next page");
    assert!(queue_more(&mut app));
    assert!(matches!(
        app.sqs_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert!(screen(&app).contains("Loading…"));
    crate::sqs::actions::next_item(&mut app);
    assert_eq!(
        app.sqs_state.queues.selected, 10,
        "no moving while it loads"
    );

    let tx = start(&mut app);
    tx.send(Ok(page(10..13, None))).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(app.sqs_state.queues.items.len(), 13);
    assert_eq!(app.sqs_state.queues.selected, 10);
    let text = screen(&app);
    assert!(text.contains("Queues (13)") && text.contains("q010"));

    for _ in 0..5 {
        crate::sqs::actions::next_item(&mut app);
    }
    assert_eq!(app.sqs_state.queues.selected, 12, "no page after the last");
}

#[tokio::test]
async fn a_page_number_past_the_pages_read_reads_the_next_page() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(0..10, Some("t2")))).unwrap();
    settle(&mut app).await;
    crate::sqs::actions::go_to_page(&mut app, 2);
    assert_eq!(app.sqs_state.queues.selected, 10);
    assert!(queue_more(&mut app));
}

#[tokio::test]
async fn right_on_the_pagination_control_past_the_pages_read_reads_the_next() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(0..10, Some("t2")))).unwrap();
    settle(&mut app).await;
    app.handle_action(Action::StartFilter);
    app.handle_action(Action::NextFilterFocus);
    assert_eq!(
        app.sqs_state.input_focus,
        crate::common::InputFocus::Pagination
    );
    app.handle_action(Action::PageDown);
    assert_eq!(app.sqs_state.queues.selected, 10, "onto page 2");
    assert!(queue_more(&mut app));
    let tx = start(&mut app);
    tx.send(Ok(page(10..20, None))).unwrap();
    settle(&mut app).await;
    app.handle_action(Action::PageUp);
    assert_eq!(app.sqs_state.queues.selected, 0, "back to page 1");
}

#[tokio::test]
async fn enter_in_the_filter_reads_again_with_the_prefix() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(0..10, Some("t2")))).unwrap();
    settle(&mut app).await;

    app.mode = Mode::FilterInput;
    app.sqs_state.input_focus = crate::common::InputFocus::Filter;
    app.sqs_state.queues.filter = "orders".into();
    app.handle_action(Action::ApplyFilter);
    assert_eq!(app.sqs_state.queue_prefix, "orders");
    assert!(app.sqs_state.queues.items.is_empty());
    assert!(app.sqs_state.queues.next_token.is_none());
    assert!(matches!(
        app.sqs_state.load_status(),
        ReadStatus::Loading { .. }
    ));
}

#[test]
fn ctrl_y_copies_the_page_the_list_reads() {
    let mut app = opened();
    app.sqs_state.queue_prefix = "orders".into();
    app.aws.config.account_id = "123456789012".into();
    let text = crate::cli_command::invocation(&app).unwrap().display;
    assert!(text.contains("sqs list-queues"), "{text}");
    assert!(text.contains("\"MaxResults\":10"), "{text}");
    assert!(text.contains("\"QueueNamePrefix\":\"orders\""), "{text}");
}
