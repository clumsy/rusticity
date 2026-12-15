use super::*;
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    elb::DetailRead,
    keymap::{Action, Mode},
};
use ratatui::{backend::TestBackend, Terminal};

const ARN: &str = "arn:aws:states:us-east-1:123456789012:stateMachine:orders";

fn row() -> StateMachineMetadata {
    StateMachineMetadata {
        name: "orders".into(),
        arn: ARN.into(),
        machine_type: "STANDARD".into(),
        creation_date: "2024-01-02T03:04:05Z".into(),
    }
}

fn detail() -> StateMachineDetail {
    StateMachineDetail {
        name: "orders".into(),
        arn: ARN.into(),
        status: "ACTIVE".into(),
        machine_type: "STANDARD".into(),
        role_arn: "arn:aws:iam::123456789012:role/sfn".into(),
        description: "Takes orders".into(),
        creation_date: "2024-01-02 03:04:05 (UTC)".into(),
        tracing: Some(true),
        log_level: "ERROR".into(),
        include_execution_data: Some(false),
        log_groups: vec!["arn:aws:logs:us-east-1:123456789012:log-group:/sfn:*".into()],
        encryption_type: "CUSTOMER_MANAGED_KMS_KEY".into(),
        kms_key: "arn:aws:kms:us-east-1:123456789012:key/k".into(),
        revision_id: "rev-1".into(),
    }
}

pub(super) fn app() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::StepFunctionsStateMachines;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.stepfunctions_state.machines.items = vec![row()].into();
    app.handle_action(Action::Select);
    app
}

pub(super) fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(220, 40)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

fn seed(app: &mut App, detail: StateMachineDetail) {
    let scope = ReadScope::from_app(app, format!("stepfunctions:machine:{ARN}"));
    app.stepfunctions_state.executions.detail = Some(DetailRead::ready(scope, detail));
}

#[test]
fn details_show_every_console_field_from_describe_state_machine() {
    let mut app = app();
    seed(&mut app, detail());
    let screen = screen(&app);
    for text in [
        "Name: orders",
        "Status: Active",
        "Type: Standard",
        "IAM role ARN: arn:aws:iam::123456789012:role/sfn",
        "Description: Takes orders",
        "Creation date: 2024-01-02 03:04:05 (UTC)",
        "X-Ray tracing: Enabled",
        "Log level: Error",
        "Include execution data: Disabled",
        "Log destination: arn:aws:logs:us-east-1:123456789012:log-group:/sfn:*",
        "Encryption: Customer managed key (arn:aws:kms:us-east-1:123456789012:key/k)",
        "Revision ID: rev-1",
    ] {
        assert!(screen.contains(text), "missing {text:?}");
    }
}

#[test]
fn fields_not_yet_read_wait_and_a_failed_read_says_so_while_the_row_stays() {
    let mut app = app();
    let waiting = screen(&app);
    assert!(waiting.contains("Name: orders") && waiting.contains("Status: …"));
    let scope = ReadScope::from_app(&app, format!("stepfunctions:machine:{ARN}"));
    let mut read = DetailRead::<StateMachineDetail>::requested(scope);
    read.cancel();
    app.stepfunctions_state.executions.detail = Some(read);
    let failed = screen(&app);
    assert!(failed.contains("Status: unavailable") && failed.contains("Cancelled"));
}

#[test]
fn an_unconfigured_machine_shows_dashes_not_made_up_values() {
    let mut app = app();
    seed(
        &mut app,
        StateMachineDetail {
            status: "ACTIVE".into(),
            ..Default::default()
        },
    );
    let screen = screen(&app);
    for text in [
        "X-Ray tracing: -",
        "Log level: -",
        "Encryption: -",
        "Log destination: -",
    ] {
        assert!(screen.contains(text), "missing {text:?}");
    }
}
