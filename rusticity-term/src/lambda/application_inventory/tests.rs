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
        ..Default::default()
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
    assert!(status(&app).is_ready());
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

    app.lambda_application_state.table.items = vec![application("stale-app", "")].into();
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

fn resource(id: &str) -> crate::lambda::Resource {
    crate::lambda::Resource {
        logical_id: id.into(),
        physical_id: format!("{id}-physical"),
        resource_type: "AWS::Lambda::Function".into(),
        last_modified: "2026-11-20 10:00:00 (UTC)".into(),
        ..Default::default()
    }
}

/// `opened` with its list read, then `my-app` entered.
async fn entered() -> App {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(vec![application("my-app", "")])).unwrap();
    settle(&mut app).await;
    app.handle_action(Action::Select);
    app
}

fn start_resources(app: &mut App) -> oneshot::Sender<Result<Vec<crate::lambda::Resource>, String>> {
    let (tx, rx) = oneshot::channel();
    assert!(app
        .lambda_application_state
        .resources_read
        .start_for_test(async move { rx.await.unwrap() }));
    tx
}

#[tokio::test]
async fn an_application_shows_only_the_resources_its_stack_read_returned() {
    let mut app = entered().await;
    let state = &app.lambda_application_state;
    assert_eq!(state.current_application.as_deref(), Some("my-app"));
    assert!(state.resources.items.is_empty(), "no made-up rows");
    assert!(matches!(status(&app), ReadStatus::Loading { .. }));
    let text = screen(&app);
    assert!(text.contains("Loading…") && !text.contains("Deployments"));
    assert!(!text.contains("ApiGatewayRestApi") && !text.contains("d-ABC123XYZ"));

    let tx = start_resources(&mut app);
    tx.send(Ok(vec![
        resource("OrdersFunction"),
        resource("OrdersTable"),
    ]))
    .unwrap();
    assert!(settle(&mut app).await);
    assert!(status(&app).is_ready());
    let text = screen(&app);
    assert!(text.contains("Resources (2)") && text.contains("OrdersFunction"));
    assert!(text.contains("2026-11-20 10:00:00 (UTC)"));
}

#[tokio::test]
async fn resources_cancel_refresh_and_fail_with_no_rows_shown() {
    let mut app = entered().await;
    let _tx = start_resources(&mut app);
    app.handle_action(Action::GoBack);
    assert!(app.lambda_application_state.current_application.is_some());
    assert!(screen(&app).contains("Cancelled"));
    app.handle_action(Action::GoBack);
    assert!(app.lambda_application_state.current_application.is_none());

    let mut app = entered().await;
    let tx = start_resources(&mut app);
    tx.send(Ok(vec![resource("Old")])).unwrap();
    settle(&mut app).await;
    app.handle_action(Action::Refresh);
    assert!(app.lambda_application_state.resources.items.is_empty());
    let tx = start_resources(&mut app);
    tx.send(Err(
        "ValidationError: Stack with id my-app does not exist".into()
    ))
    .unwrap();
    settle(&mut app).await;
    assert_eq!(status(&app), ReadStatus::Failed);
    let text = screen(&app);
    assert!(text.contains("does not exist") && !text.contains("Old"));
}
