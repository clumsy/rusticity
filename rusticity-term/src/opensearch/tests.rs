//! App-level tests for OpenSearch › Domains: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the domain page: Details from the fresh read only, the Cluster
//! configuration, Logs and Tags tabs, a failed tags or page read,
//! bookmarks, Event history, Config, related resources and an ARN open. No
//! test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const LOGS: &str = "arn:aws:es:us-east-2:123456789012:domain/logs";

fn logs() -> Domain {
    Domain {
        name: "logs".into(),
        id: "123456789012/logs".into(),
        arn: LOGS.into(),
        status: "Active".into(),
        version: "OpenSearch_2.11".into(),
        instance_type: "r6g.large.search".into(),
        instance_count: Some(3),
        volume_type: "gp3".into(),
        volume_size: Some(100),
        endpoint: "vpc-logs-abc.us-east-2.es.amazonaws.com".into(),
        vpc_id: "vpc-1".into(),
        ..Default::default()
    }
}

fn search() -> Domain {
    Domain {
        name: "search".into(),
        id: "123456789012/search".into(),
        arn: "arn:aws:es:us-east-2:123456789012:domain/search".into(),
        status: "UpgradingEngineVersion".into(),
        version: "Elasticsearch_7.10".into(),
        instance_type: "t3.small.search".into(),
        instance_count: Some(1),
        endpoint: "search-search-xyz.us-east-2.es.amazonaws.com".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::OpenSearchDomains;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.opensearch_state.list.rows.items = vec![search(), logs()].into();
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
    let list = &app.opensearch_state.list;
    list.filtered().iter().map(|d| d.name.clone()).collect()
}

fn cell(column: &str, domain: &Domain) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(domain))
}

#[test]
fn the_list_follows_lambda_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("OpenSearch › Domains"), at("Lambda › Applications") + 1);
    assert_eq!(Service::OpenSearchDomains.name(), "OpenSearch › Domains");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "opensearch".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::OpenSearchDomains);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "OpenSearch > Domains");
}

#[test]
fn domains_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::OpenSearchDomains);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.opensearch_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["logs", "search"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Domains (2)") && text.contains("Name ↑"),
        "{text}"
    );
    let (logs, search) = (logs(), search());
    for (column, domain, expected) in [
        ("Domain status", &logs, "Active"),
        ("Domain status", &search, "Upgrading engine version"),
        ("Version", &logs, "OpenSearch 2.11"),
        ("Version", &search, "Elasticsearch 7.10"),
        ("Data nodes", &logs, "3"),
        ("Storage", &logs, "gp3, 100 GiB"),
        ("Storage", &search, "-"),
        ("VPC", &search, "-"),
    ] {
        assert_eq!(
            cell(column, domain),
            expected,
            "{column} of {}",
            domain.name
        );
    }
    assert_eq!(STATES.style("Active").fg, Some(Color::Green));
    assert_eq!(
        STATES.style("Upgrading engine version").fg,
        Some(Color::Yellow)
    );
    assert_eq!(STATES.style("Isolated").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.opensearch_state.list.rows.filter = "elasticsearch".into();
    assert_eq!(names(&app), ["search"]);
    app.opensearch_state.list.rows.filter = "vpc-logs-abc".into();
    assert_eq!(names(&app), ["logs"], "hidden columns match too");
    app.opensearch_state.list.rows.filter = "instance type:r6g".into();
    assert_eq!(names(&app), ["logs"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.opensearch_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.opensearch_state;
    let what = "OpenSearch domains read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: es:ListDomainNames")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("es:ListDomainNames") && !text.contains("search-search-xyz"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url =
        "https://us-east-2.console.aws.amazon.com/aos/home?region=us-east-2#opensearch/domains";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws opensearch list-domain-names "),
        "{line}"
    );
}

/// The page read of `logs`: fresh values the row does not have.
fn detail() -> DomainDetail {
    DomainDetail {
        domain: Domain {
            subnets: vec!["subnet-1".into(), "subnet-2".into()],
            security_groups: vec!["sg-1".into()],
            zone_awareness: Some(true),
            standby: Some(false),
            encryption_at_rest: Some(true),
            kms_key: "arn:aws:kms:us-east-2:123456789012:key/k1".into(),
            node_to_node: Some(true),
            enforce_https: Some(true),
            tls_policy: "Policy-Min-TLS-1-2-2019-07".into(),
            fine_grained: Some(false),
            iops: Some(3000),
            throughput: Some(125),
            nodes: vec![
                Nodes {
                    role: "Dedicated master nodes".into(),
                    instance_type: "m6g.large.search".into(),
                    count: Some(3),
                },
                Nodes {
                    role: "Data nodes".into(),
                    instance_type: "r6g.large.search".into(),
                    count: Some(3),
                },
            ],
            logs: vec![
                DomainLog {
                    kind: "Search slow logs".into(),
                    enabled: Some(false),
                    log_group_arn: String::new(),
                },
                DomainLog {
                    kind: "Error logs".into(),
                    enabled: Some(true),
                    log_group_arn: "arn:aws:logs:us-east-2:123456789012:log-group:/aws/os/logs"
                        .into(),
                },
            ],
            ip_address_type: "dualstack".into(),
            software_version: "R20240101-P1".into(),
            software_update_available: Some(true),
            software_update_status: "PENDING_UPDATE".into(),
            auto_tune: "ENABLED".into(),
            off_peak_window: "02:30 UTC".into(),
            ..logs()
        },
        packages: Ok(vec![DomainPackage {
            name: "synonyms".into(),
            id: "F1".into(),
            kind: "TXT-DICTIONARY".into(),
            status: "ACTIVE".into(),
            ..Default::default()
        }]),
        vpc_endpoints: Ok(vec![DomainVpcEndpoint {
            id: "aos-1".into(),
            owner: "123456789012".into(),
            status: "ACTIVE".into(),
        }]),
        tags: Ok(vec![("team".into(), "search".into())]),
    }
}

/// The page of `logs`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<DomainDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "opensearch:domain:logs");
    let view = app.opensearch_state.view.as_mut().expect("Enter opens it");
    let what = "OpenSearch domain read failed";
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
    assert_eq!(app.breadcrumbs(), "OpenSearch > Domains > logs");
    let text = screen(&app);
    for field in [
        "Name: logs",
        "Domain status: Active",
        "Version: OpenSearch 2.11",
        "Endpoint: vpc-logs-abc.us-east-2.es.amazonaws.com",
        "Subnets: subnet-1, subnet-2",
        "Storage: gp3, 100 GiB",
        "Throughput: 125 MiB/s",
        "Encryption at rest: Enabled",
        "Require HTTPS: Yes",
        "Fine-grained access control: Disabled",
        "Custom endpoint: -",
        "IP address type: Dualstack",
        "Service software version: R20240101-P1",
        "Service software update available: Yes",
        "Service software update status: Pending update",
        "Auto-Tune: Enabled",
        "Off-peak window: 02:30 UTC",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains(
            "Cluster configuration (2) ⋮ Logs (2) ⋮ Packages (1) ⋮ VPC endpoints (1) ⋮ Tags (1)"
        ) && text.contains("Cluster configuration (2)"),
        "{text}"
    );
    let view = app.opensearch_state.view.as_ref().unwrap();
    let order: Vec<_> = view
        .nodes
        .filtered()
        .iter()
        .map(|n| n.role.clone())
        .collect();
    assert_eq!(order, ["Data nodes", "Dedicated master nodes"]);
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Logs (2)") && text.contains("/aws/os/logs") && text.contains("Disabled"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Packages (1)") && text.contains("synonyms") && text.contains("Active"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("VPC endpoints (1)") && text.contains("aos-1"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Name: logs"), "{text}");
    assert!(text.contains("Version: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn failed_packages_leave_the_other_tabs() {
    let mut app = entered(Ok(DomainDetail {
        packages: Err("OpenSearch ListPackagesForDomain: AccessDenied".into()),
        ..detail()
    }))
    .await;
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("ListPackagesForDomain"), "{text}");
    assert!(text.contains("Domain status: Active"), "the details stay");
}

#[tokio::test]
async fn failed_tags_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(DomainDetail {
        tags: Err("OpenSearch ListTags: AccessDenied".into()),
        ..detail()
    }))
    .await;
    for _ in 0..4 {
        press(&mut app, KeyCode::Tab);
    }
    let text = screen(&app);
    assert!(text.contains("OpenSearch ListTags"), "{text}");
    assert!(text.contains("Domain status: Active"), "the details stay");

    let denied = "AccessDenied: es:DescribeDomain";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Version: unavailable"), "{text}");
    assert!(!text.contains("m6g.large.search"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_domain() {
    let mut app = entered(Ok(detail())).await;
    let url =
        "https://us-east-2.console.aws.amazon.com/aos/home?region=us-east-2#opensearch/domains/logs";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(LOGS));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("describe-domain", r#""DomainName":"logs""#),
        ("describe-domain", r#""DomainName":"logs""#),
        ("list-packages-for-domain", r#""DomainName":"logs""#),
        ("list-vpc-endpoints-for-domain", r#""DomainName":"logs""#),
        ("list-tags", r#""ARN":"arn:aws:es:"#),
    ] {
        let text = line(&app);
        let start = format!("aws opensearch {operation} ");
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
async fn domains_are_bookmarkable_targets_of_event_history_and_config() {
    let mut list = Box::new(app());
    press(&mut list, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    let search = "arn:aws:es:us-east-2:123456789012:domain/search";
    for (app, name, arn) in [(&list, "search", search), (&page, "logs", LOGS)] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.arn.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::OpenSearchDomain, name, arn, "us-east-2"),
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
async fn a_domain_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(LOGS).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::OpenSearchDomain, "logs")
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
    assert_eq!(app.current_service, Service::OpenSearchDomains);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.opensearch_state.pending.as_deref(), Some("logs"));
    let scope = scope(&app);
    let state = &mut app.opensearch_state;
    let what = "OpenSearch domains read";
    state
        .drive(&scope, what, async { Ok(vec![search(), logs()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.opensearch_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "logs");
    assert_eq!(
        app.opensearch_state.list.rows.items.len(),
        1,
        "only its row"
    );
}

#[test]
fn a_domain_found_by_its_arn_copies_describe_domain() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(LOGS).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws opensearch describe-domain ")
            && line.contains(r#""DomainName":"logs""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_domain_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for mut app in [list, page] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(
            selected.id, "logs",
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
