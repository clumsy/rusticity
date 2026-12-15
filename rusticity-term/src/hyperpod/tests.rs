//! App-level tests for SageMaker › HyperPod clusters: registration, the
//! console columns, filter, fresh-only refresh and failure, console and
//! CLI; then the cluster page: Details from the fresh read only, the
//! Instance groups, Nodes and Tags tabs, a failed section or page read,
//! bookmarks, Event history, related resources and an ARN open. No test
//! makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const TRAIN: &str = "arn:aws:sagemaker:us-east-2:123456789012:cluster/abc123";
const EVAL: &str = "arn:aws:sagemaker:us-east-2:123456789012:cluster/def456";

fn train() -> HyperPodCluster {
    HyperPodCluster {
        name: "train".into(),
        arn: TRAIN.into(),
        status: "InService".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
    }
}

fn eval() -> HyperPodCluster {
    HyperPodCluster {
        name: "eval".into(),
        arn: EVAL.into(),
        status: "RollingBack".into(),
        created: "2026-12-02 10:00:00 (UTC)".into(),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::HyperPodClusters;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.hyperpod_state.list.rows.items = vec![train(), eval()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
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
    let list = &app.hyperpod_state.list;
    list.filtered().iter().map(|c| c.name.clone()).collect()
}

#[test]
fn the_list_follows_sagemaker_endpoints_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("SageMaker › HyperPod clusters"),
        at("SageMaker › Endpoints") + 1
    );
    assert_eq!(
        Service::HyperPodClusters.name(),
        "SageMaker › HyperPod clusters"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "hyperpod".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::HyperPodClusters);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "SageMaker > HyperPod clusters");
}

#[test]
fn clusters_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::HyperPodClusters);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.hyperpod_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["eval", "train"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("HyperPod clusters (2)") && text.contains("Name ↑"),
        "{text}"
    );
    assert!(
        text.contains("In service") && text.contains("Rolling back"),
        "{text}"
    );
    assert_eq!(STATES.style("In service").fg, Some(Color::Green));
    assert_eq!(STATES.style("Rolling back").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Failed").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.hyperpod_state.list.rows.filter = "rolling".into();
    assert_eq!(names(&app), ["eval"]);
    app.hyperpod_state.list.rows.filter = "cluster/abc123".into();
    assert_eq!(names(&app), ["train"], "hidden columns match too");
    app.hyperpod_state.list.rows.filter = "status:in service".into();
    assert_eq!(names(&app), ["train"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.hyperpod_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.hyperpod_state;
    let what = "HyperPod clusters read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: sagemaker:ListClusters")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("sagemaker:ListClusters") && !text.contains("Rolling back"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/sagemaker/home?region=us-east-2#/cluster-management";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws sagemaker list-clusters "), "{line}");
}

/// The page read of `train`: fresh values the row does not have.
fn detail() -> HyperPodClusterDetail {
    HyperPodClusterDetail {
        cluster: train(),
        failure: String::new(),
        orchestrator: "EKS".into(),
        eks_cluster: "arn:aws:eks:us-east-2:123456789012:cluster/ml".into(),
        node_recovery: "Automatic".into(),
        node_provisioning: "Continuous".into(),
        auto_scaling: "Enable".into(),
        auto_scaling_status: "InService".into(),
        cluster_role: String::new(),
        subnets: vec!["subnet-0a".into()],
        security_groups: vec!["sg-0hp".into()],
        groups: vec![
            InstanceGroup {
                name: "workers".into(),
                instance_type: "ml.p5.48xlarge".into(),
                current: Some(2),
                target: Some(4),
                status: "Updating".into(),
                execution_role: "arn:aws:iam::123456789012:role/hyperpod-exec".into(),
                lifecycle_scripts: "s3://hp-scripts/lifecycle".into(),
                scripts: vec!["on_create.sh".into()],
                image_status: "UpdateAvailable".into(),
                image_version: "3.0.8".into(),
                capacity: "On-Demand".into(),
                training_plan: "arn:aws:sagemaker:us-east-2:123456789012:training-plan/p5-week"
                    .into(),
                zones: vec!["us-east-2a".into()],
                operations: vec![("Scaling".into(), 2)],
                storage: Some(500),
                gpu_partitions: "all-1g.10gb".into(),
            },
            InstanceGroup {
                name: "controller".into(),
                instance_type: "ml.m5.xlarge".into(),
                current: Some(1),
                target: Some(1),
                status: "InService".into(),
                ..Default::default()
            },
        ],
        restricted_groups: vec![RestrictedGroup {
            name: "forge".into(),
            status: "InService".into(),
            instance_type: "ml.p5.48xlarge".into(),
            current: Some(1),
            storage: Some(200),
            ..Default::default()
        }],
        nodes: Ok(vec![ClusterNode {
            instance_id: "i-0a".into(),
            group: "workers".into(),
            instance_type: "ml.p5.48xlarge".into(),
            status: "Running".into(),
            launched: "2026-12-01 10:05:00 (UTC)".into(),
            private_dns: "ip-10-0-0-1.ec2.internal".into(),
            last_software_update: "2026-12-02 10:05:00 (UTC)".into(),
            image_version: "3.0.8".into(),
            image_status: "UpdateAvailable".into(),
        }]),
        tags: Ok(vec![("team".into(), "ml".into())]),
    }
}

/// The page of `train`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<HyperPodClusterDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, format!("hyperpod:cluster:{TRAIN}"));
    let view = app.hyperpod_state.view.as_mut().expect("Enter opens it");
    let what = "HyperPod cluster read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = view.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await);
    app
}

#[tokio::test]
async fn the_details_and_tabs_show_the_fresh_read() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(app.breadcrumbs(), "SageMaker > HyperPod clusters > train");
    let text = screen(&app);
    for field in [
        "Name: train",
        "Status: In service",
        "Orchestrator: EKS",
        "EKS cluster: arn:aws:eks:us-east-2:123456789012:cluster/ml",
        "Node recovery: Automatic",
        "Subnets: subnet-0a",
        "Instances: 3",
        "Cluster role: -",
        "Node provisioning mode: Continuous",
        "Autoscaling: Enabled (In service)",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains(
            "Instance groups (2) ⋮ Restricted instance groups (1) ⋮ Nodes (1) ⋮ Tags (1)"
        ) && text.contains("Instance groups (2)"),
        "{text}"
    );
    assert!(
        text.contains("ml.p5.48xlarge") && text.contains("Updating"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Restricted instance groups (1)") && text.contains("forge"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Nodes (1)") && text.contains("ip-10-0-0-1.ec2.internal"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Name: train"), "{text}");
    assert!(text.contains("Status: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn failed_nodes_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(HyperPodClusterDetail {
        nodes: Err("SageMaker ListClusterNodes: AccessDenied".into()),
        ..detail()
    }))
    .await;
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("ListClusterNodes"), "{text}");
    assert!(text.contains("Orchestrator: EKS"), "the details stay");

    let denied = "AccessDenied: sagemaker:DescribeCluster";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Orchestrator: unavailable"), "{text}");
    assert!(!text.contains("ml.p5.48xlarge"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_cluster() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/sagemaker/home?region=us-east-2#/cluster-management/train";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(TRAIN));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("describe-cluster", r#""ClusterName":"train""#.to_string()),
        ("describe-cluster", r#""ClusterName":"train""#.to_string()),
        ("list-cluster-nodes", r#""ClusterName":"train""#.to_string()),
        ("list-tags", format!(r#""ResourceArn":"{TRAIN}""#)),
    ] {
        let text = line(&app);
        let start = format!("aws sagemaker {operation} ");
        assert!(text.starts_with(&start) && text.contains(&input), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn clusters_are_bookmarkable_targets_of_event_history_by_arn() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, name, arn) in [(&list, "eval", EVAL), (&page, "train", TRAIN)] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::HyperPodCluster, arn, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [name, arn]);
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn a_cluster_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(TRAIN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::HyperPodCluster, TRAIN)
    );
    let mut app = Box::new(App::new_without_client(
        "beta".into(),
        Some("eu-west-1".into()),
    ));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::HyperPodClusters);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.hyperpod_state.pending.as_deref(), Some(TRAIN));
    let scope = scope(&app);
    let state = &mut app.hyperpod_state;
    let what = "HyperPod clusters read";
    state
        .drive(&scope, what, async { Ok(vec![eval(), train()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.hyperpod_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "train");
    assert_eq!(app.hyperpod_state.list.rows.items.len(), 1, "only its row");
    assert_eq!(
        app.breadcrumbs(),
        "SageMaker > HyperPod clusters > train",
        "named by its name, not its ARN"
    );
}

#[test]
fn a_cluster_found_by_its_arn_copies_describe_cluster() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(TRAIN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    let input = format!(r#""ClusterName":"{TRAIN}""#);
    assert!(
        line.starts_with("aws sagemaker describe-cluster ")
            && line.contains(&input)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_cluster_runs_on() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, arn) in [(list, EVAL), (page, TRAIN)] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(selected.id, arn, "the entered page, else the selected row");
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
fn instance_groups_show_every_console_column_in_console_order() {
    let headers: Vec<&str> = GROUP_COLUMNS.iter().map(|(h, _)| *h).collect();
    assert_eq!(
        headers,
        [
            "Instance group",
            "Status",
            "AMI status",
            "AMI release version",
            "Instance type",
            "Instance capacity",
            "Training plan",
            "Current count",
            "Target count",
            "Availability Zone",
            "Operations",
            "Lifecycle configuration",
            "Cluster creation scripts",
            "Execution role ARN",
            "Instance storage size in GB",
            "GPU partition configuration",
        ]
    );
    let group = detail().groups[0].clone();
    let cell = |header: &str| {
        let (_, read) = GROUP_COLUMNS.iter().find(|(h, _)| *h == header).unwrap();
        read(&group)
    };
    for (header, text) in [
        ("AMI status", "Update available"),
        ("AMI release version", "3.0.8"),
        ("Instance capacity", "On-Demand"),
        ("Training plan", "p5-week"),
        ("Availability Zone", "us-east-2a"),
        ("Operations", "Scaling (2)"),
        ("Lifecycle configuration", "s3://hp-scripts/lifecycle"),
        ("Cluster creation scripts", "on_create.sh"),
        (
            "Execution role ARN",
            "arn:aws:iam::123456789012:role/hyperpod-exec",
        ),
        ("Instance storage size in GB", "500"),
        ("GPU partition configuration", "all-1g.10gb"),
    ] {
        assert_eq!(cell(header), text, "{header}");
    }
    assert_eq!(STATES.style("Update available").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("End of life").fg, Some(Color::Red));
}
