//! App-level tests for Batch › Job queues: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the queue page: Details from the fresh read only, its tabs, a failed
//! section or page read; then a job. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::batch::TimeLimitAction;

const ENV_A: &str = "arn:aws:batch:us-east-2:999999999999:compute-environment/spot";
const ENV_B: &str = "arn:aws:batch:us-east-2:999999999999:compute-environment/ondemand";

fn work() -> JobQueue {
    JobQueue {
        name: "work".into(),
        arn: "arn:aws:batch:us-east-2:999999999999:job-queue/work".into(),
        state: "ENABLED".into(),
        status: "VALID".into(),
        priority: Some(10),
        scheduling_policy_arn: "arn:aws:batch:us-east-2:999999999999:scheduling-policy/fair".into(),
        compute_environments: vec![ENV_A.into(), ENV_B.into()],
        ..Default::default()
    }
}

fn idle() -> JobQueue {
    JobQueue {
        name: "idle".into(),
        arn: "arn:aws:batch:us-east-2:999999999999:job-queue/idle".into(),
        state: "DISABLED".into(),
        status: "INVALID".into(),
        priority: Some(1),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::BatchJobQueues;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.batch_state.list.rows.items = vec![work(), idle()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(240, 50)).unwrap();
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
    let list = &app.batch_state.list;
    list.filtered().iter().map(|q| q.name.clone()).collect()
}

#[test]
fn the_list_is_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert!(at("Athena › Workgroups") < at("Batch › Job queues"));
    assert!(at("Batch › Job queues") < at("Bedrock › Foundation models"));
    assert_eq!(Service::BatchJobQueues.name(), "Batch › Job queues");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "job queues".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::BatchJobQueues);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "Batch > Job queues");
}

#[test]
fn queues_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::BatchJobQueues);
    assert_eq!(model.columns().count(), COLUMNS.len(), "every column");
    assert_eq!(app.batch_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["idle", "work"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Job queues (2)") && text.contains("Name ↑"),
        "{text}"
    );
    for cell in ["Enabled", "Valid", "Invalid", "fair", "spot, ondemand"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(
        !text.contains("job-queue/work"),
        "the ARN is hidden: {text}"
    );
}

#[test]
fn the_filter_matches_every_column() {
    let mut app = app();
    app.batch_state.list.rows.filter = "ondemand".into();
    assert_eq!(names(&app), ["work"]);
    app.batch_state.list.rows.filter = "job-queue/idle".into();
    assert_eq!(names(&app), ["idle"], "hidden columns match too");
}

#[test]
fn the_states_show_in_their_colors() {
    for (text, color) in [
        ("Running", Some(Color::Green)),
        ("Succeeded", Some(Color::Green)),
        ("Valid", Some(Color::Green)),
        ("Enabled", Some(Color::Green)),
        ("Runnable", Some(Color::Yellow)),
        ("Submitted", Some(Color::Yellow)),
        ("Failed", Some(Color::Red)),
        ("Invalid", Some(Color::Red)),
        ("Disabled", None),
    ] {
        assert_eq!(style(text).fg, color, "{text}");
    }
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.batch_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.batch_state;
    let what = "Batch job queues read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: batch:DescribeJobQueues")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("batch:DescribeJobQueues") && !text.contains("spot, ondemand"),
        "{text}"
    );
}

#[test]
fn console_and_cli_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/batch/home?region=us-east-2#queues";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(idle().arn.as_str()));
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws batch describe-job-queues ") && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

fn environment(name: &str, order: i32, provisioning: &str) -> ComputeEnvironment {
    ComputeEnvironment {
        name: name.into(),
        arn: format!("arn:aws:batch:us-east-2:999999999999:compute-environment/{name}"),
        order: Some(order),
        state: "ENABLED".into(),
        status: "VALID".into(),
        kind: "MANAGED".into(),
        provisioning: provisioning.into(),
        min_vcpus: Some(0),
        desired_vcpus: Some(4),
        max_vcpus: Some(64),
        instance_types: vec!["m5".into(), "c5".into()],
        allocation_strategy: "BEST_FIT_PROGRESSIVE".into(),
        ..Default::default()
    }
}

fn job(id: &str, status: &str, created: &str) -> Job {
    Job {
        id: id.into(),
        name: format!("n-{id}"),
        arn: format!("arn:aws:batch:us-east-2:999999999999:job/{id}"),
        status: status.into(),
        created: created.into(),
        started: "2026-12-01 10:01:00 (UTC)".into(),
        stopped: "2026-12-01 10:03:00 (UTC)".into(),
        duration: Some(120),
        ..Default::default()
    }
}

/// The page read of `work`: fresh values the row does not have.
fn detail() -> JobQueueDetail {
    JobQueueDetail {
        queue: JobQueue {
            status_reason: "JobQueue Healthy".into(),
            queue_type: "ECS".into(),
            time_limit_actions: vec![TimeLimitAction {
                state: "RUNNABLE".into(),
                action: "CANCEL".into(),
                max_seconds: Some(600),
                reason: "CAPACITY".into(),
            }],
            tags: vec![("team".into(), "data".into())],
            ..work()
        },
        compute_environments: Ok(vec![
            environment("spot", 1, "SPOT"),
            environment("ondemand", 2, "EC2"),
        ]),
        jobs: Ok(vec![
            job("j2", "FAILED", "2026-12-01 10:00:00 (UTC)"),
            job("j1", "SUCCEEDED", "2026-11-30 10:00:00 (UTC)"),
        ]),
    }
}

/// The page of `work`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<JobQueueDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "batch:job-queue:work");
    let view = app.batch_state.view.as_mut().expect("Enter opens it");
    let what = "Batch job queue read failed";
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
    assert_eq!(app.breadcrumbs(), "Batch > Job queues > work");
    let text = screen(&app);
    for field in [
        "Name: work",
        "Status reason: JobQueue Healthy",
        "Priority: 10",
        "Type: ECS",
        "Scheduling policy: fair",
        "Cancel after 10m in Runnable (CAPACITY)",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Compute environments (2) ⋮ Jobs (2) ⋮ Tags (1)"),
        "{text}"
    );
    let spot = text.find("spot").expect("spot");
    let ondemand = text.rfind("ondemand").expect("ondemand");
    assert!(spot < ondemand, "in the queue's order: {text}");
    for cell in ["Minimum vCPUs", "m5, c5", "Best fit progressive", "EC2"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in ["Jobs (2)", "n-j2", "Failed", "Succeeded", "2m"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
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
    assert!(text.contains("Name: work"), "{text}");
    assert!(text.contains("State: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(JobQueueDetail {
        jobs: Err("Batch ListJobs: AccessDenied".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ondemand"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("ListJobs"), "{text}");
    assert!(text.contains("Priority: 10"), "the details stay: {text}");

    let app = entered(Err("AccessDenied: batch:DescribeJobQueues".into())).await;
    let text = screen(&app);
    assert!(text.contains("DescribeJobQueues"), "{text}");
    assert!(!text.contains("JobQueue Healthy"), "{text}");
}

fn job_detail() -> JobDetail {
    JobDetail {
        job: job("j2", "FAILED", "2026-12-01 10:00:00 (UTC)"),
        queue: "arn:aws:batch:us-east-2:999999999999:job-queue/work".into(),
        definition: "arn:aws:batch:us-east-2:999999999999:job-definition/run:3".into(),
        image: "repo/run:1".into(),
        vcpus: "2".into(),
        memory: "4096 MiB".into(),
        exit_code: Some(1),
        log_stream: "run/default/bbb".into(),
        log_group: "/aws/batch/job".into(),
        attempts: vec![
            rusticity_core::batch::Attempt {
                exit_code: Some(137),
                reason: "Host EC2 terminated".into(),
                ..Default::default()
            },
            rusticity_core::batch::Attempt {
                exit_code: Some(1),
                reason: "OutOfMemory".into(),
                ..Default::default()
            },
        ],
        dependencies: vec!["d1".into()],
        ..Default::default()
    }
}

#[tokio::test]
async fn enter_on_a_job_opens_its_page_and_escape_returns() {
    let mut app = entered(Ok(detail())).await;
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.breadcrumbs(), "Batch > Job queues > work > j2");
    let scope = crate::async_read::ReadScope::from_app(&app, "batch:job:j2");
    let job = app.batch_state.view.as_mut().unwrap().job.as_mut().unwrap();
    let read = || async move { Ok::<_, String>(Box::new(job_detail())) };
    let (started, _) = job.read.drive(&scope, "Batch job read failed", read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await);
    let text = screen(&app);
    for field in [
        "Job ID: j2",
        "Status: Failed",
        "Job queue: work",
        "Job definition: run:3",
        "Container image: repo/run:1",
        "vCPUs: 2",
        "Memory: 4096 MiB",
        "Exit code: 1",
        "Attempts (",
        "Host EC2 terminated",
        "OutOfMemory",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert_eq!(
        app.get_console_url(),
        "https://us-east-2.console.aws.amazon.com/batch/home?region=us-east-2#jobs/detail/j2"
    );
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws batch describe-jobs "), "{line}");
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("d1"));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.breadcrumbs(), "Batch > Job queues > work");
    assert!(screen(&app).contains("n-j2"));
}

#[tokio::test]
async fn each_tab_names_its_own_read_in_the_cli() {
    let mut app = entered(Ok(detail())).await;
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    assert!(
        line(&app).starts_with("aws batch describe-compute-environments "),
        "{}",
        line(&app)
    );
    press(&mut app, KeyCode::Tab);
    assert!(line(&app).starts_with("aws batch list-jobs "));
    press(&mut app, KeyCode::Tab);
    assert!(line(&app).starts_with("aws batch describe-job-queues "));
}
