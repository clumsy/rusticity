//! App-level tests for one NAT gateway: the Details pane and the Secondary
//! IPv4 addresses and Tags tabs. The detail read is injected; no test makes
//! an AWS request.
use super::nat_gateways::{self, Tab};
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::vpc::{NatAddress, NatGateway, NatGatewayDetail};
use std::time::Duration;

fn gateway(id: &str) -> NatGateway {
    NatGateway {
        name: format!("{id}-name"),
        nat_gateway_id: id.into(),
        connectivity_type: "public".into(),
        availability_mode: "zonal".into(),
        state: "available".into(),
        primary_public_ip: "198.51.100.1".into(),
        primary_private_ip: "10.0.1.5".into(),
        primary_network_interface: "eni-1".into(),
        vpc_id: "vpc-a".into(),
        subnet_id: "subnet-1".into(),
        created: "2026-11-30 10:00:00 (UTC)".into(),
        arn: format!("arn:aws:ec2:us-east-2:123456789012:natgateway/{id}"),
        ..Default::default()
    }
}

fn detail() -> NatGatewayDetail {
    NatGatewayDetail {
        gateway: NatGateway {
            primary_public_ip: "203.0.113.7".into(),
            ..gateway("nat-a")
        },
        secondary: vec![
            NatAddress {
                private_ip: "10.0.1.7".into(),
                network_interface_id: "eni-1".into(),
                status: "failed".into(),
                failure_message: "No free address".into(),
                ..Default::default()
            },
            NatAddress {
                private_ip: "10.0.1.9".into(),
                public_ip: "203.0.113.9".into(),
                allocation_id: "eipalloc-9".into(),
                network_interface_id: "eni-1".into(),
                status: "succeeded".into(),
                ..Default::default()
            },
        ],
        tags: vec![("team".into(), "net".into())],
    }
}

/// The list with two gateways, the cursor on `nat-a`.
fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::VpcNatGateways;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.nat_gateways_state.list.rows.items = vec![gateway("nat-b"), gateway("nat-a")].into();
    nat_gateways::mark_loaded(&mut app);
    app
}

async fn entered(result: Result<NatGatewayDetail, String>) -> App {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "vpc:nat-gateway:nat-a");
    let view = app.nat_gateways_state.view.as_mut().unwrap();
    let (started, _) = view
        .read
        .drive(&scope, "NAT gateway read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(nat_gateways::poll(&mut app).await);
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

#[test]
fn the_state_icon_has_no_dot_before_it() {
    let text = screen(&app());
    // The emoji takes two cells on screen.
    assert!(text.contains("✅") && text.contains("Available"), "{text}");
    assert!(
        !text.contains(crate::ui::palette::DOT),
        "the icon marks the state: {text}"
    );
}

#[test]
fn enter_opens_the_gateway_and_shows_only_what_is_read() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let view = app.nat_gateways_state.view.as_ref().unwrap();
    assert_eq!(view.source.nat_gateway_id, "nat-a");
    assert_eq!(view.tab, Tab::SecondaryAddresses);
    assert!(matches!(
        app.nat_gateways_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(
        nat_gateways::breadcrumb(&app),
        ["VPC", "NAT gateways", "nat-a"]
    );
    let text = screen(&app);
    assert!(text.contains("NAT gateway ID: nat-a"), "{text}");
    assert!(
        !text.contains("198.51.100.1"),
        "the list row is not the fresh read"
    );
    assert!(text.contains("Secondary IPv4 addresses") && text.contains("Tags"));
    assert!(!text.contains("Monitoring"), "not read, not shown");
    assert!(text.contains("Loading…"));
}

#[tokio::test]
async fn both_tabs_show_their_fresh_rows() {
    let mut app = entered(Ok(detail())).await;
    let text = screen(&app);
    assert!(text.contains("Primary public IPv4 address: 203.0.113.7"));
    assert!(text.contains("10.0.1.7") && text.contains("Failed: No free address"));
    assert!(text.contains("eipalloc-9") && text.contains("Succeeded"));
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("team") && text.contains("net"));
}

#[tokio::test]
async fn a_failed_read_shows_its_error_and_no_rows() {
    let app = entered(Err("UnauthorizedOperation: ec2:DescribeNatGateways".into())).await;
    let text = screen(&app);
    assert!(text.contains("ec2:DescribeNatGateways"));
    assert!(!text.contains("has no secondary IPv4 addresses"));
}

#[tokio::test]
async fn refresh_clears_then_esc_cancels_and_then_goes_back() {
    let mut app = entered(Ok(detail())).await;
    app.handle_action(crate::keymap::Action::Refresh);
    assert!(app
        .nat_gateways_state
        .view
        .as_ref()
        .unwrap()
        .addresses
        .rows
        .items
        .is_empty());
    assert!(!screen(&app).contains("eipalloc-9"));
    press(&mut app, KeyCode::Esc);
    assert!(app.nat_gateways_state.view.is_some(), "first Esc cancels");
    assert!(screen(&app).contains("Cancelled"));
    press(&mut app, KeyCode::Esc);
    assert!(app.nat_gateways_state.view.is_none());
    assert_eq!(app.nat_gateways_state.list.rows.items.len(), 2);
}

#[tokio::test]
async fn ctrl_y_and_ctrl_o_point_at_the_gateway() {
    let app = entered(Ok(detail())).await;
    let text = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        text.contains("describe-nat-gateways") && text.contains("nat-a"),
        "{text}"
    );
    assert!(nat_gateways::console_url(&app).ends_with("#NatGatewayDetails:natGatewayId=nat-a"));
}

#[tokio::test]
async fn an_aws_context_change_closes_the_gateway() {
    let mut app = entered(Ok(detail())).await;
    app.aws.config.region = "eu-west-1".into();
    assert!(nat_gateways::poll(&mut app).await);
    assert!(app.nat_gateways_state.view.is_none());
}
