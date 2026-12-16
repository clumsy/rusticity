//! App-level tests for AppSync › APIs: registration, the console columns,
//! filter, fresh-only refresh and failure, console and CLI; then the API
//! page: Details from the fresh read only, the Data sources, Functions and
//! Tags tabs, a failed section or page read, bookmarks, Event history,
//! related resources and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const WEB_ARN: &str = "arn:aws:appsync:us-east-2:999999999999:apis/abc123";
const ALL_ARN: &str = "arn:aws:appsync:us-east-2:999999999999:apis/def456";

fn web() -> Api {
    Api {
        name: "web".into(),
        id: "abc123".into(),
        arn: WEB_ARN.into(),
        api_type: "GRAPHQL".into(),
        authentication: "API_KEY".into(),
        visibility: "GLOBAL".into(),
    }
}

fn all() -> Api {
    Api {
        name: "all".into(),
        id: "def456".into(),
        arn: ALL_ARN.into(),
        api_type: "MERGED".into(),
        authentication: "AWS_IAM".into(),
        visibility: "PRIVATE".into(),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::AppSyncApis;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.appsync_state.list.rows.items = vec![web(), all()].into();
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
    let list = &app.appsync_state.list;
    list.filtered().iter().map(|r| r.name.clone()).collect()
}

#[test]
fn the_list_follows_app_runner_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("AppSync › APIs"), at("App Runner › Services") + 1);
    assert_eq!(Service::AppSyncApis.name(), "AppSync › APIs");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "appsync".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::AppSyncApis);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "AppSync > APIs");
}

#[test]
fn apis_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::AppSyncApis);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.appsync_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["all", "web"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("APIs (2)") && text.contains("Name ↑"),
        "{text}"
    );
    for cell in [
        "abc123",
        "GraphQL",
        "Merged",
        "API key",
        "AWS Identity and Access Management (IAM)",
        "Global",
        "Private",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(!text.contains(WEB_ARN), "the ARN is hidden: {text}");
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.appsync_state.list.rows.filter = "merged".into();
    assert_eq!(names(&app), ["all"]);
    app.appsync_state.list.rows.filter = "apis/abc123".into();
    assert_eq!(names(&app), ["web"], "hidden columns match too");
    app.appsync_state.list.rows.filter = "visibility:private".into();
    assert_eq!(names(&app), ["all"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.appsync_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.appsync_state;
    let what = "AppSync APIs read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: appsync:ListGraphqlApis")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("appsync:ListGraphqlApis") && !text.contains("abc123"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/appsync/home?region=us-east-2#/apis";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws appsync list-graphql-apis ") && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of `web`: fresh values the row does not have.
fn detail() -> ApiDetail {
    ApiDetail {
        api: Api {
            visibility: "PRIVATE".into(),
            ..web()
        },
        graphql_endpoint: "https://abc.appsync-api.us-east-2.amazonaws.com/graphql".into(),
        realtime_endpoint: "wss://abc.appsync-realtime-api.us-east-2.amazonaws.com/graphql".into(),
        additional_authentication: vec!["AMAZON_COGNITO_USER_POOLS".into()],
        log_level: "ERROR".into(),
        log_role: "arn:aws:iam::999999999999:role/log".into(),
        exclude_verbose_content: Some(true),
        xray: Some(true),
        web_acl: "arn:aws:wafv2:us-east-2:999999999999:regional/webacl/acl/w-1".into(),
        owner: "999999999999".into(),
        owner_contact: String::new(),
        introspection: "DISABLED".into(),
        query_depth_limit: Some(5),
        resolver_count_limit: None,
        merged_api_role: String::new(),
        user_pools: vec![],
        authorizers: vec![],
        tags: vec![("team".into(), "web".into())],
        data_sources: Ok(vec![DataSource {
            name: "Posts".into(),
            source_type: "AMAZON_DYNAMODB".into(),
            resource: "posts-table".into(),
            resource_arn: "arn:aws:dynamodb:us-east-2:999999999999:table/posts-table".into(),
            service_role: "arn:aws:iam::999999999999:role/ddb".into(),
            description: String::new(),
        }]),
        functions: Ok(vec![Function {
            name: "getPost".into(),
            data_source: "Posts".into(),
            runtime: "APPSYNC_JS 1.0.0".into(),
        }]),
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<ApiDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let key = format!("appsync:api:{}", "abc123");
    let scope = crate::async_read::ReadScope::from_app(&app, &key);
    let view = app.appsync_state.view.as_mut().expect("Enter opens it");
    let what = "AppSync API read failed";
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
    assert_eq!(app.breadcrumbs(), "AppSync > APIs > web");
    let text = screen(&app);
    for field in [
        "API name: web",
        "Visibility: Private",
        "GraphQL endpoint: https://abc.appsync-api.us-east-2.amazonaws.com/graphql",
        "Default authentication mode: API key",
        "Additional authentication modes: Amazon Cognito user pool",
        "Log level: Error",
        "Include verbose content: No",
        "X-Ray tracing: Enabled",
        "Introspection: Disabled",
        "Query depth limit: 5",
        "Resolver count limit: -",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Data sources (1) ⋮ Functions (1) ⋮ Tags (1)"),
        "{text}"
    );
    for cell in ["Posts", "Amazon DynamoDB table", "posts-table", "role/ddb"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in ["Functions (1)", "getPost", "APPSYNC_JS 1.0.0"] {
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
    assert!(text.contains("API name: web"), "{text}");
    assert!(text.contains("API type: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(ApiDetail {
        data_sources: Err("AppSync ListDataSources: AccessDeniedException".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListDataSources"), "{text}");
    assert!(text.contains("Introspection: Disabled"), "the details stay");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("getPost"), "{text}");

    let app = entered(Err("AccessDenied: appsync:GetGraphqlApi".into())).await;
    let text = screen(&app);
    assert!(text.contains("API type: unavailable"), "{text}");
    assert!(!text.contains("getPost"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_api() {
    let mut app = entered(Ok(detail())).await;
    let url =
        "https://us-east-2.console.aws.amazon.com/appsync/home?region=us-east-2#/abc123/v1/home";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WEB_ARN));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("list-data-sources", r#""apiId":"abc123""#),
        ("list-functions", r#""apiId":"abc123""#),
        ("list-tags-for-resource", WEB_ARN),
    ] {
        let text = line(&app);
        let start = format!("aws appsync {operation} ");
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
async fn apis_are_bookmarkable_targets_of_event_history() {
    let mut list = Box::new(app());
    press(&mut list, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, id, name, names) in [
        (&list, "abc123", "web", ["abc123", WEB_ARN]),
        (&page, "abc123", "web", ["abc123", WEB_ARN]),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::AppSyncApi, id, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, found, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(found, names);
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn ctrl_l_reads_what_the_api_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, id) in [(list, "def456"), (page, "abc123")] {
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

#[test]
fn a_api_found_by_its_arn_copies_its_describe_call() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(WEB_ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws appsync get-graphql-api ")
            && line.contains(r#""apiId":"abc123""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn a_api_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WEB_ARN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::AppSyncApi, "abc123")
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
    assert_eq!(app.current_service, Service::AppSyncApis);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.appsync_state.pending.as_deref(), Some("abc123"));
    let scope = scope(&app);
    let state = &mut app.appsync_state;
    let what = "AppSync APIs read";
    state
        .drive(&scope, what, async { Ok(vec![web(), all()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.appsync_state.view.as_ref().expect("its page");
    assert_eq!(
        <Tables as crate::vpc::page::Page>::id(&view.source),
        "abc123"
    );
    assert_eq!(app.breadcrumbs(), "AppSync > APIs > web");
}
