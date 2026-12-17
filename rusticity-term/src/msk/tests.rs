//! App-level tests for MSK › Clusters: registration, the console columns,
//! states, filter, fresh-only refresh and failure, console and CLI; then the
//! cluster page: Details from the fresh read only, the Brokers, Bootstrap
//! servers, Operations and Tags tabs, a failed section or page read,
//! bookmarks, Event history, related resources and an ARN open. No test
//! makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const WEB_ARN: &str = "arn:aws:kafka:us-east-2:999999999999:cluster/web/abc-1";
const EVENTS_ARN: &str = "arn:aws:kafka:us-east-2:999999999999:cluster/events/def-2";

fn web() -> Cluster {
    Cluster {
        name: "web".into(),
        arn: WEB_ARN.into(),
        state: "ACTIVE".into(),
        cluster_type: "PROVISIONED".into(),
        kafka_version: "3.6.0".into(),
        broker_type: "kafka.m5.large".into(),
        brokers: Some(3),
        created: "2026-12-01 10:00:00 (UTC)".into(),
    }
}

fn events() -> Cluster {
    Cluster {
        name: "events".into(),
        arn: EVENTS_ARN.into(),
        state: "REBOOTING_BROKER".into(),
        cluster_type: "SERVERLESS".into(),
        created: "2026-12-02 10:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::MskClusters;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.msk_state.list.rows.items = vec![web(), events()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(240, 60)).unwrap();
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
    let list = &app.msk_state.list;
    list.filtered().iter().map(|r| r.name.clone()).collect()
}

#[test]
fn the_list_follows_lambda_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("MSK › Clusters"), at("Lambda › Layers") + 1);
    assert_eq!(Service::MskClusters.name(), "MSK › Clusters");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "msk ›".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::MskClusters);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "MSK > Clusters");
}

#[test]
fn clusters_show_the_console_columns_by_name_with_their_states() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::MskClusters);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.msk_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["events", "web"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Clusters (2)") && text.contains("Cluster name ↑"),
        "{text}"
    );
    for cell in [
        "Active",
        "Rebooting broker",
        "Provisioned",
        "Serverless",
        "3.6.0",
        "kafka.m5.large",
        "2026-12-01 10:00:00 (UTC)",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(!text.contains(WEB_ARN), "the ARN is hidden: {text}");
    assert_eq!(STATES.color("Active"), Some(Color::Green));
    for busy in ["Creating", "Updating", "Maintenance", "Rebooting broker"] {
        assert_eq!(STATES.color(busy), Some(Color::Yellow), "{busy}");
    }
    for bad in ["Failed", "Deleting"] {
        assert_eq!(STATES.color(bad), Some(Color::Red), "{bad}");
    }
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.msk_state.list.rows.filter = "serverless".into();
    assert_eq!(names(&app), ["events"]);
    app.msk_state.list.rows.filter = "cluster/web".into();
    assert_eq!(names(&app), ["web"], "hidden columns match too");
    app.msk_state.list.rows.filter = "broker type:m5".into();
    assert_eq!(names(&app), ["web"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.msk_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.msk_state;
    let what = "MSK clusters read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: kafka:ListClustersV2")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("kafka:ListClustersV2") && !text.contains("kafka.m5.large"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/msk/home?region=us-east-2#/clusters";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws kafka list-clusters-v2 ") && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of `web`: fresh values the row does not have.
fn detail() -> ClusterDetail {
    ClusterDetail {
        cluster: Cluster {
            kafka_version: "3.7.0".into(),
            ..web()
        },
        state_message: String::new(),
        active_operation: String::new(),
        storage_per_broker: Some(100),
        storage_mode: "LOCAL".into(),
        metadata_mode: "KRaft",
        client_broker_encryption: "TLS".into(),
        in_cluster_encryption: Some(true),
        kms_key: "arn:aws:kms:us-east-2:999999999999:key/k-1".into(),
        authentication: vec!["IAM", "SASL/SCRAM"],
        certificate_authorities: vec![],
        monitoring: "PER_BROKER".into(),
        jmx_exporter: Some(true),
        node_exporter: Some(false),
        log_group: "/msk/web".into(),
        log_bucket: "logs".into(),
        log_prefix: "web".into(),
        firehose_stream: String::new(),
        configuration_arn: "arn:aws:kafka:us-east-2:999999999999:configuration/conf/c-1".into(),
        configuration_revision: Some(2),
        subnets: vec!["subnet-a".into(), "subnet-b".into()],
        security_groups: vec!["sg-1".into()],
        tags: vec![("team".into(), "web".into())],
        brokers: Some(Ok(vec![Broker {
            id: Some(1.0),
            client_subnet: "subnet-a".into(),
            client_ip: "10.0.0.5".into(),
            instance_type: "kafka.m5.large".into(),
            endpoints: vec!["b-1.web.kafka.us-east-2.amazonaws.com".into()],
            eni: "eni-1".into(),
        }])),
        bootstrap: Some(Ok(vec![BootstrapServers {
            authentication: "IAM",
            network: "Private",
            servers: "b-1.web:9098,b-2.web:9098".into(),
        }])),
        operations: Some(Ok(vec![Operation {
            arn: "op-1".into(),
            operation_type: "UPDATE_BROKER_COUNT".into(),
            state: "UPDATE_COMPLETE".into(),
            start: "2026-12-01 10:00:00 (UTC)".into(),
            end: "2026-12-01 10:30:00 (UTC)".into(),
        }])),
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<ClusterDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let key = format!("msk:cluster:{WEB_ARN}");
    let scope = crate::async_read::ReadScope::from_app(&app, &key);
    let view = app.msk_state.view.as_mut().expect("Enter opens it");
    let what = "MSK cluster read failed";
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
    assert_eq!(app.breadcrumbs(), "MSK > Clusters > web");
    let text = screen(&app);
    for field in [
        "Cluster name: web",
        "Apache Kafka version: 3.7.0",
        "Metadata mode: KRaft",
        "EBS storage volume per broker: 100 GiB",
        "Storage mode: EBS storage only",
        "Encryption between clients and brokers: TLS encryption",
        "Encryption within the cluster: Enabled",
        "Authentication: IAM, SASL/SCRAM",
        "Monitoring level: Enhanced broker-level monitoring",
        "Open monitoring with Prometheus: JMX Exporter",
        "CloudWatch Logs log group: /msk/web",
        "S3 bucket: s3://logs/web",
        "Configuration revision: 2",
        "Subnets: subnet-a, subnet-b",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Brokers ⋮ Bootstrap servers ⋮ Operations ⋮ Tags"),
        "{text}"
    );
    assert!(
        text.contains("b-1.web.kafka.us-east-2.amazonaws.com") && text.contains("10.0.0.5"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Bootstrap servers (1)") && text.contains("b-1.web:9098,b-2.web:9098"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in ["Operations (1)", "Update broker count", "Update complete"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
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
    assert!(text.contains("Cluster name: web"), "{text}");
    assert!(
        text.contains("Apache Kafka version: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(ClusterDetail {
        brokers: Some(Err("MSK ListNodes: ForbiddenException".into())),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListNodes"), "{text}");
    assert!(text.contains("Metadata mode: KRaft"), "the details stay");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("b-1.web:9098"), "{text}");

    let app = entered(Err("AccessDenied: kafka:DescribeClusterV2".into())).await;
    let text = screen(&app);
    assert!(text.contains("Apache Kafka version: unavailable"), "{text}");
    assert!(!text.contains("10.0.0.5"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_cluster() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/msk/home?region=us-east-2#/cluster/arn%3Aaws%3Akafka%3Aus-east-2%3A999999999999%3Acluster%2Fweb%2Fabc-1/view";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WEB_ARN));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("list-nodes", WEB_ARN),
        ("get-bootstrap-brokers", WEB_ARN),
        ("list-cluster-operations-v2", WEB_ARN),
        ("list-tags-for-resource", WEB_ARN),
    ] {
        let text = line(&app);
        let start = format!("aws kafka {operation} ");
        assert!(text.starts_with(&start) && text.contains(input), "{text}");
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
    for (app, name, arn) in [(&list, "events", EVENTS_ARN), (&page, "web", WEB_ARN)] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::MskCluster, arn, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [arn], "MSK calls name the ARN");
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn ctrl_l_reads_what_the_cluster_runs_with() {
    let mut list = Box::new(app());
    press(&mut list, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, arn) in [(list, WEB_ARN), (page, WEB_ARN)] {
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
fn a_cluster_found_by_its_arn_copies_describe_cluster_v2() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(WEB_ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    let input = format!(r#""ClusterArn":"{WEB_ARN}""#);
    assert!(
        line.starts_with("aws kafka describe-cluster-v2 ")
            && line.contains(&input)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn a_cluster_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WEB_ARN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str(), target.name.as_str()),
        (ResourceKind::MskCluster, WEB_ARN, "web")
    );
    let mut app = Box::new(App::new_without_client(
        "beta".into(),
        Some("eu-west-1".into()),
    ));
    app.aws.config.account_id = "999999999999".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::MskClusters);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.msk_state.pending.as_deref(), Some(WEB_ARN));
    let scope = scope(&app);
    let state = &mut app.msk_state;
    let what = "MSK clusters read";
    state
        .drive(&scope, what, async { Ok(vec![events(), web()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.msk_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "web");
    assert_eq!(app.msk_state.list.rows.items.len(), 1, "only its row");
    assert_eq!(
        app.breadcrumbs(),
        "MSK > Clusters > web",
        "named by its name, not its ARN"
    );
}
