//! App-level tests for VPC › Elastic IPs and one address: its Summary and
//! Tags. Reads are injected; no test makes an AWS request.
use super::elastic_ips;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crate::preferences::bindings;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::vpc::{ElasticIp, ElasticIpDetail};

fn address(ip: &str, id: &str, name: &str, instance: &str) -> ElasticIp {
    let associated = !instance.is_empty();
    ElasticIp {
        name: name.into(),
        public_ip: ip.into(),
        allocation_id: id.into(),
        instance_id: instance.into(),
        private_ip: if associated {
            "10.0.1.5".into()
        } else {
            String::new()
        },
        association_id: if associated {
            "eipassoc-1".into()
        } else {
            String::new()
        },
        network_interface_owner_id: if associated {
            "123456789012".into()
        } else {
            String::new()
        },
        network_border_group: "us-east-2".into(),
        arn: format!("arn:aws:ec2:us-east-2:123456789012:elastic-ip/{id}"),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::VpcElasticIps;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.elastic_ips_state.list.rows.items = vec![
        address("203.0.113.9", "eipalloc-c", "spare", ""),
        ElasticIp {
            reverse_dns: "web.example.com.".into(),
            ..address("198.51.100.10", "eipalloc-b", "web-ip", "i-1")
        },
        address("198.51.100.9", "eipalloc-a", "batch-ip", ""),
    ]
    .into();
    elastic_ips::mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(260, 40)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

fn ips(app: &App) -> Vec<String> {
    app.elastic_ips_state
        .list
        .filtered()
        .iter()
        .map(|a| a.public_ip.clone())
        .collect()
}

#[test]
fn the_list_follows_internet_gateways_in_the_picker() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("VPC › Elastic IPs"), at("VPC › Internet gateways") + 1);
    assert_eq!(at("VPC › NAT gateways"), at("VPC › Elastic IPs") + 1);
    assert_eq!(Service::VpcElasticIps.name(), "VPC › Elastic IPs");
}

#[test]
fn addresses_show_association_and_reverse_dns_in_address_order() {
    let app = app();
    let columns: Vec<_> = bindings::model_for(&app, Service::VpcElasticIps)
        .columns()
        .map(|c| c.id.to_string())
        .collect();
    assert_eq!(
        columns,
        [
            "Name",
            "Allocated IPv4 address",
            "Type",
            "Allocation ID",
            "Reverse DNS record",
            "Associated instance ID",
            "Private IP address",
            "Association ID",
            "Network interface owner account ID",
            "Network border group",
        ],
        "the console columns, in console order, and no Name"
    );
    let text = screen(&app);
    assert!(text.contains("Elastic IP addresses (3)"), "{text}");
    assert!(text.contains("Allocated IPv4 address ↑"));
    for cell in [
        "eipalloc-b",
        "web.example.com.",
        "i-1",
        "10.0.1.5",
        "eipassoc-1",
        "123456789012",
        "us-east-2",
    ] {
        assert!(text.contains(cell), "{cell}");
    }
    assert_eq!(
        ips(&app),
        ["198.51.100.9", "198.51.100.10", "203.0.113.9"],
        "addresses sort by value, not as text"
    );
}

#[test]
fn an_unavailable_reverse_dns_read_is_marked_as_such() {
    let mut app = app();
    for row in &mut app.elastic_ips_state.list.rows.items {
        row.reverse_dns = "Unavailable".into();
    }
    assert!(screen(&app).contains("Unavailable"));
    assert_eq!(
        super::list::style("Unavailable").fg,
        Some(ratatui::style::Color::Yellow)
    );
}

#[test]
fn the_filter_matches_the_name_tag() {
    let mut app = app();
    app.handle_action(Action::StartFilter);
    for c in "web-ip".chars() {
        app.handle_action(Action::FilterInput(c));
    }
    assert_eq!(ips(&app), ["198.51.100.10"]);
}

#[test]
fn right_expands_the_row_with_every_column() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Right);
    assert_eq!(app.elastic_ips_state.list.rows.expanded_item, Some(1));
    let text = screen(&app);
    assert!(
        text.contains("Reverse DNS record: web.example.com."),
        "{text}"
    );
    assert!(text.contains("Association ID: eipassoc-1"));
}

/// What the page read of `eipalloc-b` returns.
fn detail() -> ElasticIpDetail {
    ElasticIpDetail {
        address: ElasticIp {
            reverse_dns: "web.example.com.".into(),
            network_interface_id: "eni-1".into(),
            scope: "vpc".into(),
            address_pool: "amazon".into(),
            ..address("198.51.100.10", "eipalloc-b", "web-ip", "i-1")
        },
        tags: vec![
            ("Name".into(), "web-ip".into()),
            ("team".into(), "web".into()),
        ],
        public_dns: Ok("ec2-198-51-100-10.us-east-2.compute.amazonaws.com".into()),
        nat_gateway_id: Err("EC2 DescribeNatGateways: denied".into()),
    }
}

/// The page of `eipalloc-b`, its read finished with `result`.
async fn entered(result: Result<ElasticIpDetail, String>) -> App {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "vpc:elastic-ip:eipalloc-b");
    let view = app.elastic_ips_state.view.as_mut().unwrap();
    let (started, _) = view
        .read
        .drive(&scope, "Elastic IP address read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(elastic_ips::poll(&mut app).await);
    app
}

#[test]
fn enter_opens_the_address_and_shows_only_what_is_read() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let view = app.elastic_ips_state.view.as_ref().unwrap();
    assert_eq!(view.source.allocation_id, "eipalloc-b");
    assert_eq!(
        elastic_ips::breadcrumb(&app),
        ["VPC", "Elastic IPs", "eipalloc-b"]
    );
    let text = screen(&app);
    assert!(text.contains("Summary") && text.contains("Allocation ID: eipalloc-b"));
    assert!(
        !text.contains("i-1") && text.contains("…"),
        "the list row is not the fresh read: {text}"
    );
    assert!(text.contains("Public DNS: …") && text.contains("NAT Gateway ID: …"));
}

#[tokio::test]
async fn the_summary_and_tags_show_the_fresh_read_with_no_ribbon() {
    let app = entered(Ok(detail())).await;
    let text = screen(&app);
    for field in [
        "Allocated IPv4 address: 198.51.100.10",
        "Reverse DNS record: web.example.com.",
        "Association ID: eipassoc-1",
        "Scope: VPC",
        "Associated instance ID: i-1",
        "Private IP address: 10.0.1.5",
        "Network interface ID: eni-1",
        "Network interface owner account ID: 123456789012",
        "Public DNS: ec2-198-51-100-10.us-east-2.compute.amazonaws.com",
        "NAT Gateway ID: unavailable",
        "Address pool: Amazon",
        "Network border group: us-east-2",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(text.contains("Tags (2)") && text.contains("team"));
    // One table: no tab ribbon, and no tab hint.
    assert!(!text.contains("⇤⇥"), "{text}");
    let lines: Vec<String> = {
        let mut terminal = Terminal::new(TestBackend::new(260, 40)).unwrap();
        terminal.draw(|f| crate::ui::render(f, &app)).unwrap();
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect()
            })
            .collect()
    };
    assert!(
        !lines.iter().any(|l| l.trim() == "Tags"),
        "a ribbon line with one tab"
    );
}

#[tokio::test]
async fn the_page_has_its_own_read_time_and_the_list_keeps_its_own() {
    let mut app = entered(Ok(detail())).await;
    let list_at = app.elastic_ips_state.inventory.status().read_at().unwrap();
    let page_at = app.elastic_ips_state.load_status().read_at().unwrap();
    assert!(page_at > list_at, "the page read, not the list read");
    press(&mut app, KeyCode::Esc);
    assert!(app.elastic_ips_state.view.is_none());
    assert_eq!(app.elastic_ips_state.load_status().read_at(), Some(list_at));
}

#[tokio::test]
async fn a_failed_read_shows_its_error_and_no_tags() {
    let app = entered(Err("UnauthorizedOperation: ec2:DescribeAddresses".into())).await;
    let text = screen(&app);
    assert!(text.contains("ec2:DescribeAddresses"), "{text}");
    assert!(text.contains("Scope: unavailable"));
    assert!(!text.contains("No tags are associated"));
}

#[tokio::test]
async fn ctrl_y_y_and_ctrl_o_point_at_the_entered_address() {
    let app = entered(Ok(detail())).await;
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.contains("ec2 describe-addresses") && line.contains("eipalloc-b"),
        "{line}"
    );
    assert_eq!(
        elastic_ips::selected_arn(&app).as_deref(),
        Some("arn:aws:ec2:us-east-2:123456789012:elastic-ip/eipalloc-b")
    );
    assert!(elastic_ips::console_url(&app).ends_with("#ElasticIpDetails:AllocationId=eipalloc-b"));
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.elastic_ips_state.list.rows.items.is_empty());
    assert!(matches!(
        app.elastic_ips_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert!(!screen(&app).contains("eipalloc-a"));
    let scope = elastic_ips::scope(&app);
    let state = &mut app.elastic_ips_state;
    super::list::drive(
        &mut state.inventory,
        &mut state.list,
        &scope,
        "Elastic IP addresses read",
        async { Err(anyhow::anyhow!("UnauthorizedOperation")) },
    )
    .await;
    tokio::task::yield_now().await;
    super::list::drive(
        &mut state.inventory,
        &mut state.list,
        &scope,
        "Elastic IP addresses read",
        std::future::pending(),
    )
    .await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    assert!(state.list.rows.items.is_empty());
    let text = screen(&app);
    assert!(text.contains("UnauthorizedOperation") && !text.contains("eipalloc-a"));
}

#[test]
fn esc_cancels_a_running_read() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.elastic_ips_state.load_status(), ReadStatus::Failed);
    let error = app.elastic_ips_state.inventory.error().unwrap();
    assert!(error.contains("Cancelled"), "{error}");
    assert_eq!(app.current_service, Service::VpcElasticIps);
}

#[test]
fn a_new_tab_starts_its_own_read_in_the_background() {
    use crate::tab_runtime::{self, TabId};
    let service = Service::VpcElasticIps;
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
        "https://us-east-2.console.aws.amazon.com/vpcconsole/home?region=us-east-2#Addresses:"
    );
    assert_eq!(
        elastic_ips::selected_arn(&app).as_deref(),
        Some("arn:aws:ec2:us-east-2:123456789012:elastic-ip/eipalloc-a")
    );
    press(&mut app, KeyCode::Down);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.contains("ec2 describe-addresses"), "{line}");
    assert!(
        !line.contains("eipalloc-b"),
        "never the highlighted row: {line}"
    );
}
