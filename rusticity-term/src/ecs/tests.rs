//! App-level tests for ECS › Clusters: registration, the console columns,
//! filter, fresh-only refresh and failure, Esc, console, CLI and the row
//! expansion, then the cluster page: Cluster overview from the fresh read
//! only, the tabs and the Infrastructure second ribbon, a failed tab read,
//! Esc and Ctrl+R, console, CLI per table, bookmarks and opening a cluster
//! from its ARN. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::ecs::EcsCluster;
use rusticity_core::finder::{Resource, ResourceKind};

fn cluster(name: &str) -> EcsCluster {
    EcsCluster {
        name: name.into(),
        arn: format!("arn:aws:ecs:us-east-2:123456789012:cluster/{name}"),
        status: "ACTIVE".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::EcsClusters;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.ecs_state.list.rows.items = vec![
        EcsCluster {
            active_services: 1,
            running_tasks: 8,
            container_insights: "enabled".into(),
            ..cluster("web")
        },
        EcsCluster {
            active_services: 3,
            running_tasks: 2,
            pending_tasks: 1,
            container_instances: 4,
            container_insights: "enhanced".into(),
            capacity_providers: vec!["FARGATE".into(), "FARGATE_SPOT".into()],
            strategy: vec![("FARGATE".into(), 1, 4), ("FARGATE_SPOT".into(), 0, 1)],
            ..cluster("batch")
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
    let mut terminal = Terminal::new(TestBackend::new(220, 30)).unwrap();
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
    app.ecs_state
        .list
        .filtered()
        .iter()
        .map(|c| c.name.clone())
        .collect()
}

fn cell(column: &str, cluster: &EcsCluster) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(cluster))
}

/// The cell of `column` in `spec` for `row`, as the table shows it.
fn shown<T>(spec: Spec<T>, column: &str, row: &T) -> String {
    let (_, read) = spec.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(row))
}

#[test]
fn the_list_follows_ecr_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("ECS › Clusters"), at("ECR › Repositories") + 1);
    assert_eq!(at("ECS › Task definitions"), at("ECS › Clusters") + 1);
    assert_eq!(at("EKS › Clusters"), at("ECS › Task definitions") + 1);
    assert_eq!(Service::EcsClusters.name(), "ECS › Clusters");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "ECS".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::EcsClusters);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    assert!(matches!(
        crate::tab_runtime::status_for(&app, id),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(app.breadcrumbs(), "ECS > Clusters");
}

#[test]
fn clusters_show_the_console_columns_by_name() {
    let app = app();
    let columns: Vec<_> = crate::preferences::bindings::model_for(&app, Service::EcsClusters)
        .columns()
        .map(|c| c.id.to_string())
        .collect();
    let console = [
        "Cluster",
        "Services",
        "Tasks",
        "Container instances",
        "CloudWatch monitoring",
        "Capacity provider strategy",
    ];
    let more = ["Status", "ARN"];
    assert_eq!(columns, [&console[..], &more[..]].concat(), "console order");
    assert_eq!(
        app.ecs_state.list.visible, console,
        "the rest in Preferences"
    );
    assert_eq!(names(&app), ["batch", "web"]);
    let text = screen(&app);
    assert!(
        text.contains("Clusters (2)") && text.contains("Cluster ↑"),
        "{text}"
    );

    let web = &app.ecs_state.list.rows.items[0];
    let batch = &app.ecs_state.list.rows.items[1];
    for (column, cluster, expected) in [
        ("Services", web, "1"),
        ("Tasks", web, "0 Pending | 8 Running"),
        ("Tasks", batch, "1 Pending | 2 Running"),
        ("Container instances", web, "0"),
        ("Container instances", batch, "4"),
        ("CloudWatch monitoring", web, "Container Insights"),
        (
            "CloudWatch monitoring",
            batch,
            "Container Insights with enhanced observability",
        ),
        ("Capacity provider strategy", web, "No default found"),
        (
            "Capacity provider strategy",
            batch,
            "FARGATE (base 1, weight 4), FARGATE_SPOT (base 0, weight 1)",
        ),
    ] {
        assert_eq!(
            cell(column, cluster),
            expected,
            "{column} of {}",
            cluster.name
        );
    }
}

#[test]
fn a_cluster_with_no_monitoring_setting_says_nothing() {
    let none = EcsCluster::default();
    assert_eq!(cell("CloudWatch monitoring", &none), "-");
    let off = EcsCluster {
        container_insights: "disabled".into(),
        ..Default::default()
    };
    assert_eq!(cell("CloudWatch monitoring", &off), "Default");
    let web = cluster("web");
    assert_eq!(cell("Status", &web), "Active");
    assert_eq!(cell("ARN", &web), web.arn);
}

#[test]
fn the_filter_matches_every_column() {
    let mut app = app();
    press(&mut app, KeyCode::Char('i'));
    for c in "spot".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert_eq!(names(&app), ["batch"]);
    app.ecs_state.list.rows.filter = "8 running".into();
    assert_eq!(names(&app), ["web"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.ecs_state.list.rows.items.is_empty());
    assert!(matches!(
        app.ecs_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let scope = scope(&app);
    let state = &mut app.ecs_state;
    state
        .drive(&scope, "ECS clusters read", async {
            Err(anyhow::anyhow!("AccessDeniedException: ecs:ListClusters"))
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(&scope, "ECS clusters read", std::future::pending())
        .await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("ecs:ListClusters") && !text.contains("batch"),
        "{text}"
    );
}

#[test]
fn esc_cancels_a_running_read() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.ecs_state.load_status(), ReadStatus::Failed);
    assert!(app
        .ecs_state
        .inventory
        .error()
        .unwrap()
        .contains("Cancelled"));
}

#[test]
fn right_expands_a_row_and_enter_opens_the_cluster() {
    let mut app = app();
    press(&mut app, KeyCode::Right);
    assert_eq!(app.ecs_state.list.rows.expanded_item, Some(0));
    assert!(screen(&app).contains(
        "Capacity provider strategy: FARGATE (base 1, weight 4), FARGATE_SPOT (base 0, weight 1)"
    ));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let view = app.ecs_state.view.as_ref().expect("the cluster page");
    assert_eq!(view.source.name, "web");
    assert_eq!(breadcrumb(&app), ["ECS", "Clusters", "web"]);
    assert_eq!(app.breadcrumbs(), "ECS > Clusters > web");
    assert!(matches!(
        app.ecs_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let text = screen(&app);
    assert!(text.contains("Cluster overview") && text.contains("Cluster name: web"));
    assert!(
        text.contains("CloudWatch monitoring: …") && !text.contains("Container Insights"),
        "nothing from the list row but its name: {text}"
    );
    assert!(text.contains("Services (_)") && !text.contains("No services"));
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let mut app = app();
    assert_eq!(
        app.get_console_url(),
        "https://us-east-2.console.aws.amazon.com/ecs/v2/clusters?region=us-east-2"
    );
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:ecs:us-east-2:123456789012:cluster/batch")
    );
    press(&mut app, KeyCode::Down);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws ecs list-clusters "), "{line}");
    assert!(!line.contains("web"), "never the highlighted row: {line}");
}

/// What the page read of `web` returns: its container instances could not
/// be read.
fn detail() -> EcsClusterDetail {
    use rusticity_core::ecs::{CapacityProvider, EcsService, EcsTask};
    EcsClusterDetail {
        cluster: EcsCluster {
            active_services: 2,
            running_tasks: 3,
            pending_tasks: 1,
            container_instances: 1,
            container_insights: "enabled".into(),
            default_namespace: "internal".into(),
            strategy: vec![("FARGATE".into(), 0, 1)],
            ..cluster("web")
        },
        draining_services: Some(1),
        tags: vec![("team".into(), "web".into())],
        providers: vec!["FARGATE".into()],
        services: Some(Ok(vec![
            EcsService {
                name: "api".into(),
                arn: "arn:aws:ecs:us-east-2:123456789012:service/web/api".into(),
                status: "ACTIVE".into(),
                scheduling_strategy: "REPLICA".into(),
                desired: 2,
                running: 2,
                launch_type: "FARGATE".into(),
                task_definition: "arn:aws:ecs:us-east-2:123456789012:task-definition/api:7"
                    .into(),
                last_deployment: "IN_PROGRESS".into(),
                ..Default::default()
            },
            EcsService {
                name: "worker".into(),
                status: "DRAINING".into(),
                scheduling_strategy: "DAEMON".into(),
                desired: 1,
                capacity_providers: vec!["web-asg".into()],
                ..Default::default()
            },
        ])),
        tasks: Some(Ok(vec![EcsTask {
            arn: "arn:aws:ecs:us-east-2:123456789012:task/web/abc123".into(),
            last_status: "RUNNING".into(),
            desired_status: "RUNNING".into(),
            task_definition: "arn:aws:ecs:us-east-2:123456789012:task-definition/api:7".into(),
            health_status: "HEALTHY".into(),
            created: "2026-01-01T00:00:00Z".into(),
            started_by: "ecs-svc/123".into(),
            group: "service:api".into(),
            launch_type: "FARGATE".into(),
            capacity_provider: "FARGATE".into(),
            ..Default::default()
        }])),
        stopped_tasks: Some(Ok(vec![EcsTask {
            arn: "arn:aws:ecs:us-east-2:123456789012:task/web/old999".into(),
            last_status: "STOPPED".into(),
            stopped_reason: "Essential container in task exited".into(),
            stopped_at: "2026-01-01T01:00:00Z".into(),
            ..Default::default()
        }])),
        capacity_providers: Some(Ok(vec![
            CapacityProvider {
                name: "FARGATE".into(),
                kind: "FARGATE".into(),
                ..Default::default()
            },
            CapacityProvider {
                name: "web-asg".into(),
                kind: "EC2_AUTOSCALING".into(),
                auto_scaling_group: "arn:aws:autoscaling:us-east-2:123456789012:autoScalingGroup:1111:autoScalingGroupName/web-asg-group".into(),
                managed_scaling: "ENABLED".into(),
                managed_termination_protection: "DISABLED".into(),
                managed_draining: "ENABLED".into(),
                base: Some(1),
                weight: Some(2),
            },
        ])),
        container_instances: Some(Err("AccessDeniedException: ecs:ListContainerInstances".into())),
    }
}

/// The page of `web`, its read finished with `result`.
async fn entered(result: Result<EcsClusterDetail, String>) -> App {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "ecs:cluster:web");
    let view = app.ecs_state.view.as_mut().unwrap();
    let (started, _) = view
        .read
        .drive(&scope, "ECS cluster read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(poll(&mut app).await);
    app
}

#[tokio::test]
async fn cluster_overview_shows_the_fresh_read_in_console_order() {
    let app = entered(Ok(detail())).await;
    let names: Vec<_> = fields(
        &app.ecs_state.view.as_ref().unwrap().source,
        None,
        ReadStatus::Idle,
    )
    .into_iter()
    .map(|(name, _)| name)
    .collect();
    assert_eq!(
        names,
        [
            "Cluster name",
            "ARN",
            "Status",
            "CloudWatch monitoring",
            "Registered container instances",
            "Services",
            "Tasks",
            "Default namespace",
            "Default capacity provider strategy",
        ]
    );
    let text = screen(&app);
    for field in [
        "ARN: arn:aws:ecs:us-east-2:123456789012:cluster/web",
        "Status: Active",
        "CloudWatch monitoring: Container Insights",
        "Registered container instances: 1",
        "Services: 1 Draining | 2 Active",
        "Tasks: 1 Pending | 3 Running",
        "Default namespace: internal",
        "Default capacity provider strategy: FARGATE (base 0, weight 1)",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    // No statistics read: no draining count claimed.
    let detail = EcsClusterDetail {
        draining_services: None,
        ..detail()
    };
    let services = fields(
        &cluster("web"),
        Some(&detail),
        ReadStatus::Ready { at: None },
    )
    .into_iter()
    .find(|(name, _)| *name == "Services")
    .unwrap()
    .1;
    assert_eq!(services, "2 Active");
}

#[tokio::test]
async fn tabs_and_the_infrastructure_ribbon_show_their_own_tables() {
    let mut app = entered(Ok(detail())).await;
    let text = screen(&app);
    for tab in [
        "Services",
        "Tasks",
        "Stopped tasks",
        "Infrastructure",
        "Tags",
    ] {
        assert!(text.contains(tab), "{tab}: {text}");
    }
    assert!(text.contains("Services (2)"), "{text}");
    for cell in [
        "api",
        "Active",
        "REPLICA",
        "2/2 Tasks running",
        "In progress",
        "api:7",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(text.contains("Draining") && text.contains("DAEMON") && text.contains("web-asg"));

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tasks (1)"), "{text}");
    for cell in [
        "abc123",
        "Running",
        "Healthy",
        "2026-01-01 00:00:00 (UTC)",
        "ecs-svc/123",
        "service:api",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }

    // Stopped tasks: why and when each stopped.
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Stopped tasks (1)"), "{text}");
    for cell in [
        "old999",
        "Stopped",
        "Essential container in task exited",
        "2026-01-01 01:00:00 (UTC)",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Capacity providers") && text.contains("Container instances"),
        "{text}"
    );
    assert!(text.contains("f/F next / previous table"), "{text}");
    for cell in [
        "EC2 Auto Scaling",
        "web-asg-group",
        "Enabled",
        "Disabled",
        "Fargate",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }

    // Container instances: its own read failed, and only its table says so.
    press(&mut app, KeyCode::Char('f'));
    let text = screen(&app);
    assert!(text.contains("ecs:ListContainerInstances"), "{text}");
    assert!(
        text.contains("Services: 1 Draining | 2 Active"),
        "the page stays"
    );
    press(&mut app, KeyCode::Char('f'));
    assert!(
        !screen(&app).contains("ecs:ListContainerInstances"),
        "wraps"
    );

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("team") && text.contains("Tags (1)"), "{text}");
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.ecs_state.view.as_ref().unwrap().tab, Tab::Services);
}

#[test]
fn page_cells_read_only_what_the_api_returned() {
    use rusticity_core::ecs::{CapacityProvider, ContainerInstance, EcsService, EcsTask};
    let task = EcsTask::default();
    for column in ["Created at", "Container instance", "Capacity provider"] {
        assert_eq!(shown(TASK_COLUMNS, column, &task), "-", "{column}");
    }
    let service = EcsService::default();
    assert_eq!(shown(SERVICE_COLUMNS, "Last deployment", &service), "-");
    assert_eq!(shown(SERVICE_COLUMNS, "Launch type", &service), "-");
    let provider = CapacityProvider {
        name: "FARGATE_SPOT".into(),
        kind: "FARGATE_SPOT".into(),
        ..Default::default()
    };
    assert_eq!(shown(PROVIDER_COLUMNS, "Type", &provider), "Fargate Spot");
    for column in ["Base", "Weight", "Auto Scaling group", "Managed scaling"] {
        assert_eq!(
            shown(PROVIDER_COLUMNS, column, &provider),
            "-",
            "not in the default strategy, no group: {column}"
        );
    }
    let instance = ContainerInstance {
        arn: "arn:aws:ecs:us-east-2:123456789012:container-instance/web/ci1".into(),
        status: "DRAINING".into(),
        running_tasks: 2,
        ..Default::default()
    };
    assert_eq!(
        shown(INSTANCE_COLUMNS, "Container instance", &instance),
        "ci1"
    );
    assert_eq!(shown(INSTANCE_COLUMNS, "Status", &instance), "Draining");
    assert_eq!(
        shown(INSTANCE_COLUMNS, "Running tasks count", &instance),
        "2"
    );
    for column in ["CPU available", "Memory available", "Agent version"] {
        assert_eq!(shown(INSTANCE_COLUMNS, column, &instance), "-", "{column}");
    }
}

#[tokio::test]
async fn a_failed_page_read_shows_its_error_and_no_rows() {
    let app = entered(Err("AccessDeniedException: ecs:DescribeClusters".into())).await;
    let text = screen(&app);
    assert!(text.contains("ecs:DescribeClusters"), "{text}");
    assert!(text.contains("Status: unavailable"));
    assert!(!text.contains("api:7"));
}

#[tokio::test]
async fn ctrl_r_reads_the_page_again_and_esc_goes_back() {
    let mut app = entered(Ok(detail())).await;
    app.handle_action(Action::Refresh);
    let view = app.ecs_state.view.as_ref().unwrap();
    assert!(view.services.rows.items.is_empty(), "nothing older shows");
    assert!(view.tags.rows.items.is_empty());
    assert!(matches!(
        app.ecs_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    press(&mut app, KeyCode::Esc);
    assert!(app.ecs_state.view.is_some(), "Esc cancels the read first");
    press(&mut app, KeyCode::Esc);
    assert!(app.ecs_state.view.is_none());
    assert_eq!(names(&app), ["batch", "web"], "the list keeps its rows");
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_cluster_and_each_table() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(
        app.get_console_url(),
        "https://us-east-2.console.aws.amazon.com/ecs/v2/clusters/web/services?region=us-east-2"
    );
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:ecs:us-east-2:123456789012:cluster/web")
    );
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    assert!(
        line(&app).starts_with("aws ecs list-services"),
        "{}",
        line(&app)
    );
    assert!(line(&app).contains("web"));
    press(&mut app, KeyCode::Tab);
    assert!(
        line(&app).starts_with("aws ecs list-tasks"),
        "{}",
        line(&app)
    );
    press(&mut app, KeyCode::Tab);
    let stopped = line(&app);
    assert!(
        stopped.starts_with("aws ecs list-tasks")
            && stopped.contains(r#""desiredStatus":"STOPPED""#),
        "{stopped}"
    );
    press(&mut app, KeyCode::Tab);
    assert!(
        line(&app).starts_with("aws ecs describe-clusters"),
        "{}",
        line(&app)
    );
    press(&mut app, KeyCode::Char('f'));
    assert!(
        line(&app).starts_with("aws ecs list-container-instances"),
        "{}",
        line(&app)
    );
    press(&mut app, KeyCode::Tab);
    let tags = line(&app);
    assert!(
        tags.starts_with("aws ecs list-tags-for-resource")
            && tags.contains("arn:aws:ecs:us-east-2:123456789012:cluster/web"),
        "{tags}"
    );
}

#[tokio::test]
async fn clusters_are_bookmarkable_and_have_no_related_hint() {
    let app = self::app();
    assert!(crate::bookmarks::available(&app), "a selected cluster");
    let selected = crate::finder::related::selected(&app).unwrap();
    assert_eq!(
        (selected.kind, selected.id.as_str()),
        (ResourceKind::EcsCluster, "batch")
    );
    assert!(!crate::finder::State::related_available(&app));
    assert!(!screen(&app).contains("^l related"));
    let page = entered(Ok(detail())).await;
    assert!(crate::bookmarks::available(&page), "the entered cluster");
    let selected = crate::finder::related::selected(&page).unwrap();
    assert_eq!(selected.id, "web");
}

#[tokio::test]
async fn a_cluster_arn_opens_its_page_once_the_list_is_in() {
    let arn = "arn:aws:ecs:us-east-2:123456789012:cluster/web";
    let target = Resource::from_arn(arn).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::EcsCluster, "web")
    );
    // A service or task ARN is not a cluster.
    for other in [
        "arn:aws:ecs:us-east-2:123456789012:service/web/api",
        "arn:aws:ecs:us-east-2:123456789012:task/web/abc123",
    ] {
        assert_eq!(
            Resource::from_arn(other).unwrap().kind,
            ResourceKind::Reference
        );
    }
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::EcsClusters);
    assert_eq!(app.ecs_state.pending.as_deref(), Some("web"));
    let scope = scope(&app);
    let state = &mut app.ecs_state;
    state
        .drive(&scope, "ECS clusters read", async {
            Ok(vec![cluster("batch"), cluster("web")])
        })
        .await;
    tokio::task::yield_now().await;
    state
        .drive(&scope, "ECS clusters read", std::future::pending())
        .await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.ecs_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "web");
    assert_eq!(app.ecs_state.list.rows.items.len(), 1, "only its row");
}
