use super::*;
use crate::keymap::Mode;
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};
use rusticity_core::StateMachineMetadata;

const SM: &str = "arn:aws:states:us-east-1:123456789012:stateMachine:orders";
const EXEC: &str = "arn:aws:states:us-east-1:123456789012:execution:orders:run-1";

fn app() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::StepFunctionsStateMachines;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.stepfunctions_state.machines.items = vec![StateMachineMetadata {
        name: "orders".into(),
        arn: SM.into(),
        machine_type: "STANDARD".into(),
        creation_date: String::new(),
    }]
    .into();
    app.handle_action(Action::Select);
    let machine = app.stepfunctions_state.executions.machine.clone().unwrap();
    let scope = ReadScope::from_app(&app, machine.arn.clone());
    let row = ExecutionMetadata {
        name: "run-1".into(),
        arn: EXEC.into(),
        state_machine_arn: SM.into(),
        status: "FAILED".into(),
        start_date: "2024-01-02T03:04:05Z".into(),
        ..Default::default()
    };
    app.stepfunctions_state
        .executions
        .test_ready_with(scope, vec![row]);
    app
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(220, 45)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

fn event(id: i64, kind: &str, step: &str, resource: &str, after: i64) -> ExecutionEvent {
    ExecutionEvent {
        id,
        kind: kind.into(),
        step: step.into(),
        resource: resource.into(),
        elapsed_millis: Some(after),
        timestamp: "2024-01-02 03:04:06 (UTC)".into(),
    }
}

fn detail() -> ExecutionDetail {
    ExecutionDetail {
        name: "run-1".into(),
        arn: EXEC.into(),
        state_machine_arn: SM.into(),
        status: "FAILED".into(),
        start_date: "2024-01-02 03:04:05 (UTC)".into(),
        stop_date: "2024-01-02 03:04:15 (UTC)".into(),
        duration_millis: Some(10_000),
        version_arn: String::new(),
        alias_arn: String::new(),
        input: r#"{"order":7}"#.into(),
        input_included: Some(true),
        output: String::new(),
        output_included: Some(false),
        redrive_count: Some(1),
        redrive_date: String::new(),
        redrive_status: "REDRIVABLE".into(),
        redrive_status_reason: String::new(),
        map_run_arn: "arn:aws:states:us-east-1:123456789012:mapRun:orders/m:1".into(),
        error: "States.TaskFailed".into(),
        cause: "boom".into(),
        events: Ok(vec![
            event(1, "ExecutionStarted", "", "", 0),
            event(2, "TaskStateEntered", "Charge", "", 12),
            event(10, "TaskScheduled", "Charge", "charge", 1500),
        ]),
        functions: vec!["arn:aws:lambda:us-east-1:123456789012:function:charge".into()],
    }
}

fn enter(app: &mut App) {
    app.handle_action(Action::Select);
    let scope = scope(app, EXEC);
    let view = app
        .stepfunctions_state
        .executions
        .execution
        .as_mut()
        .unwrap();
    view.read = DetailRead::ready(scope, detail());
    view.fill();
}

#[test]
fn enter_opens_the_execution_and_esc_goes_back_to_the_machine() {
    let mut app = app();
    assert!(app.stepfunctions_state.executions.execution.is_none());
    enter(&mut app);
    let view = app
        .stepfunctions_state
        .executions
        .execution
        .as_ref()
        .unwrap();
    assert_eq!(view.source.arn, EXEC);
    assert_eq!(
        app.breadcrumbs(),
        "Step Functions > State machines > orders > run-1"
    );
    app.handle_action(Action::GoBack);
    assert!(app.stepfunctions_state.executions.execution.is_none());
    assert!(app.stepfunctions_state.executions.machine.is_some());
    assert_eq!(
        app.breadcrumbs(),
        "Step Functions > State machines > orders"
    );
}

#[test]
fn esc_cancels_a_running_read_first_and_ctrl_r_reads_again() {
    let mut app = app();
    app.handle_action(Action::Select);
    app.handle_action(Action::GoBack);
    let view = app
        .stepfunctions_state
        .executions
        .execution
        .as_ref()
        .unwrap();
    assert!(view.read.error().unwrap().contains("Cancelled"));
    app.handle_action(Action::Refresh);
    let view = app
        .stepfunctions_state
        .executions
        .execution
        .as_ref()
        .unwrap();
    assert!(view.read.is_busy() && view.read.error().is_none());
}

#[test]
fn the_details_pane_shows_what_describe_execution_returns() {
    let mut app = app();
    enter(&mut app);
    let screen = screen(&app);
    for text in [
        "Name: run-1",
        "Status: Failed",
        "Start time: 2024-01-02 03:04:05 (UTC)",
        "End time: 2024-01-02 03:04:15 (UTC)",
        "Duration: 10s",
        "Input size: 11 bytes",
        "Output size: -",
        "Redrive count: 1",
        "Redrive status: Redrivable",
        "Map Run: arn:aws:states:us-east-1:123456789012:mapRun:orders/m:1",
        "Error: States.TaskFailed",
        "Cause: boom",
    ] {
        assert!(screen.contains(text), "missing {text:?}");
    }
}

#[test]
fn the_events_tab_lists_every_event_in_order_with_its_step_and_resource() {
    let mut app = app();
    enter(&mut app);
    let screen = screen(&app);
    for text in [
        "Events (3)",
        "ID",
        "Type",
        "Step",
        "Resource",
        "Started after",
        "Timestamp",
    ] {
        assert!(screen.contains(text), "missing {text:?}");
    }
    // 10 follows 2 as a number.
    let at = |s: &str| screen.find(s).unwrap();
    assert!(at("TaskStateEntered") < at("TaskScheduled"));
    assert!(
        screen.contains("charge") && screen.contains("1s "),
        "{screen}"
    );
}

#[test]
fn the_input_and_output_tabs_show_json_or_say_there_is_none() {
    let mut app = app();
    enter(&mut app);
    app.handle_action(Action::NextDetailTab);
    let input = screen(&app);
    assert!(
        input.contains("\"order\": 7") && input.contains("/ search"),
        "{input}"
    );
    app.handle_action(Action::NextDetailTab);
    assert!(screen(&app).contains("The output of this execution is not kept."));
    app.handle_action(Action::NextDetailTab);
    assert_eq!(
        app.stepfunctions_state
            .executions
            .execution
            .as_ref()
            .unwrap()
            .tab,
        Tab::Events
    );
}

#[test]
fn a_failed_events_read_says_so_and_keeps_the_details() {
    let mut app = app();
    enter(&mut app);
    let scope = scope(&app, EXEC);
    let mut failed = detail();
    failed.events = Err("Step Functions GetExecutionHistory: AccessDenied".into());
    let view = app
        .stepfunctions_state
        .executions
        .execution
        .as_mut()
        .unwrap();
    view.read = DetailRead::ready(scope, failed);
    view.fill();
    let screen = screen(&app);
    assert!(screen.contains("AccessDenied") && screen.contains("Status: Failed"));
}

#[test]
fn the_page_has_its_own_copy_console_and_cli_targets_and_never_a_mutation() {
    let mut app = app();
    enter(&mut app);
    assert!(app.get_console_url().ends_with(&format!(
        "#/v2/executions/details/{}",
        crate::console::component(EXEC)
    )));
    let args = crate::cli_command::invocation(&app).unwrap().args;
    assert_eq!(&args[..2], ["stepfunctions", "get-execution-history"]);
    app.handle_action(Action::NextDetailTab);
    let args = crate::cli_command::invocation(&app).unwrap().args;
    assert_eq!(&args[..2], ["stepfunctions", "describe-execution"]);
    assert!(table(&app).is_none());
    app.handle_action(Action::PrevDetailTab);
    assert!(table(&app).is_some());
}

fn table(app: &App) -> Option<&dyn crate::spec_table::AnyTable> {
    crate::stepfunctions::machine::table(app)
}

#[test]
fn an_execution_is_a_bookmarkable_target_of_event_history_by_arn() {
    let mut app = app();
    enter(&mut app);
    let selected = crate::finder::related::selected(&app).unwrap();
    let found = (selected.kind, selected.id.as_str(), selected.name.as_str());
    assert_eq!(found, (ResourceKind::Execution, EXEC, "orders:run-1"));
    assert_eq!(selected.region, "us-east-1");
    assert!(crate::bookmarks::available(&app));
    let (_, names, _) = crate::cloudtrail::history::target(&app).unwrap();
    assert_eq!(names, [EXEC]);
}

#[tokio::test]
async fn an_execution_arn_queues_its_machine_and_then_its_page() {
    let target = Resource::from_arn(EXEC).unwrap();
    let mut app = Box::new(App::new_without_client(
        "beta".into(),
        Some("eu-west-1".into()),
    ));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::StepFunctionsStateMachines);
    assert_eq!(app.aws.config.region, "us-east-1", "the Region of its ARN");
    let state = &app.stepfunctions_state;
    assert_eq!(state.pending_focus.as_deref(), Some(SM));
    assert_eq!(state.pending_execution.as_deref(), Some(EXEC));
    assert!(state.open_after_load);
}

#[test]
fn an_execution_found_by_its_arn_copies_describe_execution() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(EXEC).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws stepfunctions describe-execution ")
            && line.contains(EXEC)
            && line.contains("--region='us-east-1'"),
        "{line}"
    );
    app.resource_finder.rows = vec![Resource {
        arn: String::new(),
        ..Resource::from_arn(EXEC).unwrap()
    }];
    assert!(crate::cli_command::invocation(&app).is_err());
}

fn press_ctrl(app: &mut App, c: char) {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    app.handle_action(crate::keymap::handle_key(key, app.mode).unwrap());
}

#[test]
fn ctrl_l_reads_the_machine_and_functions_of_the_entered_execution() {
    let mut app = app();
    enter(&mut app);
    let selected = crate::finder::related::selected(&app).unwrap();
    assert_eq!(selected.kind, ResourceKind::Execution);
    assert!(crate::finder::State::related_available(&app));
    assert!(
        screen(&app).contains("^l related"),
        "the status bar says so"
    );
    press_ctrl(&mut app, 'l');
    assert_eq!(app.mode, Mode::ResourceFinder);
    assert_eq!(app.resource_finder.related_source.as_ref(), Some(&selected));
}
