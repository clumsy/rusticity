use super::*;
use crate::app::Tab;
use crate::async_read::ReadStatus;
use crate::lambda::Application;
use crate::tab_runtime::{self, TabId};
use tokio::sync::oneshot;

fn application(name: &str, last_modified: &str) -> Application {
    Application {
        name: name.into(),
        arn: format!("arn:aws:cloudformation:us-east-1:123456789012:stack/{name}/1"),
        description: String::new(),
        status: "CREATE_COMPLETE".into(),
        last_modified: last_modified.into(),
    }
}

/// A new Applications tab; its first read is queued by the tab runtime.
fn opened() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.tabs.push(Tab {
        id: TabId::new(),
        service: Service::LambdaApplications,
        title: "Lambda › Applications".into(),
        breadcrumb: "Lambda › Applications".into(),
    });
    app.current_tab = 0;
    app.current_service = Service::LambdaApplications;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    request(&mut app);
    app
}

fn start(app: &mut App) -> oneshot::Sender<Result<Vec<Application>, String>> {
    let (tx, rx) = oneshot::channel();
    assert!(app
        .lambda_application_state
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

fn status(app: &App) -> ReadStatus {
    app.lambda_application_state.load_status()
}

#[tokio::test]
async fn the_list_reads_in_the_background_and_shows_newest_first() {
    let mut app = opened();
    assert!(matches!(status(&app), ReadStatus::Loading { .. }));
    assert!(tab_runtime::has_background_work(&app));
    let text = screen(&app);
    assert!(text.contains("Loading…") && text.contains("Loading Lambda applications"));

    let tx = start(&mut app);
    tx.send(Ok(vec![
        application("older-app", "2025-01-01 00:00:00 (UTC)"),
        application("newer-app", "2025-06-01 00:00:00 (UTC)"),
    ]))
    .unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(status(&app), ReadStatus::Ready);
    let names: Vec<_> = crate::ui::lambda::filtered_lambda_applications(&app)
        .iter()
        .map(|a| a.name.clone())
        .collect();
    assert_eq!(names, ["newer-app", "older-app"]);
    assert!(screen(&app).contains("Applications (2)"));
}

#[tokio::test]
async fn esc_cancels_refresh_clears_and_a_failure_shows_no_rows() {
    let mut app = opened();
    let _tx = start(&mut app);
    app.handle_action(Action::GoBack);
    assert_eq!(status(&app), ReadStatus::Failed);
    assert!(screen(&app).contains("Cancelled"));

    app.lambda_application_state.table.items = vec![application("stale-app", "")];
    app.handle_action(Action::Refresh);
    assert!(matches!(status(&app), ReadStatus::Loading { .. }));
    assert!(app.lambda_application_state.table.items.is_empty());
    let tx = start(&mut app);
    tx.send(Err("AccessDenied".into())).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(status(&app), ReadStatus::Failed);
    let text = screen(&app);
    assert!(text.contains("AccessDenied") && !text.contains("stale-app"));
}

#[tokio::test]
async fn an_aws_context_change_drops_rows_and_the_entered_application() {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(vec![application("my-app", "")])).unwrap();
    settle(&mut app).await;
    app.handle_action(Action::Select);
    assert!(app.lambda_application_state.current_application.is_some());
    app.aws.config.region = "eu-west-1".into();
    assert!(poll(&mut app).await);
    assert!(app.lambda_application_state.current_application.is_none());
    assert!(app.lambda_application_state.table.items.is_empty());
    assert!(app.lambda_application_state.resources.items.is_empty());
}
