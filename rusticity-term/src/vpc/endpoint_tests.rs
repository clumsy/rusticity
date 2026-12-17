//! App-level tests for VPC › Endpoints: the list and one endpoint's page.
//! Reads are injected; no test makes an AWS request.
use super::endpoints::{self, Tab};
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crate::preferences::bindings;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::vpc::{
    EndpointInterface, EndpointNotification, VpcEndpoint, VpcEndpointDetail,
};

fn endpoint(id: &str, name: &str, kind: &str, service: &str, state: &str) -> VpcEndpoint {
    VpcEndpoint {
        name: name.into(),
        vpc_endpoint_id: id.into(),
        vpc_id: "vpc-a".into(),
        service_name: service.into(),
        endpoint_type: kind.into(),
        state: state.into(),
        created: "2026-11-30 10:00:00 (UTC)".into(),
        owner_id: "123456789012".into(),
        arn: format!("arn:aws:ec2:us-east-2:123456789012:vpc-endpoint/{id}"),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::VpcEndpoints;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.vpc_endpoints_state.list.rows.items = vec![
        endpoint(
            "vpce-b",
            "partner-api",
            "Interface",
            "com.amazonaws.vpce.us-east-2.vpce-svc-1",
            "PendingAcceptance",
        ),
        endpoint(
            "vpce-a",
            "s3-gateway",
            "Gateway",
            "com.amazonaws.us-east-2.s3",
            "Available",
        ),
        endpoint("vpce-c", "old", "Interface", "", "Rejected"),
    ]
    .into();
    endpoints::mark_loaded(&mut app);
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
    app.vpc_endpoints_state
        .list
        .filtered()
        .iter()
        .map(|e| e.vpc_endpoint_id.clone())
        .collect()
}

#[test]
fn the_list_follows_security_groups_in_the_picker() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("VPC › Endpoints"), at("VPC › Security groups") + 1);
    assert_eq!(Service::VpcEndpoints.name(), "VPC › Endpoints");
}

#[test]
fn endpoints_show_service_type_and_status_ordered_by_id() {
    let app = app();
    let columns: Vec<_> = bindings::model_for(&app, Service::VpcEndpoints)
        .columns()
        .map(|c| c.id.to_string())
        .collect();
    assert_eq!(
        columns,
        [
            "Name",
            "VPC endpoint ID",
            "VPC ID",
            "Service name",
            "Endpoint type",
            "Status",
            "Creation time",
        ],
        "the console columns, in console order, and no Name"
    );
    let text = screen(&app);
    assert!(text.contains("Endpoints (3)"), "{text}");
    assert!(text.contains("VPC endpoint ID ↑"));
    for cell in [
        "com.amazonaws.us-east-2.s3",
        "com.amazonaws.vpce.us-east-2.vpce-svc-1",
        "Gateway",
        "Interface",
        "Available",
        "Pending acceptance",
        "Rejected",
        "2026-11-30 10:00:00 (UTC)",
    ] {
        assert!(text.contains(cell), "{cell}");
    }
    assert!(
        !text.contains("PendingAcceptance"),
        "the API state is not shown raw"
    );
    assert!(
        !text.contains(crate::ui::palette::DOT),
        "the icon marks the state, so no dot goes before it: {text}"
    );
    assert_eq!(ids(&app), ["vpce-a", "vpce-b", "vpce-c"]);
}

#[test]
fn endpoint_states_carry_the_shared_colors() {
    use ratatui::style::Color;
    for (raw, color) in [
        ("Available", Some(Color::Green)),
        ("PendingAcceptance", Some(Color::Yellow)),
        ("Pending", Some(Color::Yellow)),
        ("Partial", Some(Color::Yellow)),
        ("Rejected", Some(Color::Red)),
        ("Failed", Some(Color::Red)),
        ("Expired", None),
    ] {
        let label = super::state_label(raw).0;
        assert_eq!(super::list::style(&label).fg, color, "{raw}: {label}");
    }
}

#[test]
fn the_filter_matches_the_name_tag() {
    let mut app = app();
    app.handle_action(Action::StartFilter);
    for c in "partner-api".chars() {
        app.handle_action(Action::FilterInput(c));
    }
    assert_eq!(ids(&app), ["vpce-b"]);
}

/// `app` with `vpce-a` entered and `result` as its finished detail read.
async fn entered(result: Result<VpcEndpointDetail, String>) -> App {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "vpc:endpoint:vpce-a");
    let view = app.vpc_endpoints_state.view.as_mut().unwrap();
    let (started, _) = view
        .read
        .drive(&scope, "VPC endpoint read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(endpoints::poll(&mut app).await);
    app
}

fn detail() -> VpcEndpointDetail {
    VpcEndpointDetail {
        endpoint: VpcEndpoint {
            state_message: "quota exceeded".into(),
            private_dns_enabled: Some(true),
            ip_address_type: "dualstack".into(),
            dns_record_ip_type: "ipv4".into(),
            dns_names: vec!["vpce-a.s3.us-east-2.vpce.amazonaws.com".into()],
            network_interface_ids: vec!["eni-1".into()],
            groups: vec![("sg-1".into(), "endpoints".into())],
            route_table_ids: vec!["rtb-1".into()],
            policy: r#"{"Statement":[{"Effect":"Allow"}]}"#.into(),
            ..endpoint(
                "vpce-a",
                "s3-gateway",
                "Gateway",
                "com.amazonaws.us-east-2.s3",
                "Available",
            )
        },
        interfaces: Ok(vec![EndpointInterface {
            subnet_id: "subnet-1".into(),
            availability_zone: "us-east-2a".into(),
            network_interface_id: "eni-1".into(),
            ipv4_address: "10.0.1.9".into(),
            ..Default::default()
        }]),
        notifications: Some(Ok(vec![EndpointNotification {
            notification_id: "vpce-nfn-1".into(),
            topic_arn: "arn:aws:sns:us-east-2:123456789012:endpoints".into(),
            notification_type: "Topic".into(),
            events: "Accept, Reject".into(),
            state: "Enabled".into(),
        }])),
        tags: vec![("team".into(), "net".into())],
    }
}

#[test]
fn enter_opens_the_endpoint_and_shows_only_what_is_read() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let view = app.vpc_endpoints_state.view.as_ref().unwrap();
    assert_eq!(view.source.vpc_endpoint_id, "vpce-a");
    assert_eq!(view.tab, Tab::Subnets);
    assert_eq!(endpoints::breadcrumb(&app), ["VPC", "Endpoints", "vpce-a"]);
    let text = screen(&app);
    assert!(text.contains("Endpoint ID: vpce-a"), "{text}");
    assert!(
        text.contains("Service name: …"),
        "the list row is not the fresh read"
    );
    for tab in [
        "Subnets",
        "Security groups",
        "Route tables",
        "Notifications",
        "Policy",
        "Tags",
    ] {
        assert!(text.contains(tab), "{tab}");
    }
    assert!(app
        .get_console_url()
        .ends_with("#EndpointDetails:vpcEndpointId=vpce-a"));
}

#[tokio::test]
async fn every_tab_shows_its_fresh_rows() {
    let mut app = entered(Ok(detail())).await;
    let text = screen(&app);
    for field in [
        "Status message: quota exceeded",
        "Private DNS names enabled: Yes",
        "DNS record IP type: IPv4",
        "IP address type: Dualstack",
        "vpce-a.s3.us-east-2.vpce.amazonaws.com",
        "subnet-1",
        "us-east-2a",
        "10.0.1.9",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.contains("describe-network-interfaces") && line.contains("eni-1"),
        "{line}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Group name") && text.contains("endpoints"));
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("rtb-1"));
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("vpce-nfn-1") && text.contains("Accept, Reject"),
        "{text}"
    );
    assert!(text.contains("arn:aws:sns:us-east-2:123456789012:endpoints"));
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.contains("describe-vpc-endpoint-connection-notifications") && line.contains("vpce-a"),
        "{line}"
    );
    press(&mut app, KeyCode::Tab);
    assert_eq!(
        app.vpc_endpoints_state.view.as_ref().unwrap().tab,
        Tab::Policy
    );
    let text = screen(&app);
    let (statement, effect) = (
        text.find("\"Statement\"").unwrap(),
        text.find("\"Effect\": \"Allow\"").unwrap(),
    );
    assert!(statement < effect, "document order: {text}");
    assert!(text.contains("│{"), "the document starts on screen: {text}");
    press(&mut app, KeyCode::Down);
    let text = screen(&app);
    assert!(
        !text.contains("│{") && text.contains("│  \"Statement\""),
        "a line down: {text}"
    );
    press(&mut app, KeyCode::Up);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.contains("describe-vpc-endpoints") && line.contains("vpce-a"),
        "{line}"
    );
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("team"));
    press(&mut app, KeyCode::Esc);
    assert!(app.vpc_endpoints_state.view.is_none());
}

#[tokio::test]
async fn denied_interfaces_fail_only_the_subnets_tab() {
    let mut app = entered(Ok(VpcEndpointDetail {
        interfaces: Err("EC2 DescribeNetworkInterfaces: denied".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("DescribeNetworkInterfaces: denied"), "{text}");
    assert!(text.contains("Status message: quota exceeded"));
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("endpoints"));
    let mut app = entered(Ok(VpcEndpointDetail {
        notifications: Some(Err(
            "EC2 DescribeVpcEndpointConnectionNotifications: denied".into(),
        )),
        ..detail()
    }))
    .await;
    assert!(screen(&app).contains("subnet-1"), "the subnets still show");
    for _ in 0..3 {
        press(&mut app, KeyCode::Tab);
    }
    assert!(screen(&app).contains("DescribeVpcEndpointConnectionNotifications: denied"));
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.vpc_endpoints_state.list.rows.items.is_empty());
    assert!(matches!(
        app.vpc_endpoints_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert!(!screen(&app).contains("vpce-a"));
    let scope = endpoints::scope(&app);
    let state = &mut app.vpc_endpoints_state;
    super::list::drive(
        &mut state.inventory,
        &mut state.list,
        &scope,
        "VPC endpoints read",
        async { Err(anyhow::anyhow!("UnauthorizedOperation")) },
    )
    .await;
    tokio::task::yield_now().await;
    super::list::drive(
        &mut state.inventory,
        &mut state.list,
        &scope,
        "VPC endpoints read",
        std::future::pending(),
    )
    .await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    assert!(state.list.rows.items.is_empty());
    let text = screen(&app);
    assert!(text.contains("UnauthorizedOperation") && !text.contains("vpce-a"));
}

#[test]
fn esc_cancels_a_running_read() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.vpc_endpoints_state.load_status(), ReadStatus::Failed);
    let error = app.vpc_endpoints_state.inventory.error().unwrap();
    assert!(error.contains("Cancelled"), "{error}");
    assert_eq!(app.current_service, Service::VpcEndpoints);
}

#[test]
fn a_new_tab_starts_its_own_read_in_the_background() {
    use crate::tab_runtime::{self, TabId};
    let service = Service::VpcEndpoints;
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
        "https://us-east-2.console.aws.amazon.com/vpcconsole/home?region=us-east-2#Endpoints:"
    );
    assert_eq!(
        endpoints::selected_arn(&app).as_deref(),
        Some("arn:aws:ec2:us-east-2:123456789012:vpc-endpoint/vpce-a")
    );
    press(&mut app, KeyCode::Down);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.contains("ec2 describe-vpc-endpoints"), "{line}");
    assert!(
        !line.contains("vpce-b"),
        "never the highlighted row: {line}"
    );
}
