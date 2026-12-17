//! App-level tests for Glue › ETL jobs: registration, the console columns,
//! filter, fresh-only refresh and failure, console and CLI; then the job
//! page: Details from the fresh read only, the Runs and Tags tabs, a failed
//! section or page read, bookmarks, Event history, Config, related
//! resources and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const NIGHTLY: &str = "arn:aws:glue:us-east-2:123456789012:job/nightly-etl";

fn nightly() -> GlueJob {
    GlueJob {
        name: "nightly-etl".into(),
        arn: NIGHTLY.into(),
        command: "glueetl".into(),
        glue_version: "4.0".into(),
        worker_type: "G.1X".into(),
        workers: Some(10),
        job_mode: "SCRIPT".into(),
        modified: "2026-12-10 09:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn adhoc() -> GlueJob {
    GlueJob {
        name: "adhoc".into(),
        arn: "arn:aws:glue:us-east-2:123456789012:job/adhoc".into(),
        command: "pythonshell".into(),
        glue_version: "3.0".into(),
        max_capacity: Some(0.0625),
        modified: "2026-12-11 09:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::GlueJobs;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.glue_state.list.rows.items = vec![nightly(), adhoc()].into();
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
    let list = &app.glue_state.list;
    list.filtered().iter().map(|j| j.name.clone()).collect()
}

fn cell(column: &str, job: &GlueJob) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(job))
}

#[test]
fn the_list_follows_fsx_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("Glue › ETL jobs"), at("FSx › File Systems") + 1);
    assert_eq!(Service::GlueJobs.name(), "Glue › ETL jobs");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "glue".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::GlueJobs);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "Glue > ETL jobs");
}

#[test]
fn jobs_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::GlueJobs);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.glue_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["adhoc", "nightly-etl"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Jobs (2)") && text.contains("Job name ↑"),
        "{text}"
    );
    let (nightly, adhoc) = (nightly(), adhoc());
    for (column, job, expected) in [
        ("Type", &nightly, "Spark"),
        ("Type", &adhoc, "Python shell"),
        ("Worker type", &adhoc, "-"),
        ("Workers", &nightly, "10"),
        ("Job mode", &nightly, "Script"),
    ] {
        assert_eq!(cell(column, job), expected, "{column} of {}", job.name);
    }
    assert_eq!(STATES.style("Succeeded").fg, Some(Color::Green));
    assert_eq!(STATES.style("Running").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Failed").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.glue_state.list.rows.filter = "python shell".into();
    assert_eq!(names(&app), ["adhoc"]);
    app.glue_state.list.rows.filter = "job/nightly".into();
    assert_eq!(names(&app), ["nightly-etl"], "hidden columns match too");
    app.glue_state.list.rows.filter = "glue version:3.0".into();
    assert_eq!(names(&app), ["adhoc"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.glue_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.glue_state;
    let what = "Glue jobs read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: glue:GetJobs")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("glue:GetJobs") && !text.contains("nightly-etl"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/gluestudio/home?region=us-east-2#/jobs";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws glue get-jobs "), "{line}");
}

fn run(id: &str, state: &str, started: &str) -> GlueJobRun {
    GlueJobRun {
        id: id.into(),
        state: state.into(),
        started: started.into(),
        execution_time: 290,
        workers: Some(10),
        worker_type: "G.1X".into(),
        ..Default::default()
    }
}

/// The page read of `nightly-etl`: fresh values the row does not have.
fn detail() -> GlueJobDetail {
    GlueJobDetail {
        job: GlueJob {
            description: "Nightly load".into(),
            script_location: "s3://scripts/nightly-etl.py".into(),
            python_version: "3".into(),
            timeout: Some(120),
            max_retries: 1,
            role: "arn:aws:iam::123456789012:role/glue-etl".into(),
            connections: vec!["warehouse".into(), "lake".into()],
            execution_class: "FLEX".into(),
            queuing: Some(true),
            max_concurrency: Some(3),
            notify_delay_after: Some(15),
            settings: rusticity_core::glue::Settings {
                language: "python".into(),
                bookmark: "job-bookmark-enable".into(),
                spark_ui: "true".into(),
                temp_dir: "s3://tmp/glue/".into(),
                ..Default::default()
            },
            ..nightly()
        },
        runs: Some(Ok(vec![
            run("jr_old", "SUCCEEDED", "2026-12-10 09:00:00 (UTC)"),
            run("jr_new", "RUNNING", "2026-12-11 09:00:00 (UTC)"),
        ])),
        runs_next: None,
        triggers: Some(Ok(vec![GlueTrigger {
            name: "nightly".into(),
            kind: "SCHEDULED".into(),
            state: "ACTIVATED".into(),
            schedule: "cron(0 9 * * ? *)".into(),
            ..Default::default()
        }])),
        tags: Some(Ok(vec![("team".into(), "data".into())])),
    }
}

/// The page of `nightly-etl`, its read finished with `result`. Boxed: the
/// app is large, and a test future holding several overflows the stack.
async fn entered(result: Result<GlueJobDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "glue:job:nightly-etl");
    let view = app.glue_state.view.as_mut().expect("Enter opens it");
    let what = "Glue job read failed";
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
    assert_eq!(app.breadcrumbs(), "Glue > ETL jobs > nightly-etl");
    let text = screen(&app);
    for field in [
        "Name: nightly-etl",
        "Description: Nightly load",
        "Type: Spark",
        "Script location: s3://scripts/nightly-etl.py",
        "Number of workers: 10",
        "Maximum capacity: -",
        "Job timeout: 120 minutes",
        "Connections: warehouse, lake",
        "Execution class: Flex",
        "Language: Python",
        "Job bookmark: Enable",
        "Job run queuing: Enabled",
        "Maximum concurrency: 3",
        "Delay notification threshold: 15 minutes",
        "Spark UI: Enabled",
        "Temporary path: s3://tmp/glue/",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Runs ⋮ Schedules ⋮ Tags") && text.contains("Runs (2)"),
        "{text}"
    );
    let view = app.glue_state.view.as_ref().unwrap();
    let order: Vec<_> = view.runs.filtered().iter().map(|r| r.id.clone()).collect();
    assert_eq!(order, ["jr_new", "jr_old"], "latest first");
    let view = app.glue_state.view.as_mut().unwrap();
    view.runs.rows.items[0].execution_time = 50;
    view.runs.sort = crate::sort::Choice {
        column: Some("Execution time"),
        direction: crate::common::SortDirection::Asc,
    };
    let order: Vec<_> = view
        .runs
        .filtered()
        .iter()
        .map(|r| r.execution_time)
        .collect();
    assert_eq!(order, [50, 290], "50s before 4m 50s");
    view.runs.sort = Default::default();
    assert!(
        text.contains("4m 50s") && text.contains("Running"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Schedules (1)") && text.contains("cron(0 9 * * ? *)"),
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
    assert!(text.contains("Name: nightly-etl"), "{text}");
    assert!(
        text.contains("Glue version: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(GlueJobDetail {
        runs: Some(Err("Glue GetJobRuns: AccessDenied".into())),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("GetJobRuns"), "{text}");
    assert!(text.contains("Type: Spark"), "the details stay");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("Tags (1)"));

    let denied = "AccessDenied: glue:GetJob";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Glue version: unavailable"), "{text}");
    assert!(!text.contains("jr_new"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_job() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/gluestudio/home?region=us-east-2#/editor/job/nightly-etl/details";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(NIGHTLY));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("get-job-runs", r#""JobName":"nightly-etl""#.to_string()),
        (
            "get-triggers",
            r#""DependentJobName":"nightly-etl""#.to_string(),
        ),
        ("get-tags", format!(r#""ResourceArn":"{NIGHTLY}""#)),
    ] {
        let text = line(&app);
        let start = format!("aws glue {operation} ");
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
async fn jobs_are_bookmarkable_targets_of_event_history_and_config() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    let adhoc = "arn:aws:glue:us-east-2:123456789012:job/adhoc";
    for (app, name, arn) in [(&list, "adhoc", adhoc), (&page, "nightly-etl", NIGHTLY)] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.arn.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::GlueJob, name, arn, "us-east-2"),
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
async fn a_job_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(NIGHTLY).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::GlueJob, "nightly-etl")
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
    assert_eq!(app.current_service, Service::GlueJobs);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.glue_state.pending.as_deref(), Some("nightly-etl"));
    let scope = scope(&app);
    let state = &mut app.glue_state;
    let what = "Glue jobs read";
    state
        .drive(&scope, what, async { Ok(vec![adhoc(), nightly()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.glue_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "nightly-etl");
    assert_eq!(app.glue_state.list.rows.items.len(), 1, "only its row");
}

#[test]
fn a_job_found_by_its_arn_copies_get_job() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(NIGHTLY).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws glue get-job ")
            && line.contains(r#""JobName":"nightly-etl""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_job_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, name) in [(list, "adhoc"), (page, "nightly-etl")] {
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
async fn m_reads_one_more_page_of_runs_and_esc_cancels_it() {
    let mut app = entered(Ok(GlueJobDetail {
        runs_next: Some("page-2".into()),
        ..detail()
    }))
    .await;
    assert!(screen(&app).contains("Runs (2+)"));
    let busy = |app: &App| app.glue_state.view.as_ref().unwrap().runs_more.is_busy();
    press(&mut app, KeyCode::Char('m'));
    assert!(busy(&app), "the read of the next page is queued");
    press(&mut app, KeyCode::Esc);
    assert!(!busy(&app), "Esc cancels it");
    assert!(app.glue_state.view.is_some(), "and stays on the page");
    press(&mut app, KeyCode::Esc);
    assert!(app.glue_state.view.is_none(), "the next Esc goes back");
}
