use super::*;
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    elb::DetailRead,
    keymap::{Action, Mode},
};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::{StateMachineAlias, StateMachineVersion};

const DEFINITION: &str = r#"{"StartAt":"Charge","States":{
  "Charge":{"Type":"Task","Resource":"arn:aws:lambda:us-east-1:123456789012:function:charge","Next":"Notify"},
  "Notify":{"Type":"Task","Resource":"arn:aws:states:::sns:publish","End":true}}}"#;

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
        definition: DEFINITION.into(),
        tags: Ok(Vec::new()),
        aliases: Ok(vec![
            StateMachineAlias {
                name: "live".into(),
                arn: format!("{ARN}:live"),
                description: "Production".into(),
                routing: vec![("10".into(), 90), ("9".into(), 10)],
                created: "2024-01-02 03:04:05 (UTC)".into(),
                updated: "2024-02-03 04:05:06 (UTC)".into(),
            },
            StateMachineAlias {
                name: "beta".into(),
                ..Default::default()
            },
        ]),
        versions: Ok(vec![
            StateMachineVersion {
                version: "9".into(),
                description: "Nine".into(),
                created: "2024-01-01 00:00:00 (UTC)".into(),
                ..Default::default()
            },
            StateMachineVersion {
                version: "10".into(),
                description: "Ten".into(),
                created: "2024-01-02 00:00:00 (UTC)".into(),
                ..Default::default()
            },
        ]),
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
    let state = &mut app.stepfunctions_state.executions;
    state.tables.fill(&detail);
    state.detail = Some(DetailRead::ready(scope, detail));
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

#[test]
fn tab_opens_the_definition_as_pretty_json_in_the_order_written() {
    let mut app = app();
    seed(&mut app, detail());
    assert!(screen(&app).contains("Executions") && screen(&app).contains("Definition"));
    app.handle_action(Action::NextDetailTab);
    let screen = screen(&app);
    assert!(screen.contains("\"StartAt\": \"Charge\""), "{screen}");
    assert!(screen.contains("\"Resource\": \"arn:aws:lambda"));
    assert!(screen.contains("/ search"));
    app.handle_action(Action::PrevDetailTab);
    assert_eq!(
        app.stepfunctions_state.executions.tables.tab,
        Tab::Executions
    );
}

#[test]
fn f_shows_the_states_with_the_lambda_task_visible_in_definition_order() {
    let mut app = app();
    seed(&mut app, detail());
    app.handle_action(Action::NextDetailTab);
    app.handle_action(Action::NextTableFocus);
    let screen = screen(&app);
    for text in ["State name", "Type", "Resource", "Next/End", "States (2)"] {
        assert!(screen.contains(text), "missing {text:?}");
    }
    let charge = screen.find("Charge").unwrap();
    let notify = screen.rfind("Notify").unwrap();
    assert!(charge < notify);
    assert!(screen.contains("arn:aws:lambda:us-east-1:123456789012:function:charge"));
    assert!(screen.contains("arn:aws:states:::sns:publish"));
}

#[test]
fn the_definition_scrolls_and_the_states_table_has_its_own_preferences() {
    let mut app = app();
    seed(&mut app, detail());
    app.handle_action(Action::NextDetailTab);
    app.handle_action(Action::NextItem);
    assert_eq!(
        app.stepfunctions_state.executions.tables.definition_scroll,
        1
    );
    assert!(table(&app).is_none());
    app.handle_action(Action::NextTableFocus);
    assert!(table(&app).is_some());
    assert_eq!(table(&app).unwrap().columns().0.len(), 4);
}

#[test]
fn the_definition_tab_commands_describe_the_machine_even_when_express() {
    let mut app = app();
    app.handle_action(Action::NextDetailTab);
    let cmd = crate::cli_command::invocation(&app).unwrap();
    assert_eq!(&cmd.args[..2], ["stepfunctions", "describe-state-machine"]);
    app.stepfunctions_state
        .executions
        .machine
        .as_mut()
        .unwrap()
        .machine_type = "EXPRESS".into();
    assert!(crate::cli_command::invocation(&app).is_ok());
    app.handle_action(Action::PrevDetailTab);
    assert!(crate::cli_command::invocation(&app).is_err());
}

#[test]
fn the_aliases_tab_shows_routing_and_the_versions_tab_the_newest_first() {
    let mut app = app();
    seed(&mut app, detail());
    app.handle_action(Action::NextDetailTab);
    app.handle_action(Action::NextDetailTab);
    let aliases = screen(&app);
    for text in [
        "Aliases (2)",
        "Name",
        "Routing",
        "Created",
        "Updated",
        "Production",
        "Version 10 (90%), Version 9 (10%)",
        "2024-02-03 04:05:06 (UTC)",
    ] {
        assert!(aliases.contains(text), "missing {text:?}");
    }
    app.handle_action(Action::NextDetailTab);
    let versions = screen(&app);
    assert!(versions.contains("Versions (2)") && versions.contains("Description"));
    // 10 above 9, not 10 below 9 as text would order them.
    assert!(versions.find("Ten").unwrap() < versions.find("Nine").unwrap());
    assert_eq!(
        table(&app).unwrap().columns().0,
        ["Version", "Description", "Created"]
    );
}

#[test]
fn a_failed_aliases_read_says_so_on_its_tab_and_not_on_the_others() {
    let mut app = app();
    let mut failed = detail();
    failed.aliases = Err("Step Functions ListStateMachineAliases: AccessDenied".into());
    seed(&mut app, failed);
    app.handle_action(Action::NextDetailTab);
    app.handle_action(Action::NextDetailTab);
    assert!(screen(&app).contains("AccessDenied"));
    app.handle_action(Action::NextDetailTab);
    let versions = screen(&app);
    assert!(!versions.contains("AccessDenied") && versions.contains("Ten"));
}

#[test]
fn the_alias_and_version_tabs_commands_read_those_lists() {
    let mut app = app();
    app.handle_action(Action::NextDetailTab);
    app.handle_action(Action::NextDetailTab);
    let args = crate::cli_command::invocation(&app).unwrap().args;
    assert_eq!(&args[..2], ["stepfunctions", "list-state-machine-aliases"]);
    app.handle_action(Action::NextDetailTab);
    let args = crate::cli_command::invocation(&app).unwrap().args;
    assert_eq!(&args[..2], ["stepfunctions", "list-state-machine-versions"]);
}

#[test]
fn ctrl_l_reads_the_role_logs_key_and_calls_of_the_entered_machine() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = app();
    seed(&mut app, detail());
    let selected = crate::finder::related::selected(&app).unwrap();
    assert_eq!(
        selected.kind,
        rusticity_core::finder::ResourceKind::StateMachine
    );
    assert_eq!(selected.id, ARN);
    assert!(crate::finder::State::related_available(&app));
    assert!(
        screen(&app).contains("^l related"),
        "the status bar says so"
    );
    let key = KeyEvent::new(KeyCode::Char('l'), KeyModifiers::CONTROL);
    app.handle_action(crate::keymap::handle_key(key, app.mode).unwrap());
    assert_eq!(app.mode, Mode::ResourceFinder);
    assert_eq!(app.resource_finder.related_source.as_ref(), Some(&selected));
}

#[test]
fn the_tags_tab_lists_tags_and_a_failed_read_says_so() {
    let mut app = app();
    let mut d = detail();
    d.tags = Ok(vec![("env".into(), "prod".into())]);
    seed(&mut app, d);
    for _ in 0..4 {
        app.handle_action(Action::NextDetailTab);
    }
    let shown = screen(&app);
    assert!(shown.contains("Tags (1)") && shown.contains("env") && shown.contains("prod"));
    let args = crate::cli_command::invocation(&app).unwrap().args;
    assert_eq!(&args[..2], ["stepfunctions", "list-tags-for-resource"]);
    let mut failed = detail();
    failed.tags = Err("ListTagsForResource: AccessDenied".into());
    seed(&mut app, failed);
    assert!(screen(&app).contains("AccessDenied"));
}
