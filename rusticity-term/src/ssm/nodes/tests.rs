//! App-level tests for Systems Manager › Managed nodes: registration, the
//! console columns, colors, filter, fresh-only refresh and failure, console
//! and CLI; then the node page: Details from the fresh read only, the
//! Associations, Patch, Run Command and Tags tabs, and a failed section or
//! page read. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

const LAB_ARN: &str = "arn:aws:ssm:us-east-2:999999999999:managed-instance/mi-0123";

fn web() -> ManagedNode {
    ManagedNode {
        id: "i-0abc".into(),
        name: "web-1".into(),
        arn: "arn:aws:ec2:us-east-2:999999999999:instance/i-0abc".into(),
        ping_status: "Online".into(),
        last_ping: "2026-12-01 10:00:00 (UTC)".into(),
        agent_version: "3.3.40.0".into(),
        latest_agent: Some(true),
        platform_type: "Linux".into(),
        platform_name: "Amazon Linux".into(),
        platform_version: "2023".into(),
        resource_type: "EC2Instance".into(),
        ip_address: "10.0.0.5".into(),
        association_status: "Success".into(),
        source_type: "AWS::EC2::Instance".into(),
        source_id: "i-0abc".into(),
        ..Default::default()
    }
}

fn lab() -> ManagedNode {
    ManagedNode {
        id: "mi-0123".into(),
        name: "lab-server".into(),
        arn: LAB_ARN.into(),
        ping_status: "ConnectionLost".into(),
        agent_version: "3.2.0.0".into(),
        latest_agent: Some(false),
        platform_type: "Windows".into(),
        resource_type: "ManagedInstance".into(),
        source_type: "AWS::SSM::ManagedInstance".into(),
        iam_role: "SSMServiceRole".into(),
        activation_id: "act-1".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::SsmManagedNodes;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.ssm_nodes_state.list.rows.items = vec![lab(), web()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(260, 50)).unwrap();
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

fn ids(app: &App) -> Vec<String> {
    let list = &app.ssm_nodes_state.list;
    list.filtered().iter().map(|n| n.id.clone()).collect()
}

#[test]
fn the_list_precedes_parameter_store_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("Systems Manager › Parameter Store"),
        at("Systems Manager › Managed nodes") + 1
    );
    assert_eq!(
        Service::SsmManagedNodes.name(),
        "Systems Manager › Managed nodes"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "managed nodes".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::SsmManagedNodes);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "Systems Manager > Managed nodes");
}

#[test]
fn nodes_show_the_console_columns_by_id_in_their_colors() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::SsmManagedNodes);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.ssm_nodes_state.list.visible, SHOWN);
    assert_eq!(ids(&app), ["i-0abc", "mi-0123"], "by ID");
    let text = screen(&app);
    assert!(
        text.contains("Managed nodes (2)") && text.contains("Node ID ↑"),
        "{text}"
    );
    for cell in [
        "web-1",
        "lab-server",
        "Online",
        "Connection lost",
        "3.3.40.0 (latest)",
        "3.2.0.0 (not latest)",
        "AWS::SSM::ManagedInstance",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(
        !text.contains("SSMServiceRole"),
        "IAM role is hidden: {text}"
    );
    assert_eq!(STATES.color("Online"), Some(Color::Green));
    assert_eq!(STATES.color("Connection lost"), Some(Color::Yellow));
    assert_eq!(STATES.color("Inactive"), Some(Color::Red));
    assert_eq!(
        <Tables as page::Page>::list_style("Online").fg,
        Some(Color::Green)
    );
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.ssm_nodes_state.list.rows.filter = "windows".into();
    assert_eq!(ids(&app), ["mi-0123"]);
    app.ssm_nodes_state.list.rows.filter = "act-1".into();
    assert_eq!(ids(&app), ["mi-0123"], "hidden columns match too");
    app.ssm_nodes_state.list.rows.filter = "ping status:online".into();
    assert_eq!(ids(&app), ["i-0abc"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.ssm_nodes_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.ssm_nodes_state;
    let what = "SSM managed nodes read";
    let denied = async {
        Err(anyhow::anyhow!(
            "AccessDenied: ssm:DescribeInstanceInformation"
        ))
    };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("ssm:DescribeInstanceInformation") && !text.contains("web-1"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/systems-manager/fleet-manager/managed-nodes?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws ssm describe-instance-information ")
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of `web`: fresh values the row does not have.
fn detail() -> ManagedNodeDetail {
    ManagedNodeDetail {
        node: ManagedNode {
            computer_name: "ip-10-0-0-5.ec2.internal".into(),
            ..web()
        },
        associations: Some(Ok(vec![NodeAssociation {
            id: "a-1".into(),
            name: "inventory".into(),
            document: "AWS-GatherSoftwareInventory".into(),
            status: "Success".into(),
            last_execution: "2026-12-01 09:00:00 (UTC)".into(),
            summary: "1 out of 1 plugin processed".into(),
            ..Default::default()
        }])),
        patch: Some(Ok(Some(PatchState {
            patch_group: "web-group".into(),
            baseline_id: "pb-0123".into(),
            installed: 40,
            missing: 3,
            not_applicable: 100,
            operation: "Scan".into(),
            operation_end: "2026-12-01 08:00:00 (UTC)".into(),
            reboot_option: "RebootIfNeeded".into(),
            ..Default::default()
        }))),
        commands: Some(Ok(vec![NodeCommand {
            command_id: "c-0001".into(),
            document: "AWS-RunPatchBaseline".into(),
            status: "TimedOut".into(),
            requested: "2026-12-01 07:00:00 (UTC)".into(),
            comment: "nightly".into(),
        }]
        .into())),
        tags: Ok(vec![("team".into(), "web".into())]),
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<ManagedNodeDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "ssm-nodes:node:i-0abc");
    let view = app.ssm_nodes_state.view.as_mut().expect("Enter opens it");
    let what = "SSM managed node read failed";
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
    assert_eq!(
        app.breadcrumbs(),
        "Systems Manager > Managed nodes > i-0abc"
    );
    let text = screen(&app);
    for field in [
        "Node ID: i-0abc",
        "Node name: web-1",
        "Ping status: Online",
        "Computer name: ip-10-0-0-5.ec2.internal",
        "SSM Agent version: 3.3.40.0 (latest)",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Associations ⋮ Patch ⋮ Run Command ⋮ Tags"),
        "{text}"
    );
    assert!(text.contains("AWS-GatherSoftwareInventory"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in ["web-group", "pb-0123", "Missing", "Reboot if needed"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in ["Run Command (1)", "c-0001", "Timed out", "nightly"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[tokio::test]
async fn a_page_shows_only_the_id_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Node ID: i-0abc"), "{text}");
    assert!(
        text.contains("Node name: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(ManagedNodeDetail {
        associations: Some(Err(
            "SSM DescribeInstanceAssociationsStatus: AccessDenied".into()
        )),
        patch: Some(Ok(None)),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(
        text.contains("DescribeInstanceAssociationsStatus"),
        "{text}"
    );
    assert!(text.contains("Node name: web-1"), "the details stay");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("This node has not reported a patch state."),
        "{text}"
    );

    let app = entered(Err("AccessDenied: ssm:DescribeInstanceInformation".into())).await;
    let text = screen(&app);
    assert!(text.contains("Node name: unavailable"), "{text}");
    assert!(!text.contains("AWS-GatherSoftwareInventory"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_node() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/systems-manager/fleet-manager/managed-nodes/i-0abc/general?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        (
            "ssm describe-instance-associations-status",
            r#""InstanceId":"i-0abc""#,
        ),
        (
            "ssm describe-instance-patch-states",
            r#""InstanceIds":["i-0abc"]"#,
        ),
        ("ssm list-command-invocations", r#""MaxResults":25"#),
        ("ec2 describe-tags", r#""Values":["i-0abc"]"#),
    ] {
        let text = line(&app);
        let start = format!("aws {operation} ");
        assert!(text.starts_with(&start) && text.contains(input), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

#[test]
fn a_managed_instance_lists_its_tags_from_systems_manager() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let view = app.ssm_nodes_state.view.as_mut().unwrap();
    view.tab = Tab::Tags;
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws ssm list-tags-for-resource ")
            && line.contains("ManagedInstance")
            && line.contains("mi-0123"),
        "{line}"
    );
    assert_eq!(selected_arn(&app).as_deref(), Some(LAB_ARN));
}

#[tokio::test]
async fn nodes_are_bookmarkable_targets_of_event_history_and_ctrl_l() {
    use rusticity_core::finder::ResourceKind;
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    let mut lab_page = Box::new(app());
    press(&mut lab_page, KeyCode::Down);
    press(&mut lab_page, KeyCode::Enter);
    // An EC2 node has no Systems Manager ARN: it goes by its ID alone.
    for (app, id, arn) in [
        (&list, "i-0abc", ""),
        (&page, "i-0abc", ""),
        (&lab_page, "mi-0123", LAB_ARN),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        let found = (
            selected.kind,
            selected.id.as_str(),
            selected.arn.as_str(),
            selected.region.as_str(),
        );
        assert_eq!(
            found,
            (ResourceKind::ManagedNode, id, arn, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        let expected: Vec<&str> = [id, arn].into_iter().filter(|n| !n.is_empty()).collect();
        assert_eq!(names, expected);
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn a_managed_instance_arn_opens_its_page_once_the_list_is_in() {
    use rusticity_core::finder::{Resource, ResourceKind};
    let target = Resource::from_arn(LAB_ARN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::ManagedNode, "mi-0123")
    );
    let mut app = Box::new(App::new_without_client(
        "beta".into(),
        Some("eu-west-1".into()),
    ));
    app.aws.config.account_id = "999999999999".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::SsmManagedNodes);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.ssm_nodes_state.pending.as_deref(), Some("mi-0123"));
    let scope = scope(&app);
    let state = &mut app.ssm_nodes_state;
    let what = "SSM managed nodes read";
    state
        .drive(&scope, what, async { Ok(vec![web(), lab()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.ssm_nodes_state.view.as_ref().expect("its page");
    assert_eq!(view.source.id, "mi-0123");
    assert_eq!(
        app.breadcrumbs(),
        "Systems Manager > Managed nodes > mi-0123"
    );
}

#[test]
fn a_node_found_by_its_arn_copies_describe_instance_information() {
    use rusticity_core::finder::Resource;
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(LAB_ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws ssm describe-instance-information ")
            && line.contains(r#""Values":["mi-0123"]"#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}
