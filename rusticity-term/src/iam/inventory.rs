//! IAM users, roles and user groups as tab-owned background reads (see
//! `crate::inventory_read`). The three lists share one `IamState`; each list
//! has its own read. An entered user, role or group reads its page (see
//! `crate::iam::page`).
use crate::{
    app::{App, Service},
    async_read::ReadScope,
    keymap::{Action, Mode},
};
use std::time::Duration;

/// A list read plus the reads of each row, which stop at
/// `rusticity_core::iam::ROW_READS_TIMEOUT`; bounded so a hung list read
/// surfaces.
const TIMEOUT: Duration = Duration::from_secs(120);

/// Role last activity needs one GetRole a role (11 s for 901 roles), so it
/// is read only while its column is shown; showing it reads the roles again.
pub(crate) fn reads_role_last_activity(app: &App) -> bool {
    app.iam_role_visible_column_ids
        .contains(&crate::iam::RoleColumn::LastActivity.id())
}

fn scope(app: &App, service: Service) -> ReadScope {
    let list = match service {
        Service::IamUsers => "users",
        Service::IamRoles => "roles",
        _ => "groups",
    };
    ReadScope::from_app(app, format!("inventory:iam:{list}"))
}

fn is_list(service: Service) -> bool {
    matches!(
        service,
        Service::IamUsers | Service::IamRoles | Service::IamUserGroups
    )
}

/// The list of the current service is on screen: nothing is entered.
pub fn active(app: &App) -> bool {
    let state = &app.iam_state;
    app.service_selected
        && match app.current_service {
            Service::IamUsers => state.current_user.is_none(),
            Service::IamRoles => {
                state.current_role.is_none() && app.view_mode != crate::app::ViewMode::PolicyView
            }
            Service::IamUserGroups => state.current_group.is_none(),
            _ => false,
        }
}

/// Clear the list of `service` and queue its read.
pub fn request(app: &mut App, service: Service) {
    let scope = scope(app, service);
    let state = &mut app.iam_state;
    match service {
        Service::IamUsers => state.users_inventory.request(&mut state.users, scope),
        Service::IamRoles => state.roles_inventory.request(&mut state.roles, scope),
        Service::IamUserGroups => state.groups_inventory.request(&mut state.groups, scope),
        _ => {}
    }
}

/// The rows of `service` were read in-line by a finder or bookmark open.
pub(crate) fn mark_loaded(app: &mut App, service: Service) {
    let scope = scope(app, service);
    let state = &mut app.iam_state;
    match service {
        Service::IamUsers => state.users_inventory.mark_loaded(scope),
        Service::IamRoles => state.roles_inventory.mark_loaded(scope),
        Service::IamUserGroups => state.groups_inventory.mark_loaded(scope),
        _ => {}
    }
}

/// Why the last read of the list of `service` failed.
pub(crate) fn error(app: &App, service: Service) -> Option<&str> {
    let state = &app.iam_state;
    match service {
        Service::IamUsers => state.users_inventory.error(),
        Service::IamRoles => state.roles_inventory.error(),
        Service::IamUserGroups => state.groups_inventory.error(),
        _ => None,
    }
}

/// Esc cancels a running read; Ctrl+R and Retry read the list again.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) {
        return false;
    }
    let service = app.current_service;
    match (app.mode, action) {
        (Mode::Normal, Action::GoBack) => {
            let state = &mut app.iam_state;
            match service {
                Service::IamUsers => state.users_inventory.cancel(&mut state.users),
                Service::IamRoles => state.roles_inventory.cancel(&mut state.roles),
                _ => state.groups_inventory.cancel(&mut state.groups),
            }
        }
        (Mode::Normal, Action::Refresh) | (Mode::ErrorModal, Action::RetryLoad) => {
            crate::inventory::dismiss_error(app);
            request(app, service);
            true
        }
        _ => false,
    }
}

/// Drive the read of the list of the current service; called for the
/// owning tab only, visible or parked.
pub async fn poll(app: &mut App) -> bool {
    let service = app.current_service;
    if !is_list(service) {
        return false;
    }
    let scope = scope(app, service);
    let config = app.aws.config.clone();
    let last_activity = reads_role_last_activity(app);
    let state = &mut app.iam_state;
    let changed = match service {
        Service::IamUsers => {
            let fetch = move || crate::ui::iam::fetch_users(config);
            state
                .users_inventory
                .poll(&mut state.users, &scope, "IAM users", TIMEOUT, fetch)
                .await
        }
        Service::IamRoles => {
            let fetch = move || crate::ui::iam::fetch_roles(config, last_activity);
            state
                .roles_inventory
                .poll(&mut state.roles, &scope, "IAM roles", TIMEOUT, fetch)
                .await
        }
        _ => {
            let fetch = move || crate::ui::iam::fetch_groups(config);
            state
                .groups_inventory
                .poll(&mut state.groups, &scope, "IAM user groups", TIMEOUT, fetch)
                .await
        }
    };
    match changed {
        Some(changed) => changed,
        None => {
            // AWS context changed: nothing entered may outlive its rows.
            match service {
                Service::IamUsers => state.current_user = None,
                Service::IamRoles => state.current_role = None,
                _ => state.current_group = None,
            }
            true
        }
    }
}

#[cfg(test)]
mod tests;
