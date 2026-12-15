//! The routes (HTTP and WebSocket APIs) or resources (REST APIs) tree of an
//! entered API, as a background read owned by its tab. Entering an API
//! clears the tree and reads it; leaving drops the read with its rows. Esc
//! cancels a running read, Ctrl+R reads the tree again, and a result is
//! accepted only for the API and AWS context it was requested for.
use crate::{
    apig::{resource::Resource, route::Route},
    app::{ApigState, App, Service},
    async_read::{ReadScope, ReadStatus},
    elb::DetailRead,
    keymap::{Action, Mode},
};
use rusticity_core::apig::ApiGatewayClient;
use std::{collections::HashMap, time::Duration};

const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Routes,
    Resources,
}

/// The page of an entered API: its tree and its other tables.
#[derive(Debug)]
pub(crate) struct Page {
    pub(crate) tree: Tree,
    pub(crate) extras: rusticity_core::apig::ApiExtras,
}

impl From<Tree> for Page {
    fn from(tree: Tree) -> Self {
        Self {
            tree,
            extras: Default::default(),
        }
    }
}

/// A tree read: the top rows and the children of each row with any.
#[derive(Debug)]
pub(crate) enum Tree {
    Routes(Vec<Route>, HashMap<String, Vec<Route>>),
    Resources(Vec<Resource>, HashMap<String, Vec<Resource>>),
}

/// The entered API and the tree its protocol has.
fn shown(state: &ApigState) -> Option<(String, Kind)> {
    let api = state.current_api.as_ref()?;
    let kind = match api.protocol_type.to_uppercase().as_str() {
        "REST" => Kind::Resources,
        "HTTP" | "WEBSOCKET" => Kind::Routes,
        _ => return None,
    };
    Some((api.id.clone(), kind))
}

fn scope(app: &App, id: &str, kind: Kind) -> ReadScope {
    ReadScope::from_app(app, format!("apig:{id}:{kind:?}"))
}

pub fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::ApiGatewayApis
        && app.apig_state.current_api.is_some()
}

/// Drop the tree read and the rows it filled.
pub(crate) fn close(state: &mut ApigState) {
    state.tree_read = None;
    state.routes.items.clear();
    state.routes.reset();
    state.route_children.clear();
    state.expanded_routes.clear();
    state.resources.items.clear();
    state.resources.reset();
    state.resource_children.clear();
    state.expanded_resources.clear();
    state.tab = Default::default();
    state.tables.clear();
}

/// Clear the tree and queue a read of the entered API.
fn request(app: &mut App) {
    close(&mut app.apig_state);
    if let Some((id, kind)) = shown(&app.apig_state) {
        let scope = scope(app, &id, kind);
        app.apig_state.tree_read = Some(DetailRead::requested(scope));
    }
}

/// Status of the tree read of the entered API.
pub(crate) fn status(state: &ApigState) -> Option<ReadStatus> {
    state.current_api.as_ref()?;
    Some(
        state
            .tree_read
            .as_ref()
            .map_or(ReadStatus::Idle, DetailRead::status),
    )
}

pub(crate) fn error(state: &ApigState) -> Option<&str> {
    state.tree_read.as_ref()?.error()
}

/// Status bar label of the tree read.
pub(crate) fn label(state: &ApigState) -> &'static str {
    match shown(state).map(|(_, kind)| kind) {
        Some(Kind::Resources) => "resources",
        Some(Kind::Routes) => "routes",
        None => "APIs",
    }
}

/// Esc cancels a running read; with nothing to cancel it goes back. Ctrl+R
/// reads the tree again.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) {
        return false;
    }
    if tab_keys(app, action) {
        return true;
    }
    if app.mode != Mode::Normal {
        return false;
    }
    match action {
        Action::GoBack => match app.apig_state.tree_read.as_mut() {
            Some(read) if read.is_busy() => {
                read.cancel();
                true
            }
            _ => false,
        },
        Action::Refresh => {
            request(app);
            true
        }
        _ => false,
    }
}

/// Tab and Shift+Tab move between the tabs of the entered API; on a table
/// tab the shared table keys apply. Esc, Ctrl+R and the keys every service
/// leaves alone are the page's.
fn tab_keys(app: &mut App, action: &Action) -> bool {
    use crate::apig::tabs::ApiTab;
    let Some(rest) = app
        .apig_state
        .current_api
        .as_ref()
        .map(|api| api.protocol_type.eq_ignore_ascii_case("REST"))
    else {
        return false;
    };
    let tab = app.apig_state.tab;
    if app.mode == Mode::Normal {
        match action {
            Action::NextDetailTab => {
                app.apig_state.tab = tab.step(rest, true);
                return true;
            }
            Action::PrevDetailTab => {
                app.apig_state.tab = tab.step(rest, false);
                return true;
            }
            _ => {}
        }
    }
    if tab == ApiTab::Tree || !matches!(app.mode, Mode::Normal | Mode::FilterInput) {
        return false;
    }
    if app.mode == Mode::Normal {
        match action {
            Action::GoBack | Action::Refresh => return false,
            // These tables keep their columns.
            Action::OpenColumnSelector => return true,
            _ if crate::elb::global(action) => return false,
            _ => {}
        }
    }
    let (state, keys) = crate::elb::keys!(app, apig_state, None);
    let tables = &mut state.tables;
    match tab {
        ApiTab::Tree => unreachable!("handled above"),
        ApiTab::Stages => crate::spec_table::input(&mut tables.stages, keys, action),
        ApiTab::Deployments => crate::spec_table::input(&mut tables.deployments, keys, action),
        ApiTab::Authorizers => crate::spec_table::input(&mut tables.authorizers, keys, action),
        ApiTab::Integrations => crate::spec_table::input(&mut tables.integrations, keys, action),
        ApiTab::Models => crate::spec_table::input(&mut tables.models, keys, action),
        ApiTab::GatewayResponses => crate::spec_table::input(&mut tables.responses, keys, action),
    };
    true
}

/// Keep the read on the entered API and drive it; called for the owning tab
/// only.
pub async fn poll(app: &mut App) -> bool {
    let Some((id, kind)) = shown(&app.apig_state) else {
        // No API entered: no tree outlives it.
        if app.apig_state.tree_read.is_some() {
            close(&mut app.apig_state);
            return true;
        }
        return false;
    };
    let scope = scope(app, &id, kind);
    let mut changed = false;
    if !app
        .apig_state
        .tree_read
        .as_ref()
        .is_some_and(|read| read.matches_scope(&scope))
    {
        // Entered another API on this tab, or the AWS context moved.
        request(app);
        changed = true;
    }
    let config = app.aws.config.clone();
    let endpoint = app
        .apig_state
        .current_api
        .as_ref()
        .map(|api| api.api_endpoint.clone())
        .unwrap_or_default();
    let read = app.apig_state.tree_read.as_mut().unwrap();
    let (moved, arrived) = read
        .drive(&scope, "API read failed", move || async move {
            let read = read_page(ApiGatewayClient::new(config), id, kind, endpoint);
            match tokio::time::timeout(TIMEOUT, read).await {
                Ok(result) => result.map(Box::new).map_err(|e| format!("{e:#}")),
                Err(_) => Err(format!("API read timed out after {}s", TIMEOUT.as_secs())),
            }
        })
        .await;
    if arrived {
        fill(&mut app.apig_state);
    }
    changed | moved
}

/// The tree and the other tables at once; the tables fail on their own.
async fn read_page(
    client: ApiGatewayClient,
    id: String,
    kind: Kind,
    endpoint: String,
) -> anyhow::Result<Page> {
    let rest = kind == Kind::Resources;
    let (tree, extras) = tokio::join!(
        read_tree(&client, &id, kind),
        client.api_extras(&id, rest, &endpoint)
    );
    Ok(Page {
        tree: tree?,
        extras,
    })
}

async fn read_tree(client: &ApiGatewayClient, id: &str, kind: Kind) -> anyhow::Result<Tree> {
    Ok(match kind {
        Kind::Routes => {
            let routes = client
                .list_routes(id)
                .await?
                .into_iter()
                .map(|r| Route {
                    route_id: r.route_id.clone(),
                    route_key: r.route_key.clone(),
                    target: r.target,
                    authorization_type: r.authorization_type,
                    api_key_required: r.api_key_required,
                    display_name: r.route_key,
                    arn: r.arn,
                    authorizer_id: r.authorizer_id,
                    authorization_scopes: r.authorization_scopes,
                    operation_name: r.operation_name,
                    api_gateway_managed: r.api_gateway_managed,
                })
                .collect();
            let (roots, children) = crate::ui::apig::build_route_hierarchy(routes);
            Tree::Routes(roots, children)
        }
        Kind::Resources => {
            let resources = client
                .list_resources(id)
                .await?
                .into_iter()
                .map(|r| Resource {
                    id: r.id,
                    path: r.path,
                    parent_id: r.parent_id,
                    methods: r.methods,
                    display_name: r.display_name,
                    arn: r.arn,
                })
                .collect();
            let (roots, children) = crate::ui::apig::build_resource_hierarchy(resources);
            Tree::Resources(roots, children)
        }
    })
}

/// Put a fresh tree where the page shows it.
fn fill(state: &mut ApigState) {
    let Some(page) = state.tree_read.as_ref().and_then(DetailRead::detail) else {
        return;
    };
    state.tables.fill(&page.extras);
    match &page.tree {
        Tree::Routes(roots, children) => {
            state.routes.items = roots.clone().into();
            state.route_children = children.clone();
        }
        Tree::Resources(roots, children) => {
            state.resources.items = roots.clone().into();
            state.resource_children = children.clone();
        }
    }
}

#[cfg(test)]
mod tests;
