//! API Gateway APIs as a tab-owned background read (see
//! `crate::inventory_read`), and the routes or resources tree of an entered
//! API (see `crate::apig::detail`).
use crate::{
    apig::api::RestApi,
    app::{App, Service},
    async_read::ReadScope,
    keymap::{Action, Mode},
};
use rusticity_core::{apig::ApiGatewayClient, AwsConfig};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);

fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:apig")
}

pub fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::ApiGatewayApis
        && app.apig_state.current_api.is_none()
}

/// Rows of one APIs read, by name. Shared by the tab read and the in-line
/// finder loader.
pub(crate) async fn fetch(config: AwsConfig) -> anyhow::Result<Vec<RestApi>> {
    let mut rows: Vec<RestApi> = ApiGatewayClient::new(config)
        .list_rest_apis()
        .await?
        .into_iter()
        .map(|a| RestApi {
            id: a.id,
            name: a.name,
            description: a.description,
            created_date: a.created_date,
            api_key_source: a.api_key_source,
            endpoint_configuration: a.endpoint_configuration,
            protocol_type: a.protocol_type,
            disable_execute_api_endpoint: a.disable_execute_api_endpoint,
            status: a.status,
            security_policy: a.security_policy,
            api_endpoint: a.api_endpoint,
            endpoint_access_mode: a.endpoint_access_mode,
            ip_address_type: a.ip_address_type,
            version: a.version,
            tags: a.tags,
            binary_media_types: a.binary_media_types,
            minimum_compression_size: a.minimum_compression_size,
            route_selection_expression: a.route_selection_expression,
            cors_allow_origins: a.cors_allow_origins,
            warnings: a.warnings,
        })
        .collect();
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(rows)
}

/// Clear the APIs and queue a read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    let state = &mut app.apig_state;
    state.inventory.request(&mut state.list.rows, scope);
}

/// Rows were loaded in-line by a finder open.
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.apig_state.inventory.mark_loaded(scope);
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) {
        return false;
    }
    match (app.mode, action) {
        (Mode::Normal, Action::GoBack) => {
            let state = &mut app.apig_state;
            state.inventory.cancel(&mut state.list.rows)
        }
        (Mode::Normal, Action::Refresh) | (Mode::ErrorModal, Action::RetryLoad) => {
            crate::inventory::dismiss_error(app);
            request(app);
            true
        }
        _ => false,
    }
}

/// Drive the list read, then the tree read of an entered API.
pub async fn poll(app: &mut App) -> bool {
    let scope = scope(app);
    let config = app.aws.config.clone();
    let state = &mut app.apig_state;
    let list = match state
        .inventory
        .poll(&mut state.list.rows, &scope, "APIs", TIMEOUT, || {
            fetch(config)
        })
        .await
    {
        Some(changed) => changed,
        None => {
            // AWS context changed: no entered API may outlive its rows.
            state.current_api = None;
            crate::apig::detail::close(state);
            true
        }
    };
    crate::apig::detail::poll(app).await || list
}
