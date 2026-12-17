//! App-level tests for VPC › Network ACLs. Reads are injected through the
//! shared list read; no test makes an AWS request.
use super::network_acls;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crate::preferences::bindings;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::vpc::NetworkAcl;

fn acl(id: &str, name: &str, subnets: &[&str], default: bool) -> NetworkAcl {
    NetworkAcl {
        name: name.into(),
        network_acl_id: id.into(),
        subnets: subnets.iter().map(|s| s.to_string()).collect(),
        is_default: Some(default),
        vpc_id: "vpc-a".into(),
        inbound_rules: 3,
        outbound_rules: 1,
        owner_id: "123456789012".into(),
        arn: format!("arn:aws:ec2:us-east-2:123456789012:network-acl/{id}"),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::VpcNetworkAcls;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.network_acls_state.list.rows.items = vec![
        acl("acl-c", "spare", &[], false),
        acl("acl-a", "main-acl", &["subnet-1", "subnet-2"], true),
        acl("acl-b", "web-acl", &["subnet-3"], false),
    ]
    .into();
    network_acls::mark_loaded(&mut app);
    app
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

fn ids(app: &App) -> Vec<String> {
    app.network_acls_state
        .list
        .filtered()
        .iter()
        .map(|a| a.network_acl_id.clone())
        .collect()
}

#[test]
fn the_list_follows_nat_gateways_in_the_picker() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("VPC › Network ACLs"), at("VPC › NAT gateways") + 1);
    assert_eq!(at("VPC › Security groups"), at("VPC › Network ACLs") + 1);
    assert_eq!(Service::VpcNetworkAcls.name(), "VPC › Network ACLs");
}

#[test]
fn network_acls_show_subnets_default_and_rule_counts_ordered_by_id() {
    let app = app();
    let columns: Vec<_> = bindings::model_for(&app, Service::VpcNetworkAcls)
        .columns()
        .map(|c| c.id.to_string())
        .collect();
    assert_eq!(
        columns,
        [
            "Name",
            "Network ACL ID",
            "Associated with",
            "Default",
            "VPC ID",
            "Inbound rules count",
            "Outbound rules count",
            "Owner",
        ],
        "the console columns, in console order, and no Name"
    );
    let text = screen(&app);
    assert!(text.contains("Network ACLs (3)"), "{text}");
    assert!(text.contains("Network ACL ID ↑"));
    for cell in [
        "2 Subnets",
        "subnet-3",
        "Yes",
        "No",
        "vpc-a",
        "3 Inbound rules",
        "1 Outbound rule",
        "123456789012",
    ] {
        assert!(text.contains(cell), "{cell}");
    }
    assert!(!text.contains("1 Outbound rules"));
    assert_eq!(ids(&app), ["acl-a", "acl-b", "acl-c"]);
}

#[test]
fn the_filter_matches_the_name_tag() {
    let mut app = app();
    app.handle_action(Action::StartFilter);
    for c in "web-acl".chars() {
        app.handle_action(Action::FilterInput(c));
    }
    assert_eq!(ids(&app), ["acl-b"]);
}

#[test]
fn right_expands_the_row_with_every_column() {
    let mut app = app();
    press(&mut app, KeyCode::Right);
    assert_eq!(app.network_acls_state.list.rows.expanded_item, Some(0));
    let text = screen(&app);
    assert!(text.contains("Associated with: 2 Subnets"), "{text}");
    assert!(text.contains("Outbound rules count: 1 Outbound rule"));
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.network_acls_state.list.rows.items.is_empty());
    assert!(matches!(
        app.network_acls_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert!(!screen(&app).contains("main-acl"));
    let scope = network_acls::scope(&app);
    let state = &mut app.network_acls_state;
    super::list::drive(
        &mut state.inventory,
        &mut state.list,
        &scope,
        "Network ACLs read",
        async { Err(anyhow::anyhow!("UnauthorizedOperation")) },
    )
    .await;
    tokio::task::yield_now().await;
    super::list::drive(
        &mut state.inventory,
        &mut state.list,
        &scope,
        "Network ACLs read",
        std::future::pending(),
    )
    .await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    assert!(state.list.rows.items.is_empty());
    let text = screen(&app);
    assert!(text.contains("UnauthorizedOperation") && !text.contains("acl-a"));
}

#[test]
fn esc_cancels_a_running_read() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.network_acls_state.load_status(), ReadStatus::Failed);
    let error = app.network_acls_state.inventory.error().unwrap();
    assert!(error.contains("Cancelled"), "{error}");
    assert_eq!(app.current_service, Service::VpcNetworkAcls);
}

#[test]
fn a_new_tab_starts_its_own_read_in_the_background() {
    use crate::tab_runtime::{self, TabId};
    let service = Service::VpcNetworkAcls;
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    let id = TabId::new();
    app.tabs.push(crate::app::Tab {
        id,
        service,
        title: service.name().into(),
        breadcrumb: service.name().into(),
    });
    app.current_tab = 0;
    app.current_service = service;
    app.service_selected = true;
    tab_runtime::sync_active(&mut app);
    // Bind the tab as a newly opened owner: that queues its first read.
    tab_runtime::reset_for_session_replace(&mut app);
    tab_runtime::sync_active(&mut app);
    assert!(matches!(
        tab_runtime::status_for(&app, id),
        ReadStatus::Loading { .. }
    ));
    assert!(tab_runtime::has_background_work(&app));
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let mut app = app();
    assert_eq!(
        app.get_console_url(),
        "https://us-east-2.console.aws.amazon.com/vpcconsole/home?region=us-east-2#acls:"
    );
    assert_eq!(
        network_acls::selected_arn(&app).as_deref(),
        Some("arn:aws:ec2:us-east-2:123456789012:network-acl/acl-a")
    );
    press(&mut app, KeyCode::Down);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.contains("ec2 describe-network-acls"), "{line}");
    assert!(!line.contains("acl-b"), "never the highlighted row: {line}");
}

// ── One network ACL ──────────────────────────────────────────────────────

fn acl_rule(number: &str, action: &str, peer: &str) -> rusticity_core::vpc::NetworkAclRule {
    rusticity_core::vpc::NetworkAclRule {
        rule_number: number.into(),
        rule_type: "All traffic".into(),
        protocol: "All".into(),
        port_range: "All".into(),
        peer: peer.into(),
        action: action.into(),
    }
}

fn detail() -> rusticity_core::vpc::NetworkAclDetail {
    use rusticity_core::vpc::AssociatedSubnet;
    rusticity_core::vpc::NetworkAclDetail {
        acl: NetworkAcl {
            owner_id: "210987654321".into(),
            ..acl("acl-a", "main-acl", &["subnet-1", "subnet-2"], true)
        },
        inbound: vec![
            acl_rule("100", "Allow", "10.0.0.0/16"),
            acl_rule("*", "Deny", "0.0.0.0/0"),
        ],
        outbound: vec![
            acl_rule("200", "Allow", "192.0.2.0/24"),
            acl_rule("*", "Deny", "0.0.0.0/0"),
        ],
        subnets: Some(Ok(vec![
            AssociatedSubnet {
                name: "web-a".into(),
                subnet_id: "subnet-1".into(),
                ipv4_cidr: "10.0.1.0/24".into(),
                ipv6_cidr: String::new(),
            },
            AssociatedSubnet {
                name: "web-b".into(),
                subnet_id: "subnet-2".into(),
                ipv4_cidr: "10.0.2.0/24".into(),
                ipv6_cidr: String::new(),
            },
        ])),
        tags: vec![("team".into(), "net".into())],
    }
}

fn view(app: &App) -> &network_acls::View {
    app.network_acls_state.view.as_ref().unwrap()
}

async fn entered(result: Result<rusticity_core::vpc::NetworkAclDetail, String>) -> App {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "vpc:network-acl:acl-a");
    let view = app.network_acls_state.view.as_mut().unwrap();
    let (started, _) = view
        .read
        .drive(&scope, "Network ACL read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(network_acls::poll(&mut app).await);
    app
}

#[test]
fn enter_opens_the_acl_and_shows_only_what_is_read() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    assert_eq!(view(&app).source.network_acl_id, "acl-a");
    assert_eq!(view(&app).tab, network_acls::Tab::InboundRules);
    assert!(matches!(
        app.network_acls_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(
        network_acls::breadcrumb(&app),
        ["VPC", "Network ACLs", "acl-a"]
    );
    let text = screen(&app);
    assert!(text.contains("Network ACL ID: acl-a"), "{text}");
    assert!(
        text.contains("Owner: …") && text.contains("Associated with: …"),
        "the list row is not the fresh read: {text}"
    );
    for tab in [
        "Inbound rules",
        "Outbound rules",
        "Subnet associations",
        "Tags",
    ] {
        assert!(text.contains(tab), "{tab}");
    }
    assert!(text.contains("Loading…"));
}

#[tokio::test]
async fn every_tab_shows_its_fresh_rows() {
    let mut app = entered(Ok(detail())).await;
    let text = screen(&app);
    assert!(
        text.contains("Owner: 210987654321"),
        "fresh Details: {text}"
    );
    assert!(text.contains("Associated with: 2 Subnets"));
    assert!(text.contains("Default: Yes"));
    assert!(text.contains("10.0.0.0/16") && text.contains("Allow"));
    assert!(!text.contains("192.0.2.0/24"), "one tab at a time");
    let numbers: Vec<_> = view(&app)
        .inbound
        .filtered()
        .iter()
        .map(|r| r.rule_number.clone())
        .collect();
    assert_eq!(numbers, ["100", "*"], "the default rule last");

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Destination") && text.contains("192.0.2.0/24"));

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("web-a") && text.contains("subnet-2"));
    assert!(text.contains("10.0.1.0/24"));

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("team") && text.contains("net"));
}

#[tokio::test]
async fn a_denied_subnets_read_fails_only_the_subnet_associations() {
    let error = "UnauthorizedOperation: ec2:DescribeSubnets";
    let mut app = entered(Ok(rusticity_core::vpc::NetworkAclDetail {
        subnets: Some(Err(error.into())),
        ..detail()
    }))
    .await;
    assert!(screen(&app).contains("10.0.0.0/16"), "the rules still show");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("ec2:DescribeSubnets"), "{text}");
    assert!(!text.contains("No subnets are associated"));
}

#[tokio::test]
async fn a_failed_read_shows_its_error_and_no_rows() {
    let mut app = entered(Err("UnauthorizedOperation: ec2:DescribeNetworkAcls".into())).await;
    let text = screen(&app);
    assert!(text.contains("ec2:DescribeNetworkAcls"));
    assert!(text.contains("Owner: unavailable"), "{text}");
    assert!(!text.contains("No inbound rules"));
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    assert!(!screen(&app).contains("No subnets are associated"));
}

#[tokio::test]
async fn refresh_clears_then_esc_cancels_and_then_goes_back() {
    let mut app = entered(Ok(detail())).await;
    app.handle_action(Action::Refresh);
    assert!(view(&app).inbound.rows.items.is_empty());
    assert!(view(&app).subnets.rows.items.is_empty());
    assert!(!screen(&app).contains("10.0.0.0/16"));

    press(&mut app, KeyCode::Esc);
    assert!(app.network_acls_state.view.is_some(), "first Esc cancels");
    assert!(screen(&app).contains("Cancelled"));
    press(&mut app, KeyCode::Esc);
    assert!(app.network_acls_state.view.is_none());
    assert_eq!(app.network_acls_state.list.rows.items.len(), 3);
}

#[tokio::test]
async fn ctrl_y_copies_the_read_behind_each_tab_and_ctrl_o_opens_the_acl() {
    let mut app = entered(Ok(detail())).await;
    let commands = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for _ in 0..2 {
        let text = commands(&app);
        assert!(
            text.contains("describe-network-acls") && text.contains("acl-a"),
            "{text}"
        );
        press(&mut app, KeyCode::Tab);
    }
    let text = commands(&app);
    assert!(
        text.contains("describe-subnets") && text.contains("vpc-a"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    assert!(commands(&app).contains("describe-network-acls"));
    assert!(network_acls::console_url(&app).ends_with("#NetworkAclDetails:networkAclId=acl-a"));
    assert_eq!(
        network_acls::selected_arn(&app).as_deref(),
        Some("arn:aws:ec2:us-east-2:123456789012:network-acl/acl-a")
    );
}

#[tokio::test]
async fn an_aws_context_change_closes_the_acl() {
    let mut app = entered(Ok(detail())).await;
    app.aws.config.region = "eu-west-1".into();
    assert!(network_acls::poll(&mut app).await);
    assert!(app.network_acls_state.view.is_none());
}
