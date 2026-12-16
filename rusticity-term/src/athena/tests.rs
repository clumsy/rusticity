//! App-level tests for Athena › Workgroups: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the workgroup page: Details from the fresh read only, the Recent queries
//! and Tags tabs, a failed section or page read, bookmarks, Event history,
//! Config, related resources and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::athena::{SavedQuery, WorkgroupSettings};
use rusticity_core::finder::{Resource, ResourceKind};

const PRIMARY: &str = "arn:aws:athena:us-east-2:123456789012:workgroup/primary";

fn primary() -> Workgroup {
    Workgroup {
        name: "primary".into(),
        arn: PRIMARY.into(),
        state: "ENABLED".into(),
        description: "Default".into(),
        engine_version: "Athena engine version 3".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn analytics() -> Workgroup {
    Workgroup {
        name: "analytics".into(),
        arn: "arn:aws:athena:us-east-2:123456789012:workgroup/analytics".into(),
        state: "DISABLED".into(),
        description: "BI dashboards".into(),
        engine_version: "Athena engine version 2".into(),
        created: "2026-12-02 10:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::AthenaWorkgroups;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.athena_state.list.rows.items = vec![primary(), analytics()].into();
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
    let list = &app.athena_state.list;
    list.filtered().iter().map(|w| w.name.clone()).collect()
}

fn cell(column: &str, workgroup: &Workgroup) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(workgroup))
}

#[test]
fn the_list_follows_app_runner_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("Athena › Workgroups"), at("App Runner › Services") + 1);
    assert_eq!(Service::AthenaWorkgroups.name(), "Athena › Workgroups");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "athena".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::AthenaWorkgroups);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "Athena > Workgroups");
}

#[test]
fn workgroups_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::AthenaWorkgroups);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.athena_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["analytics", "primary"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Workgroups (2)") && text.contains("Name ↑"),
        "{text}"
    );
    let (primary, analytics) = (primary(), analytics());
    for (column, workgroup, expected) in [
        ("State", &primary, "Enabled"),
        ("State", &analytics, "Disabled"),
        ("Engine version", &primary, "Athena engine version 3"),
        ("Creation time", &analytics, "2026-12-02 10:00:00 (UTC)"),
    ] {
        assert_eq!(
            cell(column, workgroup),
            expected,
            "{column} of {}",
            workgroup.name
        );
    }
    assert_eq!(STATES.style("Enabled").fg, Some(Color::Green));
    assert_eq!(STATES.style("Running").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Failed").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.athena_state.list.rows.filter = "dashboards".into();
    assert_eq!(names(&app), ["analytics"]);
    app.athena_state.list.rows.filter = "workgroup/primary".into();
    assert_eq!(names(&app), ["primary"], "hidden columns match too");
    app.athena_state.list.rows.filter = "state:disabled".into();
    assert_eq!(names(&app), ["analytics"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.athena_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.athena_state;
    let what = "Athena workgroups read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: athena:ListWorkGroups")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("athena:ListWorkGroups") && !text.contains("BI dashboards"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/athena/home?region=us-east-2#/workgroups";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws athena list-work-groups "), "{line}");
}

fn run(id: &str, state: &str, submitted: &str) -> QueryRun {
    QueryRun {
        id: id.into(),
        state: state.into(),
        statement_type: "DML".into(),
        database: "sales".into(),
        submitted: submitted.into(),
        run_time_ms: Some(1250),
        data_scanned: Some(2048),
        catalog: "AwsDataCatalog".into(),
        queue_time_ms: Some(10),
        dpu_count: "4".into(),
        result_reused: Some(false),
        ..Default::default()
    }
}

/// The page read of `primary`: fresh values the row does not have.
fn detail() -> WorkgroupDetail {
    WorkgroupDetail {
        workgroup: primary(),
        settings: WorkgroupSettings {
            output_location: "s3://athena-results/primary/".into(),
            encryption: "SSE_KMS".into(),
            kms_key: "arn:aws:kms:us-east-2:123456789012:key/k1".into(),
            enforce: Some(true),
            metrics: Some(false),
            requester_pays: Some(false),
            scan_limit: Some(10_000_000_000),
            execution_role: String::new(),
            expected_bucket_owner: "123456789012".into(),
            bucket_owner_full_control: Some(true),
            managed_results: Some(false),
            minimum_encryption: Some(true),
            cloudwatch_logs: Some(true),
            ..Default::default()
        },
        saved: Ok(vec![SavedQuery {
            id: "n1".into(),
            name: "daily-report".into(),
            description: "Daily".into(),
            database: "sales".into(),
        }]),
        queries: Ok(vec![
            run("q-old", "SUCCEEDED", "2026-12-10 09:00:00 (UTC)"),
            run("q-new", "RUNNING", "2026-12-11 09:00:00 (UTC)"),
        ]),
        queries_next: None,
        tags: Ok(vec![("team".into(), "bi".into())]),
    }
}

/// The page of `primary`, its read finished with `result`. Boxed: the app
/// is large, and a test future holding several overflows the stack.
async fn entered(result: Result<WorkgroupDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "athena:workgroup:primary");
    let view = app.athena_state.view.as_mut().expect("Enter opens it");
    let what = "Athena workgroup read failed";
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
    assert_eq!(app.breadcrumbs(), "Athena > Workgroups > primary");
    let text = screen(&app);
    for field in [
        "Name: primary",
        "State: Enabled",
        "Query result location: s3://athena-results/primary/",
        "Encryption: SSE-KMS",
        "Override client-side settings: Yes",
        "Publish query metrics to CloudWatch: No",
        "Data limit per query: 10.00 GB",
        "Execution role: -",
        "Expected bucket owner: 123456789012",
        "Bucket owner full control: Yes",
        "Managed query results: Disabled",
        "Minimum encryption: Enabled",
        "CloudWatch logs: Enabled",
        "Identity Center application ARN: -",
        "Recent queries: 2",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Recent queries (2) ⋮ Saved queries (1) ⋮ Tags (1)")
            && text.contains("Recent queries (2)"),
        "{text}"
    );
    let view = app.athena_state.view.as_ref().unwrap();
    let order: Vec<_> = view
        .queries
        .filtered()
        .iter()
        .map(|q| q.id.clone())
        .collect();
    assert_eq!(order, ["q-new", "q-old"], "latest first");
    let view = app.athena_state.view.as_mut().unwrap();
    view.queries.rows.items[0].run_time_ms = Some(50_000);
    view.queries.rows.items[1].run_time_ms = Some(290_000);
    view.queries.sort = crate::sort::Choice {
        column: Some("Run time"),
        direction: crate::common::SortDirection::Asc,
    };
    let order: Vec<_> = view
        .queries
        .filtered()
        .iter()
        .map(|q| q.run_time_ms)
        .collect();
    assert_eq!(order, [Some(50_000), Some(290_000)], "50s before 4m 50s");
    view.queries.rows.items[0].run_time_ms = Some(1250);
    view.queries.rows.items[1].run_time_ms = Some(1250);
    view.queries.sort = Default::default();
    let view = app.athena_state.view.as_ref().unwrap();
    let (_, run_time) = QUERY_COLUMNS
        .iter()
        .find(|(id, _)| *id == "Run time")
        .unwrap();
    assert_eq!(run_time(view.queries.filtered()[0]), "1s", "1250 ms");
    assert!(
        text.contains("2.05 KB") && text.contains("Running"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Saved queries (1)") && text.contains("daily-report") && text.contains("n1"),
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
    assert!(text.contains("Name: primary"), "{text}");
    assert!(text.contains("State: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(WorkgroupDetail {
        queries: Err("Athena ListQueryExecutions: AccessDenied".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListQueryExecutions"), "{text}");
    assert!(text.contains("Encryption: SSE-KMS"), "the details stay");
    assert!(text.contains("Recent queries: -"), "{text}");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("Tags (1)"));

    let denied = "AccessDenied: athena:GetWorkGroup";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("State: unavailable"), "{text}");
    assert!(!text.contains("q-new"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_workgroup() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/athena/home?region=us-east-2#/workgroups/details/primary";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(PRIMARY));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        (
            "list-query-executions",
            r#""WorkGroup":"primary""#.to_string(),
        ),
        ("list-named-queries", r#""WorkGroup":"primary""#.to_string()),
        (
            "list-tags-for-resource",
            format!(r#""ResourceARN":"{PRIMARY}""#),
        ),
    ] {
        let text = line(&app);
        let start = format!("aws athena {operation} ");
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
async fn workgroups_are_bookmarkable_targets_of_event_history_and_config() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    let analytics = "arn:aws:athena:us-east-2:123456789012:workgroup/analytics";
    for (app, name, arn) in [(&list, "analytics", analytics), (&page, "primary", PRIMARY)] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.arn.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::Workgroup, name, arn, "us-east-2"),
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
async fn a_workgroup_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(PRIMARY).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::Workgroup, "primary")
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
    assert_eq!(app.current_service, Service::AthenaWorkgroups);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.athena_state.pending.as_deref(), Some("primary"));
    let scope = scope(&app);
    let state = &mut app.athena_state;
    let what = "Athena workgroups read";
    state
        .drive(&scope, what, async { Ok(vec![analytics(), primary()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.athena_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "primary");
    assert_eq!(app.athena_state.list.rows.items.len(), 1, "only its row");
}

#[test]
fn a_workgroup_found_by_its_arn_copies_get_work_group() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(PRIMARY).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws athena get-work-group ")
            && line.contains(r#""WorkGroup":"primary""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_workgroup_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, name) in [(list, "analytics"), (page, "primary")] {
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

#[test]
fn the_other_query_columns_are_in_preferences_only() {
    let table = <Tables as crate::vpc::page::Page>::new();
    assert_eq!(table.queries.visible, QUERIES_SHOWN);
    let shown = run("q-1", "SUCCEEDED", "2026-12-10 09:00:00 (UTC)");
    let read = |column: &str| {
        let (_, read) = QUERY_COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
        read(&shown)
    };
    assert_eq!(read("Catalog"), "AwsDataCatalog");
    assert_eq!(read("Queue time"), "10ms");
    assert_eq!(read("DPU count"), "4");
    assert_eq!(read("Result reuse"), "No");
    assert_eq!(read("Output location"), "");
}

#[tokio::test]
async fn the_ribbon_counts_the_rows_of_each_tab_read() {
    let app = Box::pin(entered(Ok(detail()))).await;
    let text = screen(&app);
    let ribbon = text
        .lines()
        .find(|line| line.contains("Saved queries"))
        .unwrap();
    assert!(ribbon.contains("Recent queries (2)"), "{ribbon}");
    assert!(ribbon.contains("Saved queries (1)"), "{ribbon}");
    assert!(ribbon.contains("Tags (1)"), "{ribbon}");

    let app = Box::pin(entered(Ok(WorkgroupDetail {
        queries: Err("AccessDenied".into()),
        ..detail()
    })))
    .await;
    let text = screen(&app);
    let ribbon = text
        .lines()
        .find(|line| line.contains("Saved queries"))
        .unwrap();
    assert!(!ribbon.contains("Recent queries ("), "{ribbon}");
    assert!(ribbon.contains("Saved queries (1)"), "{ribbon}");
    assert_eq!(app.athena_state.view.as_ref().unwrap().tab, Tab::Queries);
}

#[test]
fn the_ribbon_has_no_counts_before_the_read() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert!(!screen(&app).contains("Tags ("));
}

#[tokio::test]
async fn m_reads_one_more_page_of_queries_and_esc_cancels_it() {
    let mut app = entered(Ok(WorkgroupDetail {
        queries_next: Some("page-2".into()),
        ..detail()
    }))
    .await;
    assert!(screen(&app).contains("Recent queries (2+)"));
    let busy = |app: &App| {
        app.athena_state
            .view
            .as_ref()
            .unwrap()
            .queries_more
            .is_busy()
    };
    press(&mut app, KeyCode::Char('m'));
    assert!(busy(&app), "the read of the next page is queued");
    press(&mut app, KeyCode::Esc);
    assert!(!busy(&app), "Esc cancels it");
    assert!(app.athena_state.view.is_some(), "and stays on the page");
    press(&mut app, KeyCode::Esc);
    assert!(app.athena_state.view.is_none(), "the next Esc goes back");
}
