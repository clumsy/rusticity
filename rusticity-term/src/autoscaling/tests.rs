//! App-level tests for EC2 › Auto Scaling groups: registration, the console
//! columns, filter, fresh-only refresh and failure, Esc, console and CLI;
//! then the group page: Details from the fresh read only, the Instance
//! management and Tags tabs, a failed read, bookmarks, Event history,
//! Config, related resources and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const ARN: &str =
    "arn:aws:autoscaling:us-east-2:123456789012:autoScalingGroup:1a2b:autoScalingGroupName/web";

fn group(name: &str) -> AutoScalingGroup {
    AutoScalingGroup {
        name: name.into(),
        arn: ARN.replace("/web", &format!("/{name}")),
        launch: format!("{name}-lt | Version $Default"),
        desired: Some(2),
        min: Some(1),
        max: Some(4),
        zones: vec!["us-east-2a".into(), "us-east-2b".into()],
        health_check_type: "EC2".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn instance(id: &str, lifecycle: &str) -> GroupInstance {
    GroupInstance {
        id: id.into(),
        instance_type: "t3.micro".into(),
        zone: "us-east-2a".into(),
        lifecycle: lifecycle.into(),
        health: "Healthy".into(),
        launch: "web-lt | Version 3".into(),
        protected: Some(false),
        zone_id: "use2-az1".into(),
        weighted_capacity: "2".into(),
    }
}

/// `web` with two instances, then `batch` being deleted, as the read
/// returns them.
fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::Ec2AutoScalingGroups;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.autoscaling_state.list.rows.items = vec![
        AutoScalingGroup {
            instances: vec![instance("i-0a", "InService"), instance("i-0b", "Pending")],
            subnets: vec!["subnet-0a".into(), "subnet-0b".into()],
            ..group("web")
        },
        AutoScalingGroup {
            launch: "batch-lc".into(),
            status: "Delete in progress".into(),
            desired: Some(0),
            min: Some(0),
            max: Some(0),
            ..group("batch")
        },
    ]
    .into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    // Tall enough for the Details pane and a tab table under it.
    let mut terminal = Terminal::new(TestBackend::new(200, 45)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn names(app: &App) -> Vec<String> {
    let list = &app.autoscaling_state.list;
    list.filtered().iter().map(|g| g.name.clone()).collect()
}

fn cell(column: &str, group: &AutoScalingGroup) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(group))
}

#[test]
fn the_list_follows_target_groups_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    let name = "EC2 › Auto Scaling groups";
    assert_eq!(at(name), at("EC2 › Target groups") + 1);
    assert_eq!(Service::Ec2AutoScalingGroups.name(), name);

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "auto scaling".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::Ec2AutoScalingGroups);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "EC2 > Auto Scaling groups");
}

#[test]
fn groups_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::Ec2AutoScalingGroups);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(
        columns,
        [
            "Name",
            "Launch template/configuration",
            "Instances",
            "Status",
            "Desired capacity",
            "Min",
            "Max",
            "Availability Zones",
            "ARN",
            "Health check type",
            "Subnets",
            "Date created",
            "Default cooldown",
            "Health check grace period",
            "Target groups",
            "Load balancers",
            "Termination policies",
            "Capacity rebalance",
            "Max instance lifetime",
            "Service-linked role",
            "Warm pool size",
            "Default instance warmup",
            "Deletion protection",
            "Desired capacity type",
        ],
        "every column, the console eight first"
    );
    assert_eq!(app.autoscaling_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["batch", "web"], "by name");
    let text = screen(&app);
    let title = text.contains("Auto Scaling groups (2)") && text.contains("Name ↑");
    assert!(title, "{text}");
    assert!(text.contains("web-lt | Version $Default") && text.contains("batch-lc"));
    assert!(!text.contains("subnet-0a"), "subnets are hidden");

    let web = &app.autoscaling_state.list.rows.items[0];
    let batch = &app.autoscaling_state.list.rows.items[1];
    for (column, group, expected) in [
        ("Instances", web, "2"),
        ("Instances", batch, "0"),
        ("Status", web, "-"),
        ("Status", batch, "Delete in progress"),
        ("Desired capacity", web, "2"),
        ("Min", web, "1"),
        ("Max", web, "4"),
        ("Availability Zones", web, "us-east-2a, us-east-2b"),
        ("Subnets", web, "subnet-0a, subnet-0b"),
        ("Subnets", batch, "-"),
    ] {
        assert_eq!(cell(column, group), expected, "{column} of {}", group.name);
    }
    let unread = AutoScalingGroup::default();
    assert_eq!(cell("Desired capacity", &unread), "-", "not read");
    assert_eq!(style("Delete in progress").fg, Some(Color::Yellow));
    assert_eq!(style("web").fg, None);
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    press(&mut app, KeyCode::Char('i'));
    for c in "delete".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert_eq!(names(&app), ["batch"]);
    app.autoscaling_state.list.rows.filter = "subnet-0b".into();
    assert_eq!(names(&app), ["web"], "hidden columns match too");
    app.autoscaling_state.list.rows.filter = "instances:2".into();
    assert_eq!(names(&app), ["web"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.autoscaling_state.list.rows.items.is_empty());
    let status = app.autoscaling_state.load_status();
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    let scope = scope(&app);
    let state = &mut app.autoscaling_state;
    let what = "Auto Scaling groups read";
    let denied = async {
        Err(anyhow::anyhow!(
            "AccessDenied: autoscaling:DescribeAutoScalingGroups"
        ))
    };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    let shown = text.contains("autoscaling:DescribeAutoScalingGroups");
    assert!(shown && !text.contains("web-lt"), "{text}");
}

#[test]
fn esc_cancels_a_running_read() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.autoscaling_state.load_status(), ReadStatus::Failed);
    let error = app.autoscaling_state.inventory.error().unwrap();
    assert!(error.contains("Cancelled"), "{error}");
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let mut app = app();
    let url =
        "https://us-east-2.console.aws.amazon.com/ec2/home?region=us-east-2#AutoScalingGroups:";
    assert_eq!(app.get_console_url(), url);
    let arn = ARN.replace("/web", "/batch");
    assert_eq!(selected_arn(&app).as_deref(), Some(arn.as_str()));
    press(&mut app, KeyCode::Down);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    let list = "aws autoscaling describe-auto-scaling-groups ";
    assert!(line.starts_with(list), "{line}");
    assert!(!line.contains("web"), "never the highlighted row: {line}");
}

/// The page read of `web`: fresh values the row does not have.
fn detail() -> AutoScalingGroup {
    AutoScalingGroup {
        instances: vec![instance("i-0a", "InService"), instance("i-0c", "Pending")],
        desired: Some(3),
        subnets: vec!["subnet-0a".into(), "subnet-0b".into()],
        target_groups: vec!["arn:aws:elasticloadbalancing:us-east-2:123456789012:targetgroup/web-tg/1".into()],
        health_check_type: "ELB".into(),
        health_check_grace: Some(300),
        default_cooldown: Some(300),
        termination_policies: vec!["OldestInstance".into(), "Default".into()],
        capacity_rebalance: Some(true),
        service_linked_role: "arn:aws:iam::123456789012:role/aws-service-role/autoscaling.amazonaws.com/AWSServiceRoleForAutoScaling".into(),
        tags: vec![rusticity_core::autoscaling::GroupTag {
            key: "team".into(),
            value: "web".into(),
            propagate: Some(true),
        }],
        desired_capacity_type: "vcpu".into(),
        predicted: Some(4),
        zone_ids: vec!["use2-az1".into(), "use2-az2".into()],
        zone_distribution: "balanced-best-effort".into(),
        zonal_shift: Some(true),
        impaired_zone_health_check: "ReplaceUnhealthy".into(),
        traffic_sources: vec!["lattice-arn".into()],
        default_warmup: Some(120),
        min_healthy: Some(90),
        max_healthy: Some(110),
        lifecycle_policy: "retain".into(),
        capacity_reservation: "capacity-reservations-first".into(),
        scale_in_protected: Some(true),
        suspended: vec!["AZRebalance".into()],
        metrics: vec!["GroupDesiredCapacity".into()],
        placement_group: "pg-1".into(),
        deletion_protection: "prevent-force-deletion".into(),
        warm_pool_size: Some(2),
        operator: "ops.amazonaws.com".into(),
        override_types: vec!["c5.large".into(), "m5.large".into()],
        on_demand_base: Some(1),
        on_demand_percentage: Some(25),
        on_demand_strategy: "prioritized".into(),
        spot_strategy: "price-capacity-optimized".into(),
        hooks: Some(Ok(vec![LifecycleHook {
            name: "drain".into(),
            transition: "autoscaling:EC2_INSTANCE_TERMINATING".into(),
            heartbeat_timeout: Some(600),
            default_result: "CONTINUE".into(),
        }])),
        warm_pool: Some(Ok(vec![GroupInstance {
            id: "i-0warm".into(),
            lifecycle: "Warmed:Stopped".into(),
            ..Default::default()
        }])),
        activities: Some(Ok(vec![Activity {
            status: "Successful".into(),
            description: "Launching a new EC2 instance: i-0c".into(),
            start: "2026-12-01 10:00:00 (UTC)".into(),
            ..Default::default()
        }])),
        refreshes: Some(Err("Auto Scaling DescribeInstanceRefreshes: AccessDenied".into())),
        ..group("web")
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<AutoScalingGroup, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let key = "autoscaling:group:web";
    let scope = crate::async_read::ReadScope::from_app(&app, key);
    let view = app.autoscaling_state.view.as_mut().expect("Enter opens it");
    let what = "Auto Scaling group read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = view.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(poll(&mut app).await);
    app
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let status = app.autoscaling_state.load_status();
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "EC2 > Auto Scaling groups > web");
    let text = screen(&app);
    assert!(text.contains("Name: web"), "{text}");
    assert!(
        text.contains("Desired capacity: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn the_details_show_the_fresh_read_in_console_order() {
    let app = entered(Ok(detail())).await;
    let source = &app.autoscaling_state.view.as_ref().unwrap().source;
    let ready = ReadStatus::Ready { at: None };
    let fields = fields(source, Some(&detail()), ready);
    let names: Vec<&str> = fields.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names,
        [
            "Name",
            "ARN",
            "Date created",
            "Desired capacity",
            "Desired capacity type",
            "Minimum capacity",
            "Maximum capacity",
            "Predicted capacity",
            "Status",
            "Launch template/configuration",
            "Instance types",
            "On-Demand base capacity",
            "On-Demand percentage above base",
            "On-Demand allocation strategy",
            "Spot allocation strategy",
            "Availability Zones",
            "Availability Zone IDs",
            "Availability Zone distribution",
            "Availability Zone impairment policy",
            "Impaired zone health check behavior",
            "Subnets",
            "Load balancer target groups",
            "Classic Load Balancers",
            "Traffic sources",
            "Health check type",
            "Health check grace period",
            "Default cooldown",
            "Default instance warmup",
            "Termination policies",
            "Minimum healthy percentage",
            "Maximum healthy percentage",
            "Instance lifecycle policy",
            "Capacity rebalance",
            "Capacity reservation preference",
            "Maximum instance lifetime",
            "Instance scale-in protection",
            "Suspended processes",
            "Enabled group metrics",
            "Placement group",
            "Service-linked role",
            "Deletion protection",
            "Warm pool size",
            "Operator",
        ]
    );
    let shown: std::collections::HashMap<_, _> = fields.iter().cloned().collect();
    for (name, value) in [
        ("Desired capacity type", "vcpu"),
        ("Predicted capacity", "4"),
        ("Availability Zone distribution", "Balanced best effort"),
        ("Availability Zone impairment policy", "Enabled"),
        ("Impaired zone health check behavior", "Replace unhealthy"),
        ("Minimum healthy percentage", "90%"),
        ("Instance lifecycle policy", "Retain"),
        (
            "Capacity reservation preference",
            "Capacity reservations first",
        ),
        ("Instance scale-in protection", "Enabled"),
        ("Deletion protection", "Prevent force deletion"),
        ("On-Demand allocation strategy", "Prioritized"),
        ("Instance types", "c5.large, m5.large"),
    ] {
        assert_eq!(shown[name], value, "{name}");
    }
    let text = screen(&app);
    for field in [
        "Desired capacity: 3",
        "Health check type: ELB",
        "Health check grace period: 300 seconds",
        "Termination policies: OldestInstance, Default",
        "Load balancer target groups: web-tg",
        "Service-linked role: AWSServiceRoleForAutoScaling",
        "Capacity rebalance: Enabled",
        "Maximum instance lifetime: -",
        "Classic Load Balancers: -",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
}

#[tokio::test]
async fn each_tab_shows_its_table_from_the_fresh_read() {
    let mut app = entered(Ok(detail())).await;
    let text = screen(&app);
    assert!(
        text.contains("Instance management (2) ⋮ Lifecycle hooks (1) ⋮ Warm pool (1) ⋮ Activity (1) ⋮ Instance refresh ⋮ Tags (1)"),
        "{text}"
    );
    assert!(
        text.contains("Instances (2)") && text.contains("i-0c"),
        "{text}"
    );
    assert!(!text.contains("i-0b"), "never the row's instances");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    let hooks = text.contains("Lifecycle hooks (1)") && text.contains("Instance terminate");
    assert!(
        hooks && text.contains("600 seconds") && text.contains("Continue"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Warm pool instances (1)") && text.contains("i-0warm"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    let activity = text.contains("Activity history (1)") && text.contains("Launching a new EC2");
    assert!(activity && text.contains("Successful"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    // One failed section leaves the page and the other tabs.
    assert!(
        text.contains("DescribeInstanceRefreshes: AccessDenied"),
        "{text}"
    );
    assert!(text.contains("Desired capacity: 3"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    let tags = text.contains("Tags (1)") && text.contains("team");
    assert!(
        tags && text.contains("Tag new instances") && text.contains("Yes"),
        "{text}"
    );
}

#[tokio::test]
async fn a_failed_page_read_shows_its_error_and_no_rows() {
    let denied = "AccessDenied: autoscaling:DescribeAutoScalingGroups";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(
        text.contains("autoscaling:DescribeAutoScalingGroups"),
        "{text}"
    );
    assert!(text.contains("Desired capacity: unavailable"), "{text}");
    assert!(!text.contains("i-0a"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_group() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/ec2/home?region=us-east-2#AutoScalingGroupDetails:id=web;view=details";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(ARN));
    let line = crate::cli_command::invocation(&app).unwrap().display;
    let one = line.starts_with("aws autoscaling describe-auto-scaling-groups ");
    assert!(
        one && line.contains(r#""AutoScalingGroupNames":["web"]"#),
        "{line}"
    );
    press(&mut app, KeyCode::Esc);
    assert!(app.autoscaling_state.view.is_none(), "Esc goes back");
    assert_eq!(names(&app), ["batch", "web"]);
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn groups_are_bookmarkable_targets_of_event_history_and_config() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, name) in [(&list, "batch"), (&page, "web")] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::AutoScalingGroup, name, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(
            names,
            [name.to_string(), ARN.replace("/web", &format!("/{name}"))]
        );
        assert_eq!(region, "us-east-2");
        assert!(
            crate::config_timeline::available(app),
            "Config records them"
        );
    }
}

#[tokio::test]
async fn a_group_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(ARN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::AutoScalingGroup, "web")
    );
    let mut app = App::new_without_client("beta".into(), Some("eu-west-1".into()));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::Ec2AutoScalingGroups);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.autoscaling_state.pending.as_deref(), Some("web"));
    let scope = scope(&app);
    let state = &mut app.autoscaling_state;
    state
        .drive(&scope, "Auto Scaling groups read", async {
            Ok(vec![group("batch"), group("web")])
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(&scope, "Auto Scaling groups read", std::future::pending())
        .await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.autoscaling_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "web");
    assert_eq!(
        app.autoscaling_state.list.rows.items.len(),
        1,
        "only its row"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_group_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, name) in [(list, "batch"), (page, "web")] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(selected.id, name, "the entered page, else the selected row");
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

#[tokio::test]
async fn a_failed_hooks_read_shows_its_error_and_the_page_stays() {
    let denied = "Auto Scaling DescribeLifecycleHooks: AccessDenied";
    let mut group = detail();
    group.hooks = Some(Err(denied.into()));
    let mut app = entered(Ok(group)).await;
    let text = screen(&app);
    assert!(
        text.contains("Desired capacity: 3") && text.contains("i-0c"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains(denied) && !text.contains("drain"), "{text}");
}

#[tokio::test]
async fn the_hooks_tab_follows_describe_lifecycle_hooks() {
    let mut app = entered(Ok(detail())).await;
    press(&mut app, KeyCode::Tab);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    let hooks = line.starts_with("aws autoscaling describe-lifecycle-hooks ");
    assert!(
        hooks && line.contains(r#""AutoScalingGroupName":"web""#),
        "{line}"
    );
}

#[tokio::test]
async fn the_new_tabs_follow_their_own_reads() {
    let mut app = entered(Ok(detail())).await;
    press(&mut app, KeyCode::Tab);
    for operation in [
        "describe-warm-pool",
        "describe-scaling-activities",
        "describe-instance-refreshes",
    ] {
        press(&mut app, KeyCode::Tab);
        let line = crate::cli_command::invocation(&app).unwrap().display;
        let start = format!("aws autoscaling {operation} ");
        assert!(line.starts_with(&start), "{line}");
        assert!(line.contains(r#""AutoScalingGroupName":"web""#), "{line}");
    }
}
