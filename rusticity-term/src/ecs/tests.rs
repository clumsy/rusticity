//! App-level tests for ECS › Clusters: registration, the console columns,
//! filter, fresh-only refresh and failure, Esc, console, CLI and the row
//! expansion. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::ecs::EcsCluster;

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
    let mut terminal = Terminal::new(TestBackend::new(200, 30)).unwrap();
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

#[test]
fn the_list_follows_ecr_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("ECS › Clusters"), at("ECR › Repositories") + 1);
    assert_eq!(at("EKS › Clusters"), at("ECS › Clusters") + 1);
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
    assert_eq!(columns, console, "the console columns, in console order");
    assert_eq!(app.ecs_state.list.visible, console, "all shown");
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
        ("Capacity provider strategy", batch, "FARGATE, FARGATE_SPOT"),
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
fn right_expands_a_row_and_clusters_are_not_bookmarkable() {
    let mut app = app();
    press(&mut app, KeyCode::Right);
    assert_eq!(app.ecs_state.list.rows.expanded_item, Some(0));
    assert!(screen(&app).contains("Capacity provider strategy: FARGATE, FARGATE_SPOT"));
    assert!(crate::finder::related::selected(&app).is_none());
    assert!(!crate::bookmarks::available(&app));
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
