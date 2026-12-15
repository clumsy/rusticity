use super::*;
use crate::app::Tab;
use crate::async_read::ReadStatus;
use crate::common::{InputFocus, PageSize};
use crate::tab_runtime::{self, status_for, TabId};
use rusticity_core::LogGroup;
use tokio::sync::oneshot;

type Reply = oneshot::Sender<Result<Page<LogGroup>, String>>;

fn group(name: &str) -> LogGroup {
    LogGroup {
        name: name.into(),
        creation_time: None,
        stored_bytes: None,
        retention_days: None,
        log_class: None,
        arn: None,
        log_group_arn: None,
        deletion_protection_enabled: None,
        kms_key_id: None,
        metric_filter_count: None,
        ..Default::default()
    }
}

/// Groups `g000`, `g001`, … for `names`, and the token after them.
fn page(names: std::ops::Range<usize>, next: Option<&str>) -> Page<LogGroup> {
    Page {
        rows: names.map(|i| group(&format!("g{i:03}"))).collect(),
        next: next.map(str::to_string),
    }
}

fn app_with_tab() -> (App, TabId) {
    let mut app = App::new_without_client("t".into(), Some("us-east-1".into()));
    let id = TabId::new();
    app.tabs.push(Tab {
        id,
        service: Service::CloudWatchLogGroups,
        title: Service::CloudWatchLogGroups.name().into(),
        breadcrumb: Service::CloudWatchLogGroups.name().into(),
    });
    app.current_service = Service::CloudWatchLogGroups;
    app.service_selected = true;
    app.view_mode = ViewMode::List;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    (app, id)
}

async fn finish(app: &mut App, rows: Vec<LogGroup>) {
    assert!(app
        .log_groups_state
        .inventory
        .start_rows_for_test(async move { Ok(rows) }));
    tokio::task::yield_now().await;
    assert!(tab_runtime::poll(app).await);
}

/// A tab with a page size of 10 whose first page read is queued.
fn opened() -> App {
    let (mut app, _) = app_with_tab();
    app.log_groups_state.log_groups.page_size = PageSize::Ten;
    request(&mut app);
    app
}

fn start(app: &mut App) -> Reply {
    let (tx, rx) = oneshot::channel();
    assert!(app
        .log_groups_state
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
async fn a_read_closes_the_entered_group_it_replaces() {
    let (mut app, id) = app_with_tab();
    finish(&mut app, vec![group("/aws/lambda/a")]).await;
    app.view_mode = ViewMode::Detail;
    app.log_groups_state.tags.items = vec![("k".into(), "v".into())].into();
    request(&mut app);
    assert_eq!(app.view_mode, ViewMode::List);
    assert!(app.log_groups_state.log_groups.items.is_empty());
    assert!(app.log_groups_state.tags.items.is_empty());
    assert!(matches!(status_for(&app, id), ReadStatus::Loading { .. }));
}

#[tokio::test]
async fn refresh_in_an_entered_group_leaves_the_list_alone() {
    let (mut app, id) = app_with_tab();
    finish(&mut app, vec![group("/aws/lambda/a")]).await;
    app.view_mode = ViewMode::Detail;
    assert!(!handle_action(&mut app, &Action::Refresh));
    assert!(!handle_action(&mut app, &Action::GoBack));
    assert_eq!(app.log_groups_state.log_groups.items.len(), 1);
    assert!(status_for(&app, id).is_ready());
}

#[tokio::test]
async fn esc_with_nothing_to_cancel_falls_through() {
    let (mut app, _) = app_with_tab();
    finish(&mut app, vec![group("/aws/lambda/a")]).await;
    assert!(!handle_action(&mut app, &Action::GoBack));
}

#[tokio::test]
async fn retry_from_the_error_dialog_reads_again() {
    let (mut app, id) = app_with_tab();
    finish(&mut app, vec![group("/aws/lambda/a")]).await;
    app.mode = Mode::ErrorModal;
    app.error_message = Some("Throttling".into());
    assert!(handle_action(&mut app, &Action::RetryLoad));
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.error_message.is_none());
    assert!(matches!(status_for(&app, id), ReadStatus::Loading { .. }));
}

#[tokio::test]
async fn the_first_page_shows_with_a_hint_that_more_groups_exist() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(0..10, Some("t2")))).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(app.log_groups_state.log_groups.items.len(), 10);
    let text = screen(&app);
    assert!(text.contains("Log groups (10+)"), "{text}");
    assert!(text.contains("[1] 2 ..."), "{text}");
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
        crate::cw::actions::logs_next_item(&mut app);
    }
    assert_eq!(app.log_groups_state.log_groups.selected, 9);
    crate::cw::actions::logs_next_item(&mut app);
    assert_eq!(
        app.log_groups_state.log_groups.selected, 10,
        "onto the next page"
    );
    assert!(queue_more(&mut app));
    assert!(matches!(
        app.log_groups_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert!(screen(&app).contains("Loading…"));
    crate::cw::actions::logs_next_item(&mut app);
    assert_eq!(
        app.log_groups_state.log_groups.selected, 10,
        "no moving while it loads"
    );

    let tx = start(&mut app);
    tx.send(Ok(page(10..13, None))).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(app.log_groups_state.log_groups.items.len(), 13);
    assert_eq!(app.log_groups_state.log_groups.selected, 10);
    let text = screen(&app);
    assert!(
        text.contains("Log groups (13)") && text.contains("g010"),
        "{text}"
    );
    assert!(!text.contains("g009"), "on the page after: {text}");

    for _ in 0..5 {
        crate::cw::actions::logs_next_item(&mut app);
    }
    assert_eq!(
        app.log_groups_state.log_groups.selected, 12,
        "no page after the last"
    );
}

#[tokio::test]
async fn page_down_and_a_page_number_past_the_pages_read_read_the_next_page() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(0..10, Some("t2")))).unwrap();
    settle(&mut app).await;
    crate::cw::actions::logs_page_down_normal_list(&mut app);
    assert_eq!(app.log_groups_state.log_groups.selected, 10);
    assert!(queue_more(&mut app));

    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(0..10, Some("t2")))).unwrap();
    settle(&mut app).await;
    crate::cw::actions::logs_go_to_page(&mut app, 2);
    assert_eq!(app.log_groups_state.log_groups.selected, 10);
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
    assert_eq!(app.log_groups_state.input_focus, InputFocus::Pagination);
    app.handle_action(Action::PageDown);
    assert_eq!(app.log_groups_state.log_groups.selected, 10, "onto page 2");
    assert!(queue_more(&mut app));
    let tx = start(&mut app);
    tx.send(Ok(page(10..20, None))).unwrap();
    settle(&mut app).await;
    app.handle_action(Action::PageUp);
    assert_eq!(
        app.log_groups_state.log_groups.selected, 0,
        "back to page 1"
    );
}

#[tokio::test]
async fn ctrl_r_reads_again_from_the_first_page() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(0..10, Some("t2")))).unwrap();
    settle(&mut app).await;
    app.handle_action(Action::Refresh);
    assert!(app.log_groups_state.log_groups.items.is_empty());
    assert!(app.log_groups_state.log_groups.next_token.is_none());
    let tx = start(&mut app);
    tx.send(Ok(page(0..3, None))).unwrap();
    settle(&mut app).await;
    assert_eq!(
        app.log_groups_state.log_groups.items.len(),
        3,
        "not appended"
    );
    assert!(screen(&app).contains("Log groups (3)"));
}

#[tokio::test]
async fn a_failed_next_page_shows_its_error_and_no_rows() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(0..10, Some("t2")))).unwrap();
    settle(&mut app).await;
    app.log_groups_state.log_groups.selected = 9;
    crate::cw::actions::logs_next_item(&mut app);
    assert!(queue_more(&mut app));
    let tx = start(&mut app);
    tx.send(Err("ThrottlingException: Rate exceeded".into()))
        .unwrap();
    settle(&mut app).await;
    assert_eq!(app.log_groups_state.load_status(), ReadStatus::Failed);
    assert!(app.log_groups_state.log_groups.items.is_empty());
    let text = screen(&app);
    assert!(text.contains("ThrottlingException") && !text.contains("g000"));
}

fn cli(app: &App) -> String {
    crate::cli_command::invocation(app).unwrap().display
}

#[tokio::test]
async fn enter_in_the_filter_reads_again_with_the_prefix_and_ctrl_r_keeps_it() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(0..10, Some("t2")))).unwrap();
    settle(&mut app).await;
    // A finder open showed one exact name; a search of its own drops that.
    app.log_groups_state.exact_match = true;

    app.mode = Mode::FilterInput;
    app.log_groups_state.input_focus = InputFocus::Filter;
    app.log_groups_state.log_groups.filter = "/aws/lambda retention:never".into();
    app.handle_action(Action::ApplyFilter);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        app.log_groups_state.name_prefix, "/aws/lambda",
        "only the text outside the terms"
    );
    assert!(!app.log_groups_state.exact_match);
    assert!(app.log_groups_state.log_groups.items.is_empty());
    assert!(app.log_groups_state.log_groups.next_token.is_none());
    assert!(matches!(
        app.log_groups_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let line = cli(&app);
    assert!(
        line.starts_with("aws logs describe-log-groups")
            && line.contains(r#""logGroupNamePrefix":"/aws/lambda""#),
        "{line}"
    );

    app.handle_action(Action::Refresh);
    assert_eq!(
        app.log_groups_state.name_prefix, "/aws/lambda",
        "Ctrl+R keeps it"
    );

    app.mode = Mode::FilterInput;
    app.log_groups_state.log_groups.filter.clear();
    app.handle_action(Action::ApplyFilter);
    assert!(
        app.log_groups_state.name_prefix.is_empty(),
        "every group again"
    );
    assert!(!cli(&app).contains("logGroupNamePrefix"));
}

#[tokio::test]
async fn enter_on_the_page_control_reads_nothing_again() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(page(0..10, Some("t2")))).unwrap();
    settle(&mut app).await;
    app.mode = Mode::FilterInput;
    app.log_groups_state.input_focus = InputFocus::Pagination;
    app.log_groups_state.log_groups.filter = "/ecs".into();
    app.handle_action(Action::ApplyFilter);
    assert!(app.log_groups_state.name_prefix.is_empty());
    assert_eq!(app.log_groups_state.log_groups.items.len(), 10);
}
