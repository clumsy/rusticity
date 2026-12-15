//! App-level tests for SageMaker › Endpoints: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the endpoint page: Details from the fresh read only, the Variants and
//! Tags tabs, a failed section or page read, bookmarks, Event history,
//! related resources and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const CHURN: &str = "arn:aws:sagemaker:us-east-2:123456789012:endpoint/churn";

fn churn() -> Endpoint {
    Endpoint {
        name: "churn".into(),
        arn: CHURN.into(),
        status: "InService".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
        modified: "2026-12-02 10:00:00 (UTC)".into(),
    }
}

fn ab_test() -> Endpoint {
    Endpoint {
        name: "ab-test".into(),
        arn: "arn:aws:sagemaker:us-east-2:123456789012:endpoint/ab-test".into(),
        status: "UpdateRollbackFailed".into(),
        created: "2026-12-03 10:00:00 (UTC)".into(),
        modified: "2026-12-03 10:00:00 (UTC)".into(),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::SageMakerEndpoints;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.sagemaker_state.list.rows.items = vec![churn(), ab_test()].into();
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

fn names(app: &App) -> Vec<String> {
    let list = &app.sagemaker_state.list;
    list.filtered().iter().map(|e| e.name.clone()).collect()
}

fn cell(column: &str, endpoint: &Endpoint) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(endpoint))
}

#[test]
fn the_list_follows_s3_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("SageMaker › Endpoints"), at("S3 › Buckets") + 1);
    assert_eq!(Service::SageMakerEndpoints.name(), "SageMaker › Endpoints");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "sagemaker".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::SageMakerEndpoints);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "SageMaker > Endpoints");
}

#[test]
fn endpoints_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::SageMakerEndpoints);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.sagemaker_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["ab-test", "churn"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Endpoints (2)") && text.contains("Name ↑"),
        "{text}"
    );
    assert_eq!(cell("Status", &churn()), "In service");
    assert_eq!(cell("Status", &ab_test()), "Update rollback failed");
    assert_eq!(STATES.style("In service").fg, Some(Color::Green));
    assert_eq!(STATES.style("Updating").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Update rollback failed").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.sagemaker_state.list.rows.filter = "rollback".into();
    assert_eq!(names(&app), ["ab-test"]);
    app.sagemaker_state.list.rows.filter = "endpoint/churn".into();
    assert_eq!(names(&app), ["churn"], "hidden columns match too");
    app.sagemaker_state.list.rows.filter = "status:in service".into();
    assert_eq!(names(&app), ["churn"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.sagemaker_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.sagemaker_state;
    let what = "SageMaker endpoints read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: sagemaker:ListEndpoints")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("sagemaker:ListEndpoints") && !text.contains("ab-test"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/sagemaker/home?region=us-east-2#/endpoints";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws sagemaker list-endpoints "), "{line}");
}

/// The page read of `churn`: fresh values the row does not have.
fn detail() -> EndpointDetail {
    EndpointDetail {
        endpoint: churn(),
        config_name: "churn-config".into(),
        failure_reason: String::new(),
        data_capture: Some(true),
        capture_destination: "s3://ml-capture/churn".into(),
        capture_status: "Started".into(),
        capture_sampling: Some(20),
        capture_kms_key: "alias/capture".into(),
        url: "https://runtime.sagemaker.us-east-2.amazonaws.com/endpoints/churn/invocations".into(),
        shadow_variants: vec![Variant {
            name: "shadow".into(),
            model: "churn-xgb-v3".into(),
            ..Default::default()
        }],
        variants: vec![
            Variant {
                name: "primary".into(),
                model: "churn-xgb".into(),
                instance_type: "ml.m5.large".into(),
                current_instances: Some(2),
                desired_instances: Some(3),
                weight: Some(0.9),
                desired_weight: Some(0.8),
                scaling_status: "ENABLED".into(),
                scaling_min: Some(1),
                scaling_max: Some(4),
                image: "img@sha256:abc".into(),
                ..Default::default()
            },
            Variant {
                name: "canary".into(),
                model: "churn-xgb-v2".into(),
                weight: Some(0.1),
                serverless_memory: Some(4096),
                max_concurrency: Some(5),
                ..Default::default()
            },
        ],
        config: Ok(EndpointConfig {
            name: "churn-config".into(),
            arn: "arn:aws:sagemaker:us-east-2:123456789012:endpoint-config/churn-config".into(),
            created: "2023-11-14 22:13:20 (UTC)".into(),
            async_success_topic: "arn:aws:sns:us-east-2:123456789012:ok".into(),
            async_max_concurrent: Some(4),
            execution_role: "arn:aws:iam::123456789012:role/sagemaker-exec".into(),
            kms_key: "arn:aws:kms:us-east-2:123456789012:key/k1".into(),
            network_isolation: Some(true),
            subnets: vec!["subnet-0a".into(), "subnet-0b".into()],
            security_groups: vec!["sg-0ml".into()],
            ..Default::default()
        }),
        tags: Ok(vec![("team".into(), "ml".into())]),
    }
}

/// The page of `churn`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<EndpointDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "sagemaker:endpoint:churn");
    let view = app.sagemaker_state.view.as_mut().expect("Enter opens it");
    let what = "SageMaker endpoint read failed";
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
    assert_eq!(app.breadcrumbs(), "SageMaker > Endpoints > churn");
    let text = screen(&app);
    for field in [
        "Name: churn",
        "Status: In service",
        "Endpoint configuration: churn-config",
        "Execution role: arn:aws:iam::123456789012:role/sagemaker-exec",
        "Network isolation: Enabled",
        "Subnets: subnet-0a, subnet-0b",
        "Data capture: Enabled",
        "Capture destination: s3://ml-capture/churn",
        "Failure reason: -",
        "URL: https://runtime.sagemaker.us-east-2.amazonaws.com/endpoints/churn/invocations",
        "Endpoint configuration creation time: 2023-11-14 22:13:20 (UTC)",
        "Capture status: Started",
        "Capture sampling percentage: 20%",
        "Capture KMS key: alias/capture",
        "Async success topic: arn:aws:sns:us-east-2:123456789012:ok",
        "Max concurrent invocations per instance: 4",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Variants (2) ⋮ Shadow variants (1) ⋮ Tags (1)")
            && text.contains("Variants (2)"),
        "{text}"
    );
    assert!(
        text.contains("ml.m5.large")
            && text.contains("Serverless, 4096 MB")
            && text.contains("0.90"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Shadow variants (1)") && text.contains("churn-xgb-v3"),
        "{text}"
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
    assert!(text.contains("Name: churn"), "{text}");
    assert!(text.contains("Status: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let app = entered(Ok(EndpointDetail {
        config: Err("SageMaker DescribeEndpointConfig: AccessDenied".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("DescribeEndpointConfig"), "{text}");
    assert!(text.contains("Execution role: -"), "{text}");
    assert!(text.contains("Status: In service"), "the rest stays");

    let denied = "AccessDenied: sagemaker:DescribeEndpoint";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Status: unavailable"), "{text}");
    assert!(!text.contains("ml.m5.large"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_endpoint() {
    let mut app = entered(Ok(detail())).await;
    let url =
        "https://us-east-2.console.aws.amazon.com/sagemaker/home?region=us-east-2#/endpoints/churn";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(CHURN));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("describe-endpoint", r#""EndpointName":"churn""#.to_string()),
        ("describe-endpoint", r#""EndpointName":"churn""#.to_string()),
        ("list-tags", format!(r#""ResourceArn":"{CHURN}""#)),
    ] {
        let text = line(&app);
        let start = format!("aws sagemaker {operation} ");
        assert!(text.starts_with(&start) && text.contains(&input), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn endpoints_are_bookmarkable_targets_of_event_history() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    let ab = "arn:aws:sagemaker:us-east-2:123456789012:endpoint/ab-test";
    for (app, name, arn) in [(&list, "ab-test", ab), (&page, "churn", CHURN)] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.arn.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::SageMakerEndpoint, name, arn, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [name, arn]);
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn an_endpoint_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(CHURN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::SageMakerEndpoint, "churn")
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
    assert_eq!(app.current_service, Service::SageMakerEndpoints);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.sagemaker_state.pending.as_deref(), Some("churn"));
    let scope = scope(&app);
    let state = &mut app.sagemaker_state;
    let what = "SageMaker endpoints read";
    state
        .drive(&scope, what, async { Ok(vec![ab_test(), churn()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.sagemaker_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "churn");
    assert_eq!(app.sagemaker_state.list.rows.items.len(), 1, "only its row");
}

#[test]
fn an_endpoint_found_by_its_arn_copies_describe_endpoint() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(CHURN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws sagemaker describe-endpoint ")
            && line.contains(r#""EndpointName":"churn""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_endpoint_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, name) in [(list, "ab-test"), (page, "churn")] {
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
