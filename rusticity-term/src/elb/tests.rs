//! App-level tests for Load balancers and Target groups. Completions are
//! injected through the real poll path; no test makes an AWS request.
use super::*;
use crate::app::Service;
use crate::common::CyclicEnum;
use crate::keymap::{handle_key, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::elb::{
    HealthCheck, Listener, ListenerRule, LoadBalancer, LoadBalancerDetail, Metric, ResourceRoute,
    SecurityGroup, Target, TargetGroup, TargetGroupDetail, ZoneMapping,
};
use rusticity_core::finder::{Resource, ResourceKind};

const LB: &str =
    "arn:aws:elasticloadbalancing:us-east-2:123456789012:loadbalancer/app/web/50dc6c495c0c9188";
const NLB: &str =
    "arn:aws:elasticloadbalancing:us-east-2:123456789012:loadbalancer/net/edge/7a1b2c3d4e5f6a7b";
const TG: &str =
    "arn:aws:elasticloadbalancing:us-east-2:123456789012:targetgroup/web-tg/73e2d6bc24d8a067";
const IP_TG: &str =
    "arn:aws:elasticloadbalancing:us-east-2:123456789012:targetgroup/ip-tg/1a2b3c4d5e6f7a8b";

fn lb(name: &str, arn: &str, lb_type: &str) -> LoadBalancer {
    LoadBalancer {
        name: name.into(),
        arn: arn.into(),
        lb_type: lb_type.into(),
        state: "active".into(),
        dns_name: format!("{name}.list-snapshot.example"),
        ..Default::default()
    }
}

fn tg(name: &str, arn: &str, target_type: &str) -> TargetGroup {
    TargetGroup {
        name: name.into(),
        arn: arn.into(),
        target_type: target_type.into(),
        protocol: "HTTP".into(),
        port: Some(80),
        load_balancer_arns: vec![LB.into()],
        ..Default::default()
    }
}

fn app(service: Service) -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.load_balancers_state.list.rows.items =
        vec![lb("web", LB, "application"), lb("edge", NLB, "network")].into();
    let scope = ReadScope::from_app(&app, "elb:load-balancers");
    app.load_balancers_state.inventory.mark_loaded(scope);
    app.target_groups_state.list.rows.items =
        vec![tg("web-tg", TG, "instance"), tg("ip-tg", IP_TG, "ip")].into();
    let scope = ReadScope::from_app(&app, "elb:target-groups");
    app.target_groups_state.inventory.mark_loaded(scope);
    // Both lists sort by Name, so `web` and `web-tg` are second; select them.
    select(&mut app.load_balancers_state.list, |l| l.name == "web");
    select(&mut app.target_groups_state.list, |t| t.name == "web-tg");
    app
}

fn select<T>(list: &mut crate::spec_table::Table<T>, row: impl Fn(&T) -> bool) {
    list.rows.selected = list.filtered().iter().position(|r| row(r)).unwrap();
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(220, 60)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

fn lb_detail() -> LoadBalancerDetail {
    LoadBalancerDetail {
        load_balancer: LoadBalancer {
            scheme: "internet-facing".into(),
            vpc_id: "vpc-1".into(),
            ip_address_type: "ipv4".into(),
            hosted_zone: "Z35SXDOTRQ7X7K".into(),
            state_reason: "Provisioning".into(),
            customer_owned_ipv4_pool: "ipv4pool-coip-1".into(),
            enforce_inbound_rules_on_private_link: "on".into(),
            ipv6_source_nat_prefix: "off".into(),
            dns_name: "web-1.us-east-2.elb.amazonaws.com".into(),
            zones: vec![ZoneMapping {
                zone: "us-east-2a".into(),
                subnet_id: "subnet-a".into(),
                allocation_ids: vec!["eipalloc-1".into()],
                outpost_id: "op-1".into(),
                ..Default::default()
            }],
            ..lb("web", LB, "application")
        },
        listeners: Ok(vec![Listener {
            arn: "listener-arn".into(),
            protocol: "HTTP".into(),
            port: Some(80),
            default_action: "Forward to target group: web-tg (100%)".into(),
            rules: Some(2),
            alpn_policy: vec!["HTTP2Only".into()],
            ..Default::default()
        }]),
        rules: Ok(vec![ListenerRule {
            listener: "HTTP:80".into(),
            listener_arn: "listener-arn".into(),
            priority: "10".into(),
            conditions: vec!["Path Pattern is /api/*".into()],
            actions: vec!["Return fixed response: 404".into()],
            arn: "rule-arn".into(),
            tags: vec![("env".into(), "prod".into())],
        }]),
        resource_map: Ok(vec![ResourceRoute {
            listener: "HTTP:80".into(),
            rule: "Default".into(),
            target_group: "web-tg".into(),
            target_group_arn: TG.into(),
            targets: Some(2),
            healthy: Some(1),
            unhealthy: Some(1),
        }]),
        security_groups: Ok(vec![SecurityGroup {
            id: "sg-1".into(),
            name: "web-sg".into(),
            description: "web ingress".into(),
        }]),
        monitoring: Ok(vec![Metric {
            name: "RequestCount",
            unit: "Count",
            points: vec![(0, 1.0)],
        }]),
        attributes: Ok(vec![
            ("deletion_protection.enabled".into(), "false".into()),
            ("idle_timeout.timeout_seconds".into(), "60".into()),
        ]),
        tags: Ok(vec![("team".into(), "web".into())]),
    }
}

fn target(id: &str, state: &str) -> Target {
    Target {
        id: id.into(),
        port: Some(80),
        state: state.into(),
        ..Default::default()
    }
}

fn tg_detail() -> TargetGroupDetail {
    TargetGroupDetail {
        target_group: TargetGroup {
            vpc_id: "vpc-1".into(),
            protocol_version: "HTTP1".into(),
            target_control_port: Some(8443),
            health_check: HealthCheck {
                protocol: "HTTP".into(),
                path: "/health".into(),
                port: "traffic-port".into(),
                healthy_threshold: Some(5),
                unhealthy_threshold: Some(2),
                timeout_seconds: Some(5),
                interval_seconds: Some(30),
                success_codes: "200".into(),
                ..Default::default()
            },
            ..tg("web-tg", TG, "instance")
        },
        targets: Ok(vec![
            Target {
                name: "web-1".into(),
                health_check_port: "8080".into(),
                ..target("i-0123456789abcdef0", "healthy")
            },
            Target {
                description: "Health checks failed".into(),
                ..target("i-0fffffffffffffff0", "unhealthy")
            },
        ]),
        monitoring: Ok(vec![]),
        attributes: Ok(vec![(
            "load_balancing.algorithm.type".into(),
            "round_robin".into(),
        )]),
        tags: Ok(vec![]),
    }
}

async fn finish_lb(app: &mut App, result: Result<LoadBalancerDetail, String>) {
    let view = app.load_balancers_state.view.as_mut().unwrap();
    assert!(view.read.read.start(async move { result.map(Box::new) }));
    tokio::task::yield_now().await;
    assert!(load_balancers::poll(app).await);
}

async fn finish_tg(app: &mut App, result: Result<TargetGroupDetail, String>) {
    let view = app.target_groups_state.view.as_mut().unwrap();
    assert!(view.read.read.start(async move { result.map(Box::new) }));
    tokio::task::yield_now().await;
    assert!(target_groups::poll(app).await);
}

fn goto_lb(app: &mut App, tab: load_balancers::Tab) {
    while app.load_balancers_state.view.as_ref().unwrap().tab != tab {
        press(app, KeyCode::Tab);
    }
}

fn goto_tg(app: &mut App, tab: target_groups::Tab) {
    while app.target_groups_state.view.as_ref().unwrap().tab != tab {
        press(app, KeyCode::Tab);
    }
}

async fn entered_lb() -> App {
    let mut app = app(Service::Ec2LoadBalancers);
    press(&mut app, KeyCode::Enter);
    finish_lb(&mut app, Ok(lb_detail())).await;
    app
}

/// The load balancers list read finishes with `rows`, as the poll takes it.
async fn list_in(app: &mut App, rows: Vec<LoadBalancer>) {
    let scope = ReadScope::from_app(app, "elb:load-balancers");
    let state = &mut app.load_balancers_state;
    let what = "Load balancers read failed";
    assert!(
        state
            .inventory
            .drive(
                &mut state.list.rows,
                &scope,
                what,
                || async move { Ok(rows) }
            )
            .await
    );
    tokio::task::yield_now().await;
    state
        .inventory
        .drive(&mut state.list.rows, &scope, what, std::future::pending)
        .await;
    assert!(state.inventory.status().is_ready());
}

/// Open `arn` as the finder, a bookmark or Resource Explorer does.
async fn open_arn(arn: &str) -> App {
    let target = Resource::from_arn(arn).unwrap();
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::Ec2LoadBalancers);
    app
}

async fn entered_tg() -> App {
    let mut app = app(Service::Ec2TargetGroups);
    press(&mut app, KeyCode::Enter);
    finish_tg(&mut app, Ok(tg_detail())).await;
    app
}

#[test]
fn both_services_are_in_the_picker_under_ec2() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("EC2 › Load balancers"), at("EC2 › Instances") + 1);
    assert_eq!(at("EC2 › Target groups"), at("EC2 › Instances") + 2);
    assert_eq!(Service::Ec2LoadBalancers.name(), "EC2 › Load balancers");
    assert_eq!(Service::Ec2TargetGroups.name(), "EC2 › Target groups");
}

#[test]
fn tabs_follow_console_names_and_order() {
    let names = |lb_type| -> Vec<&str> {
        load_balancers::Tab::ALL
            .iter()
            .map(|t| t.name(lb_type))
            .collect()
    };
    assert_eq!(
        names("application"),
        [
            "Listeners and rules",
            "Listener rules",
            "Network mapping",
            "Resource map",
            "Security",
            "Monitoring",
            "Attributes",
            "Tags",
        ]
    );
    assert_eq!(names("network")[0], "Listeners");
    let tg: Vec<_> = target_groups::Tab::ALL.iter().map(|t| t.name()).collect();
    assert_eq!(
        tg,
        [
            "Targets",
            "Monitoring",
            "Health checks",
            "Attributes",
            "Tags"
        ]
    );
}

#[tokio::test]
async fn the_list_never_claims_empty_before_success_and_refresh_clears_it() {
    let mut app = app(Service::Ec2LoadBalancers);
    let text = screen(&app);
    assert!(text.contains("Load balancers (2)") && text.contains("web"));
    for header in [
        "Name",
        "DNS name",
        "State",
        "VPC ID",
        "Availability Zones",
        "Type",
        "Date created",
    ] {
        assert!(text.contains(header), "{header}");
    }
    ctrl(&mut app, 'r');
    assert!(app.load_balancers_state.list.rows.items.is_empty());
    assert!(matches!(
        app.load_balancers_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let text = screen(&app);
    assert!(!text.contains("No load balancers") && !text.contains("list-snapshot"));
}

#[test]
fn enter_opens_the_exact_filtered_row_and_queues_its_read() {
    let mut app = app(Service::Ec2LoadBalancers);
    app.load_balancers_state.list.rows.filter = "edge".into();
    app.load_balancers_state.list.rows.reset();
    press(&mut app, KeyCode::Enter);
    let view = app.load_balancers_state.view.as_ref().unwrap();
    assert_eq!(view.source.arn, NLB);
    assert!(view.read.is_busy());
    assert_eq!(
        app.load_balancers_state.list.rows.filter, "edge",
        "list kept"
    );
    assert_eq!(app.breadcrumbs(), "EC2 > Load balancers > edge");
    assert!(
        screen(&app).contains("Listeners ⋮ Listener rules ⋮ Network mapping"),
        "NLB tab name"
    );
}

#[tokio::test]
async fn details_show_only_identity_until_the_fresh_read() {
    let mut app = app(Service::Ec2LoadBalancers);
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    // The ARN is too long for its column, so it goes on the row below.
    let (head, tail) = LB.split_at(LB.find(":123456789012:").unwrap() + 1);
    assert!(text.contains("Details") && text.contains(head), "{text}");
    assert!(text.contains(tail), "{text}");
    assert!(text.contains("Loading…") && !text.contains("list-snapshot"));
    finish_lb(&mut app, Ok(lb_detail())).await;
    let text = screen(&app);
    for expected in [
        "Load balancer type: Application",
        "Status: Active",
        "Scheme: Internet-facing",
        "Load balancer IP address type: IPv4",
        "Hosted zone: Z35SXDOTRQ7X7K",
        "Availability Zones: subnet-a (us-east-2a)",
        "DNS name: web-1.us-east-2.elb.amazonaws.com",
    ] {
        assert!(text.contains(expected), "{expected}");
    }
}

#[tokio::test]
async fn every_load_balancer_tab_renders_its_data() {
    use load_balancers::Tab;
    let mut app = entered_lb().await;
    let text = screen(&app);
    assert!(text.contains("Listeners (1)") && text.contains("Forward to target group: web-tg"));
    assert!(text.contains("2 rules") && text.contains("HTTP2Only"));
    assert!(text.contains("State reason: Provisioning"), "{text}");
    assert!(text.contains("Customer-owned IPv4 pool: ipv4pool-coip-1"));
    goto_lb(&mut app, Tab::Rules);
    let text = screen(&app);
    assert!(text.contains("Listener rules (1)") && text.contains("Path Pattern is /api/*"));
    assert!(text.contains("Return fixed response: 404") && text.contains("env=prod"));
    goto_lb(&mut app, Tab::NetworkMapping);
    let text = screen(&app);
    assert!(text.contains("Network mapping") && text.contains("Mappings (1)"));
    assert!(text.contains("subnet-a") && text.contains("eipalloc-1") && text.contains("op-1"));
    assert!(text.contains("Enable prefix for IPv6 source NAT: Off"));
    goto_lb(&mut app, Tab::ResourceMap);
    let text = screen(&app);
    assert!(text.contains("Resource map (1)") && text.contains("web-tg"));
    goto_lb(&mut app, Tab::Security);
    let text = screen(&app);
    assert!(text.contains("web ingress"));
    assert!(text.contains("Enforce inbound rules on PrivateLink traffic: On"));
    goto_lb(&mut app, Tab::Monitoring);
    assert!(screen(&app).contains("RequestCount (Count)"));
    goto_lb(&mut app, Tab::Attributes);
    let text = screen(&app);
    assert!(text.contains("Deletion protection: Off"));
    assert!(text.contains("Connection idle timeout: 60 seconds"));
    goto_lb(&mut app, Tab::Tags);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"));
    assert!(text.contains("Status: Active"), "the Details pane stays");
}

#[tokio::test]
async fn a_failed_section_fails_only_its_tab() {
    use load_balancers::Tab;
    let mut app = app(Service::Ec2LoadBalancers);
    press(&mut app, KeyCode::Enter);
    let mut d = lb_detail();
    d.security_groups = Err("Security groups unavailable: UnauthorizedOperation".into());
    finish_lb(&mut app, Ok(d)).await;
    goto_lb(&mut app, Tab::Security);
    let text = screen(&app);
    assert!(text.contains("UnauthorizedOperation") && !text.contains("web ingress"));
    goto_lb(&mut app, Tab::Tags);
    assert!(screen(&app).contains("team"));
}

#[tokio::test]
async fn refresh_clears_everything_and_a_failure_never_restores_it() {
    use load_balancers::Tab;
    let mut app = entered_lb().await;
    goto_lb(&mut app, Tab::Tags);
    ctrl(&mut app, 'r');
    let view = app.load_balancers_state.view.as_ref().unwrap();
    assert!(view.read.is_busy() && view.read.detail().is_none());
    assert!(view.tags.rows.items.is_empty() && view.listeners.rows.items.is_empty());
    assert_eq!(view.tab, Tab::Tags, "tab survives");
    assert!(!screen(&app).contains("team"));
    finish_lb(&mut app, Err("AccessDenied: DescribeLoadBalancers".into())).await;
    let text = screen(&app);
    assert!(text.contains("AccessDenied") && !text.contains("team"));
    assert!(text.contains("Status: unavailable"));
}

#[tokio::test]
async fn aws_context_change_closes_the_page() {
    let mut app = app(Service::Ec2LoadBalancers);
    press(&mut app, KeyCode::Enter);
    app.aws.config.region = "eu-west-1".into();
    assert!(load_balancers::poll(&mut app).await);
    assert!(app.load_balancers_state.view.is_none());
}

#[tokio::test]
async fn esc_cancels_a_running_read_then_returns_to_the_list() {
    let mut app = app(Service::Ec2LoadBalancers);
    press(&mut app, KeyCode::Enter);
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let view = app.load_balancers_state.view.as_mut().unwrap();
    assert!(view.read.read.start(async move {
        let _keep = tx;
        std::future::pending::<Result<Box<LoadBalancerDetail>, String>>().await
    }));
    press(&mut app, KeyCode::Esc);
    let view = app.load_balancers_state.view.as_ref().unwrap();
    assert!(!view.read.is_busy() && view.read.error().unwrap().contains("Cancelled"));
    tokio::task::yield_now().await;
    assert!(rx.await.is_err(), "the read task was aborted");
    press(&mut app, KeyCode::Esc);
    assert!(app.load_balancers_state.view.is_none());
    assert_eq!(app.breadcrumbs(), "EC2 > Load balancers");
}

#[tokio::test]
async fn copy_console_and_cli_follow_the_current_view() {
    use load_balancers::Tab;
    let mut app = app(Service::Ec2LoadBalancers);
    assert!(app
        .get_console_url()
        .ends_with("/ec2/home?region=us-east-2#LoadBalancers:"));
    let command = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        command.starts_with("aws elbv2 describe-load-balancers "),
        "{command}"
    );
    press(&mut app, KeyCode::Enter);
    finish_lb(&mut app, Ok(lb_detail())).await;
    assert!(app
        .get_console_url()
        .contains("#LoadBalancer:loadBalancerArn=arn"));
    let buffer = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 4, 1));
    press(&mut app, KeyCode::Char('y'));
    let mut copied = None;
    assert!(app.clipboard.complete_with(&buffer, |text| {
        copied = Some(text);
        Ok(())
    }));
    assert_eq!(copied.as_deref(), Some(LB));
    goto_lb(&mut app, Tab::Rules);
    let command = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        command.starts_with("aws elbv2 describe-rules ") && command.contains("listener-arn"),
        "{command}"
    );
    for (tab, operation) in [
        (Tab::Listeners, "aws elbv2 describe-listeners "),
        (Tab::NetworkMapping, "aws elbv2 describe-load-balancers "),
        (Tab::ResourceMap, "aws elbv2 describe-target-groups "),
        (
            Tab::Attributes,
            "aws elbv2 describe-load-balancer-attributes ",
        ),
        (Tab::Tags, "aws elbv2 describe-tags "),
    ] {
        goto_lb(&mut app, tab);
        let command = crate::cli_command::invocation(&app).unwrap().display;
        assert!(
            command.starts_with(operation) && command.contains(LB),
            "{command}"
        );
    }
}

#[tokio::test]
async fn preferences_route_to_the_tab_table_and_panes_are_read_only() {
    use crate::preferences::bindings::model_for;
    use load_balancers::Tab;
    let mut app = entered_lb().await;
    for (tab, count) in [
        (Tab::Listeners, 11),
        (Tab::Rules, 6),
        (Tab::NetworkMapping, 8),
        (Tab::ResourceMap, 6),
        (Tab::Security, 3),
        (Tab::Monitoring, 0),
        (Tab::Attributes, 0),
        (Tab::Tags, 2),
    ] {
        goto_lb(&mut app, tab);
        let model = model_for(&app, Service::Ec2LoadBalancers);
        assert_eq!(model.column_count(), count, "{tab:?}");
        press(&mut app, KeyCode::Char('p'));
        let expected = if count == 0 {
            Mode::Normal
        } else {
            Mode::ColumnSelector
        };
        assert_eq!(app.mode, expected, "{tab:?}");
        app.mode = Mode::Normal;
    }
}

#[tokio::test]
async fn the_sort_chooser_orders_a_detail_table() {
    let mut app = app(Service::Ec2LoadBalancers);
    press(&mut app, KeyCode::Enter);
    let mut d = lb_detail();
    d.tags = Ok(vec![("b".into(), "2".into()), ("a".into(), "1".into())]);
    finish_lb(&mut app, Ok(d)).await;
    goto_lb(&mut app, load_balancers::Tab::Tags);
    let keys = |app: &App| -> Vec<String> {
        let view = app.load_balancers_state.view.as_ref().unwrap();
        view.tags.filtered().iter().map(|t| t.key.clone()).collect()
    };
    assert_eq!(keys(&app), ["a", "b"], "Key, ascending, by default");
    crate::sort_tests::sort_by(&mut app, "Key");
    assert_eq!(keys(&app), ["b", "a"]);
}

#[tokio::test]
async fn target_groups_list_then_targets_with_health_and_counts() {
    use target_groups::Tab;
    let mut app = app(Service::Ec2TargetGroups);
    app.target_groups_state.list.rows.items[1]
        .load_balancer_arns
        .clear();
    let text = screen(&app);
    assert!(text.contains("Target groups (2)") && text.contains("Instance"));
    for header in [
        "Name",
        "ARN",
        "Port",
        "Protocol",
        "Target type",
        "Load balancer",
        "VPC ID",
    ] {
        assert!(text.contains(header), "{header}");
    }
    assert!(text.contains("None associated"));
    assert_eq!(
        target_groups::load_balancer_names(&[LB.into(), NLB.into()]),
        "web, edge"
    );
    let mut app = entered_tg().await;
    let text = screen(&app);
    for expected in [
        "Target type: Instance",
        "Protocol : Port: HTTP: 80",
        "Target control port: 8443",
        "Target group ARN: arn:aws:elasticloadbalancing:us-east-2:123456789012:targetgroup/web-tg/",
        "Health check port",
        "8080",
        "Total targets: 2",
        "Healthy: 1",
        "Unhealthy: 1",
        "Registered targets (2)",
        "Instance ID",
        "web-1",
        "Health checks failed",
    ] {
        assert!(text.contains(expected), "{expected}");
    }
    goto_tg(&mut app, Tab::HealthChecks);
    let text = screen(&app);
    assert!(text.contains("Port: Traffic port"));
    assert!(text.contains("Healthy threshold: 5 consecutive health check successes"));
    goto_tg(&mut app, Tab::Attributes);
    assert!(screen(&app).contains("Load balancing algorithm: Round robin"));
    goto_tg(&mut app, Tab::Tags);
    assert!(screen(&app).contains("No tags are associated with this target group."));
    let command = crate::cli_command::invocation(&app).unwrap().display;
    assert!(command.starts_with("aws elbv2 describe-tags ") && command.contains(TG));
}

#[tokio::test]
async fn ip_targets_are_headed_by_ip_address() {
    let mut app = app(Service::Ec2TargetGroups);
    app.target_groups_state.list.rows.filter = "ip-tg".into();
    app.target_groups_state.list.rows.reset();
    press(&mut app, KeyCode::Enter);
    let mut d = tg_detail();
    d.target_group = tg("ip-tg", IP_TG, "ip");
    d.targets = Ok(vec![target("10.0.0.5", "initial")]);
    finish_tg(&mut app, Ok(d)).await;
    let text = screen(&app);
    assert!(text.contains("IP address") && !text.contains("Instance ID"));
    assert!(text.contains("10.0.0.5") && text.contains("Initial"));
}

#[tokio::test]
async fn failed_targets_show_unavailable_counts_not_zero() {
    let mut app = app(Service::Ec2TargetGroups);
    press(&mut app, KeyCode::Enter);
    let mut d = tg_detail();
    d.targets = Err("Targets unavailable: AccessDenied".into());
    finish_tg(&mut app, Ok(d)).await;
    let text = screen(&app);
    assert!(text.contains("Total targets: Unavailable") && text.contains("AccessDenied"));
    assert!(!text.contains("web-1"));
}

#[test]
fn attributes_use_console_labels_then_raw_keys() {
    let fields = attribute_fields(&[
        ("zz.unknown".into(), "x".into()),
        ("routing.http2.enabled".into(), "true".into()),
        ("deletion_protection.enabled".into(), "false".into()),
        ("access_logs.s3.bucket".into(), String::new()),
    ]);
    let labels: Vec<_> = fields.iter().map(|(l, v)| format!("{l}: {v}")).collect();
    assert_eq!(
        labels,
        [
            "Deletion protection: Off",
            "HTTP/2: On",
            "access_logs.s3.bucket: -",
            "zz.unknown: x",
        ]
    );
}

#[tokio::test]
async fn the_tab_shows_a_spinner_while_its_read_runs() {
    use crate::app::Tab as AppTab;
    use crate::tab_runtime::{self, TabId};
    let mut app = app(Service::Ec2LoadBalancers);
    for _ in 0..2 {
        app.tabs.push(AppTab {
            id: TabId::new(),
            service: Service::Ec2LoadBalancers,
            title: "EC2 › Load balancers".into(),
            breadcrumb: "EC2 › Load balancers".into(),
        });
    }
    app.current_tab = 0;
    tab_runtime::sync_active(&mut app);
    // A fresh tab starts blank and queues its own read.
    app.current_tab = 1;
    tab_runtime::sync_active(&mut app);
    assert!(app.load_balancers_state.list.rows.items.is_empty());
    assert!(matches!(
        app.load_balancers_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let tabs: String = screen(&app).chars().skip(220).take(220).collect();
    // The frame follows elapsed time, so any spinner frame will do.
    assert!(
        crate::ui::SPINNER_FRAMES.iter().any(|frame| {
            tabs.contains(&format!(
                "EC2 › Load balancers ✓ ⋮ EC2 › Load balancers {frame}"
            ))
        }),
        "{}",
        tabs.trim_end()
    );
}

#[tokio::test]
async fn a_load_balancer_arn_opens_its_page_once_the_list_is_in() {
    let mut app = open_arn(NLB).await;
    assert!(
        app.load_balancers_state.view.is_none(),
        "not before the list"
    );
    list_in(
        &mut app,
        vec![lb("web", LB, "application"), lb("edge", NLB, "network")],
    )
    .await;
    load_balancers::open_pending(&mut app);
    let view = app.load_balancers_state.view.as_ref().expect("its page");
    assert_eq!(view.source.arn, NLB);
    assert_eq!(
        app.load_balancers_state.list.rows.items.len(),
        1,
        "only its row"
    );
    assert_eq!(app.breadcrumbs(), "EC2 > Load balancers > edge");
    // Opened once: a later list read opens nothing on its own.
    load_balancers::open_pending(&mut app);
    assert_eq!(
        app.load_balancers_state.view.as_ref().unwrap().source.arn,
        NLB
    );
}

#[tokio::test]
async fn a_load_balancer_that_is_gone_fails_the_list_and_says_so() {
    let mut app = open_arn(NLB).await;
    list_in(&mut app, vec![lb("web", LB, "application")]).await;
    load_balancers::open_pending(&mut app);
    assert!(app.load_balancers_state.view.is_none());
    assert_eq!(app.load_balancers_state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("Resource not found or not accessible") && !text.contains("list-snapshot"),
        "{text}"
    );
}

#[tokio::test]
async fn load_balancers_are_bookmarkable_targets_of_event_history_and_config() {
    let list = app(Service::Ec2LoadBalancers);
    let page = entered_lb().await;
    for app in [&list, &page] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::LoadBalancer, LB, "web", "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (label, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(label, "Load balancer web");
        assert_eq!(names, [LB], "ELB calls take the ARN");
        assert_eq!(region, "us-east-2");
        assert!(
            crate::config_timeline::available(app),
            "Config records them"
        );
    }
}

#[tokio::test]
async fn ctrl_l_reads_what_the_load_balancer_uses() {
    // Boxed: the app is large, and a test future holding two overflows the
    // stack.
    let list = Box::new(app(Service::Ec2LoadBalancers));
    let page = Box::new(Box::pin(entered_lb()).await);
    for mut app in [list, page] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(selected.id, LB, "the entered page, else the selected row");
        assert!(crate::finder::State::related_available(&app));
        assert!(
            screen(&app).contains("^l related"),
            "the status bar says so"
        );
        ctrl(&mut app, 'l');
        assert_eq!(app.mode, Mode::ResourceFinder);
        assert_eq!(app.resource_finder.related_source.as_ref(), Some(&selected));
    }
}

/// The target groups list read finishes with `rows`, as the poll takes it.
async fn target_groups_in(app: &mut App, rows: Vec<TargetGroup>) {
    let scope = ReadScope::from_app(app, "elb:target-groups");
    let state = &mut app.target_groups_state;
    let what = "Target groups read failed";
    let start = || async move { Ok(rows) };
    assert!(
        state
            .inventory
            .drive(&mut state.list.rows, &scope, what, start)
            .await
    );
    tokio::task::yield_now().await;
    let pending = std::future::pending;
    state
        .inventory
        .drive(&mut state.list.rows, &scope, what, pending)
        .await;
    assert!(state.inventory.status().is_ready());
}

#[tokio::test]
async fn a_target_group_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(IP_TG).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str(), target.name.as_str()),
        (ResourceKind::TargetGroup, IP_TG, "ip-tg")
    );
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::Ec2TargetGroups);
    let rows = vec![tg("web-tg", TG, "instance"), tg("ip-tg", IP_TG, "ip")];
    target_groups_in(&mut app, rows).await;
    target_groups::open_pending(&mut app);
    let view = app.target_groups_state.view.as_ref().expect("its page");
    assert_eq!(view.source.arn, IP_TG);
    let rows = app.target_groups_state.list.rows.items.len();
    assert_eq!(rows, 1, "only its row");
    assert_eq!(app.breadcrumbs(), "EC2 > Target groups > ip-tg");
}

#[tokio::test]
async fn a_target_group_that_is_gone_fails_the_list_and_says_so() {
    let target = Resource::from_arn(IP_TG).unwrap();
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    target_groups_in(&mut app, vec![tg("web-tg", TG, "instance")]).await;
    target_groups::open_pending(&mut app);
    assert!(app.target_groups_state.view.is_none());
    let status = app.target_groups_state.load_status();
    assert_eq!(status, ReadStatus::Failed);
    let text = screen(&app);
    let gone = text.contains("Resource not found or not accessible");
    assert!(gone, "{text}");
}

#[tokio::test]
async fn target_groups_are_bookmarkable_targets_of_event_history_and_config() {
    // Boxed: the app is large, and a test future holding two overflows the
    // stack.
    let list = Box::new(app(Service::Ec2TargetGroups));
    let page = Box::new(Box::pin(entered_tg()).await);
    for app in [list, page] {
        let selected = crate::finder::related::selected(&app).unwrap();
        let found = (
            selected.kind,
            selected.id.as_str(),
            selected.name.as_str(),
            selected.region.as_str(),
        );
        let expected = (ResourceKind::TargetGroup, TG, "web-tg", "us-east-2");
        assert_eq!(found, expected, "the entered page, else the selected row");
        assert!(crate::bookmarks::available(&app));
        let (label, names, region) = crate::cloudtrail::history::target(&app).unwrap();
        assert_eq!(label, "Target group web-tg");
        assert_eq!(names, [TG], "ELB calls take the ARN");
        assert_eq!(region, "us-east-2");
        let recorded = crate::config_timeline::available(&app);
        assert!(recorded, "Config records them");
    }
}

#[test]
fn the_list_opens_on_the_console_columns_and_keeps_the_rest_for_preferences() {
    let app = app(Service::Ec2LoadBalancers);
    let text = screen(&app);
    assert!(
        text.contains("Date created") && !text.contains("Scheme"),
        "{text}"
    );
    let all: Vec<_> = load_balancers::LIST_COLUMNS.iter().map(|c| c.0).collect();
    assert_eq!(
        &all[7..],
        [
            "Scheme",
            "IP address type",
            "Security groups",
            "Hosted zone",
            "ARN"
        ]
    );
}

#[test]
fn the_target_group_list_keeps_new_columns_for_preferences() {
    let app = app(Service::Ec2TargetGroups);
    let text = screen(&app);
    assert!(
        text.contains("VPC ID") && !text.contains("Protocol version"),
        "{text}"
    );
    let all: Vec<_> = target_groups::LIST_COLUMNS.iter().map(|c| c.0).collect();
    assert_eq!(&all[7..], ["Protocol version", "IP address type"]);
}
