//! App-level tests for one security group: the Details pane and the Inbound
//! rules, Outbound rules, VPC associations and Tags tabs. The detail read is injected; no test
//! makes an AWS request.
use super::security_groups::{self, Tab};
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::common::SortDirection;
use crate::keymap::{handle_key, Action, Mode};
use crate::preferences::{bindings, PreferenceRow};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::{
    ec2::detail::Ec2SecurityGroupRule,
    vpc::{SecurityGroup, SecurityGroupDetail, VpcAssociation},
};
use std::time::Duration;

fn group(id: &str, name: &str) -> SecurityGroup {
    SecurityGroup {
        group_id: id.into(),
        group_name: name.into(),
        vpc_id: "vpc-a".into(),
        description: format!("{name} access"),
        owner_id: "123456789012".into(),
        inbound_rules: 2,
        outbound_rules: 1,
        arn: format!("arn:aws:ec2:us-east-2:123456789012:security-group/{id}"),
        ..Default::default()
    }
}

fn rule(id: &str, name: &str, rule_type: &str, ports: &str, peer: &str) -> Ec2SecurityGroupRule {
    Ec2SecurityGroupRule {
        name: name.into(),
        rule_id: id.into(),
        ip_version: "IPv4".into(),
        rule_type: rule_type.into(),
        port_range: ports.into(),
        protocol: "TCP".into(),
        peer: peer.into(),
        security_group: "web".into(),
        description: format!("{rule_type} rule"),
    }
}

fn detail() -> SecurityGroupDetail {
    SecurityGroupDetail {
        group: SecurityGroup {
            description: "fresh description".into(),
            ..group("sg-a", "web")
        },
        tags: vec![("team".into(), "payments".into())],
        inbound: Ok(vec![
            rule("sgr-2", "ssh-in", "SSH", "22", "10.0.0.0/8"),
            rule("sgr-1", "web-in", "HTTPS", "443", "0.0.0.0/0"),
        ]),
        outbound: Ok(vec![rule("sgr-3", "", "All traffic", "All", "sg-b")]),
        vpc_associations: Some(Ok(vec![VpcAssociation {
            vpc_id: "vpc-shared".into(),
            vpc_owner_id: "210987654321".into(),
            state: "associated".into(),
        }])),
    }
}

/// The list with two groups, the cursor on `sg-a`.
fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::VpcSecurityGroups;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.security_groups_state.list.rows.items =
        vec![group("sg-b", "db"), group("sg-a", "web")].into();
    security_groups::mark_loaded(&mut app);
    app
}

/// `app` with `sg-a` entered and `result` as its finished detail read.
async fn entered(result: Result<SecurityGroupDetail, String>) -> App {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    finish(&mut app, result).await;
    app
}

async fn finish(app: &mut App, result: Result<SecurityGroupDetail, String>) {
    let scope = crate::async_read::ReadScope::from_app(app, "vpc:security-group:sg-a");
    let view = app.security_groups_state.view.as_mut().unwrap();
    let (started, _) = view
        .read
        .drive(&scope, "Security group read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(security_groups::poll(app).await);
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(240, 40)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

fn view(app: &App) -> &security_groups::View {
    app.security_groups_state.view.as_ref().unwrap()
}

#[test]
fn enter_opens_the_group_and_shows_only_what_is_read() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    assert_eq!(view(&app).source.group_id, "sg-a");
    assert!(matches!(
        app.security_groups_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(
        security_groups::breadcrumb(&app),
        ["VPC", "Security groups", "sg-a"]
    );
    let text = screen(&app);
    assert!(text.contains("Security group name: web"), "{text}");
    assert!(text.contains("Security group ID: sg-a"));
    assert!(text.contains("Description") && text.contains("…"));
    assert!(
        !text.contains("web access"),
        "the list row is not the fresh read"
    );
    for tab in [
        "Inbound rules",
        "Outbound rules",
        "VPC associations",
        "Tags",
    ] {
        assert!(text.contains(tab), "{tab}");
    }
    assert!(!text.contains("Sharing"), "Sharing is not read");
    assert!(text.contains("Loading…"));
}

#[tokio::test]
async fn the_fresh_read_fills_the_details_and_every_tab() {
    let mut app = entered(Ok(detail())).await;
    assert!(app.security_groups_state.load_status().is_ready());
    let text = screen(&app);
    for cell in [
        "fresh description",
        "vpc-a",
        "123456789012",
        "2 Permission entries",
        "1 Permission entry",
        "Inbound rules (2)",
        "Security group rule ID ↑",
        "IP version",
        "Type",
        "Port range",
        "Source",
        "HTTPS",
        "0.0.0.0/0",
    ] {
        assert!(text.contains(cell), "{cell}");
    }
    let ids: Vec<_> = view(&app)
        .inbound
        .filtered()
        .iter()
        .map(|r| r.rule_id.clone())
        .collect();
    assert_eq!(ids, ["sgr-1", "sgr-2"], "ordered by rule ID");

    press(&mut app, KeyCode::Tab);
    assert_eq!(view(&app).tab, Tab::OutboundRules);
    let text = screen(&app);
    assert!(text.contains("Outbound rules (1)") && text.contains("Destination"));
    assert!(text.contains("All traffic") && text.contains("sg-b"));

    press(&mut app, KeyCode::Tab);
    assert_eq!(view(&app).tab, Tab::VpcAssociations);
    let text = screen(&app);
    assert!(text.contains("VPC owner ID") && text.contains("vpc-shared"));
    assert!(text.contains("210987654321") && text.contains("Associated"));
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.contains("describe-security-group-vpc-associations") && line.contains("sg-a"),
        "{line}"
    );

    press(&mut app, KeyCode::Tab);
    assert_eq!(view(&app).tab, Tab::Tags);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("payments"));
}

#[tokio::test]
async fn denied_vpc_associations_fail_only_their_tab() {
    let mut app = entered(Ok(SecurityGroupDetail {
        vpc_associations: Some(Err(
            "UnauthorizedOperation: DescribeSecurityGroupVpcAssociations".into(),
        )),
        ..detail()
    }))
    .await;
    assert!(screen(&app).contains("Inbound rules (2)"));
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::BackTab);
    assert_eq!(view(&app).tab, Tab::VpcAssociations);
    let text = screen(&app);
    assert!(
        text.contains("DescribeSecurityGroupVpcAssociations"),
        "{text}"
    );
    assert!(!text.contains("associated with no other VPC"));
}

#[tokio::test]
async fn denied_rules_show_their_error_and_tags_still_show() {
    let mut app = entered(Ok(SecurityGroupDetail {
        inbound: Err("UnauthorizedOperation".into()),
        outbound: Err("UnauthorizedOperation".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("UnauthorizedOperation"), "{text}");
    assert!(!text.contains("Inbound rules (0)"));
    press(&mut app, KeyCode::BackTab);
    assert_eq!(view(&app).tab, Tab::Tags);
    assert!(screen(&app).contains("payments"));
}

#[tokio::test]
async fn a_failed_read_shows_its_error_and_no_older_rows() {
    let mut app = entered(Ok(detail())).await;
    app.handle_action(Action::Refresh);
    assert!(view(&app).inbound.rows.items.is_empty());
    assert!(!screen(&app).contains("HTTPS"));
    finish(&mut app, Err("RequestExpired".into())).await;
    assert_eq!(app.security_groups_state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(text.contains("RequestExpired") && !text.contains("fresh description"));
    assert!(text.contains("unavailable"), "the Details pane says so");
}

#[test]
fn esc_cancels_a_running_read_then_goes_back_to_the_list() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Esc);
    assert!(
        app.security_groups_state.view.is_some(),
        "the read was cancelled"
    );
    assert!(screen(&app).contains("Cancelled"));
    press(&mut app, KeyCode::Esc);
    assert!(app.security_groups_state.view.is_none());
    assert!(screen(&app).contains("Security groups (2)"));
}

#[tokio::test]
async fn an_aws_context_change_closes_the_group() {
    let mut app = entered(Ok(detail())).await;
    app.aws.config.region = "eu-west-1".into();
    assert!(security_groups::poll(&mut app).await);
    assert!(app.security_groups_state.view.is_none());
}

#[tokio::test]
async fn console_copy_and_cli_follow_the_entered_group() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(
        app.get_console_url(),
        "https://us-east-2.console.aws.amazon.com/vpcconsole/home?region=us-east-2#SecurityGroup:groupId=sg-a"
    );
    assert_eq!(
        security_groups::selected_arn(&app).as_deref(),
        Some("arn:aws:ec2:us-east-2:123456789012:security-group/sg-a")
    );
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.contains("ec2 describe-security-group-rules"), "{line}");
    assert!(line.contains("group-id") && line.contains("sg-a"), "{line}");
    press(&mut app, KeyCode::BackTab);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.contains("ec2 describe-tags") && line.contains("resource-id"),
        "{line}"
    );
    press(&mut app, KeyCode::Esc);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.contains("ec2 describe-security-groups") && !line.contains("sg-a"),
        "{line}"
    );
}

#[tokio::test]
async fn preferences_and_sort_follow_the_tab_on_screen() {
    let mut app = entered(Ok(detail())).await;
    let model = bindings::model_for(&app, Service::VpcSecurityGroups);
    let ids: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(
        ids,
        [
            "Name",
            "Security group rule ID",
            "IP version",
            "Type",
            "Protocol",
            "Port range",
            "Source",
            "Description",
        ]
    );
    let marked = model.rows().iter().find_map(|row| match row {
        PreferenceRow::Sort {
            value,
            selected: true,
            direction,
            ..
        } => Some((*value, *direction)),
        _ => None,
    });
    assert_eq!(
        marked,
        Some(("Security group rule ID", Some(SortDirection::Asc)))
    );
    crate::sort_tests::sort_by(&mut app, "Port range");
    let ports: Vec<_> = view(&app)
        .inbound
        .filtered()
        .iter()
        .map(|r| r.port_range.clone())
        .collect();
    assert_eq!(ports, ["22", "443"]);
    press(&mut app, KeyCode::Esc);
    let model = bindings::model_for(&app, Service::VpcSecurityGroups);
    assert!(model.columns().any(|c| c.id == "Security group name"));
}
