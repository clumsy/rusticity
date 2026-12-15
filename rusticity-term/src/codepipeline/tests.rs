//! App-level tests for CodePipeline › Pipelines: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the pipeline page: Details from the fresh read only, the Stages,
//! Executions and Tags tabs, a failed section or page read, bookmarks,
//! Event history, Config, related resources and an ARN open. No test makes
//! an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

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
fn the_list_follows_codedeploy_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("CodePipeline › Pipelines"),
        at("CodeDeploy › Applications") + 1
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
    assert_eq!(STATES.style("Succeeded").fg, Some(Color::Green));
    assert_eq!(STATES.style("In progress").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Failed").fg, Some(Color::Red));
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
        polling_disabled: String::new(),
        artifact_stores: vec![rusticity_core::codepipeline::ArtifactStore {
            location: "web-artifacts".into(),
            ..Default::default()
        }],
        variables: vec![PipelineVariable {
            name: "STAGE".into(),
            default: "beta".into(),
            description: "Where it deploys".into(),
        }],
        triggers: vec![PipelineTrigger {
            source_action: "Source".into(),
            event: "PullRequest".into(),
            pull_request_events: vec!["OPEN".into(), "UPDATED".into()],
            branches_include: vec!["main".into(), "release/*".into()],
            ..Default::default()
        }],
        actions: Ok(vec![
            action("Build", 1, "Test", 2, ""),
            action("Source", 0, "Source", 1, "Succeeded"),
            PipelineAction {
                stage_status: "InProgress".into(),
                error: "JobFailed: Build failed".into(),
                ..action("Build", 1, "Build", 1, "InProgress")
            },
        ]),
        executions: Ok(vec![
            PipelineExecution {
                duration: Some(125),
                ..execution("e1", "Succeeded", "2026-12-01 10:00:00 (UTC)")
            },
            execution("e2", "InProgress", "2026-12-03 10:00:00 (UTC)"),
        ]),
        executions_next: None,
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
        text.contains(
            "Stages (3) ⋮ Executions (2) ⋮ Triggers (1) ⋮ Variables (1) ⋮ Settings ⋮ Tags (1)"
        ) && text.contains("Stages (3)"),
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
    assert!(
        text.contains("In progress") && text.contains("Stage status"),
        "{text}"
    );
    assert_eq!(
        view.actions.visible, ACTIONS_SHOWN,
        "the rest in Preferences"
    );
    assert!(!text.contains("JobFailed"), "{text}");
    assert_eq!(owner("ThirdParty"), "Third party");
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
    assert_eq!(view.executions.visible, EXECUTIONS_SHOWN);
    assert!(
        text.contains("Duration") && text.contains("2m 5s"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in [
        "Triggers (1)",
        "Pull request",
        "Open, Updated",
        "main, release/*",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Variables (1)") && text.contains("Where it deploys"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in [
        "Settings (",
        "General",
        "Pipeline ARN",
        "Default AWS managed key",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

fn execution_detail() -> ExecutionDetail {
    ExecutionDetail {
        id: "e2".into(),
        status: "Failed".into(),
        status_summary: "Build failed".into(),
        pipeline_version: Some(4),
        trigger: "Webhook".into(),
        trigger_detail: String::new(),
        execution_mode: "QUEUED".into(),
        execution_type: "STANDARD".into(),
        rollback_target: String::new(),
        revisions: vec![ExecutionRevision {
            artifact: "SourceArtifact".into(),
            revision_id: "1a2b3c".into(),
            summary: "Fix the build".into(),
            ..Default::default()
        }],
        actions: Ok(vec![
            ActionRun {
                stage: "Source".into(),
                action: "Source".into(),
                status: "Succeeded".into(),
                started: "2026-12-03 10:00:00 (UTC)".into(),
                duration: Some(5),
                summary: "Fix the build".into(),
                output_artifacts: vec!["SourceArtifact (s3://web-artifacts/a1.zip)".into()],
                ..Default::default()
            },
            ActionRun {
                stage: "Build".into(),
                action: "Build".into(),
                status: "Failed".into(),
                started: "2026-12-03 10:00:10 (UTC)".into(),
                duration: Some(125),
                error: "JobFailed: Build failed".into(),
                ..Default::default()
            },
        ]),
    }
}

/// The newest execution of `web` entered from Executions, its read
/// finished with `result`.
async fn executed(result: Result<ExecutionDetail, String>) -> Box<App> {
    let mut app = Box::pin(entered(Ok(detail()))).await;
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "codepipeline:execution:web:e2");
    let execution = execution_of_mut(&mut app).expect("Enter opens the execution");
    let what = "CodePipeline execution read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = execution.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await);
    app
}

#[tokio::test]
async fn enter_on_an_execution_opens_its_timeline_and_revisions() {
    let mut app = executed(Ok(execution_detail())).await;
    assert_eq!(app.breadcrumbs(), "CodePipeline > Pipelines > web > e2");
    let text = screen(&app);
    for field in [
        "Execution ID: e2",
        "Status: Failed",
        "Status summary: Build failed",
        "Pipeline version: 4",
        "Timeline ⋮ Source revisions",
        "Timeline (2)",
        "2m 5s",
        "Fix the build",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    let execution = execution_of(&app).unwrap();
    let order: Vec<_> = execution
        .runs
        .filtered()
        .iter()
        .map(|r| r.stage.clone())
        .collect();
    assert_eq!(order, ["Source", "Build"], "in the order they started");
    assert_eq!(
        execution.runs.visible, RUNS_SHOWN,
        "the rest in Preferences"
    );
    let columns: Vec<_> = RUN_COLUMNS.iter().map(|(id, _)| *id).collect();
    assert!(columns.contains(&"Output artifacts"), "{columns:?}");
    let url = "https://us-east-2.console.aws.amazon.com/codesuite/codepipeline/pipelines/web/executions/e2/timeline?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    let text = line(&app);
    assert!(
        text.starts_with("aws codepipeline list-action-executions ")
            && text.contains(r#""pipelineExecutionId":"e2""#),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Source revisions (1)") && text.contains("SourceArtifact"),
        "{text}"
    );
    let text = line(&app);
    assert!(
        text.starts_with("aws codepipeline get-pipeline-execution "),
        "{text}"
    );

    press(&mut app, KeyCode::Esc);
    assert!(
        execution_of(&app).is_none(),
        "Esc goes back to the pipeline"
    );
    assert_eq!(app.breadcrumbs(), "CodePipeline > Pipelines > web");
    assert!(screen(&app).contains("Latest executions (2)"));
}

#[tokio::test]
async fn failed_action_runs_leave_the_execution_and_a_failed_read_fails_it() {
    let app = executed(Ok(ExecutionDetail {
        actions: Err("CodePipeline ListActionExecutions: AccessDenied".into()),
        ..execution_detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListActionExecutions"), "{text}");
    assert!(text.contains("Status: Failed"), "the details stay");

    let app = executed(Err("AccessDenied: codepipeline:GetPipelineExecution".into())).await;
    let text = screen(&app);
    assert!(
        text.contains("Execution ID: e2") && text.contains("Status: unavailable"),
        "{text}"
    );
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
        ("get-pipeline", r#""name":"web""#.to_string()),
        ("get-pipeline", r#""name":"web""#.to_string()),
        ("get-pipeline", r#""name":"web""#.to_string()),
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

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn pipelines_are_bookmarkable_targets_of_event_history_and_config() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    let api = "arn:aws:codepipeline:us-east-2:123456789012:api";
    for (app, name, arn) in [(&list, "api", api), (&page, "web", WEB)] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.arn.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::Pipeline, name, arn, "us-east-2"),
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
async fn a_pipeline_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WEB).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::Pipeline, "web")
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
    assert_eq!(app.current_service, Service::CodePipelinePipelines);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.codepipeline_state.pending.as_deref(), Some("web"));
    let scope = scope(&app);
    let state = &mut app.codepipeline_state;
    let what = "CodePipeline pipelines read";
    let pipelines = vec![
        pipeline("api", "V1", "SUPERSEDED"),
        pipeline("web", "V2", "QUEUED"),
    ];
    state.drive(&scope, what, async { Ok(pipelines) }).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.codepipeline_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "web");
    assert_eq!(
        app.codepipeline_state.list.rows.items.len(),
        1,
        "only its row"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_pipeline_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, name) in [(list, "api"), (page, "web")] {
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

#[tokio::test]
async fn m_reads_one_more_page_of_executions_and_esc_cancels_it() {
    let mut app = entered(Ok(PipelineDetail {
        executions_next: Some("page-2".into()),
        ..detail()
    }))
    .await;
    let busy = |app: &App| {
        let view = app.codepipeline_state.view.as_ref().unwrap();
        view.executions_more.is_busy()
    };
    press(&mut app, KeyCode::Char('m'));
    assert!(!busy(&app), "Stages has no next page");
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("Latest executions (2+)"));
    press(&mut app, KeyCode::Char('m'));
    assert!(busy(&app), "the read of the next page is queued");
    press(&mut app, KeyCode::Esc);
    assert!(!busy(&app), "Esc cancels it");
    assert!(
        app.codepipeline_state.view.is_some(),
        "and stays on the page"
    );
}
