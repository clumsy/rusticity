//! App-level tests for EMR › Clusters: registration, the console columns,
//! states, newest-first order, filter, fresh-only refresh and failure,
//! console and CLI; then the cluster page: Details from the fresh read
//! only, the Instances, Steps, Bootstrap actions and Tags tabs, a failed
//! section or page read, bookmarks, Event history, related resources and
//! an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const WEB_ID: &str = "j-WEB";
const OLD_ID: &str = "j-OLD";
const WEB_ARN: &str = "arn:aws:elasticmapreduce:us-east-2:999999999999:cluster/j-WEB";
const OLD_ARN: &str = "arn:aws:elasticmapreduce:us-east-2:999999999999:cluster/j-OLD";

fn web() -> Cluster {
    Cluster {
        name: "web".into(),
        id: WEB_ID.into(),
        arn: WEB_ARN.into(),
        state: "WAITING".into(),
        created: "2026-12-02 10:00:00 (UTC)".into(),
        elapsed_seconds: Some(3600),
        normalized_instance_hours: Some(48),
    }
}

fn old() -> Cluster {
    Cluster {
        name: "old".into(),
        id: OLD_ID.into(),
        arn: OLD_ARN.into(),
        state: "TERMINATED_WITH_ERRORS".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
        elapsed_seconds: Some(90),
        normalized_instance_hours: Some(8),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::EmrClusters;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.emr_state.list.rows.items = vec![old(), web()].into();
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
    let list = &app.emr_state.list;
    list.filtered().iter().map(|r| r.name.clone()).collect()
}

#[test]
fn the_list_follows_elasticache_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("EMR › Clusters"), at("ElastiCache › Caches") + 1);
    assert_eq!(Service::EmrClusters.name(), "EMR › Clusters");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "emr ›".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::EmrClusters);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "EMR > Clusters");
}

#[test]
fn clusters_show_the_console_columns_newest_first_with_their_states() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::EmrClusters);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.emr_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["web", "old"], "newest first");
    let text = screen(&app);
    assert!(
        text.contains("Clusters (2)") && text.contains("Creation time ↓"),
        "{text}"
    );
    for cell in [
        "Waiting",
        "Terminated with errors",
        "j-WEB",
        "1h",
        "1m 30s",
        "48",
        "2026-12-02 10:00:00 (UTC)",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(!text.contains(WEB_ARN), "the ARN is hidden: {text}");
    for good in ["Running", "Waiting"] {
        assert_eq!(STATES.color(good), Some(Color::Green), "{good}");
    }
    for busy in ["Starting", "Bootstrapping", "Terminating"] {
        assert_eq!(STATES.color(busy), Some(Color::Yellow), "{busy}");
    }
    assert_eq!(STATES.color("Terminated with errors"), Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.emr_state.list.rows.filter = "errors".into();
    assert_eq!(names(&app), ["old"]);
    app.emr_state.list.rows.filter = "cluster/j-web".into();
    assert_eq!(names(&app), ["web"], "hidden columns match too");
    app.emr_state.list.rows.filter = "cluster id:j-old".into();
    assert_eq!(names(&app), ["old"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.emr_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.emr_state;
    let what = "EMR clusters read";
    let denied = async {
        Err(anyhow::anyhow!(
            "AccessDenied: elasticmapreduce:ListClusters"
        ))
    };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("elasticmapreduce:ListClusters") && !text.contains("j-WEB"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/emr/home?region=us-east-2#/clusters";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws emr list-clusters ") && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of `web`: fresh values the row does not have.
fn detail() -> ClusterDetail {
    ClusterDetail {
        cluster: Cluster {
            state: "RUNNING".into(),
            ..web()
        },
        state_reason: "ALL_STEPS_COMPLETED: Steps done".into(),
        ready: String::new(),
        ended: String::new(),
        collection: "INSTANCE_GROUP".into(),
        release_label: "emr-7.1.0".into(),
        applications: vec!["Hadoop 3.3.6".into(), "Spark 3.5.0".into()],
        auto_terminate: Some(false),
        termination_protected: Some(true),
        step_concurrency: Some(2),
        log_uri: "s3://emr-logs/web/".into(),
        service_role: "EMR_DefaultRole".into(),
        instance_profile: "EMR_EC2_DefaultRole".into(),
        subnet: "subnet-a".into(),
        primary_security_group: "sg-m".into(),
        core_security_group: "sg-s".into(),
        service_access_security_group: "sg-a".into(),
        additional_primary_security_groups: vec!["sg-m2".into(), "sg-m3".into()],
        additional_core_security_groups: vec![],
        primary_public_dns: "ec2-1.compute.amazonaws.com".into(),
        security_configuration: "sec".into(),
        tags: vec![("team".into(), "web".into())],
        idle_timeout: Ok(Some(3600)),
        instances: Some(Ok(vec![InstanceGroup {
            name: "Core".into(),
            node_type: "Core".into(),
            market: "Spot".into(),
            instance_type: "m5.2xlarge".into(),
            requested: Some(4),
            running: Some(3),
            state: "RESIZING".into(),
        }])),
        steps: Some(Ok(vec![Step {
            name: "load-data".into(),
            state: "COMPLETED".into(),
            action_on_failure: "CANCEL_AND_WAIT".into(),
            start: "2026-12-02 10:05:00 (UTC)".into(),
            end: "2026-12-02 10:07:00 (UTC)".into(),
            elapsed_seconds: Some(120),
        }])),
        bootstrap_actions: Some(Ok(vec![BootstrapAction {
            name: "install".into(),
            script_path: "s3://scripts/install.sh".into(),
            args: vec!["-v".into(), "1".into()],
        }])),
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<ClusterDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Enter);
    let key = format!("emr:cluster:{WEB_ID}");
    let scope = crate::async_read::ReadScope::from_app(&app, &key);
    let view = app.emr_state.view.as_mut().expect("Enter opens it");
    assert_eq!(view.source.id, WEB_ID, "the newest is first");
    let what = "EMR cluster read failed";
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
    assert_eq!(app.breadcrumbs(), "EMR > Clusters > web");
    let text = screen(&app);
    for field in [
        "Cluster name: web",
        "Cluster ID: j-WEB",
        "Status: Running",
        "Status reason: ALL_STEPS_COMPLETED: Steps done",
        "Release label: emr-7.1.0",
        "Applications: Hadoop 3.3.6, Spark 3.5.0",
        "Auto-termination: After 1h idle",
        "Step concurrency level: 2",
        "Termination protection: Enabled",
        "Log URI: s3://emr-logs/web/",
        "Primary node public DNS: ec2-1.compute.amazonaws.com",
        "Amazon EMR service role: EMR_DefaultRole",
        "EC2 instance profile: EMR_EC2_DefaultRole",
        "Subnet: subnet-a",
        "Primary node security group: sg-m",
        "Additional primary node security groups: sg-m2, sg-m3",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Instances ⋮ Steps ⋮ Bootstrap actions ⋮ Tags"),
        "{text}"
    );
    for cell in ["m5.2xlarge", "Spot", "Resizing"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in [
        "Steps (1)",
        "load-data",
        "Completed",
        "Cancel and wait",
        "2m",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("s3://scripts/install.sh") && text.contains("-v 1"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[test]
fn auto_termination_reads_as_the_console_words_it() {
    let d = |idle, auto| ClusterDetail {
        idle_timeout: idle,
        auto_terminate: auto,
        ..detail()
    };
    assert_eq!(
        auto_termination(&d(Ok(Some(90)), Some(false))),
        "After 1m 30s idle"
    );
    assert_eq!(
        auto_termination(&d(Ok(None), Some(true))),
        "After the last step"
    );
    assert_eq!(auto_termination(&d(Ok(None), Some(false))), "Disabled");
    assert_eq!(
        auto_termination(&d(Err("denied".into()), None)),
        "unavailable"
    );
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Cluster name: web"), "{text}");
    assert!(
        text.contains("Release label: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(ClusterDetail {
        instances: Some(Err("EMR ListInstanceGroups: AccessDenied".into())),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListInstanceGroups"), "{text}");
    assert!(
        text.contains("Release label: emr-7.1.0"),
        "the details stay"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("load-data"), "{text}");

    let app = entered(Err("AccessDenied: elasticmapreduce:DescribeCluster".into())).await;
    let text = screen(&app);
    assert!(text.contains("Release label: unavailable"), "{text}");
    assert!(!text.contains("m5.2xlarge"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_cluster() {
    let mut app = entered(Ok(detail())).await;
    let url =
        "https://us-east-2.console.aws.amazon.com/emr/home?region=us-east-2#/clusterDetails/j-WEB";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WEB_ARN));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for operation in [
        "describe-cluster",
        "list-steps",
        "describe-cluster",
        "describe-cluster",
    ] {
        let text = line(&app);
        let start = format!("aws emr {operation} ");
        // The AWS CLI writes describe-cluster by hand: it takes a flag.
        let input = if operation == "describe-cluster" {
            "--cluster-id=j-WEB"
        } else {
            r#""ClusterId":"j-WEB""#
        };
        assert!(text.starts_with(&start) && text.contains(input), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

#[tokio::test]
async fn a_fleet_cluster_copies_list_instance_fleets() {
    let mut app = entered(Ok(ClusterDetail {
        collection: "INSTANCE_FLEET".into(),
        ..detail()
    }))
    .await;
    let text = crate::cli_command::invocation(&app).unwrap().display;
    assert!(text.starts_with("aws emr list-instance-fleets "), "{text}");
    press(&mut app, KeyCode::Tab);
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn clusters_are_bookmarkable_targets_of_event_history() {
    let mut list = Box::new(app());
    press(&mut list, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, id, name, names) in [
        (&list, OLD_ID, "old", [OLD_ID, OLD_ARN]),
        (&page, WEB_ID, "web", [WEB_ID, WEB_ARN]),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::EmrCluster, id, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, found, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(found, names);
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn ctrl_l_reads_what_the_cluster_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for mut app in [list, page] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(
            selected.id, WEB_ID,
            "the entered page, else the selected row"
        );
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
fn a_cluster_found_by_its_arn_copies_its_describe_call() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(WEB_ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws emr describe-cluster ")
            && line.contains("--cluster-id=j-WEB")
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn a_cluster_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WEB_ARN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::EmrCluster, WEB_ID)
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
    assert_eq!(app.current_service, Service::EmrClusters);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.emr_state.pending.as_deref(), Some(WEB_ID));
    let scope = scope(&app);
    let state = &mut app.emr_state;
    let what = "EMR clusters read";
    state
        .drive(&scope, what, async { Ok(vec![old(), web()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.emr_state.view.as_ref().expect("its page");
    assert_eq!(<Tables as crate::vpc::page::Page>::id(&view.source), WEB_ID);
    assert_eq!(app.breadcrumbs(), "EMR > Clusters > web");
}

#[tokio::test]
async fn a_tab_is_read_only_the_first_time_it_is_shown() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let steps = detail().steps;
    let mut app = entered(Ok(ClusterDetail {
        steps: None,
        ..detail()
    }))
    .await;
    let started = Arc::new(AtomicBool::new(false));
    let flag = started.clone();
    let read = crate::vpc::page::tab_read(
        async move {
            flag.store(true, Ordering::SeqCst);
            steps.unwrap()
        },
        |d: &mut ClusterDetail, rows| d.steps = Some(rows),
    );
    crate::vpc::page::set_tab_read::<Tables>(&mut app, 1, read);
    Box::pin(poll(&mut app)).await;
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(!started.load(Ordering::SeqCst), "Steps is not on screen");

    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("Loading"), "{}", screen(&app));
    assert!(Box::pin(poll(&mut app)).await, "its read starts");
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await, "and lands");
    assert!(started.load(Ordering::SeqCst));
    let text = screen(&app);
    assert!(text.contains("load-data"), "{text}");
    assert!(!Box::pin(poll(&mut app)).await, "read once");
}
