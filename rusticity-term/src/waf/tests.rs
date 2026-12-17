//! App-level tests for WAF › Web ACLs: registration, the console columns,
//! filter, fresh-only refresh and failure, console and CLI; then the web
//! ACL page: Details from the fresh read only, the Rules, Associated
//! resources and Tags tabs, a failed section or page read, bookmarks,
//! Event history, Config, related resources and an ARN open. No test makes
//! an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};
use rusticity_core::waf::{FirewallManagerGroup, WafLogging, REGIONAL};

const API: &str = "arn:aws:wafv2:us-east-2:123456789012:regional/webacl/api-acl/a1";
const SITE: &str = "arn:aws:wafv2:us-east-1:123456789012:global/webacl/site-acl/s1";

fn acl(name: &str, id: &str, arn: &str, scope: &str) -> WebAcl {
    WebAcl {
        name: name.into(),
        id: id.into(),
        arn: arn.into(),
        description: format!("Guards {name}"),
        scope: scope.into(),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::WafWebAcls;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.waf_state.list.rows.items = vec![
        acl("site-acl", "s1", SITE, CLOUDFRONT),
        acl("api-acl", "a1", API, REGIONAL),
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
    let list = &app.waf_state.list;
    list.filtered().iter().map(|a| a.name.clone()).collect()
}

#[test]
fn the_list_follows_transit_gateways_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("WAF › Web ACLs"), at("VPC › Transit gateways") + 1);
    assert_eq!(Service::WafWebAcls.name(), "WAF › Web ACLs");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "waf".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::WafWebAcls);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "WAF > Web ACLs");
}

#[test]
fn web_acls_show_the_console_columns_by_name_with_their_scope() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::WafWebAcls);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.waf_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["api-acl", "site-acl"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Web ACLs (2)") && text.contains("Name ↑"),
        "{text}"
    );
    assert!(
        text.contains("Regional") && text.contains("CloudFront (global)"),
        "{text}"
    );
    assert_eq!(STATES.style("Block").fg, Some(Color::Red));
    assert_eq!(STATES.style("Allow").fg, Some(Color::Green));
    assert_eq!(STATES.style("Count").fg, Some(Color::Yellow));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.waf_state.list.rows.filter = "global".into();
    assert_eq!(names(&app), ["site-acl"]);
    app.waf_state.list.rows.filter = "regional/webacl".into();
    assert_eq!(names(&app), ["api-acl"], "hidden columns match too");
    app.waf_state.list.rows.filter = "scope:regional".into();
    assert_eq!(names(&app), ["api-acl"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.waf_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.waf_state;
    let what = "WAF web ACLs read";
    let denied = async { Err(anyhow::anyhow!("WAFAccessDenied: wafv2:ListWebACLs")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("wafv2:ListWebACLs") && !text.contains("Guards"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://console.aws.amazon.com/wafv2/homev2/web-acls?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws wafv2 list-web-acls ") && line.contains(r#""Scope":"REGIONAL""#),
        "{line}"
    );
}

fn rule(priority: i32, name: &str, action: &str, kind: &str) -> WafRule {
    WafRule {
        priority,
        name: name.into(),
        action: action.into(),
        kind: kind.into(),
        ..Default::default()
    }
}

/// The page read of `api-acl`: fresh values the row does not have.
fn detail() -> WebAclDetail {
    WebAclDetail {
        acl: acl("api-acl", "a1", API, REGIONAL),
        default_action: "Allow".into(),
        capacity: 725,
        metric: "api-acl".into(),
        sampled_requests: Some(true),
        firewall_manager: false,
        metrics_enabled: Some(true),
        token_domains: vec!["example.com".into()],
        captcha_immunity: Some(300),
        challenge_immunity: Some(4500),
        firewall_manager_groups: vec![FirewallManagerGroup {
            position: "First".into(),
            priority: 1,
            name: "fms-common".into(),
            action: "Use rule actions".into(),
            kind: "AWS AWSManagedRulesCommonRuleSet".into(),
        }],
        custom_response_bodies: vec![("busy".into(), "TEXT_HTML".into())],
        logging: Some(Ok(WafLogging {
            destinations: vec![
                "arn:aws:logs:us-east-2:123456789012:log-group:aws-waf-logs-api".into(),
            ],
            redacted_fields: vec!["URI path".into(), "Single header: cookie".into()],
            filtering: "Keep, 2 filters".into(),
        })),
        rules: vec![
            WafRule {
                custom_response: "429 (busy)".into(),
                ..rule(10, "rate", "Block", "Rate-based, 2000 requests")
            },
            rule(9, "office", "Allow", "IP set"),
        ],
        resources: Some(Ok(vec![
            "arn:aws:elasticloadbalancing:us-east-2:123456789012:loadbalancer/app/web/1".into(),
        ])),
        tags: Some(Ok(vec![("team".into(), "api".into())])),
    }
}

/// The page of `api-acl`, its read finished with `result`. Boxed: the app
/// is large, and a test future holding several overflows the stack.
async fn entered(result: Result<WebAclDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "waf:web-acl:a1");
    let view = app.waf_state.view.as_mut().expect("Enter opens it");
    let what = "WAF web ACL read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = view.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await);
    app
}

#[tokio::test]
async fn the_details_and_tabs_show_the_fresh_read_rules_by_priority() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(app.breadcrumbs(), "WAF > Web ACLs > api-acl", "by its name");
    let text = screen(&app);
    for field in [
        "Name: api-acl",
        "ID: a1",
        "Scope: Regional",
        "Default action: Allow",
        "Rules: 2",
        "Capacity (WCUs): 725",
        "Sampled requests: Enabled",
        "CloudWatch metrics: Enabled",
        "Token domains: example.com",
        "CAPTCHA immunity time: 5m",
        "Challenge immunity time: 1h 15m",
        "Managed by Firewall Manager: No",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains(
            "Rules ⋮ Associated resources ⋮ Firewall Manager rule groups ⋮ Custom response bodies ⋮ Logging and metrics ⋮ Tags"
        ) && text.contains("Rules (2)"),
        "{text}"
    );
    assert!(
        text.contains("429 (busy)"),
        "custom response column: {text}"
    );
    let view = app.waf_state.view.as_ref().unwrap();
    let order: Vec<_> = view.rules.filtered().iter().map(|r| r.priority).collect();
    assert_eq!(order, [9, 10], "9 before 10");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Associated resources (1)") && text.contains("Load balancer"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Firewall Manager rule groups (1)") && text.contains("fms-common"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Custom response bodies (1)") && text.contains("TEXT_HTML"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Logging and metrics (3)")
            && text.contains("Logging destination")
            && text.contains("aws-waf-logs-api")
            && text.contains("URI path, Single header: cookie")
            && text.contains("Keep, 2 filters"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[tokio::test]
async fn a_page_shows_only_the_name_id_and_scope_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(
        text.contains("Name: api-acl") && text.contains("Scope: Regional"),
        "{text}"
    );
    assert!(
        text.contains("Default action: …"),
        "nothing else from the row: {text}"
    );
}

#[tokio::test]
async fn a_failed_section_leaves_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(WebAclDetail {
        resources: Some(Err("WAF ListResourcesForWebACL: WAFAccessDenied".into())),
        ..detail()
    }))
    .await;
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("ListResourcesForWebACL"), "{text}");
    assert!(text.contains("Capacity (WCUs): 725"), "the details stay");

    let denied = "WAFAccessDenied: wafv2:GetWebACL";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Default action: unavailable"), "{text}");
    assert!(!text.contains("Rate-based"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_web_acl() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://console.aws.amazon.com/wafv2/homev2/web-acl/api-acl/a1/overview?region=us-east-2&scope=REGIONAL";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(API));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("get-web-acl", r#""Id":"a1""#.to_string()),
        (
            "list-resources-for-web-acl",
            format!(r#""WebACLArn":"{API}""#),
        ),
        ("get-web-acl", r#""Id":"a1""#.to_string()),
        ("get-web-acl", r#""Id":"a1""#.to_string()),
        (
            "get-logging-configuration",
            format!(r#""ResourceArn":"{API}""#),
        ),
        (
            "list-tags-for-resource",
            format!(r#""ResourceARN":"{API}""#),
        ),
    ] {
        let text = line(&app);
        let start = format!("aws wafv2 {operation} ");
        assert!(text.starts_with(&start) && text.contains(&input), "{text}");
        assert!(text.contains("--region='us-east-2'"), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

#[tokio::test]
async fn a_cloudfront_web_acl_reads_in_us_east_1_and_lists_its_distributions() {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let view = app.waf_state.view.as_ref().expect("Enter opens it");
    assert_eq!(view.source.scope, CLOUDFRONT);
    let url = app.get_console_url();
    assert!(url.contains("region=global&scope=CLOUDFRONT"), "{url}");
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    let rules = line(&app);
    assert!(rules.contains("--region='us-east-1'"), "{rules}");
    press(&mut app, KeyCode::Tab);
    let resources = line(&app);
    assert!(
        resources.starts_with("aws cloudfront list-distributions-by-web-acl-id ")
            && resources.contains(SITE),
        "{resources}"
    );
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn web_acls_are_bookmarkable_targets_of_event_history_and_config() {
    let mut cloudfront = Box::new(app());
    press(&mut cloudfront, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, id, name, arn, region, history) in [
        (
            &cloudfront,
            "s1",
            "site-acl",
            SITE,
            "us-east-1",
            "us-east-1",
        ),
        (&page, "a1", "api-acl", API, "us-east-2", "us-east-2"),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.arn.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::WebAcl, id, name, arn, region),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (label, names, found) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [id, arn]);
        assert_eq!(found, history, "CloudFront ones are recorded in us-east-1");
        assert!(label.starts_with("Web ACL "), "{label}");
        assert!(
            crate::config_timeline::available(app),
            "Config records them"
        );
    }
}

#[tokio::test]
async fn a_web_acl_arn_opens_its_page_in_its_region_once_the_list_is_in() {
    for (arn, region, id) in [(API, "us-east-2", "a1"), (SITE, "us-east-1", "s1")] {
        let target = Resource::from_arn(arn).unwrap();
        assert_eq!(
            (target.kind, target.id.as_str()),
            (ResourceKind::WebAcl, id)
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
        assert_eq!(app.current_service, Service::WafWebAcls);
        assert_eq!(app.aws.config.region, region, "the Region of its ARN");
        assert_eq!(app.waf_state.pending.as_deref(), Some(id));
        let scope = scope(&app);
        let state = &mut app.waf_state;
        let what = "WAF web ACLs read";
        let rows = vec![
            acl("api-acl", "a1", API, REGIONAL),
            acl("site-acl", "s1", SITE, CLOUDFRONT),
        ];
        state.drive(&scope, what, async { Ok(rows) }).await;
        tokio::task::yield_now().await;
        state.drive(&scope, what, std::future::pending()).await;
        crate::vpc::page::open_pending::<Tables>(&mut app);
        let view = app.waf_state.view.as_ref().expect("its page");
        assert_eq!(view.source.id, id, "by its ID");
        assert_eq!(app.waf_state.list.rows.items.len(), 1, "only its row");
    }
}

#[test]
fn a_web_acl_found_by_its_arn_copies_get_web_acl_in_its_scope() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    for (arn, scope, region) in [
        (API, "REGIONAL", "us-east-2"),
        (SITE, "CLOUDFRONT", "us-east-1"),
    ] {
        let resource = Resource::from_arn(arn).unwrap();
        app.resource_finder.rows = vec![resource.clone()];
        let line = crate::cli_command::invocation(&app).unwrap().display;
        assert!(line.starts_with("aws wafv2 get-web-acl "), "{line}");
        for input in [
            format!(r#""Id":"{}""#, resource.id),
            format!(r#""Name":"{}""#, resource.name),
            format!(r#""Scope":"{scope}""#),
        ] {
            assert!(line.contains(&input), "{input}: {line}");
        }
        assert!(line.contains(&format!("--region='{region}'")), "{line}");
    }
}

#[tokio::test]
async fn ctrl_l_reads_what_the_web_acl_protects_and_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for mut app in [list, page] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(selected.id, "a1", "the entered page, else the selected row");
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
