//! App-level tests for one subnet: the Details pane and the Flow logs, Route
//! table, Network ACL, CIDR reservations and Tags tabs. The detail read is injected; no test makes an
//! AWS request.
use super::subnets::{self, Rules, Tab, View};
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::vpc::{CidrReservation, FlowLog, NetworkAclRule, Route, Subnet, SubnetDetail};
use std::time::Duration;

fn subnet(id: &str) -> Subnet {
    Subnet {
        subnet_id: id.into(),
        name: format!("{id}-name"),
        state: "available".into(),
        vpc_id: "vpc-a".into(),
        ipv4_cidr: "10.0.1.0/24".into(),
        available_ipv4: Some(250),
        availability_zone: "us-east-2a".into(),
        route_table: "rtb-list".into(),
        network_acl: "acl-list".into(),
        arn: format!("arn:aws:ec2:us-east-2:123456789012:subnet/{id}"),
        ..Default::default()
    }
}

fn rule(number: &str, action: &str) -> NetworkAclRule {
    NetworkAclRule {
        rule_number: number.into(),
        rule_type: "All traffic".into(),
        protocol: "All".into(),
        port_range: "All".into(),
        peer: "0.0.0.0/0".into(),
        action: action.into(),
    }
}

fn detail() -> SubnetDetail {
    SubnetDetail {
        subnet: Subnet {
            available_ipv4: Some(249),
            network_border_group: "us-east-2".into(),
            route_table: "rtb-main".into(),
            internet_access: Some(true),
            network_acl: "acl-9".into(),
            ..subnet("subnet-a")
        },
        routes: Ok(vec![
            Route {
                destination: "10.0.0.0/16".into(),
                target: "local".into(),
                status: "active".into(),
                propagated: false,
            },
            Route {
                destination: "0.0.0.0/0".into(),
                target: "igw-1".into(),
                status: "active".into(),
                propagated: false,
            },
        ]),
        inbound: Ok(vec![rule("100", "Allow"), rule("*", "Deny")]),
        outbound: Ok(vec![
            rule("*", "Deny"),
            NetworkAclRule {
                rule_type: "HTTPS (443)".into(),
                protocol: "TCP (6)".into(),
                port_range: "443".into(),
                peer: "192.0.2.0/24".into(),
                ..rule("1000", "Allow")
            },
            rule("200", "Allow"),
        ]),
        flow_logs: Ok(vec![FlowLog {
            name: "all-traffic".into(),
            flow_log_id: "fl-1".into(),
            filter: "ALL".into(),
            destination_type: "cloud-watch-logs".into(),
            destination: "vpc-logs".into(),
            iam_role: "arn:aws:iam::123456789012:role/flow".into(),
            max_aggregation_interval: Some(600),
            log_format: "${version} ${srcaddr}".into(),
        }]),
        reservations: Ok(vec![
            CidrReservation {
                cidr: "10.0.1.0/28".into(),
                reservation_type: "prefix".into(),
                description: "prefixes".into(),
                ipv6: false,
            },
            CidrReservation {
                cidr: "2001:db8::/80".into(),
                reservation_type: "explicit".into(),
                ipv6: true,
                ..Default::default()
            },
        ]),
        tags: vec![("team".into(), "net".into())],
    }
}

/// The list with two subnets, the cursor on `subnet-a`.
fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::VpcSubnets;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.subnets_state.list.rows.items = vec![subnet("subnet-b"), subnet("subnet-a")].into();
    subnets::mark_loaded(&mut app);
    app
}

async fn entered(result: Result<SubnetDetail, String>) -> App {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "vpc:subnet:subnet-a");
    let view = app.subnets_state.view.as_mut().unwrap();
    let (started, _) = view
        .read
        .drive(&scope, "Subnet read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(subnets::poll(&mut app).await);
    app
}

fn view(app: &App) -> &View {
    app.subnets_state.view.as_ref().unwrap()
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
fn enter_opens_the_subnet_and_shows_only_what_is_read() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    assert_eq!(view(&app).source.subnet_id, "subnet-a");
    assert_eq!(view(&app).tab, Tab::FlowLogs);
    assert!(matches!(
        app.subnets_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(subnets::breadcrumb(&app), ["VPC", "Subnets", "subnet-a"]);
    let text = screen(&app);
    assert!(text.contains("Subnet ID: subnet-a"), "{text}");
    assert!(
        !text.contains("rtb-list"),
        "the list row is not the fresh read"
    );
    for tab in [
        "Flow logs",
        "Route table",
        "Network ACL",
        "CIDR reservations",
        "Tags",
    ] {
        assert!(text.contains(tab), "{tab}");
    }
    assert!(!text.contains("Sharing"), "Sharing is not read, not shown");
    assert!(text.contains("Loading…"));
}

#[tokio::test]
async fn every_tab_shows_its_fresh_rows() {
    let mut app = entered(Ok(detail())).await;
    let text = screen(&app);
    assert!(text.contains("Route table: rtb-main"), "fresh Details");
    assert!(text.contains("Internet access: Yes"), "{text}");
    assert!(text.contains("Network border group: us-east-2"));
    assert!(text.contains("Available IPv4 addresses: 249"));
    assert!(text.contains("IPv4 CIDR reservations: 10.0.1.0/28"));
    assert!(text.contains("IPv6 CIDR reservations: 2001:db8::/80"));
    for cell in [
        "all-traffic",
        "fl-1",
        "All",
        "CloudWatch Logs",
        "vpc-logs",
        "10m",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }

    press(&mut app, KeyCode::Tab);
    assert_eq!(view(&app).tab, Tab::RouteTable);
    let text = screen(&app);
    assert!(text.contains("10.0.0.0/16") && text.contains("local"));
    assert!(text.contains("igw-1"));
    assert!(!text.contains("next / previous table"), "one table here");

    press(&mut app, KeyCode::Tab);
    assert_eq!(view(&app).tab, Tab::NetworkAcl);
    let text = screen(&app);
    assert!(text.contains("Inbound rules") && text.contains("Outbound rules"));
    assert!(text.contains("All traffic") && text.contains("0.0.0.0/0"));
    assert!(!text.contains("192.0.2.0/24"), "one table at a time");
    assert!(text.contains("f/F") && text.contains("next / previous table"));

    press(&mut app, KeyCode::Char('f'));
    assert_eq!(view(&app).rules, Rules::Outbound);
    let text = screen(&app);
    assert!(text.contains("Destination") && text.contains("192.0.2.0/24"));
    assert!(text.contains("HTTPS (443)") && text.contains("TCP (6)"));
    press(&mut app, KeyCode::Char('F'));
    assert_eq!(view(&app).rules, Rules::Inbound);

    press(&mut app, KeyCode::Tab);
    assert_eq!(view(&app).tab, Tab::CidrReservations);
    let text = screen(&app);
    assert!(text.contains("Reservation type") && text.contains("Prefix"));
    assert!(text.contains("prefixes") && text.contains("Explicit"));

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("team") && text.contains("net"));
}

#[tokio::test]
async fn rules_run_in_evaluation_order_with_the_default_rule_last() {
    let app = entered(Ok(detail())).await;
    let numbers: Vec<_> = view(&app)
        .outbound
        .filtered()
        .iter()
        .map(|r| r.rule_number.clone())
        .collect();
    assert_eq!(numbers, ["200", "1000", "*"]);
}

#[tokio::test]
async fn a_denied_acl_read_fails_only_the_rule_tables() {
    let error = "UnauthorizedOperation: ec2:DescribeNetworkAcls";
    let mut app = entered(Ok(SubnetDetail {
        subnet: Subnet {
            network_acl: "Unavailable".into(),
            ..detail().subnet
        },
        inbound: Err(error.into()),
        outbound: Err(error.into()),
        ..detail()
    }))
    .await;
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("10.0.0.0/16"), "Routes still show");
    assert!(text.contains("Network ACL: Unavailable"));
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("ec2:DescribeNetworkAcls"));
    assert!(!text.contains("No rules in the network ACL"));
    press(&mut app, KeyCode::Char('f'));
    assert!(screen(&app).contains("ec2:DescribeNetworkAcls"));
}

#[tokio::test]
async fn a_denied_route_read_fails_only_the_routes() {
    let mut app = entered(Ok(SubnetDetail {
        routes: Err("UnauthorizedOperation: ec2:DescribeRouteTables".into()),
        ..detail()
    }))
    .await;
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("ec2:DescribeRouteTables"));
    assert!(!text.contains("No routes in the route table"));
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("All traffic"), "the rules still show");
}

#[tokio::test]
async fn a_denied_flow_log_or_reservation_read_fails_only_its_tab() {
    let mut app = entered(Ok(SubnetDetail {
        flow_logs: Err("UnauthorizedOperation: ec2:DescribeFlowLogs".into()),
        reservations: Err("UnauthorizedOperation: ec2:GetSubnetCidrReservations".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ec2:DescribeFlowLogs"), "{text}");
    assert!(
        text.contains("IPv4 CIDR reservations: unavailable"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    assert!(
        screen(&app).contains("10.0.0.0/16"),
        "the routes still show"
    );
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("ec2:GetSubnetCidrReservations"));
}

#[tokio::test]
async fn a_failed_read_shows_its_error_and_no_rows() {
    let mut app = entered(Err("UnauthorizedOperation: ec2:DescribeSubnets".into())).await;
    let text = screen(&app);
    assert!(text.contains("ec2:DescribeSubnets"));
    assert!(!text.contains("rtb-list") && !text.contains("No routes"));
    press(&mut app, KeyCode::Tab);
    assert!(!screen(&app).contains("No rules"));
}

#[tokio::test]
async fn refresh_clears_then_esc_cancels_and_then_goes_back() {
    let mut app = entered(Ok(detail())).await;
    press(&mut app, KeyCode::Tab);
    app.handle_action(crate::keymap::Action::Refresh);
    assert!(view(&app).inbound.rows.items.is_empty());
    assert!(view(&app).routes.rows.items.is_empty());
    assert!(!screen(&app).contains("0.0.0.0/0"));

    press(&mut app, KeyCode::Esc);
    assert!(app.subnets_state.view.is_some(), "first Esc cancels");
    assert!(screen(&app).contains("Cancelled"));
    press(&mut app, KeyCode::Esc);
    assert!(app.subnets_state.view.is_none());
    assert_eq!(app.subnets_state.list.rows.items.len(), 2);
}

#[tokio::test]
async fn ctrl_y_copies_the_read_behind_each_tab() {
    let mut app = entered(Ok(detail())).await;
    let text = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        text.contains("describe-flow-logs") && text.contains("subnet-a"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        text.contains("describe-route-tables") && text.contains("vpc-a"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        text.contains("describe-network-acls") && text.contains("subnet-a"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        text.contains("get-subnet-cidr-reservations") && text.contains("subnet-a"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        text.contains("describe-subnets") && text.contains("subnet-a"),
        "{text}"
    );
}

#[tokio::test]
async fn an_aws_context_change_closes_the_subnet() {
    let mut app = entered(Ok(detail())).await;
    app.aws.config.region = "eu-west-1".into();
    assert!(subnets::poll(&mut app).await);
    assert!(app.subnets_state.view.is_none());
}

#[test]
fn ctrl_o_opens_the_subnet_page() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    assert!(subnets::console_url(&app).ends_with("#SubnetDetails:subnetId=subnet-a"));
}
