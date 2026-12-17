//! App-level tests for Redshift › Clusters: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the cluster page: Details from the fresh read only, the Nodes, Audit
//! logging, IAM roles and Tags tabs, a failed section or page read,
//! bookmarks, Event history, Config, related resources and an ARN open. No
//! test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const WAREHOUSE: &str = "arn:aws:redshift:us-east-2:123456789012:cluster:warehouse";

fn warehouse() -> RedshiftCluster {
    RedshiftCluster {
        id: "warehouse".into(),
        arn: WAREHOUSE.into(),
        status: "available".into(),
        availability: "Available".into(),
        node_type: "ra3.xlplus".into(),
        nodes: Some(2),
        storage_mb: Some(4_194_304),
        endpoint: "warehouse.abc.us-east-2.redshift.amazonaws.com:5439".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn analytics() -> RedshiftCluster {
    RedshiftCluster {
        id: "analytics".into(),
        arn: "arn:aws:redshift:us-east-2:123456789012:cluster:analytics".into(),
        status: "hardware-failure".into(),
        node_type: "dc2.large".into(),
        nodes: Some(1),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::RedshiftClusters;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.redshift_state.list.rows.items = vec![warehouse(), analytics()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 55)).unwrap();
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
    let list = &app.redshift_state.list;
    list.filtered().iter().map(|c| c.id.clone()).collect()
}

fn cell(column: &str, cluster: &RedshiftCluster) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(cluster))
}

#[test]
fn the_list_follows_rds_snapshots_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("Redshift › Clusters"), at("RDS › Snapshots") + 1);
    assert_eq!(Service::RedshiftClusters.name(), "Redshift › Clusters");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "redshift".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::RedshiftClusters);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "Redshift > Clusters");
}

#[test]
fn clusters_show_the_console_columns_by_identifier() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::RedshiftClusters);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.redshift_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["analytics", "warehouse"], "by identifier");
    let text = screen(&app);
    assert!(
        text.contains("Clusters (2)") && text.contains("Cluster ↑"),
        "{text}"
    );
    let (warehouse, analytics) = (warehouse(), analytics());
    for (column, cluster, expected) in [
        ("Status", &warehouse, "Available"),
        ("Status", &analytics, "Hardware failure"),
        ("Total storage", &warehouse, "4096 GiB"),
        ("Total storage", &analytics, "-"),
        ("Nodes", &warehouse, "2"),
    ] {
        assert_eq!(
            cell(column, cluster),
            expected,
            "{column} of {}",
            cluster.id
        );
    }
    let mut app = app;
    app.redshift_state.list.rows.items[1].storage_mb = Some(524_288);
    app.redshift_state.list.sort = crate::sort::Choice {
        column: Some("Total storage"),
        direction: crate::common::SortDirection::Desc,
    };
    assert_eq!(
        names(&app),
        ["warehouse", "analytics"],
        "4096 GiB before 512 GiB"
    );
    assert_eq!(STATES.style("Available").fg, Some(Color::Green));
    assert_eq!(STATES.style("Resizing").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Hardware failure").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.redshift_state.list.rows.filter = "hardware".into();
    assert_eq!(names(&app), ["analytics"]);
    app.redshift_state.list.rows.filter = "redshift.amazonaws.com".into();
    assert_eq!(names(&app), ["warehouse"], "hidden columns match too");
    app.redshift_state.list.rows.filter = "node type:dc2".into();
    assert_eq!(names(&app), ["analytics"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.redshift_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.redshift_state;
    let what = "Redshift clusters read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: redshift:DescribeClusters")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("redshift:DescribeClusters") && !text.contains("ra3.xlplus"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/redshiftv2/home?region=us-east-2#clusters";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws redshift describe-clusters "),
        "{line}"
    );
}

#[test]
fn each_audit_log_says_where_it_goes() {
    let s3 = AuditLogging {
        enabled: true,
        destination: "s3".into(),
        bucket: "dw-audit".into(),
        prefix: "warehouse/".into(),
        exports: vec![],
        ..Default::default()
    };
    let rows = log_rows(&s3);
    assert!(rows
        .iter()
        .all(|r| r.enabled && r.destination == "s3://dw-audit/warehouse/"));
    let cloudwatch = AuditLogging {
        destination: "cloudwatch".into(),
        exports: vec!["userlog".into()],
        ..s3.clone()
    };
    let found: Vec<(&str, String)> = log_rows(&cloudwatch)
        .iter()
        .map(|r| (r.kind, r.destination.clone()))
        .collect();
    assert_eq!(
        found,
        [
            ("Connection log", String::new()),
            ("User log", "CloudWatch Logs".to_string()),
            ("User activity log", String::new()),
        ],
        "only the exported ones"
    );
    let off = AuditLogging::default();
    assert!(log_rows(&off)
        .iter()
        .all(|r| !r.enabled && r.destination.is_empty()));
}

/// The page read of `warehouse`: fresh values the row does not have.
fn detail() -> RedshiftClusterDetail {
    RedshiftClusterDetail {
        cluster: RedshiftCluster {
            version: "1.0".into(),
            database: "dev".into(),
            vpc_id: "vpc-0dw".into(),
            security_groups: vec!["sg-0dw".into(), "sg-1dw".into()],
            public: Some(false),
            encrypted: Some(true),
            enhanced_vpc_routing: Some(true),
            snapshot_retention: Some(7),
            roles: vec![RedshiftRole {
                arn: "arn:aws:iam::123456789012:role/redshift-copy".into(),
                status: "in-sync".into(),
                default: true,
            }],
            cluster_nodes: vec![
                RedshiftNode {
                    role: "LEADER".into(),
                    private_ip: "10.0.0.10".into(),
                    public_ip: String::new(),
                },
                RedshiftNode {
                    role: "COMPUTE-0".into(),
                    private_ip: "10.0.0.11".into(),
                    public_ip: String::new(),
                },
            ],
            tags: vec![("team".into(), "data".into())],
            namespace: "ns-uuid-1".into(),
            modify_status: "modifying".into(),
            pending_values: "Nodes: 4".into(),
            allow_version_upgrade: Some(true),
            parameter_groups: vec!["default.redshift-1.0 (in-sync)".into()],
            ..warehouse()
        },
        logging: Ok(AuditLogging {
            enabled: true,
            destination: "s3".into(),
            bucket: "dw-audit".into(),
            prefix: "warehouse/".into(),
            exports: vec![],
            last_delivery: "2024-01-02 03:04:05 (UTC)".into(),
            ..Default::default()
        }),
        snapshots: Some(Ok(vec![RedshiftSnapshot {
            id: "nightly-1".into(),
            status: "available".into(),
            kind: "automated".into(),
            size_mb: Some(2048),
            nodes: Some(2),
            ..Default::default()
        }])),
        datashares: Some(Ok(vec![RedshiftDatashare {
            name: "ns-1/sales".into(),
            consumers: vec!["999999999999".into()],
            status: "ACTIVE".into(),
            ..Default::default()
        }])),
    }
}

/// The page of `warehouse`, its read finished with `result`. Boxed: the
/// app is large, and a test future holding several overflows the stack.
async fn entered(result: Result<RedshiftClusterDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "redshift:cluster:warehouse");
    let view = app.redshift_state.view.as_mut().expect("Enter opens it");
    let what = "Redshift cluster read failed";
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
    assert_eq!(app.breadcrumbs(), "Redshift > Clusters > warehouse");
    let text = screen(&app);
    for field in [
        "Cluster identifier: warehouse",
        "Status: Available",
        "Node type: ra3.xlplus",
        "Total storage: 4096 GiB",
        "Security groups: sg-0dw, sg-1dw",
        "Publicly accessible: No",
        "Encrypted: Yes",
        "Enhanced VPC routing: Enabled",
        "Snapshot retention: 7 days",
        "Cluster namespace: ns-uuid-1",
        "Modify status: Modifying",
        "Pending modified values: Nodes: 4",
        "Allow version upgrade: Yes",
        "Parameter group: default.redshift-1.0 (in-sync)",
        "Last audit log delivery: 2024-01-02 03:04:05 (UTC)",
        "Admin password secret: -",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Nodes ⋮ Audit logging ⋮ IAM roles ⋮ Snapshots ⋮ Datashares ⋮ Tags")
            && text.contains("Nodes (2)"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Audit logging (3)") && text.contains("s3://dw-audit/warehouse/"),
        "{text}"
    );
    let view = app.redshift_state.view.as_ref().unwrap();
    let order: Vec<_> = view.logs.filtered().iter().map(|l| l.kind).collect();
    assert_eq!(
        order,
        ["Connection log", "User log", "User activity log"],
        "in the order the cluster writes them"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("IAM roles (1)") && text.contains("role/redshift-copy"),
        "{text}"
    );
    for _ in 0..3 {
        press(&mut app, KeyCode::Tab);
    }
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[tokio::test]
async fn a_page_shows_only_the_identifier_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Cluster identifier: warehouse"), "{text}");
    assert!(
        text.contains("Node type: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn snapshots_and_datashares_are_tabs_that_fail_alone() {
    let mut app = entered(Ok(detail())).await;
    for _ in 0..3 {
        press(&mut app, KeyCode::Tab);
    }
    let text = screen(&app);
    assert!(
        text.contains("Snapshots (1)") && text.contains("nightly-1") && text.contains("2 GiB"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Datashares (1)") && text.contains("ns-1/sales") && text.contains("Active"),
        "{text}"
    );
    let mut app = entered(Ok(RedshiftClusterDetail {
        datashares: Some(Err(
            "Redshift DescribeDataSharesForProducer: AccessDenied".into()
        )),
        ..detail()
    }))
    .await;
    for _ in 0..4 {
        press(&mut app, KeyCode::Tab);
    }
    let text = screen(&app);
    assert!(text.contains("DescribeDataSharesForProducer"), "{text}");
    assert!(text.contains("Node type: ra3.xlplus"), "the details stay");
}

#[tokio::test]
async fn failed_logging_leaves_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(RedshiftClusterDetail {
        logging: Err("Redshift DescribeLoggingStatus: AccessDenied".into()),
        ..detail()
    }))
    .await;
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("DescribeLoggingStatus"), "{text}");
    assert!(text.contains("Node type: ra3.xlplus"), "the details stay");

    let denied = "AccessDenied: redshift:DescribeClusters";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Node type: unavailable"), "{text}");
    assert!(!text.contains("10.0.0.11"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_cluster() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/redshiftv2/home?region=us-east-2#cluster-details?cluster=warehouse";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WAREHOUSE));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for operation in [
        "describe-clusters",
        "describe-logging-status",
        "describe-clusters",
        "describe-cluster-snapshots",
        "describe-data-shares-for-producer",
        "describe-clusters",
    ] {
        let text = line(&app);
        let start = format!("aws redshift {operation} ");
        let id = if operation == "describe-data-shares-for-producer" {
            r#""ProducerArn":"#
        } else {
            r#""ClusterIdentifier":"warehouse""#
        };
        assert!(text.starts_with(&start) && text.contains(id), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn clusters_are_bookmarkable_targets_of_event_history_and_config() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    let analytics = "arn:aws:redshift:us-east-2:123456789012:cluster:analytics";
    for (app, id, arn) in [
        (&list, "analytics", analytics),
        (&page, "warehouse", WAREHOUSE),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.arn.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::RedshiftCluster, id, arn, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [id, arn]);
        assert_eq!(region, "us-east-2");
        assert!(
            crate::config_timeline::available(app),
            "Config records them"
        );
    }
}

#[tokio::test]
async fn a_cluster_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WAREHOUSE).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::RedshiftCluster, "warehouse")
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
    assert_eq!(app.current_service, Service::RedshiftClusters);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.redshift_state.pending.as_deref(), Some("warehouse"));
    let scope = scope(&app);
    let state = &mut app.redshift_state;
    let what = "Redshift clusters read";
    state
        .drive(&scope, what, async { Ok(vec![analytics(), warehouse()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.redshift_state.view.as_ref().expect("its page");
    assert_eq!(view.source.id, "warehouse");
    assert_eq!(app.redshift_state.list.rows.items.len(), 1, "only its row");
}

#[test]
fn a_cluster_found_by_its_arn_copies_describe_clusters() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(WAREHOUSE).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws redshift describe-clusters ")
            && line.contains(r#""ClusterIdentifier":"warehouse""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_cluster_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, id) in [(list, "analytics"), (page, "warehouse")] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(selected.id, id, "the entered page, else the selected row");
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
