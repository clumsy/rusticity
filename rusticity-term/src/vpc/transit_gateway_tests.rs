//! App-level tests for one transit gateway: the Details pane and the
//! Attachments, Route tables and Tags tabs; then bookmarks, Event history,
//! related resources and an ARN open. The reads are injected; no test makes
//! an AWS request.
use super::transit_gateways::{self, Tab};
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Mode};
use crate::spec_table::AnyTable;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};
use rusticity_core::vpc::{
    TransitGateway, TransitGatewayAttachment, TransitGatewayDetail, TransitGatewayRouteTable,
};
use std::time::Duration;

fn gateway(id: &str) -> TransitGateway {
    TransitGateway {
        name: format!("{id}-name"),
        transit_gateway_id: id.into(),
        owner_id: "123456789012".into(),
        state: "available".into(),
        amazon_side_asn: "64512".into(),
        description: "hub".into(),
        arn: format!("arn:aws:ec2:us-east-2:123456789012:transit-gateway/{id}"),
        ..Default::default()
    }
}

fn detail() -> TransitGatewayDetail {
    TransitGatewayDetail {
        gateway: TransitGateway {
            dns_support: "enable".into(),
            vpn_ecmp_support: "disable".into(),
            default_route_table_association: "enable".into(),
            association_route_table_id: "tgw-rtb-1".into(),
            default_route_table_propagation: "enable".into(),
            propagation_route_table_id: "tgw-rtb-1".into(),
            auto_accept_shared_attachments: "disable".into(),
            multicast_support: "disable".into(),
            cidr_blocks: vec!["10.8.0.0/24".into(), "10.9.0.0/24".into()],
            ..gateway("tgw-a")
        },
        attachments: Ok(vec![
            TransitGatewayAttachment {
                attachment_id: "tgw-attach-1".into(),
                resource_type: "vpc".into(),
                resource_id: "vpc-77".into(),
                resource_owner_id: "111111111111".into(),
                state: "available".into(),
                association_route_table_id: "tgw-rtb-1".into(),
            },
            TransitGatewayAttachment {
                attachment_id: "tgw-attach-2".into(),
                resource_type: "direct-connect-gateway".into(),
                resource_id: "dx-1".into(),
                state: "pending".into(),
                ..Default::default()
            },
        ]),
        route_tables: Some(Ok(vec![TransitGatewayRouteTable {
            route_table_id: "tgw-rtb-1".into(),
            name: "core".into(),
            state: "available".into(),
            default_association: Some(true),
            default_propagation: Some(false),
        }])),
        tags: vec![("team".into(), "net".into())],
    }
}

/// The list with two gateways, the cursor on `tgw-a`.
fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::VpcTransitGateways;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.transit_gateways_state.list.rows.items = vec![gateway("tgw-b"), gateway("tgw-a")].into();
    transit_gateways::mark_loaded(&mut app);
    app
}

async fn entered(result: Result<TransitGatewayDetail, String>) -> App {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "vpc:transit-gateway:tgw-a");
    let view = app.transit_gateways_state.view.as_mut().unwrap();
    let (started, _) = view
        .read
        .drive(&scope, "Transit gateway read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(transit_gateways::poll(&mut app).await);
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
fn the_list_shows_the_console_columns_and_keeps_the_arn_for_preferences() {
    let app = app();
    let text = screen(&app);
    for header in [
        "Name",
        "Transit gateway ID",
        "Owner ID",
        "State",
        "Amazon side ASN",
        "Description",
    ] {
        assert!(text.contains(header), "{header}: {text}");
    }
    assert!(text.contains("64512") && text.contains("Available"));
    assert!(
        !text.contains(crate::ui::palette::DOT),
        "the icon marks the state, so no dot goes before it: {text}"
    );
    assert!(!text.contains("transit-gateway/tgw-a"), "{text}");
    let columns = app.transit_gateways_state.list.columns().0;
    assert!(columns.contains(&"ARN"), "{columns:?}");
}

#[test]
fn enter_opens_the_gateway_and_shows_only_what_is_read() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let view = app.transit_gateways_state.view.as_ref().unwrap();
    assert_eq!(view.source.transit_gateway_id, "tgw-a");
    assert_eq!(view.tab, Tab::Attachments);
    assert!(matches!(
        app.transit_gateways_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(
        transit_gateways::breadcrumb(&app),
        ["VPC", "Transit gateways", "tgw-a"]
    );
    let text = screen(&app);
    assert!(text.contains("Transit gateway ID: tgw-a"), "{text}");
    assert!(text.contains("Attachments") && text.contains("Route tables"));
    assert!(text.contains("Loading…"));
}

#[tokio::test]
async fn the_details_and_every_tab_show_their_fresh_rows() {
    let mut app = entered(Ok(detail())).await;
    let text = screen(&app);
    assert!(text.contains("DNS support: Enable"), "{text}");
    assert!(text.contains("VPN ECMP support: Disable"), "{text}");
    assert!(text.contains("Association route table ID: tgw-rtb-1"));
    assert!(text.contains("CIDR blocks: 10.8.0.0/24, 10.9.0.0/24"));
    assert!(text.contains("Attachments ⋮ Route tables ⋮ Tags"), "{text}");
    assert!(
        text.contains("Attachments (2)"),
        "the table title counts: {text}"
    );
    assert!(text.contains("tgw-attach-1") && text.contains("vpc-77") && text.contains("VPC"));
    assert!(text.contains("Direct Connect Gateway") && text.contains("111111111111"));
    assert!(!text.contains(crate::ui::palette::DOT), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("tgw-rtb-1") && text.contains("core"),
        "{text}"
    );
    assert!(text.contains("Yes") && text.contains("No"));
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("team") && text.contains("net"));
}

#[tokio::test]
async fn a_failed_section_fails_only_its_tab() {
    let mut failing = detail();
    failing.attachments = Err("EC2 DescribeTransitGatewayAttachments: denied".into());
    let mut app = entered(Ok(failing)).await;
    let text = screen(&app);
    assert!(text.contains("DescribeTransitGatewayAttachments"), "{text}");
    assert!(!text.contains("has no attachments"));
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("core"));
}

#[tokio::test]
async fn a_failed_read_shows_its_error_and_no_rows() {
    let app = entered(Err(
        "UnauthorizedOperation: ec2:DescribeTransitGateways".into()
    ))
    .await;
    let text = screen(&app);
    assert!(text.contains("ec2:DescribeTransitGateways"));
    assert!(!text.contains("has no attachments"));
}

#[tokio::test]
async fn refresh_clears_then_esc_cancels_and_then_goes_back() {
    let mut app = entered(Ok(detail())).await;
    app.handle_action(crate::keymap::Action::Refresh);
    assert!(app
        .transit_gateways_state
        .view
        .as_ref()
        .unwrap()
        .attachments
        .rows
        .items
        .is_empty());
    assert!(!screen(&app).contains("tgw-attach-1"));
    press(&mut app, KeyCode::Esc);
    assert!(
        app.transit_gateways_state.view.is_some(),
        "first Esc cancels"
    );
    press(&mut app, KeyCode::Esc);
    assert!(app.transit_gateways_state.view.is_none());
    assert_eq!(app.transit_gateways_state.list.rows.items.len(), 2);
}

#[tokio::test]
async fn ctrl_y_and_ctrl_o_follow_the_tab_on_screen() {
    let mut app = entered(Ok(detail())).await;
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    let text = line(&app);
    assert!(
        text.contains("describe-transit-gateway-attachments") && text.contains("tgw-a"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    assert!(line(&app).contains("describe-transit-gateway-route-tables"));
    press(&mut app, KeyCode::Tab);
    let text = line(&app);
    assert!(
        text.contains("describe-transit-gateways") && text.contains("tgw-a"),
        "{text}"
    );
    assert!(transit_gateways::console_url(&app)
        .ends_with("#TransitGatewayDetails:transitGatewayId=tgw-a"));
}

#[test]
fn the_list_points_at_the_console_and_copies_the_selected_arn() {
    let mut app = app();
    assert_eq!(
        app.get_console_url(),
        "https://us-east-2.console.aws.amazon.com/vpcconsole/home?region=us-east-2#TransitGateways:"
    );
    assert_eq!(
        transit_gateways::selected_arn(&app).as_deref(),
        Some("arn:aws:ec2:us-east-2:123456789012:transit-gateway/tgw-a")
    );
    press(&mut app, KeyCode::Down);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.contains("ec2 describe-transit-gateways"), "{line}");
    assert!(!line.contains("tgw-b"), "never the highlighted row: {line}");
}

#[tokio::test]
async fn an_aws_context_change_closes_the_gateway() {
    let mut app = entered(Ok(detail())).await;
    app.aws.config.region = "eu-west-1".into();
    assert!(transit_gateways::poll(&mut app).await);
    assert!(app.transit_gateways_state.view.is_none());
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

const TGW_A: &str = "arn:aws:ec2:us-east-2:123456789012:transit-gateway/tgw-a";

#[tokio::test]
async fn gateways_are_bookmarkable_targets_of_event_history_by_id() {
    let mut list = app();
    press(&mut list, KeyCode::Down);
    let page = entered(Ok(detail())).await;
    for (app, id) in [(&list, "tgw-b"), (&page, "tgw-a")] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.clone(),
                selected.region.as_str()
            ),
            (
                ResourceKind::TransitGateway,
                id,
                format!("{id}-name"),
                "us-east-2"
            ),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [id], "EC2 calls name the ID");
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn ctrl_l_reads_what_the_gateway_attaches() {
    let list = app();
    let page = entered(Ok(detail())).await;
    for mut app in [list, page] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(selected.id, "tgw-a");
        assert!(crate::finder::State::related_available(&app));
        assert!(
            screen(&app).contains("^l related"),
            "the status bar says so"
        );
        press_ctrl(&mut app, 'l');
        assert_eq!(app.mode, Mode::ResourceFinder);
        assert_eq!(app.resource_finder.related_source.as_ref(), Some(&selected));
    }
}

#[test]
fn a_gateway_found_by_its_arn_copies_describe_transit_gateways() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(TGW_A).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws ec2 describe-transit-gateways ")
            && line.contains(r#""TransitGatewayIds":["tgw-a"]"#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn a_gateway_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(TGW_A).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::TransitGateway, "tgw-a")
    );
    let mut app = App::new_without_client("beta".into(), Some("eu-west-1".into()));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::VpcTransitGateways);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.transit_gateways_state.pending.as_deref(), Some("tgw-a"));
    let scope = transit_gateways::scope(&app);
    let state = &mut app.transit_gateways_state;
    let what = "Transit gateways read";
    state
        .drive(&scope, what, async {
            Ok(vec![gateway("tgw-b"), gateway("tgw-a")])
        })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<transit_gateways::Tables>(&mut app);
    let view = app.transit_gateways_state.view.as_ref().expect("its page");
    assert_eq!(view.source.transit_gateway_id, "tgw-a");
    assert_eq!(
        app.transit_gateways_state.list.rows.items.len(),
        1,
        "only its row"
    );
}
