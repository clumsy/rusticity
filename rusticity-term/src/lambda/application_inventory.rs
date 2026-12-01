//! Lambda applications root inventory as a tab-owned background read (see
//! `crate::inventory_read`).
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    keymap::{Action, Mode},
};
use rusticity_core::LambdaClient;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);

fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:lambda-applications")
}

pub fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::LambdaApplications
        && app.lambda_application_state.current_application.is_none()
}

pub fn request(app: &mut App) {
    let scope = scope(app);
    let state = &mut app.lambda_application_state;
    state.inventory.request(&mut state.table, scope);
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) {
        return false;
    }
    match (app.mode, action) {
        (Mode::Normal, Action::GoBack) => {
            let state = &mut app.lambda_application_state;
            state.inventory.cancel(&mut state.table)
        }
        (Mode::Normal, Action::Refresh) | (Mode::ErrorModal, Action::RetryLoad) => {
            crate::inventory::dismiss_error(app);
            request(app);
            true
        }
        _ => false,
    }
}

/// Drive the list read, then the resources read of an entered application.
pub async fn poll(app: &mut App) -> bool {
    let list = poll_list(app).await;
    crate::lambda::applications::poll_resources(app).await || list
}

async fn poll_list(app: &mut App) -> bool {
    let scope = scope(app);
    let config = app.aws.config.clone();
    let state = &mut app.lambda_application_state;
    let fetch = move || async move {
        LambdaClient::new(config)
            .list_applications()
            .await
            .map(crate::ui::lambda::application_rows)
    };
    match state
        .inventory
        .poll(
            &mut state.table,
            &scope,
            "Lambda applications",
            TIMEOUT,
            fetch,
        )
        .await
    {
        Some(changed) => changed,
        None => {
            // AWS context changed: no entered application may outlive its rows.
            state.current_application = None;
            state.resources_read = Default::default();
            state.resources.items.clear();
            state.resources.reset();
            true
        }
    }
}

#[cfg(test)]
mod tests;
