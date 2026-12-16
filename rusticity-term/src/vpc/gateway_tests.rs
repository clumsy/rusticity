//! App-level tests for VPC › Route tables, Internet gateways and NAT
//! gateways. Reads are injected through the shared list read; no test makes
//! an AWS request.
use super::{internet_gateways, nat_gateways, route_tables};
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crate::preferences::bindings;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::vpc::{InternetGateway, NatGateway, RouteTable};

const ARN: &str = "arn:aws:ec2:us-east-2:123456789012";

fn route_table(id: &str, name: &str, subnets: &[&str], main: bool) -> RouteTable {
    RouteTable {
        name: name.into(),
        route_table_id: id.into(),
        explicit_subnets: subnets.iter().map(|s| s.to_string()).collect(),
        main,
        vpc_id: "vpc-a".into(),
        owner_id: "123456789012".into(),
        arn: format!("{ARN}:route-table/{id}"),
        ..Default::default()
    }
}

fn internet_gateway(id: &str, name: &str, state: &str, vpc: &str) -> InternetGateway {
    InternetGateway {
        name: name.into(),
        internet_gateway_id: id.into(),
        state: state.into(),
        vpc_id: vpc.into(),
        owner_id: "123456789012".into(),
        arn: format!("{ARN}:internet-gateway/{id}"),
    }
}

fn nat_gateway(id: &str, name: &str, state: &str, mode: &str) -> NatGateway {
    NatGateway {
        name: name.into(),
        nat_gateway_id: id.into(),
        connectivity_type: "public".into(),
        availability_mode: mode.into(),
        state: state.into(),
        primary_public_ip: "203.0.113.5".into(),
        primary_private_ip: "10.0.0.5".into(),
        primary_network_interface: "eni-a".into(),
        vpc_id: "vpc-a".into(),
        subnet_id: if mode == "zonal" {
            "subnet-a".into()
        } else {
            String::new()
        },
        created: "2026-01-02 03:04:05 (UTC)".into(),
        arn: format!("{ARN}:natgateway/{id}"),
        ..Default::default()
    }
}

fn app(service: Service) -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.route_tables_state.list.rows.items = vec![
        route_table("rtb-b", "private-routes", &["subnet-1", "subnet-2"], false),
        route_table("rtb-a", "main-routes", &[], true),
        route_table("rtb-c", "public-routes", &["subnet-3"], false),
    ]
    .into();
    route_tables::mark_loaded(&mut app);
    app.internet_gateways_state.list.rows.items = vec![
        internet_gateway("igw-b", "spare", "detached", ""),
        internet_gateway("igw-a", "main-igw", "available", "vpc-a"),
    ]
    .into();
    internet_gateways::mark_loaded(&mut app);
    app.nat_gateways_state.list.rows.items = vec![
        nat_gateway("nat-b", "regional-nat", "pending", "regional"),
        nat_gateway("nat-a", "zonal-nat", "available", "zonal"),
    ]
    .into();
    nat_gateways::mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(320, 40)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

fn columns(app: &App, service: Service) -> Vec<String> {
    bindings::model_for(app, service)
        .columns()
        .map(|c| c.id.to_string())
        .collect()
}

#[test]
fn the_lists_follow_the_vpc_console_navigation_in_the_picker() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    let vpcs = at("VPC › VPCs");
    assert_eq!(at("VPC › Route tables"), vpcs + 2);
    assert_eq!(at("VPC › Internet gateways"), vpcs + 3);
    // Elastic IPs come between them, as in the console.
    assert_eq!(at("VPC › NAT gateways"), vpcs + 5);
    assert_eq!(Service::VpcRouteTables.name(), "VPC › Route tables");
    assert_eq!(
        Service::VpcInternetGateways.name(),
        "VPC › Internet gateways"
    );
    assert_eq!(Service::VpcNatGateways.name(), "VPC › NAT gateways");
}

#[test]
fn route_tables_show_associations_main_and_owner_ordered_by_id() {
    let app = app(Service::VpcRouteTables);
    assert_eq!(
        columns(&app, Service::VpcRouteTables),
        [
            "Name",
            "Route table ID",
            "Explicit subnet associations",
            "Edge associations",
            "Main",
            "VPC",
            "Owner ID",
        ]
    );
    let text = screen(&app);
    assert!(text.contains("Route tables (3)"), "{text}");
    assert!(text.contains("Route table ID ↑"));
    assert!(text.contains("2 subnets") && text.contains("subnet-3"));
    assert!(text.contains("Yes") && text.contains("No"));
    let ids: Vec<_> = app
        .route_tables_state
        .list
        .filtered()
        .iter()
        .map(|r| r.route_table_id.clone())
        .collect();
    assert_eq!(ids, ["rtb-a", "rtb-b", "rtb-c"]);
}

#[test]
fn internet_gateways_show_attached_and_detached_gateways() {
    let app = app(Service::VpcInternetGateways);
    assert_eq!(
        columns(&app, Service::VpcInternetGateways),
        ["Name", "Internet gateway ID", "State", "VPC ID", "Owner"]
    );
    let text = screen(&app);
    assert!(text.contains("Internet gateways (2)"), "{text}");
    // The emoji is two cells wide, so the screen text is checked word by word.
    assert!(text.contains("Attached") && text.contains("Detached"));
    assert!(
        !text.contains(crate::ui::palette::DOT),
        "the icon marks the state, so no dot goes before it: {text}"
    );
    assert!(
        !text.contains("available"),
        "the API state is not shown raw"
    );
    assert_eq!(super::attachment_label("available"), "✅ Attached");
    assert_eq!(super::attachment_label("detached"), "Detached");
}

#[test]
fn nat_gateways_show_zonal_and_regional_gateways() {
    let mut app = app(Service::VpcNatGateways);
    assert_eq!(
        columns(&app, Service::VpcNatGateways),
        [
            "Name",
            "NAT gateway ID",
            "Connectivity type",
            "Availability mode",
            "State",
            "State message",
            "Primary public IPv4 address",
            "Primary private IPv4 address",
            "Primary network interface ID",
            "VPC",
            "Subnet",
            "Created",
            "Deleted",
        ]
    );
    let text = screen(&app);
    assert!(text.contains("NAT gateways (2)"), "{text}");
    for cell in [
        "NAT gateway ID ↑",
        "Public",
        "Zonal",
        "Regional",
        "Available",
        "Pending",
        "203.0.113.5",
        "eni-a",
        "subnet-a",
        "2026-01-02 03:04:05 (UTC)",
    ] {
        assert!(text.contains(cell), "{cell}");
    }
    app.nat_gateways_state.list.rows.items[0].state = "failed".into();
    app.nat_gateways_state.list.rows.items[0].state_message = "No Elastic IP".into();
    let text = screen(&app);
    assert!(text.contains("Failed") && text.contains("No Elastic IP"));
    assert_eq!(
        super::list::style("Failed").fg,
        Some(ratatui::style::Color::Red)
    );
}

#[test]
fn the_filter_matches_the_name_tag_of_the_name_column() {
    for (service, name) in [
        (Service::VpcRouteTables, "private-routes"),
        (Service::VpcInternetGateways, "main-igw"),
        (Service::VpcNatGateways, "regional-nat"),
    ] {
        let mut app = app(service);
        app.handle_action(Action::StartFilter);
        for c in name.chars() {
            app.handle_action(Action::FilterInput(c));
        }
        let shown = match service {
            Service::VpcRouteTables => app.route_tables_state.list.filtered().len(),
            Service::VpcInternetGateways => app.internet_gateways_state.list.filtered().len(),
            _ => app.nat_gateways_state.list.filtered().len(),
        };
        assert_eq!(shown, 1, "{service:?} {name}");
        assert_eq!(columns(&app, service)[0], "Name", "{service:?}");
    }
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app(Service::VpcNatGateways);
    app.handle_action(Action::Refresh);
    assert!(app.nat_gateways_state.list.rows.items.is_empty());
    assert!(matches!(
        app.nat_gateways_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert!(!screen(&app).contains("zonal-nat"));
    let scope = nat_gateways::scope(&app);
    let state = &mut app.nat_gateways_state;
    super::list::drive(
        &mut state.inventory,
        &mut state.list,
        &scope,
        "NAT gateways read",
        async { Err(anyhow::anyhow!("UnauthorizedOperation")) },
    )
    .await;
    tokio::task::yield_now().await;
    super::list::drive(
        &mut state.inventory,
        &mut state.list,
        &scope,
        "NAT gateways read",
        std::future::pending(),
    )
    .await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    assert!(state.list.rows.items.is_empty());
    assert!(screen(&app).contains("UnauthorizedOperation"));
}

#[test]
fn a_new_tab_starts_its_own_read_in_the_background() {
    use crate::tab_runtime::{self, TabId};
    for service in [
        Service::VpcRouteTables,
        Service::VpcInternetGateways,
        Service::VpcNatGateways,
    ] {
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
        assert!(
            matches!(
                tab_runtime::status_for(&app, id),
                ReadStatus::Loading { .. }
            ),
            "{service:?}"
        );
        assert!(tab_runtime::has_background_work(&app), "{service:?}");
    }
}

#[test]
fn esc_cancels_a_running_read_on_each_list() {
    for service in [
        Service::VpcRouteTables,
        Service::VpcInternetGateways,
        Service::VpcNatGateways,
    ] {
        let mut app = app(service);
        app.handle_action(Action::Refresh);
        press(&mut app, KeyCode::Esc);
        let (status, error) = match service {
            Service::VpcRouteTables => (
                app.route_tables_state.load_status(),
                app.route_tables_state.inventory.error(),
            ),
            Service::VpcInternetGateways => (
                app.internet_gateways_state.load_status(),
                app.internet_gateways_state.inventory.error(),
            ),
            _ => (
                app.nat_gateways_state.load_status(),
                app.nat_gateways_state.inventory.error(),
            ),
        };
        assert_eq!(status, ReadStatus::Failed, "{service:?}");
        assert!(error.unwrap().contains("Cancelled"), "{service:?}");
        assert_eq!(app.current_service, service);
    }
}

#[test]
fn console_and_copy_follow_each_list() {
    for (service, fragment, arn) in [
        (
            Service::VpcRouteTables,
            "RouteTables:",
            format!("{ARN}:route-table/rtb-a"),
        ),
        (
            Service::VpcInternetGateways,
            "igws:",
            format!("{ARN}:internet-gateway/igw-a"),
        ),
        (
            Service::VpcNatGateways,
            "NatGateways:",
            format!("{ARN}:natgateway/nat-a"),
        ),
    ] {
        let app = app(service);
        assert_eq!(
            app.get_console_url(),
            format!(
                "https://us-east-2.console.aws.amazon.com/vpcconsole/home?region=us-east-2#{fragment}"
            )
        );
        let selected = match service {
            Service::VpcRouteTables => route_tables::selected_arn(&app),
            Service::VpcInternetGateways => internet_gateways::selected_arn(&app),
            _ => nat_gateways::selected_arn(&app),
        };
        assert_eq!(selected, Some(arn), "{service:?}");
    }
}

#[test]
fn the_cli_command_lists_the_whole_region() {
    for (service, command) in [
        (Service::VpcRouteTables, "describe-route-tables"),
        (Service::VpcInternetGateways, "describe-internet-gateways"),
        (Service::VpcNatGateways, "describe-nat-gateways"),
    ] {
        let mut app = app(service);
        press(&mut app, KeyCode::Down);
        let line = crate::cli_command::invocation(&app).unwrap().display;
        assert!(line.contains(&format!("ec2 {command}")), "{line}");
        for row in ["rtb-a", "rtb-b", "igw-a", "igw-b", "nat-a", "nat-b"] {
            assert!(!line.contains(row), "never the highlighted row: {line}");
        }
    }
}

#[tokio::test]
async fn enter_opens_an_internet_gateway_with_its_details_and_tags() {
    use rusticity_core::vpc::InternetGatewayDetail;
    let mut app = app(Service::VpcInternetGateways);
    // The list opens ordered by ID: the cursor is on igw-a.
    press(&mut app, KeyCode::Enter);
    let view = app.internet_gateways_state.view.as_ref().unwrap();
    assert_eq!(view.source.internet_gateway_id, "igw-a");
    assert_eq!(
        internet_gateways::breadcrumb(&app),
        ["VPC", "Internet gateways", "igw-a"]
    );
    let text = screen(&app);
    assert!(text.contains("Internet gateway ID: igw-a"), "{text}");
    assert!(
        !text.contains("vpc-a"),
        "the list row is not the fresh read"
    );
    assert!(app
        .get_console_url()
        .ends_with("#InternetGateway:internetGatewayId=igw-a"));
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.contains("describe-internet-gateways") && line.contains("igw-a"),
        "{line}"
    );

    let scope = crate::async_read::ReadScope::from_app(&app, "vpc:internet-gateway:igw-a");
    let view = app.internet_gateways_state.view.as_mut().unwrap();
    let detail = InternetGatewayDetail {
        gateway: internet_gateway("igw-a", "main-igw", "available", "vpc-fresh"),
        tags: vec![("team".into(), "net".into())],
    };
    let (started, _) = view
        .read
        .drive(&scope, "Internet gateway read failed", || async move {
            Ok(Box::new(detail))
        })
        .await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(internet_gateways::poll(&mut app).await);
    let text = screen(&app);
    for field in ["VPC ID: vpc-fresh", "Owner: 123456789012", "team", "net"] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(text.contains("Attached"), "{text}");
    press(&mut app, KeyCode::Esc);
    assert!(app.internet_gateways_state.view.is_none());
}
