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
    ];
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
fn enter_expands_the_row_with_every_column() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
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
