//! App-level tests for one route table: the Details pane and the Routes,
//! Subnet associations, Edge associations and Tags tabs. The detail read is
//! injected; no test makes an AWS request.
use super::route_tables::{self, Subnets, Tab};
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::vpc::{
    AssociatedSubnet, EdgeAssociation, Propagation, Route, RouteTable, RouteTableDetail,
};
use std::time::Duration;

fn table(id: &str, subnets: &[&str]) -> RouteTable {
    RouteTable {
        name: format!("{id}-name"),
        route_table_id: id.into(),
        explicit_subnets: subnets.iter().map(|s| s.to_string()).collect(),
        edge_gateways: Vec::new(),
        main: false,
        vpc_id: "vpc-a".into(),
        owner_id: "111122223333".into(),
        arn: format!("arn:aws:ec2:us-east-2:123456789012:route-table/{id}"),
    }
}

fn subnet(id: &str, cidr: &str) -> AssociatedSubnet {
    AssociatedSubnet {
        name: format!("{id}-name"),
        subnet_id: id.into(),
        ipv4_cidr: cidr.into(),
        ipv6_cidr: String::new(),
    }
}

fn detail() -> RouteTableDetail {
    RouteTableDetail {
        table: RouteTable {
            edge_gateways: vec!["igw-1".into()],
            owner_id: "210987654321".into(),
            ..table("rtb-a", &["subnet-1"])
        },
        routes: vec![
            Route {
                destination: "10.0.0.0/16".into(),
                target: "local".into(),
                status: "active".into(),
                propagated: false,
            },
            Route {
                destination: "0.0.0.0/0".into(),
                target: "nat-1".into(),
                status: "blackhole".into(),
                propagated: true,
            },
        ],
        associated: (vec!["subnet-1".into()], vec!["subnet-1".into()]),
        propagating: vec!["vgw-1".into()],
        explicit_subnets: Some(Ok(vec![subnet("subnet-1", "10.0.1.0/24")])),
        implicit_subnets: Some(Ok(vec![subnet("subnet-9", "10.0.9.0/24")])),
        edges: vec![EdgeAssociation {
            gateway_id: "igw-1".into(),
            association_id: "rtbassoc-2".into(),
            state: "associated".into(),
        }],
        propagation: Some(Ok(vec![Propagation {
            gateway_id: "vgw-1".into(),
            propagating: true,
        }])),
        tags: vec![("team".into(), "net".into())],
    }
}

/// The list with two route tables, the cursor on `rtb-a`.
fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::VpcRouteTables;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.route_tables_state.list.rows.items =
        vec![table("rtb-b", &[]), table("rtb-a", &["subnet-1"])].into();
    route_tables::mark_loaded(&mut app);
    app
}

/// `app` with `rtb-a` entered and `result` as its finished detail read.
async fn entered(result: Result<RouteTableDetail, String>) -> App {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    finish(&mut app, result).await;
    app
}

async fn finish(app: &mut App, result: Result<RouteTableDetail, String>) {
    let scope = crate::async_read::ReadScope::from_app(app, "vpc:route-table:rtb-a");
    let view = app.route_tables_state.view.as_mut().unwrap();
    let (started, _) = view
        .read
        .drive(&scope, "Route table read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(route_tables::poll(app).await);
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

fn view(app: &App) -> &route_tables::View {
    app.route_tables_state.view.as_ref().unwrap()
}

#[test]
fn enter_opens_the_table_and_shows_only_what_is_read() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    assert_eq!(view(&app).source.route_table_id, "rtb-a");
    assert!(matches!(
        app.route_tables_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(
        route_tables::breadcrumb(&app),
        ["VPC", "Route tables", "rtb-a"]
    );
    let text = screen(&app);
    assert!(text.contains("Route table ID: rtb-a"), "{text}");
    assert!(text.contains("Owner ID") && text.contains("…"));
    assert!(
        !text.contains("111122223333"),
        "the list row is not the fresh read"
    );
    for tab in [
        "Routes",
        "Subnet associations",
        "Edge associations",
        "Route propagation",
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
    assert!(text.contains("Owner ID: 210987654321"), "fresh Details");
    assert!(text.contains("Edge associations: igw-1"));
    assert!(text.contains("10.0.0.0/16") && text.contains("local"));
    assert!(text.contains("Active") && text.contains("Blackhole"));

    press(&mut app, KeyCode::Tab);
    assert_eq!(view(&app).tab, Tab::SubnetAssociations);
    let text = screen(&app);
    assert!(text.contains("Explicit subnet associations"));
    assert!(text.contains("subnet-1") && text.contains("10.0.1.0/24"));
    assert!(!text.contains("subnet-9"), "one table at a time");
    assert!(text.contains("f/F") && text.contains("next / previous table"));

    press(&mut app, KeyCode::Char('f'));
    assert_eq!(view(&app).subnets, Subnets::WithoutExplicit);
    let text = screen(&app);
    assert!(text.contains("subnet-9") && !text.contains("subnet-1-name"));
    press(&mut app, KeyCode::Char('F'));
    assert_eq!(view(&app).subnets, Subnets::Explicit);

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("rtbassoc-2") && text.contains("Associated"));
    press(&mut app, KeyCode::Tab);
    assert_eq!(view(&app).tab, Tab::RoutePropagation);
    let text = screen(&app);
    assert!(text.contains("Virtual private gateway") && text.contains("vgw-1"));
    assert!(text.contains("Propagation") && text.contains("Yes"));
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("team") && screen(&app).contains("net"));
}

#[tokio::test]
async fn a_denied_gateways_read_fails_only_route_propagation() {
    let mut app = entered(Ok(RouteTableDetail {
        propagation: Some(Err("UnauthorizedOperation: ec2:DescribeVpnGateways".into())),
        ..detail()
    }))
    .await;
    assert!(screen(&app).contains("10.0.0.0/16"), "Routes still show");
    for _ in 0..3 {
        press(&mut app, KeyCode::Tab);
    }
    let text = screen(&app);
    assert!(text.contains("ec2:DescribeVpnGateways"), "{text}");
    assert!(!text.contains("No virtual private gateway"));
    let text = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        text.contains("describe-vpn-gateways") && text.contains("vpc-a"),
        "{text}"
    );
}

#[tokio::test]
async fn a_denied_subnets_read_fails_only_the_subnet_tables() {
    let mut app = entered(Ok(RouteTableDetail {
        explicit_subnets: Some(Err("UnauthorizedOperation: ec2:DescribeSubnets".into())),
        implicit_subnets: Some(Err("UnauthorizedOperation: ec2:DescribeSubnets".into())),
        ..detail()
    }))
    .await;
    assert!(screen(&app).contains("10.0.0.0/16"), "Routes still show");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("ec2:DescribeSubnets"));
    assert!(!text.contains("No subnets are explicitly associated"));
}

#[tokio::test]
async fn refresh_clears_then_esc_cancels_and_then_goes_back() {
    let mut app = entered(Ok(detail())).await;
    press(&mut app, KeyCode::Tab);
    app.handle_action(crate::keymap::Action::Refresh);
    assert!(view(&app).explicit.rows.items.is_empty());
    assert!(view(&app).routes.rows.items.is_empty());
    assert!(!screen(&app).contains("subnet-1"));

    press(&mut app, KeyCode::Esc);
    assert!(app.route_tables_state.view.is_some(), "first Esc cancels");
    assert!(screen(&app).contains("Cancelled"));
    press(&mut app, KeyCode::Esc);
    assert!(app.route_tables_state.view.is_none());
    assert_eq!(app.route_tables_state.list.rows.items.len(), 2);
}

#[tokio::test]
async fn ctrl_y_copies_the_read_behind_each_tab() {
    let mut app = entered(Ok(detail())).await;
    let text = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        text.contains("describe-route-tables") && text.contains("rtb-a"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        text.contains("describe-subnets") && text.contains("vpc-a"),
        "{text}"
    );
}

#[tokio::test]
async fn an_aws_context_change_closes_the_table() {
    let mut app = entered(Ok(detail())).await;
    app.aws.config.region = "eu-west-1".into();
    assert!(route_tables::poll(&mut app).await);
    assert!(app.route_tables_state.view.is_none());
}

#[test]
fn ctrl_o_opens_the_route_table_page() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    assert!(route_tables::console_url(&app).ends_with("#RouteTableDetails:RouteTableId=rtb-a"));
}
