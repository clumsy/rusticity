//! App-level tests for ElastiCache › Caches: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the cache page: Details from the fresh read only, the Nodes and Tags
//! tabs, a failed tags or page read, bookmarks, Event history, Config,
//! related resources and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::elasticache::{Backup, LogDelivery, Shard, SubnetGroup};
use rusticity_core::finder::{Resource, ResourceKind};

const WEB: &str = "arn:aws:elasticache:us-east-2:123456789012:replicationgroup:web";

fn node(name: &str, role: &str, zone: &str) -> CacheNode {
    CacheNode {
        name: name.into(),
        shard: "0001".into(),
        role: role.into(),
        zone: zone.into(),
        status: "available".into(),
        endpoint: format!("{name}.abc.use2.cache.amazonaws.com:6379"),
        node_type: "cache.t4g.small".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
    }
}

fn web() -> Cache {
    Cache {
        name: "web".into(),
        arn: WEB.into(),
        group: true,
        engine: "valkey".into(),
        engine_version: "8.0.1".into(),
        node_type: "cache.t4g.small".into(),
        status: "available".into(),
        shards: Some(1),
        nodes: vec![
            node("web-001", "primary", "us-east-2a"),
            node("web-002", "replica", "us-east-2b"),
        ],
        cluster_mode: "disabled".into(),
        multi_az: "enabled".into(),
        automatic_failover: "enabled".into(),
        transit_encryption: Some(true),
        at_rest_encryption: Some(true),
        description: "Web cache".into(),
        endpoint: "web.abc.ng.0001.use2.cache.amazonaws.com:6379".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
        subnet_group: "private".into(),
        ..Default::default()
    }
}

fn sessions() -> Cache {
    Cache {
        name: "sessions".into(),
        arn: "arn:aws:elasticache:us-east-2:123456789012:cluster:sessions".into(),
        engine: "memcached".into(),
        engine_version: "1.6.22".into(),
        node_type: "cache.t4g.micro".into(),
        status: "create-failed".into(),
        nodes: vec![CacheNode {
            name: "0001".into(),
            zone: "us-east-2a".into(),
            status: "available".into(),
            ..Default::default()
        }],
        transit_encryption: Some(false),
        at_rest_encryption: Some(false),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::ElastiCacheCaches;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.elasticache_state.list.rows.items = vec![web(), sessions()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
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
    let list = &app.elasticache_state.list;
    list.filtered().iter().map(|c| c.name.clone()).collect()
}

fn cell(column: &str, cache: &Cache) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(cache))
}

#[test]
fn the_list_follows_eks_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("ElastiCache › Caches"), at("EKS › Clusters") + 1);
    assert_eq!(Service::ElastiCacheCaches.name(), "ElastiCache › Caches");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "elasticache".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::ElastiCacheCaches);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "ElastiCache > Caches");
}

#[test]
fn caches_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::ElastiCacheCaches);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.elasticache_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["sessions", "web"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Caches (2)") && text.contains("Name ↑"),
        "{text}"
    );
    assert!(!text.contains("Web cache"), "the description is hidden");

    let (web, sessions) = (web(), sessions());
    for (column, cache, expected) in [
        ("Status", &web, "Available"),
        ("Status", &sessions, "Create failed"),
        ("Engine", &web, "Valkey"),
        ("Engine", &sessions, "Memcached"),
        ("Shards", &web, "1"),
        ("Shards", &sessions, "-"),
        ("Nodes", &web, "2"),
        ("Cluster mode", &web, "Disabled"),
        ("Cluster mode", &sessions, "-"),
        ("Multi-AZ", &web, "Enabled"),
        ("Automatic failover", &web, "Enabled"),
        ("Data tiering", &web, "-"),
        ("Encryption in transit", &web, "Yes"),
        ("Encryption at rest", &sessions, "No"),
    ] {
        assert_eq!(cell(column, cache), expected, "{column} of {}", cache.name);
    }
    assert_eq!(cell("Nodes", &Cache::default()), "-", "not read");
    assert_eq!(engine("redis"), "Redis OSS");
    assert_eq!(STATES.style("Available").fg, Some(Color::Green));
    assert_eq!(STATES.style("Modifying").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Create failed").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.elasticache_state.list.rows.filter = "memcached".into();
    assert_eq!(names(&app), ["sessions"]);
    app.elasticache_state.list.rows.filter = "web cache".into();
    assert_eq!(names(&app), ["web"], "hidden columns match too");
    app.elasticache_state.list.rows.filter = "engine:valkey".into();
    assert_eq!(names(&app), ["web"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.elasticache_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.elasticache_state;
    let what = "ElastiCache caches read";
    let denied = async {
        Err(anyhow::anyhow!(
            "AccessDenied: elasticache:DescribeReplicationGroups"
        ))
    };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    let shown = text.contains("elasticache:DescribeReplicationGroups");
    assert!(shown && !text.contains("Valkey"), "{text}");
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/elasticache/home?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    let list = "aws elasticache describe-cache-clusters ";
    assert!(
        line.starts_with(list) && line.contains("ShowCacheNodeInfo"),
        "{line}"
    );
}

/// The page read of `web`: fresh values the row does not have.
fn detail() -> CacheDetail {
    CacheDetail {
        cache: Cache {
            engine_version: "8.1.0".into(),
            nodes: vec![
                node("web-001", "primary", "us-east-2a"),
                node("web-002", "replica", "us-east-2b"),
                node("web-003", "replica", "us-east-2c"),
            ],
            kms_key: "arn:aws:kms:us-east-2:123456789012:key/k1".into(),
            data_tiering: "disabled".into(),
            reader_endpoint: "web-ro.abc.use2.cache.amazonaws.com:6379".into(),
            global_datastore: "gds".into(),
            global_datastore_role: "primary".into(),
            network_type: "dual_stack".into(),
            ip_discovery: "ipv4".into(),
            subnet_group: "private".into(),
            security_groups: vec!["sg-1".into(), "sg-2".into()],
            transit_encryption_mode: "preferred".into(),
            user_groups: vec!["ug-1".into()],
            maintenance_window: "sun:05:00-sun:06:00".into(),
            auto_minor_version_upgrade: Some(true),
            sns_topic: "arn:aws:sns:us-east-2:123456789012:cache".into(),
            backup_retention: Some(7),
            backup_window: "03:00-04:00".into(),
            shard_list: vec![Shard {
                name: "0001".into(),
                status: "available".into(),
                slots: "0-5461".into(),
                nodes: 3,
            }],
            logs: vec![LogDelivery {
                log_type: "slow-log".into(),
                format: "json".into(),
                destination_type: "cloudwatch-logs".into(),
                destination: "/cache/slow".into(),
                status: "active".into(),
            }],
            ..web()
        },
        tags: Some(Ok(vec![("team".into(), "web".into())])),
        subnet_group: Some(Ok(SubnetGroup {
            vpc_id: "vpc-1".into(),
            subnet_ids: vec!["subnet-a".into(), "subnet-b".into()],
        })),
        backups: Some(Ok(vec![Backup {
            name: "web-daily".into(),
            status: "available".into(),
            source: "automated".into(),
            created: "2026-12-02 03:00:00 (UTC)".into(),
            shards: Some(1),
        }])),
        service_updates: Some(Err("ElastiCache DescribeUpdateActions: AccessDenied".into())),
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<CacheDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let key = "elasticache:cache:web";
    let scope = crate::async_read::ReadScope::from_app(&app, key);
    let view = app.elasticache_state.view.as_mut().expect("Enter opens it");
    let what = "ElastiCache cache read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = view.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(poll(&mut app).await);
    app
}

#[tokio::test]
async fn the_details_and_tabs_show_the_fresh_read() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(app.breadcrumbs(), "ElastiCache > Caches > web");
    let text = screen(&app);
    for field in [
        "Name: web",
        "Engine: Valkey",
        "Engine version: 8.1.0",
        "Nodes: 3",
        "Automatic failover: Enabled",
        "KMS key: arn:aws:kms:us-east-2:123456789012:key/k1",
        "Data tiering: Disabled",
        "Reader endpoint: web-ro.abc.use2.cache.amazonaws.com:6379",
        "Global datastore: gds (Primary)",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Nodes ⋮ Shards ⋮ Network and security ⋮ Logs ⋮ Maintenance and backups ⋮ Backups ⋮ Service updates ⋮ Tags")
            && text.contains("Nodes (3)"),
        "{text}"
    );
    assert!(
        text.contains("web-003") && text.contains("Replica"),
        "{text}"
    );
    assert!(text.contains("Node type") && text.contains("cache.t4g.small"));
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("0001") && text.contains("0-5461") && text.contains("Available"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for setting in [
        "Network type",
        "Dual stack",
        "vpc-1",
        "subnet-a, subnet-b",
        "sg-1, sg-2",
        "Preferred",
        "ug-1",
    ] {
        assert!(text.contains(setting), "{setting}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Slow log")
            && text.contains("CloudWatch Logs")
            && text.contains("/cache/slow"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("sun:05:00-sun:06:00")
            && text.contains("7 day(s)")
            && text.contains("03:00-04:00"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("web-daily") && text.contains("Automated") && text.contains("2026-12-02"),
        "{text}"
    );
    // Its own read failed, and only its table says so.
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("DescribeUpdateActions"), "{text}");
    assert!(text.contains("Name: web"), "the page stays");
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
    assert!(text.contains("Name: web"), "{text}");
    assert!(
        text.contains("Engine version: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn failed_tags_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(CacheDetail {
        tags: Some(Err("ElastiCache ListTagsForResource: AccessDenied".into())),
        ..detail()
    }))
    .await;
    for _ in 0..7 {
        press(&mut app, KeyCode::Tab);
    }
    let text = screen(&app);
    assert!(text.contains("ListTagsForResource"), "{text}");
    assert!(text.contains("Engine version: 8.1.0"), "the details stay");

    let denied = "AccessDenied: elasticache:DescribeReplicationGroups";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Engine version: unavailable"), "{text}");
    assert!(!text.contains("web-001"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_cache() {
    let mut app = entered(Ok(detail())).await;
    let url =
        "https://us-east-2.console.aws.amazon.com/elasticache/home?region=us-east-2#/valkey/web";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WEB));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    let nodes = line(&app);
    let group = r#""ReplicationGroupId":"web""#;
    assert!(
        nodes.starts_with("aws elasticache describe-replication-groups ") && nodes.contains(group),
        "{nodes}"
    );
    press(&mut app, KeyCode::Tab);
    assert!(line(&app).starts_with("aws elasticache describe-replication-groups "));
    press(&mut app, KeyCode::Tab);
    let network = line(&app);
    assert!(
        network.starts_with("aws elasticache describe-cache-subnet-groups ")
            && network.contains("private"),
        "{network}"
    );
    press(&mut app, KeyCode::Tab);
    assert!(line(&app).starts_with("aws elasticache describe-replication-groups "));
    press(&mut app, KeyCode::Tab);
    assert!(line(&app).starts_with("aws elasticache describe-replication-groups "));
    press(&mut app, KeyCode::Tab);
    let backups = line(&app);
    assert!(
        backups.starts_with("aws elasticache describe-snapshots ") && backups.contains(group),
        "{backups}"
    );
    press(&mut app, KeyCode::Tab);
    let updates = line(&app);
    assert!(
        updates.starts_with("aws elasticache describe-update-actions ")
            && updates.contains(r#""ReplicationGroupIds":["web"]"#),
        "{updates}"
    );
    press(&mut app, KeyCode::Tab);
    let tags = line(&app);
    assert!(
        tags.starts_with("aws elasticache list-tags-for-resource ") && tags.contains(WEB),
        "{tags}"
    );
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn caches_are_bookmarkable_targets_of_event_history_and_config() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    let sessions = "arn:aws:elasticache:us-east-2:123456789012:cluster:sessions";
    for (app, name, arn) in [(&list, "sessions", sessions), (&page, "web", WEB)] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.arn.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::Cache, name, arn, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [name, arn]);
        assert_eq!(region, "us-east-2");
        assert!(
            crate::config_timeline::available(app),
            "Config records them"
        );
    }
}

#[tokio::test]
async fn a_cache_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WEB).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::Cache, "web")
    );
    let mut app = App::new_without_client("beta".into(), Some("eu-west-1".into()));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::ElastiCacheCaches);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.elasticache_state.pending.as_deref(), Some("web"));
    let scope = scope(&app);
    let state = &mut app.elasticache_state;
    let what = "ElastiCache caches read";
    state
        .drive(&scope, what, async { Ok(vec![sessions(), web()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.elasticache_state.view.as_ref().expect("its page");
    assert!(view.source.group, "the replication group, read as one");
    assert_eq!(
        app.elasticache_state.list.rows.items.len(),
        1,
        "only its row"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_cache_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, name) in [(list, "sessions"), (page, "web")] {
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
