use super::*;
use crate::apig::api::RestApi;
use crate::app::Tab;
use crate::tab_runtime::{self, TabId};
use tokio::sync::oneshot;

type Reply = oneshot::Sender<Result<Page, String>>;

fn api(id: &str, protocol: &str) -> RestApi {
    RestApi {
        id: id.into(),
        name: format!("{id}-api"),
        description: String::new(),
        created_date: String::new(),
        api_key_source: String::new(),
        endpoint_configuration: String::new(),
        protocol_type: protocol.into(),
        disable_execute_api_endpoint: false,
        status: "AVAILABLE".into(),
        security_policy: String::new(),
        ..Default::default()
    }
}

/// An API Gateway tab with `apis` read.
fn opened(apis: Vec<RestApi>) -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.tabs.push(Tab {
        id: TabId::new(),
        service: Service::ApiGatewayApis,
        title: "API Gateway › APIs".into(),
        breadcrumb: "API Gateway › APIs".into(),
    });
    app.current_tab = 0;
    app.current_service = Service::ApiGatewayApis;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    app.apig_state.list.rows.items = apis.into();
    crate::apig::inventory::mark_loaded(&mut app);
    app
}

/// Keep the read on the entered API and start it with a stand-in for AWS.
async fn start(app: &mut App) -> Reply {
    let (id, kind) = shown(&app.apig_state).expect("an entered API");
    let scope = scope(app, &id, kind);
    if !app
        .apig_state
        .tree_read
        .as_ref()
        .is_some_and(|read| read.matches_scope(&scope))
    {
        request(app);
    }
    let (tx, rx) = oneshot::channel::<Result<Page, String>>();
    let read = app.apig_state.tree_read.as_mut().unwrap();
    let (started, done) = read
        .drive(&scope, "API read failed", move || async move {
            rx.await.unwrap().map(Box::new)
        })
        .await;
    assert!(started && !done);
    tx
}

async fn settle(app: &mut App) -> bool {
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(app).await
}

fn screen(app: &App) -> String {
    use ratatui::{backend::TestBackend, Terminal};
    let mut terminal = Terminal::new(TestBackend::new(160, 30)).unwrap();
    terminal
        .draw(|frame| crate::ui::render(frame, app))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

fn route(key: &str) -> Route {
    Route {
        route_id: format!("id-{key}"),
        route_key: key.into(),
        target: String::new(),
        authorization_type: "NONE".into(),
        api_key_required: false,
        display_name: key.into(),
        arn: String::new(),
        ..Default::default()
    }
}

#[tokio::test]
async fn the_list_reads_in_the_background() {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.tabs.push(Tab {
        id: TabId::new(),
        service: Service::ApiGatewayApis,
        title: "API Gateway › APIs".into(),
        breadcrumb: "API Gateway › APIs".into(),
    });
    app.current_service = Service::ApiGatewayApis;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    assert!(matches!(
        app.apig_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let text = screen(&app);
    assert!(text.contains("Loading…") && text.contains("Loading APIs"));
    // Esc cancels the list read and Ctrl+R reads it again.
    app.handle_action(Action::GoBack);
    assert_eq!(app.apig_state.load_status(), ReadStatus::Failed);
    app.handle_action(Action::Refresh);
    assert!(matches!(
        app.apig_state.load_status(),
        ReadStatus::Loading { .. }
    ));
}

#[tokio::test]
async fn an_entered_api_shows_only_a_fresh_tree() {
    let mut app = opened(vec![api("http1", "HTTP")]);
    app.handle_action(Action::Select);
    let tx = start(&mut app).await;
    assert!(matches!(
        app.apig_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let text = screen(&app);
    assert!(text.contains("Loading…") && text.contains("Loading routes"));
    assert!(!text.contains("No routes found"));

    let (roots, children) = crate::ui::apig::build_route_hierarchy(vec![route("GET /orders")]);
    tx.send(Ok(Tree::Routes(roots, children).into())).unwrap();
    assert!(settle(&mut app).await);
    assert!(app.apig_state.load_status().is_ready());
    assert!(screen(&app).contains("/orders"));

    // Leaving drops the tree; another API reads its own.
    app.handle_action(Action::GoBack);
    assert!(poll(&mut app).await);
    assert!(app.apig_state.routes.items.is_empty());
    assert!(app.apig_state.tree_read.is_none());
}

#[tokio::test]
async fn an_entered_api_shows_its_tree_under_a_tab_ribbon() {
    let words = |text: &str, word: &str| text.matches(word).count();

    let mut app = opened(vec![api("http1", "HTTP")]);
    app.handle_action(Action::Select);
    let tx = start(&mut app).await;
    let (roots, children) = crate::ui::apig::build_route_hierarchy(vec![route("GET /orders")]);
    tx.send(Ok(Tree::Routes(roots, children).into())).unwrap();
    assert!(settle(&mut app).await);
    let text = screen(&app);
    assert!(text.contains("http1-api - Routes"), "{text}");
    assert_eq!(
        words(&text, "Routes"),
        2,
        "the tab and the table title: {text}"
    );
    // Tab and Shift+Tab leave the API open and come back to the tree.
    app.handle_action(Action::NextDetailTab);
    app.handle_action(Action::PrevDetailTab);
    assert!(app.apig_state.current_api.is_some());
    assert_eq!(screen(&app), text);

    let mut app = opened(vec![api("rest1", "REST")]);
    app.handle_action(Action::Select);
    let tx = start(&mut app).await;
    let (roots, children) =
        crate::ui::apig::build_resource_hierarchy(vec![crate::apig::resource::Resource {
            id: "root".into(),
            path: "/".into(),
            parent_id: None,
            methods: vec!["GET".into()],
            display_name: "/".into(),
            arn: String::new(),
        }]);
    tx.send(Ok(Tree::Resources(roots, children).into()))
        .unwrap();
    assert!(settle(&mut app).await);
    let text = screen(&app);
    assert!(text.contains("rest1-api - Resources"), "{text}");
    assert_eq!(
        words(&text, "Resources"),
        2,
        "the tab and the table title: {text}"
    );
}

#[tokio::test]
async fn a_failed_tree_read_never_claims_there_are_no_resources() {
    let mut app = opened(vec![api("rest1", "REST")]);
    app.handle_action(Action::Select);
    let tx = start(&mut app).await;
    tx.send(Err("TooManyRequestsException".into())).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(app.apig_state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(text.contains("TooManyRequestsException"));
    assert!(!text.contains("No resources found"));
}

#[tokio::test]
async fn esc_cancels_the_tree_read_then_goes_back_and_refresh_reads_again() {
    let mut app = opened(vec![api("ws1", "WEBSOCKET")]);
    app.handle_action(Action::Select);
    let _tx = start(&mut app).await;
    app.handle_action(Action::GoBack);
    assert!(app.apig_state.current_api.is_some(), "first Esc cancels");
    assert!(screen(&app).contains("Cancelled"));

    app.handle_action(Action::Refresh);
    assert!(matches!(
        app.apig_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(
        app.apig_state.list.rows.items.len(),
        1,
        "the list rows stay"
    );
    app.handle_action(Action::GoBack);
    app.handle_action(Action::GoBack);
    assert!(app.apig_state.current_api.is_none());
}

#[tokio::test]
async fn an_entered_api_shows_its_details_above_the_tree() {
    let mut http = api("http1", "HTTP");
    http.version = "2024-05".into();
    http.route_selection_expression = "$request.method $request.path".into();
    http.tags = vec![("team".into(), "web".into())];
    let mut app = opened(vec![http]);
    app.handle_action(Action::Select);
    let tx = start(&mut app).await;
    let (roots, children) = crate::ui::apig::build_route_hierarchy(vec![route("GET /orders")]);
    tx.send(Ok(Tree::Routes(roots, children).into())).unwrap();
    assert!(settle(&mut app).await);
    let text = screen(&app);
    for shown in [
        "Details",
        "API ID: http1",
        "Version: 2024-05",
        "Route selection expression: $request.method $request.path",
        "Tags: team=web",
        "http1-api - Routes",
    ] {
        assert!(text.contains(shown), "{shown}: {text}");
    }
}

#[tokio::test]
async fn an_api_has_tabs_beside_its_tree_and_each_table_fails_alone() {
    use crate::apig::tabs::ApiTab;
    use rusticity_core::apig::{ApiExtras, Stage};
    let mut app = opened(vec![api("http1", "HTTP")]);
    app.handle_action(Action::Select);
    let tx = start(&mut app).await;
    let (roots, children) = crate::ui::apig::build_route_hierarchy(vec![route("GET /orders")]);
    let extras = ApiExtras {
        stages: Ok(vec![Stage {
            name: "$default".into(),
            deployment_id: "d1".into(),
            ..Default::default()
        }]),
        authorizers: Err("API Gateway GetAuthorizers: AccessDenied".into()),
        ..Default::default()
    };
    tx.send(Ok(Page {
        tree: Tree::Routes(roots, children),
        extras,
    }))
    .unwrap();
    assert!(settle(&mut app).await);
    let text = screen(&app);
    assert!(
        text.contains("Routes ⋮ Stages ⋮ Deployments ⋮ Authorizers ⋮ Integrations ⋮ Models"),
        "{text}"
    );
    app.handle_action(Action::NextDetailTab);
    assert_eq!(app.apig_state.tab, ApiTab::Stages);
    let text = screen(&app);
    assert!(
        text.contains("Stages (1)") && text.contains("$default") && text.contains("d1"),
        "{text}"
    );
    app.handle_action(Action::NextDetailTab);
    app.handle_action(Action::NextDetailTab);
    let text = screen(&app);
    assert!(
        text.contains("GetAuthorizers") && text.contains("AccessDenied"),
        "{text}"
    );
    assert!(text.contains("Details"), "the page stays: {text}");
    app.handle_action(Action::PrevDetailTab);
    app.handle_action(Action::PrevDetailTab);
    app.handle_action(Action::PrevDetailTab);
    assert_eq!(app.apig_state.tab, ApiTab::Tree);
    app.handle_action(Action::PrevDetailTab);
    assert_eq!(app.apig_state.tab, ApiTab::Models, "wraps");
    // A REST API has Gateway responses instead of Integrations.
    let rest = ApiTab::of(true);
    assert!(rest.contains(&ApiTab::GatewayResponses) && !rest.contains(&ApiTab::Integrations));
}
