//! App-level tests for WAF › Web ACLs: registration, the console columns,
//! filter, fresh-only refresh and failure, console and CLI; then the web
//! ACL page: Details from the fresh read only, the Rules, Associated
//! resources and Tags tabs, a failed section or page read. No test makes
//! an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::waf::REGIONAL;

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
fn the_list_follows_vpc_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("WAF › Web ACLs"), at("VPC › Endpoints") + 1);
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
        rules: vec![
            rule(10, "rate", "Block", "Rate-based, 2000 requests"),
            rule(9, "office", "Allow", "IP set"),
        ],
        resources: Ok(vec![
            "arn:aws:elasticloadbalancing:us-east-2:123456789012:loadbalancer/app/web/1".into(),
        ]),
        tags: Ok(vec![("team".into(), "api".into())]),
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
        "Managed by Firewall Manager: No",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Rules ⋮ Associated resources ⋮ Tags") && text.contains("Rules (2)"),
        "{text}"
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
        resources: Err("WAF ListResourcesForWebACL: WAFAccessDenied".into()),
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
