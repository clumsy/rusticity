//! App-level tests for Resource Explorer › Resources. Searches finish through
//! the real poll path with injected results; no test makes an AWS request.
use super::*;
use crate::keymap::handle_key;
use crate::preferences::{bindings, PreferenceRow};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::ResourceKind;

fn resource(id: &str, tags: Option<&[(&str, &str)]>) -> ExplorerResource {
    ExplorerResource {
        arn: format!("arn:aws:ec2:us-east-2:123456789012:instance/{id}"),
        identifier: id.into(),
        service: "ec2".into(),
        resource_type: "ec2:instance".into(),
        region: "us-east-2".into(),
        owner_account: "123456789012".into(),
        application: String::new(),
        tags: tags.map(|tags| {
            tags.iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        }),
        last_reported_at: "2026-11-20T10:00:00Z".into(),
    }
}

const DEFAULT_VIEW: &str = "arn:aws:resource-explorer-2:us-east-2:123456789012:view/default/1";
const TEAM_VIEW: &str = "arn:aws:resource-explorer-2:us-east-2:123456789012:view/team/2";

fn views() -> Vec<resource_explorer::ExplorerView> {
    vec![
        resource_explorer::ExplorerView {
            arn: DEFAULT_VIEW.into(),
            name: "default".into(),
            default: true,
        },
        resource_explorer::ExplorerView {
            arn: TEAM_VIEW.into(),
            name: "team".into(),
            default: false,
        },
    ]
}

fn found() -> ResourceSearch {
    ResourceSearch {
        view_arn: DEFAULT_VIEW.into(),
        views: views(),
        resources: vec![
            ExplorerResource {
                application: "Billing".into(),
                ..resource("i-0b", Some(&[("Name", "web"), ("Stage", "prod")]))
            },
            resource("i-0a", Some(&[("Stage", "")])),
        ],
        complete: true,
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::ResourceExplorerResources;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 40)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

async fn finish(app: &mut App, result: Result<ResourceSearch, String>) {
    let scope = scope(app);
    let read = app.resource_explorer_state.read.as_mut().unwrap();
    read.drive(&scope, "Resource search failed", || async move {
        result.map(Box::new)
    })
    .await;
    tokio::task::yield_now().await;
    assert!(poll(app).await, "the result arrived");
}

async fn searched() -> App {
    let mut app = app();
    request(&mut app);
    finish(&mut app, Ok(found())).await;
    app
}

fn identifiers(app: &App) -> Vec<String> {
    app.resource_explorer_state
        .list
        .filtered()
        .iter()
        .map(|r| r.identifier.clone())
        .collect()
}

fn busy(app: &App) -> bool {
    matches!(
        app.resource_explorer_state.load_status(),
        ReadStatus::Loading { .. }
    )
}

#[test]
fn the_service_is_resource_explorer_resources_and_opening_it_searches() {
    assert_eq!(
        Service::ResourceExplorerResources.name(),
        "Resource Explorer › Resources"
    );
    let mut app = App::new_without_client("beta".into(), None);
    assert!(app
        .service_picker
        .services
        .contains(&"Resource Explorer › Resources"));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "resource explorer".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::ResourceExplorerResources);
    assert!(busy(&app), "the new tab searched at once");
    assert_eq!(
        app.resource_explorer_state.query, "",
        "everything in the view"
    );
    let crumbs = app.breadcrumbs();
    assert!(
        crumbs.contains("Resource Explorer") && crumbs.contains("Resources"),
        "{crumbs}"
    );
}

#[tokio::test]
async fn results_show_the_console_columns_ordered_by_identifier() {
    let app = searched().await;
    let text = screen(&app);
    assert!(text.contains("Resources (2)"), "{text}");
    let header = [
        "Identifier ↑",
        "Service",
        "Resource type",
        "Region",
        "Owner account",
        "Application",
        "Tags",
    ];
    let mut at = 0;
    for name in header {
        let found = text[at..].find(name).unwrap_or_else(|| panic!("{name}"));
        at += found;
    }
    for cell in [
        "i-0a",
        "ec2:instance",
        "us-east-2",
        "123456789012",
        "Billing",
    ] {
        assert!(text.contains(cell), "{cell}");
    }
    assert_eq!(identifiers(&app), ["i-0a", "i-0b"]);
    assert!(
        text.contains("Query template"),
        "the dropdown is in the filter line"
    );
}

#[tokio::test]
async fn typing_edits_the_query_and_enter_searches_it() {
    let mut app = searched().await;
    press(&mut app, KeyCode::Char('i'));
    typed(&mut app, "service:s3");
    assert_eq!(
        identifiers(&app),
        ["i-0a", "i-0b"],
        "the query is not a local filter"
    );
    assert!(!busy(&app), "no search while typing");
    press(&mut app, KeyCode::Enter);
    let state = &app.resource_explorer_state;
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(state.query, "service:s3");
    assert!(state.list.rows.items.is_empty(), "old results go at once");
    assert!(busy(&app));
    assert!(!screen(&app).contains("i-0b"));
}

#[tokio::test]
async fn esc_puts_back_the_query_on_screen() {
    let mut app = searched().await;
    press(&mut app, KeyCode::Char('i'));
    typed(&mut app, "tag:none");
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.resource_explorer_state.list.rows.filter, "");
    assert!(!busy(&app));
    assert_eq!(identifiers(&app), ["i-0a", "i-0b"]);
}

#[tokio::test]
async fn a_template_without_a_value_searches_at_once() {
    let mut app = searched().await;
    press(&mut app, KeyCode::Char('i'));
    press(&mut app, KeyCode::Tab);
    assert_eq!(
        app.resource_explorer_state.list.dropdown_choice(),
        Some((TEMPLATE, 0))
    );
    let text = screen(&app);
    for name in TEMPLATES {
        assert!(text.contains(name), "the open list shows {name}");
    }
    press(&mut app, KeyCode::Down);
    assert_eq!(
        app.resource_explorer_state.list.dropdown_choice(),
        Some((TEMPLATE, 1))
    );
    typed(&mut app, "x");
    press(&mut app, KeyCode::Enter);
    let state = &app.resource_explorer_state;
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(state.query, "tag:none");
    assert_eq!(state.list.rows.filter, "tag:none");
    assert!(busy(&app));
}

#[tokio::test]
async fn a_template_that_takes_a_value_waits_for_it() {
    let mut app = searched().await;
    press(&mut app, KeyCode::Char('i'));
    press(&mut app, KeyCode::Tab);
    for _ in 0..3 {
        press(&mut app, KeyCode::Down);
    }
    press(&mut app, KeyCode::Enter);
    let state = &app.resource_explorer_state;
    assert_eq!(app.mode, Mode::FilterInput);
    assert_eq!(state.list.focus, InputFocus::Filter);
    assert_eq!(state.list.rows.filter, "tag:none resourcetype:");
    assert!(!busy(&app), "nothing is searched without the type");
    typed(&mut app, "ec2:volume");
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.resource_explorer_state.query,
        "tag:none resourcetype:ec2:volume"
    );
    assert!(busy(&app));
}

#[test]
fn every_template_has_a_query() {
    assert_eq!(TEMPLATES.len(), TEMPLATE_QUERIES.len());
}

#[tokio::test]
async fn a_partial_result_says_there_are_more() {
    let mut app = app();
    request(&mut app);
    let mut partial = found();
    partial.complete = false;
    finish(&mut app, Ok(partial)).await;
    assert!(screen(&app).contains("Resources (2+)"));
}

#[tokio::test]
async fn right_on_a_result_shows_its_arn_its_view_and_every_tag() {
    let mut app = searched().await;
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Right);
    let text = screen(&app);
    for line in [
        "ARN: arn:aws:ec2:us-east-2:123456789012:instance/i-0b",
        "Rusticity view: EC2 › Instances",
        "Last reported:",
        "Tag: Name: web",
        "Tag: Stage: prod",
    ] {
        assert!(text.contains(line), "{line}");
    }
    assert!(
        app.resource_finder.pending_open.is_none(),
        "Right only expands"
    );
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Right);
    assert!(screen(&app).contains("Tag: Stage: (empty value)"));
}

#[tokio::test]
async fn a_view_without_tags_says_so() {
    let mut app = app();
    request(&mut app);
    let found = ResourceSearch {
        resources: vec![resource("i-0c", None)],
        complete: true,
        ..Default::default()
    };
    finish(&mut app, Ok(found)).await;
    press(&mut app, KeyCode::Right);
    assert!(screen(&app).contains("Tags: the view does not include tags"));
}

/// One result, `arn` in `region`, searched in a signed-in tab.
async fn one(arn: &str, resource_type: &str, region: &str) -> App {
    let mut app = app();
    app.aws.connected = true;
    app.tabs.push(crate::app::Tab {
        id: crate::tab_runtime::TabId::new(),
        service: Service::ResourceExplorerResources,
        title: "Resource Explorer › Resources".into(),
        breadcrumb: "Resource Explorer › Resources".into(),
    });
    crate::tab_runtime::sync_active(&mut app);
    request(&mut app);
    let found = ResourceSearch {
        resources: vec![ExplorerResource {
            arn: arn.into(),
            resource_type: resource_type.into(),
            region: region.into(),
            ..resource("only", None)
        }],
        complete: true,
        ..Default::default()
    };
    finish(&mut app, Ok(found)).await;
    app
}

#[tokio::test]
async fn enter_opens_the_result_in_a_new_tab_and_keeps_the_search() {
    let arn = "arn:aws:ec2:us-east-2:123456789012:instance/i-0a";
    let mut app = one(arn, "ec2:instance", "us-east-2").await;
    let explorer = app.tabs[0].id;
    let enter = handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), app.mode);
    assert!(opens(&app, enter.clone()));
    // The event loop asks the shared open path, as for ACM.
    assert!(crate::finder::navigation::opens(&app, enter));
    press(&mut app, KeyCode::Enter);
    let target = app.resource_finder.pending_open.clone().unwrap();
    assert_eq!(target.kind, ResourceKind::Instance);
    assert_eq!((target.id.as_str(), target.arn.as_str()), ("i-0a", arn));
    assert_eq!(app.resource_explorer_state.list.rows.expanded_item, None);

    // The event loop opens it as it opens a finder result.
    assert!(!crate::finder::navigation::open_pending(&mut app).await);
    assert!(app.resource_finder.pending_open.is_none());
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.current_service, Service::Ec2Instances);
    assert_eq!(app.ec2_state.pending_focus.as_deref(), Some("i-0a"));
    app.handle_action(Action::PrevTab);
    assert_eq!(app.tabs[app.current_tab].id, explorer);
    assert_eq!(app.resource_explorer_state.list.rows.items.len(), 1);
}

#[tokio::test]
async fn a_result_in_another_region_opens_there() {
    let arn = "arn:aws:ec2:us-west-2:123456789012:instance/i-0a";
    let mut app = one(arn, "ec2:instance", "us-west-2").await;
    press(&mut app, KeyCode::Enter);
    crate::finder::navigation::open_pending(&mut app).await;
    assert_eq!(app.current_service, Service::Ec2Instances);
    assert_eq!(app.aws.config.region, "us-west-2");
    assert_eq!(
        crate::tab_runtime::context_of(&app, app.tabs[0].id)
            .config
            .region,
        "us-east-2",
        "the search tab keeps its Region"
    );
}

#[tokio::test]
async fn a_bucket_opens_in_the_region_of_the_result() {
    let mut app = one("arn:aws:s3:::logs", "s3:bucket", "eu-west-1").await;
    press(&mut app, KeyCode::Enter);
    let target = app.resource_finder.pending_open.clone().unwrap();
    assert_eq!(target.kind, ResourceKind::Bucket);
    assert_eq!(
        (target.id.as_str(), target.region.as_str()),
        ("logs", "eu-west-1")
    );
}

#[tokio::test]
async fn a_type_with_no_view_only_expands_and_says_so() {
    let arn = "arn:aws:ec2:us-east-2:123456789012:network-interface/eni-1";
    let mut app = one(arn, "ec2:network-interface", "us-east-2").await;
    press(&mut app, KeyCode::Enter);
    assert!(app.resource_finder.pending_open.is_none());
    assert_eq!(app.resource_explorer_state.list.rows.expanded_item, Some(0));
    assert!(screen(&app).contains("Rusticity view: none for this resource type yet"));
    assert!(!crate::finder::navigation::open_pending(&mut app).await);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.mode, Mode::Normal);
}

#[tokio::test]
async fn a_result_of_another_account_opens_nothing_and_says_why() {
    let arn = "arn:aws:ec2:us-east-2:999999999999:instance/i-0a";
    let mut app = one(arn, "ec2:instance", "us-east-2").await;
    press(&mut app, KeyCode::Enter);
    assert!(!crate::finder::navigation::open_pending(&mut app).await);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.current_service, Service::ResourceExplorerResources);
    assert_eq!(app.mode, Mode::ErrorModal);
    assert!(app
        .error_message
        .as_deref()
        .unwrap()
        .contains("account 999999999999"));
}

#[tokio::test]
async fn enter_in_the_filter_still_searches_and_opens_nothing() {
    let mut app = one(
        "arn:aws:ec2:us-east-2:123456789012:instance/i-0a",
        "ec2:instance",
        "us-east-2",
    )
    .await;
    press(&mut app, KeyCode::Char('i'));
    assert!(!opens(&app, Some(Action::Select)));
    assert!(!opens(&app, Some(Action::ApplyFilter)));
    press(&mut app, KeyCode::Enter);
    assert!(busy(&app), "searched");
    assert!(app.resource_finder.pending_open.is_none());
}

#[tokio::test]
async fn refresh_repeats_the_query_on_screen_and_a_failure_shows_no_rows() {
    let mut app = searched().await;
    app.resource_explorer_state.query = "service:ec2".into();
    app.resource_explorer_state.list.rows.filter = "service:ec2".into();
    ctrl(&mut app, 'r');
    assert_eq!(app.resource_explorer_state.query, "service:ec2");
    assert!(app.resource_explorer_state.list.rows.items.is_empty());
    assert!(busy(&app));
    finish(
        &mut app,
        Err("UnauthorizedException: no default view in this Region".into()),
    )
    .await;
    assert_eq!(
        app.resource_explorer_state.load_status(),
        ReadStatus::Failed
    );
    let text = screen(&app);
    assert!(text.contains("no default view"), "{text}");
    assert!(!text.contains("i-0b"));
}

#[test]
fn esc_cancels_a_running_search() {
    let mut app = app();
    request(&mut app);
    press(&mut app, KeyCode::Esc);
    let state = &app.resource_explorer_state;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    assert!(state
        .read
        .as_ref()
        .unwrap()
        .error()
        .unwrap()
        .contains("Cancelled"));
    assert_eq!(app.current_service, Service::ResourceExplorerResources);
}

#[tokio::test]
async fn a_new_aws_context_searches_again_and_drops_the_old_rows() {
    let mut app = searched().await;
    app.aws.config.region = "eu-west-1".into();
    assert!(poll(&mut app).await);
    assert!(app.resource_explorer_state.list.rows.items.is_empty());
    assert!(busy(&app));
}

#[tokio::test]
async fn sort_by_marks_identifier_and_offers_no_default_order() {
    let mut app = searched().await;
    let rows: Vec<(&'static str, bool)> =
        bindings::model_for(&app, Service::ResourceExplorerResources)
            .rows()
            .iter()
            .filter_map(|row| match row {
                PreferenceRow::Sort {
                    value, selected, ..
                } => Some((*value, *selected)),
                _ => None,
            })
            .collect();
    assert_eq!(rows[0], ("Identifier", true));
    assert_eq!(rows.iter().filter(|(_, selected)| *selected).count(), 1);
    crate::sort_tests::sort_by(&mut app, "Identifier");
    assert_eq!(identifiers(&app), ["i-0b", "i-0a"]);
}

#[tokio::test]
async fn copy_console_and_cli_follow_the_query() {
    let mut app = searched().await;
    assert_eq!(
        app.get_console_url(),
        "https://us-east-2.console.aws.amazon.com/resource-explorer/home?region=us-east-2#/search"
    );
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:ec2:us-east-2:123456789012:instance/i-0a")
    );
    press(&mut app, KeyCode::Char('i'));
    typed(&mut app, "-tag:none");
    assert_eq!(
        cli_target(&app),
        ("resource-explorer-2 list-resources", serde_json::json!({})),
        "the command is the query on screen, not the typed one"
    );
    assert!(
        app.get_console_url().ends_with("#/search"),
        "Ctrl+O also follows the query on screen, not the typed one"
    );
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        cli_target(&app),
        (
            "resource-explorer-2 list-resources",
            serde_json::json!({"Filters": {"FilterString": "-tag:none"}})
        ),
        "filters only: listed past 1,000"
    );
    assert_eq!(
        app.get_console_url(),
        "https://us-east-2.console.aws.amazon.com/resource-explorer/home?region=us-east-2#/search?query=-tag%3Anone",
        "the default view: no view in the link"
    );
    press(&mut app, KeyCode::Char('i'));
    typed(&mut app, " web");
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        cli_target(&app),
        (
            "resource-explorer-2 search",
            serde_json::json!({"QueryString": "-tag:none web"})
        ),
        "a keyword needs Search"
    );
}

#[tokio::test]
async fn the_view_dropdown_lists_the_views_and_searches_in_the_chosen_one() {
    let mut app = searched().await;
    let text = screen(&app);
    assert!(text.contains("View: default"), "{text}");
    press(&mut app, KeyCode::Char('i'));
    typed(&mut app, "service:ec2");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    assert_eq!(
        app.resource_explorer_state.list.dropdown_choice(),
        Some((VIEW, 0)),
        "the view that answered is highlighted"
    );
    let text = screen(&app);
    assert!(
        text.contains("default (default)") && text.contains("team"),
        "{text}"
    );
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let state = &app.resource_explorer_state;
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(state.view.as_deref(), Some(TEAM_VIEW));
    assert_eq!(state.query, "service:ec2", "the typed query, in that view");
    assert!(state.list.rows.items.is_empty() && busy(&app));
    let text = screen(&app);
    assert!(
        !text.contains("View: default") && !text.contains("i-0b"),
        "{text}"
    );
    assert_eq!(
        cli_target(&app).1,
        serde_json::json!({"Filters": {"FilterString": "service:ec2"}, "ViewArn": TEAM_VIEW})
    );
    assert_eq!(
        app.get_console_url(),
        format!(
            "https://us-east-2.console.aws.amazon.com/resource-explorer/home?region=us-east-2#/search?query=service%3Aec2&view={}",
            crate::console::component(TEAM_VIEW)
        ),
        "Ctrl+O opens the chosen view"
    );

    finish(
        &mut app,
        Ok(ResourceSearch {
            view_arn: TEAM_VIEW.into(),
            ..found()
        }),
    )
    .await;
    assert!(screen(&app).contains("View: team"));
    ctrl(&mut app, 'r');
    assert_eq!(
        app.resource_explorer_state.view.as_deref(),
        Some(TEAM_VIEW),
        "Ctrl+R keeps the view"
    );
}

/// The link the console itself wrote for this search, on a multi-session
/// host; Rusticity opens the regional host and the console redirects.
const CONSOLE_LINK: &str = "https://280156627303-ppk6mwbb.resource-explorer.console.aws.amazon.com/resource-explorer/home?region=us-west-2#/search?query=service%3Aec2&view=arn%3Aaws%3Aresource-explorer-2%3Aus-west-2%3A280156627303%3Aview%2Fus-west-2%2F9f23c711-07c6-4906-9a4f-35e0a6398a2a";

#[test]
fn ctrl_o_writes_the_view_and_query_as_the_console_does() {
    let mut app = app();
    app.aws.config.region = "us-west-2".into();
    let state = &mut app.resource_explorer_state;
    state.query = "service:ec2".into();
    state.view = Some(
        "arn:aws:resource-explorer-2:us-west-2:280156627303:view/us-west-2/9f23c711-07c6-4906-9a4f-35e0a6398a2a"
            .into(),
    );
    let url = console_url(&app);
    let path = |link: &str| link[link.find("/resource-explorer/home").unwrap()..].to_string();
    assert_eq!(path(&url), path(CONSOLE_LINK));
    assert!(url.starts_with("https://us-west-2.console.aws.amazon.com/"));
}

#[tokio::test]
async fn a_new_aws_context_goes_back_to_the_default_view() {
    let mut app = searched().await;
    app.resource_explorer_state.view = Some(TEAM_VIEW.into());
    request(&mut app);
    finish(&mut app, Ok(found())).await;
    app.aws.config.region = "eu-west-1".into();
    assert!(poll(&mut app).await);
    assert_eq!(app.resource_explorer_state.view, None);
    assert!(busy(&app));
}

#[tokio::test]
async fn without_the_views_read_the_view_that_answered_is_the_only_choice() {
    let mut app = app();
    request(&mut app);
    finish(
        &mut app,
        Ok(ResourceSearch {
            views: Vec::new(),
            views_error: Some("AccessDeniedException".into()),
            ..found()
        }),
    )
    .await;
    press(&mut app, KeyCode::Char('i'));
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    assert_eq!(
        app.resource_explorer_state.list.dropdown_choice(),
        Some((VIEW, 0))
    );
    let text = screen(&app);
    assert!(text.contains("View: default"), "{text}");
    assert!(!text.contains("team"));
}
