//! App-level tests for CodePipeline › Pipelines: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the pipeline page: Details from the fresh read only, the Stages,
//! Executions and Tags tabs, a failed section or page read. No test makes
//! an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

const WEB: &str = "arn:aws:codepipeline:us-east-2:123456789012:web";

fn pipeline(name: &str, kind: &str, mode: &str) -> Pipeline {
    Pipeline {
        name: name.into(),
        arn: format!("arn:aws:codepipeline:us-east-2:123456789012:{name}"),
        pipeline_type: kind.into(),
        execution_mode: mode.into(),
        version: Some(3),
        created: "2026-12-01 10:00:00 (UTC)".into(),
        updated: "2026-12-02 10:00:00 (UTC)".into(),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::CodePipelinePipelines;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.codepipeline_state.list.rows.items = vec![
        pipeline("web", "V2", "QUEUED"),
        pipeline("api", "V1", "SUPERSEDED"),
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

fn names(app: &App) -> Vec<String> {
    let list = &app.codepipeline_state.list;
    list.filtered().iter().map(|p| p.name.clone()).collect()
}

#[test]
fn the_list_follows_cloudfront_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("CodePipeline › Pipelines"),
        at("CloudFront › Distributions") + 1
    );
    assert_eq!(
        Service::CodePipelinePipelines.name(),
        "CodePipeline › Pipelines"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "codepipeline".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::CodePipelinePipelines);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "CodePipeline > Pipelines");
}

#[test]
fn pipelines_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::CodePipelinePipelines);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.codepipeline_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["api", "web"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Pipelines (2)") && text.contains("Name ↑"),
        "{text}"
    );
    assert!(
        text.contains("Queued") && text.contains("Superseded"),
        "{text}"
    );
    assert!(!text.contains("arn:aws:codepipeline"), "the ARN is hidden");
    assert_eq!(status("InProgress"), "In progress");
    assert_eq!(style("Succeeded").fg, Some(Color::Green));
    assert_eq!(style("In progress").fg, Some(Color::Yellow));
    assert_eq!(style("Failed").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.codepipeline_state.list.rows.filter = "superseded".into();
    assert_eq!(names(&app), ["api"]);
    app.codepipeline_state.list.rows.filter = "codepipeline:us-east-2:123456789012:web".into();
    assert_eq!(names(&app), ["web"], "hidden columns match too");
    app.codepipeline_state.list.rows.filter = "type:v2".into();
    assert_eq!(names(&app), ["web"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.codepipeline_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.codepipeline_state;
    let what = "CodePipeline pipelines read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: codepipeline:ListPipelines")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("codepipeline:ListPipelines") && !text.contains("Superseded"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/codesuite/codepipeline/pipelines?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws codepipeline list-pipelines "),
        "{line}"
    );
}

fn action(
    stage: &str,
    stage_order: usize,
    name: &str,
    run_order: i32,
    status: &str,
) -> PipelineAction {
    PipelineAction {
        stage: stage.into(),
        stage_order,
        name: name.into(),
        category: "Build".into(),
        provider: "CodeBuild".into(),
        run_order: Some(run_order),
        status: status.into(),
        ..Default::default()
    }
}

fn execution(id: &str, status: &str, started: &str) -> PipelineExecution {
    PipelineExecution {
        id: id.into(),
        status: status.into(),
        trigger: "Webhook".into(),
        source_revisions: "Source: Fix the build".into(),
        started: started.into(),
        ..Default::default()
    }
}

/// The page read of `web`: fresh values the row does not have, the rows in
/// an order the tables put right.
fn detail() -> PipelineDetail {
    PipelineDetail {
        pipeline: Pipeline {
            version: Some(4),
            ..pipeline("web", "V2", "QUEUED")
        },
        role_arn: "arn:aws:iam::123456789012:role/pipeline".into(),
        artifact_bucket: "web-artifacts".into(),
        artifact_key: String::new(),
        stages: 2,
        actions: Ok(vec![
            action("Build", 1, "Test", 2, ""),
            action("Source", 0, "Source", 1, "Succeeded"),
            action("Build", 1, "Build", 1, "InProgress"),
        ]),
        executions: Ok(vec![
            execution("e1", "Succeeded", "2026-12-01 10:00:00 (UTC)"),
            execution("e2", "InProgress", "2026-12-03 10:00:00 (UTC)"),
        ]),
        tags: Ok(vec![("team".into(), "web".into())]),
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<PipelineDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "codepipeline:pipeline:web");
    let view = app
        .codepipeline_state
        .view
        .as_mut()
        .expect("Enter opens it");
    let what = "CodePipeline pipeline read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = view.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await);
    app
}

#[tokio::test]
async fn the_details_and_tabs_show_the_fresh_read_in_pipeline_order() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(app.breadcrumbs(), "CodePipeline > Pipelines > web");
    let text = screen(&app);
    for field in [
        "Name: web",
        "Type: V2",
        "Execution mode: Queued",
        "Version: 4",
        "Stages: 2",
        "Service role: arn:aws:iam::123456789012:role/pipeline",
        "Artifact store: web-artifacts",
        "Artifact encryption key: -",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Stages ⋮ Executions ⋮ Tags") && text.contains("Stages (3)"),
        "{text}"
    );
    let view = app.codepipeline_state.view.as_ref().unwrap();
    let order: Vec<_> = view
        .actions
        .filtered()
        .iter()
        .map(|a| a.name.clone())
        .collect();
    assert_eq!(order, ["Source", "Build", "Test"], "stage, then run order");
    assert!(text.contains("In progress"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Latest executions (2)"), "{text}");
    let view = app.codepipeline_state.view.as_ref().unwrap();
    let order: Vec<_> = view
        .executions
        .filtered()
        .iter()
        .map(|e| e.id.clone())
        .collect();
    assert_eq!(order, ["e2", "e1"], "newest first");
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
    assert!(text.contains("Name: web"), "{text}");
    assert!(text.contains("Type: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn a_failed_section_leaves_the_page_and_a_failed_read_fails_it() {
    let app = entered(Ok(PipelineDetail {
        actions: Err("CodePipeline GetPipelineState: AccessDenied".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("GetPipelineState"), "{text}");
    assert!(text.contains("Stages: 2"), "the details stay");

    let denied = "AccessDenied: codepipeline:GetPipeline";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Type: unavailable"), "{text}");
    assert!(!text.contains("CodeBuild"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_pipeline() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/codesuite/codepipeline/pipelines/web/view?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WEB));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("get-pipeline-state", r#""name":"web""#.to_string()),
        ("list-pipeline-executions", r#""maxResults":25"#.to_string()),
        (
            "list-tags-for-resource",
            format!(r#""resourceArn":"{WEB}""#),
        ),
    ] {
        let text = line(&app);
        let start = format!("aws codepipeline {operation} ");
        assert!(text.starts_with(&start) && text.contains(&input), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}
