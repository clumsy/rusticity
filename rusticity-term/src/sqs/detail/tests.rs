use super::*;
use crate::app::Tab;
use crate::sqs::Queue;
use crate::tab_runtime::{self, TabId};
use tokio::sync::oneshot;

type Reply = oneshot::Sender<Result<TabData, String>>;

const URL: &str = "https://sqs.us-east-1.amazonaws.com/123456789012/orders";

/// An SQS tab with `orders` read and entered on its Queue policies tab.
fn entered(policy: &str) -> App {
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
    app.sqs_state.queues.items = vec![Queue {
        name: "orders".into(),
        url: URL.into(),
        policy: policy.into(),
        ..Default::default()
    }]
    .into();
    crate::sqs::inventory::mark_loaded(&mut app);
    app.handle_action(Action::Select);
    assert_eq!(app.sqs_state.current_queue.as_deref(), Some(URL));
    app
}

fn show(app: &mut App, tab: QueueDetailTab) {
    while app.sqs_state.detail_tab != tab {
        crate::sqs::actions::next_detail_tab(app);
    }
}

/// Start the queued read of the tab on screen with a stand-in for AWS.
async fn start(app: &mut App) -> Reply {
    let (url, kind) = shown(app).expect("a tab with a read");
    let scope = scope(app, &url, &kind);
    let (tx, rx) = oneshot::channel::<Result<TabData, String>>();
    let read = app.sqs_state.tab_read.as_mut().expect("queued on show");
    let (started, done) = read
        .drive(&scope, "Queue read failed", move || async move {
            rx.await.unwrap().map(Box::new)
        })
        .await;
    assert!(started && !done);
    tx
}

async fn settle(app: &mut App) -> bool {
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(app).await
}

fn screen(app: &App) -> String {
    use ratatui::{backend::TestBackend, Terminal};
    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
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

fn trigger(uuid: &str) -> LambdaTrigger {
    LambdaTrigger {
        uuid: uuid.into(),
        arn: format!("arn:aws:lambda:us-east-1:123456789012:function:{uuid}"),
        status: "Enabled".into(),
        last_modified: "1764500000".into(),
    }
}

#[test]
fn queue_policies_show_the_policy_the_list_read() {
    let app = entered(r#"{"Statement": [{"Sid": "only-orders-app"}]}"#);
    let text = screen(&app);
    assert!(text.contains("only-orders-app"));
    assert!(!text.contains("sqs:*"), "no made-up policy");

    let app = entered("");
    let text = screen(&app);
    assert!(text.contains("This queue has no access policy."));
    assert!(!text.contains("2012-10-17"));
}

#[tokio::test]
async fn a_tab_with_a_read_shows_only_a_fresh_one() {
    let mut app = entered("");
    show(&mut app, QueueDetailTab::LambdaTriggers);
    assert!(matches!(tab_status(&app), Some(ReadStatus::Loading { .. })));
    let text = screen(&app);
    assert!(text.contains("Loading…") && text.contains("Loading Lambda triggers"));

    let tx = start(&mut app).await;
    tx.send(Ok(TabData::Triggers(vec![trigger("orders-worker")])))
        .unwrap();
    assert!(settle(&mut app).await);
    assert!(tab_status(&app).is_some_and(ReadStatus::is_ready));
    assert!(screen(&app).contains("orders-worker"));

    // Going back a tab and forward again reads it again, with no old rows.
    crate::sqs::actions::prev_detail_tab(&mut app);
    crate::sqs::actions::next_detail_tab(&mut app);
    assert!(app.sqs_state.triggers.items.is_empty());
    assert!(matches!(tab_status(&app), Some(ReadStatus::Loading { .. })));
}

#[tokio::test]
async fn a_failed_read_shows_its_error_and_no_rows() {
    let mut app = entered("");
    show(&mut app, QueueDetailTab::Tagging);
    let tx = start(&mut app).await;
    tx.send(Err("AccessDenied: sqs:ListQueueTags".into()))
        .unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(tab_status(&app), Some(ReadStatus::Failed));
    let text = screen(&app);
    assert!(text.contains("AccessDenied: sqs:ListQueueTags"));
    assert!(!text.contains("No tags on this queue."));
}

#[tokio::test]
async fn subscriptions_read_again_for_another_region() {
    let mut app = entered("");
    show(&mut app, QueueDetailTab::SnsSubscriptions);
    let tx = start(&mut app).await;
    tx.send(Ok(TabData::Subscriptions(vec![SnsSubscription {
        subscription_arn: "arn:aws:sns:us-east-1:123456789012:orders:1".into(),
        topic_arn: "arn:aws:sns:us-east-1:123456789012:orders".into(),
    }])))
    .unwrap();
    settle(&mut app).await;
    assert_eq!(app.sqs_state.subscriptions.items.len(), 1);

    // Choose eu-west-1 in the Subscription region dropdown.
    app.mode = Mode::FilterInput;
    app.sqs_state.input_focus = crate::ui::sqs::SUBSCRIPTION_REGION;
    app.sqs_state.subscription_region_selected = crate::aws::Region::all()
        .iter()
        .position(|r| r.code == "eu-west-1")
        .unwrap();
    app.handle_action(Action::ApplyFilter);
    assert_eq!(subscription_region(&app), "eu-west-1");
    assert!(app.sqs_state.subscriptions.items.is_empty());
    assert!(matches!(tab_status(&app), Some(ReadStatus::Loading { .. })));
    assert_eq!(
        shown(&app).map(|(_, kind)| kind),
        Some(Kind::Subscriptions("eu-west-1".into()))
    );
}

#[tokio::test]
async fn redrive_tasks_show_the_latest_task_or_say_there_is_none() {
    let mut app = entered("");
    show(&mut app, QueueDetailTab::DeadLetterQueueRedriveTasks);
    seed(&mut app, TabData::RedriveTasks(Vec::new()));
    assert!(screen(&app).contains("No redrive tasks for this queue."));

    show(&mut app, QueueDetailTab::QueuePolicies);
    show(&mut app, QueueDetailTab::DeadLetterQueueRedriveTasks);
    seed(
        &mut app,
        TabData::RedriveTasks(vec![MessageMoveTask {
            task_handle: "task-1".into(),
            started: "2025-11-30 10:53:20 (UTC)".into(),
            status: "RUNNING".into(),
            percent: "25%".into(),
            destination: String::new(),
            messages_moved: 25,
            messages_to_move: Some(100),
            failure_reason: "AccessDenied".into(),
        }]),
    );
    let text = screen(&app);
    assert!(text.contains("task-1") && text.contains("RUNNING") && text.contains("25%"));
    assert!(text.contains("Messages moved: 25") && text.contains("Messages to move: 100"));
    assert!(text.contains("Failure reason: AccessDenied"), "{text}");
    assert!(!text.contains("Redrive destination"), "not read, not shown");
}

#[tokio::test]
async fn esc_cancels_the_tab_read_then_goes_back() {
    let mut app = entered("");
    show(&mut app, QueueDetailTab::EventBridgePipes);
    let _tx = start(&mut app).await;
    app.handle_action(Action::GoBack);
    assert!(app.sqs_state.current_queue.is_some(), "first Esc cancels");
    assert_eq!(tab_status(&app), Some(ReadStatus::Failed));
    assert!(screen(&app).contains("Cancelled"));
    app.handle_action(Action::GoBack);
    assert!(app.sqs_state.current_queue.is_none());
}

#[test]
fn monitoring_charts_wait_for_their_read() {
    let mut app = entered("");
    show(&mut app, QueueDetailTab::Monitoring);
    assert!(app.sqs_state.is_metrics_loading());
    let text = screen(&app);
    assert!(text.contains("Loading metrics"));
    assert!(!text.contains("Approximate age of oldest message"));
    seed(&mut app, TabData::Metrics(Box::default()));
    assert!(!app.sqs_state.is_metrics_loading());
    assert!(screen(&app).contains("Approximate age of oldest message"));
}
