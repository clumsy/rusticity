use crate::app::{App, Service};
use crate::common::{CyclicEnum, InputFocus};
use crate::table::TableState;
use crate::ui::iam::{
    filtered_credentials, filtered_group_users, filtered_iam_groups, filtered_iam_policies,
    filtered_iam_roles, filtered_iam_users, filtered_last_accessed, filtered_memberships,
    filtered_tags as filtered_iam_tags, filtered_user_tags, GroupTab, RoleTab, UserTab,
    GROUP_FILTER_CONTROLS, HISTORY_FILTER, POLICY_FILTER_CONTROLS, POLICY_TYPE_DROPDOWN,
    ROLE_FILTER_CONTROLS, USER_LAST_ACCESSED_FILTER_CONTROLS, USER_SIMPLE_FILTER_CONTROLS,
};

// ── The tables of an entered page ─────────────────────────────────────────────

/// A table of the page of an entered user, role or group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PageTable {
    Policies,
    Memberships,
    Credentials,
    GroupUsers,
    RoleTags,
    UserTags,
    LastAccessed,
}

/// The table the tab on screen shows: None on the lists and on the Trust
/// relationships document.
pub(crate) fn page_table(app: &App) -> Option<PageTable> {
    let state = &app.iam_state;
    match app.current_service {
        Service::IamUsers if state.current_user.is_some() => Some(match state.user_tab {
            UserTab::Permissions => PageTable::Policies,
            UserTab::Groups => PageTable::Memberships,
            UserTab::Tags => PageTable::UserTags,
            UserTab::SecurityCredentials => PageTable::Credentials,
            UserTab::LastAccessed => PageTable::LastAccessed,
        }),
        Service::IamRoles if state.current_role.is_some() => match state.role_tab {
            RoleTab::Permissions => Some(PageTable::Policies),
            RoleTab::TrustRelationships => None,
            RoleTab::Tags => Some(PageTable::RoleTags),
            RoleTab::LastAccessed => Some(PageTable::LastAccessed),
        },
        Service::IamUserGroups if state.current_group.is_some() => Some(match state.group_tab {
            GroupTab::Users => PageTable::GroupUsers,
            GroupTab::Permissions => PageTable::Policies,
            GroupTab::AccessAdvisor => PageTable::LastAccessed,
        }),
        _ => None,
    }
}

/// The filter text of the table on screen of the entered page.
pub(crate) fn page_filter_mut(app: &mut App) -> Option<&mut String> {
    let table = page_table(app)?;
    let state = &mut app.iam_state;
    Some(match table {
        PageTable::Policies => &mut state.policies.filter,
        PageTable::Memberships => &mut state.user_group_memberships.filter,
        PageTable::Credentials => &mut state.user_credentials.filter,
        PageTable::GroupUsers => &mut state.group_users.filter,
        PageTable::RoleTags => &mut state.tags.filter,
        PageTable::UserTags => &mut state.user_tags.filter,
        PageTable::LastAccessed => &mut state.last_accessed_filter,
    })
}

#[derive(Clone, Copy)]
enum Step {
    Next,
    Prev,
    PageDown,
    PageUp,
    Expand,
    Collapse,
    Reset,
}

fn step<T>(table: &mut TableState<T>, len: usize, how: Step) {
    match how {
        Step::Next => table.next_item(len),
        Step::Prev => table.prev_item(),
        Step::PageDown => table.page_down(len),
        Step::PageUp => table.page_up(),
        Step::Expand => table.expand(),
        Step::Collapse => table.collapse(),
        Step::Reset => table.reset(),
    }
}

/// `how` on the table on screen of the entered page, over its rows in the
/// order shown; false when no such table is on screen.
fn step_page(app: &mut App, how: Step) -> bool {
    let Some(table) = page_table(app) else {
        return false;
    };
    match table {
        PageTable::Policies => {
            let len = filtered_iam_policies(app).len();
            step(&mut app.iam_state.policies, len, how);
        }
        PageTable::Memberships => {
            let len = filtered_memberships(app).len();
            step(&mut app.iam_state.user_group_memberships, len, how);
        }
        PageTable::Credentials => {
            let len = filtered_credentials(app).len();
            step(&mut app.iam_state.user_credentials, len, how);
        }
        PageTable::GroupUsers => {
            let len = filtered_group_users(app).len();
            step(&mut app.iam_state.group_users, len, how);
        }
        PageTable::RoleTags => {
            let len = filtered_iam_tags(app).len();
            step(&mut app.iam_state.tags, len, how);
        }
        PageTable::UserTags => {
            let len = filtered_user_tags(app).len();
            step(&mut app.iam_state.user_tags, len, how);
        }
        PageTable::LastAccessed => {
            let len = filtered_last_accessed(app).len();
            step(&mut app.iam_state.last_accessed_services, len, how);
        }
    }
    true
}

// ── Filter reset ──────────────────────────────────────────────────────────────

pub fn apply_filter_reset_users(app: &mut App) {
    if app.iam_state.current_user.is_none() {
        app.iam_state.users.reset();
    } else {
        step_page(app, Step::Reset);
    }
}

pub fn apply_filter_reset_roles(app: &mut App) {
    if app.iam_state.current_role.is_none() {
        app.iam_state.roles.reset();
    } else {
        step_page(app, Step::Reset);
    }
}

pub fn apply_filter_reset_groups(app: &mut App) {
    if app.iam_state.current_group.is_none() {
        app.iam_state.groups.reset();
    } else {
        step_page(app, Step::Reset);
    }
}

pub fn reset_on_service_select_roles(app: &mut App) {
    app.iam_state.roles.reset();
}

pub fn reset_on_service_select_users(app: &mut App) {
    app.iam_state.users.reset();
}

pub fn reset_on_service_select_groups(app: &mut App) {
    app.iam_state.groups.reset();
}

// ── Filter focus ──────────────────────────────────────────────────────────────

pub fn next_filter_focus_roles(app: &mut App) {
    if app.iam_state.current_role.is_some() {
        app.iam_state.policy_input_focus = app
            .iam_state
            .policy_input_focus
            .next(&POLICY_FILTER_CONTROLS);
    } else {
        app.iam_state.role_input_focus = app.iam_state.role_input_focus.next(&ROLE_FILTER_CONTROLS);
    }
}

pub fn prev_filter_focus_roles(app: &mut App) {
    if app.iam_state.current_role.is_some() {
        app.iam_state.policy_input_focus = app
            .iam_state
            .policy_input_focus
            .prev(&POLICY_FILTER_CONTROLS);
    } else {
        app.iam_state.role_input_focus = app.iam_state.role_input_focus.prev(&ROLE_FILTER_CONTROLS);
    }
}

pub fn next_filter_focus_users(app: &mut App) {
    // The tab filters belong to an entered user; the list has its own.
    let entered = app.iam_state.current_user.is_some();
    if entered && app.iam_state.user_tab == UserTab::Permissions {
        app.iam_state.policy_input_focus = app
            .iam_state
            .policy_input_focus
            .next(&POLICY_FILTER_CONTROLS);
    } else if entered && app.iam_state.user_tab == UserTab::LastAccessed {
        app.iam_state.last_accessed_input_focus = app
            .iam_state
            .last_accessed_input_focus
            .next(&USER_LAST_ACCESSED_FILTER_CONTROLS);
    } else {
        app.iam_state.user_input_focus = app
            .iam_state
            .user_input_focus
            .next(&USER_SIMPLE_FILTER_CONTROLS);
    }
}

pub fn prev_filter_focus_users(app: &mut App) {
    // The tab filters belong to an entered user; the list has its own.
    let entered = app.iam_state.current_user.is_some();
    if entered && app.iam_state.user_tab == UserTab::Permissions {
        app.iam_state.policy_input_focus = app
            .iam_state
            .policy_input_focus
            .prev(&POLICY_FILTER_CONTROLS);
    } else if entered && app.iam_state.user_tab == UserTab::LastAccessed {
        app.iam_state.last_accessed_input_focus = app
            .iam_state
            .last_accessed_input_focus
            .prev(&USER_LAST_ACCESSED_FILTER_CONTROLS);
    } else {
        app.iam_state.user_input_focus = app
            .iam_state
            .user_input_focus
            .prev(&USER_SIMPLE_FILTER_CONTROLS);
    }
}

pub fn next_filter_focus_groups(app: &mut App) {
    app.iam_state.group_input_focus = app.iam_state.group_input_focus.next(&GROUP_FILTER_CONTROLS);
}

pub fn prev_filter_focus_groups(app: &mut App) {
    app.iam_state.group_input_focus = app.iam_state.group_input_focus.prev(&GROUP_FILTER_CONTROLS);
}

pub fn is_pagination_focused_roles(app: &App) -> bool {
    app.iam_state.current_role.is_none() && app.iam_state.role_input_focus == InputFocus::Pagination
}

pub fn is_filter_focused_roles(app: &App) -> bool {
    app.iam_state.current_role.is_none() && app.iam_state.role_input_focus == InputFocus::Filter
}

pub fn is_filter_focused_policy_view(app: &App) -> bool {
    app.iam_state.policy_input_focus == InputFocus::Filter
}

pub fn is_pagination_focused_policy_view(app: &App) -> bool {
    app.iam_state.policy_input_focus == InputFocus::Pagination
}

// ── Navigation ────────────────────────────────────────────────────────────────

pub fn next_item_users(app: &mut App) {
    if !step_page(app, Step::Next) {
        let filtered = filtered_iam_users(app);
        if !filtered.is_empty() {
            app.iam_state.users.next_item(filtered.len());
        }
    }
}

pub fn next_item_roles(app: &mut App) {
    if step_page(app, Step::Next) {
        return;
    }
    if app.iam_state.current_role.is_some() {
        // Trust relationships: the document scrolls.
        let lines = app.iam_state.trust_policy_document.lines().count();
        let max_scroll = lines.saturating_sub(1);
        app.iam_state.trust_policy_scroll = (app.iam_state.trust_policy_scroll + 1).min(max_scroll);
    } else {
        let filtered = filtered_iam_roles(app);
        if !filtered.is_empty() {
            app.iam_state.roles.next_item(filtered.len());
        }
    }
}

pub fn next_item_groups(app: &mut App) {
    if !step_page(app, Step::Next) {
        let filtered = filtered_iam_groups(app);
        if !filtered.is_empty() {
            app.iam_state.groups.next_item(filtered.len());
        }
    }
}

pub fn prev_item_users(app: &mut App) {
    if !step_page(app, Step::Prev) {
        app.iam_state.users.prev_item();
    }
}

pub fn prev_item_roles(app: &mut App) {
    if step_page(app, Step::Prev) {
        return;
    }
    if app.iam_state.current_role.is_some() {
        app.iam_state.trust_policy_scroll = app.iam_state.trust_policy_scroll.saturating_sub(1);
    } else {
        app.iam_state.roles.prev_item();
    }
}

pub fn prev_item_groups(app: &mut App) {
    if !step_page(app, Step::Prev) {
        app.iam_state.groups.prev_item();
    }
}

pub fn page_down_filter_input_roles(app: &mut App) {
    let page_size = app.iam_state.roles.page_size.value();
    let filtered_count = filtered_iam_roles(app).len();
    app.iam_state.role_input_focus.handle_page_down(
        &mut app.iam_state.roles.selected,
        &mut app.iam_state.roles.scroll_offset,
        page_size,
        filtered_count,
    );
}

pub fn page_down_filter_input_policy_view(app: &mut App) {
    let page_size = app.iam_state.policies.page_size.value();
    let filtered_count = filtered_iam_policies(app).len();
    app.iam_state.policy_input_focus.handle_page_down(
        &mut app.iam_state.policies.selected,
        &mut app.iam_state.policies.scroll_offset,
        page_size,
        filtered_count,
    );
}

pub fn page_down_normal_users(app: &mut App) {
    if !step_page(app, Step::PageDown) {
        let len = filtered_iam_users(app).len();
        crate::app::nav_page_down(&mut app.iam_state.users.selected, len, 10);
    }
}

pub fn page_down_normal_roles(app: &mut App) {
    if !step_page(app, Step::PageDown) && app.iam_state.current_role.is_none() {
        let filtered = filtered_iam_roles(app);
        app.iam_state.roles.page_down(filtered.len());
    }
}

pub fn page_down_normal_groups(app: &mut App) {
    if !step_page(app, Step::PageDown) {
        let filtered = filtered_iam_groups(app);
        if !filtered.is_empty() {
            app.iam_state.groups.page_down(filtered.len());
        }
    }
}

pub fn page_up_filter_input_roles(app: &mut App) {
    let page_size = app.iam_state.roles.page_size.value();
    app.iam_state.role_input_focus.handle_page_up(
        &mut app.iam_state.roles.selected,
        &mut app.iam_state.roles.scroll_offset,
        page_size,
    );
}

pub fn page_up_filter_input_policy_view(app: &mut App) {
    let page_size = app.iam_state.policies.page_size.value();
    app.iam_state.policy_input_focus.handle_page_up(
        &mut app.iam_state.policies.selected,
        &mut app.iam_state.policies.scroll_offset,
        page_size,
    );
}

pub fn page_up_normal_users(app: &mut App) {
    if !step_page(app, Step::PageUp) {
        app.iam_state.users.page_up();
    }
}

pub fn page_up_normal_roles(app: &mut App) {
    if !step_page(app, Step::PageUp) && app.iam_state.current_role.is_none() {
        app.iam_state.roles.page_up();
    }
}

pub fn page_up_normal_groups(app: &mut App) {
    if !step_page(app, Step::PageUp) {
        app.iam_state.groups.page_up();
    }
}

pub fn go_to_page_users(app: &mut App, page: usize) {
    let filtered_count = filtered_iam_users(app).len();
    app.iam_state.users.goto_page(page, filtered_count);
}

pub fn go_to_page_roles(app: &mut App, page: usize) {
    let filtered_count = filtered_iam_roles(app).len();
    app.iam_state.roles.goto_page(page, filtered_count);
}

pub fn scroll_up_policy_view(app: &mut App) {
    app.iam_state.policy_scroll = app.iam_state.policy_scroll.saturating_sub(10);
}

pub fn scroll_down_policy_view(app: &mut App) {
    let lines = app.iam_state.policy_document.lines().count();
    let max_scroll = lines.saturating_sub(1);
    app.iam_state.policy_scroll = (app.iam_state.policy_scroll + 10).min(max_scroll);
}

pub fn scroll_up_trust_policy(app: &mut App) {
    app.iam_state.trust_policy_scroll = app.iam_state.trust_policy_scroll.saturating_sub(10);
}

pub fn scroll_down_trust_policy(app: &mut App) {
    let lines = app.iam_state.trust_policy_document.lines().count();
    let max_scroll = lines.saturating_sub(1);
    app.iam_state.trust_policy_scroll = (app.iam_state.trust_policy_scroll + 10).min(max_scroll);
}

pub fn scroll_down_policy_view_one(app: &mut App) {
    let lines = app.iam_state.policy_document.lines().count();
    let max_scroll = lines.saturating_sub(1);
    app.iam_state.policy_scroll = (app.iam_state.policy_scroll + 1).min(max_scroll);
}

pub fn scroll_up_policy_view_one(app: &mut App) {
    app.iam_state.policy_scroll = app.iam_state.policy_scroll.saturating_sub(1);
}

// ── FilterInput next_item (dropdown cycling) ──────────────────────────────────

pub fn next_item_filter_input_users(app: &mut App) {
    if app.iam_state.user_tab == UserTab::Permissions
        && app.iam_state.policy_input_focus == POLICY_TYPE_DROPDOWN
    {
        cycle_policy_type_next(app);
    } else if app.iam_state.user_tab == UserTab::LastAccessed
        && app.iam_state.last_accessed_input_focus == HISTORY_FILTER
    {
        app.iam_state.last_accessed_history_filter =
            app.iam_state.last_accessed_history_filter.next();
        app.iam_state.last_accessed_services.reset();
    }
}

pub fn prev_item_filter_input_users(app: &mut App) {
    if app.iam_state.user_tab == UserTab::Permissions
        && app.iam_state.policy_input_focus == POLICY_TYPE_DROPDOWN
    {
        cycle_policy_type_prev(app);
    } else if app.iam_state.user_tab == UserTab::LastAccessed
        && app.iam_state.last_accessed_input_focus == HISTORY_FILTER
    {
        app.iam_state.last_accessed_history_filter =
            app.iam_state.last_accessed_history_filter.prev();
        app.iam_state.last_accessed_services.reset();
    }
}

pub fn next_item_filter_input_roles(app: &mut App) {
    if app.iam_state.role_tab == RoleTab::Permissions
        && app.iam_state.policy_input_focus == POLICY_TYPE_DROPDOWN
    {
        cycle_policy_type_next(app);
    }
}

pub fn prev_item_filter_input_roles(app: &mut App) {
    if app.iam_state.role_tab == RoleTab::Permissions
        && app.iam_state.policy_input_focus == POLICY_TYPE_DROPDOWN
    {
        cycle_policy_type_prev(app);
    }
}

fn cycle_policy_type_next(app: &mut App) {
    let types = ["All types", "AWS managed", "Customer managed"];
    let current_idx = types
        .iter()
        .position(|&t| t == app.iam_state.policy_type_filter)
        .unwrap_or(0);
    app.iam_state.policy_type_filter = types[(current_idx + 1) % types.len()].to_string();
    app.iam_state.policies.reset();
}

fn cycle_policy_type_prev(app: &mut App) {
    let types = ["All types", "AWS managed", "Customer managed"];
    let current_idx = types
        .iter()
        .position(|&t| t == app.iam_state.policy_type_filter)
        .unwrap_or(0);
    let prev_idx = if current_idx == 0 {
        types.len() - 1
    } else {
        current_idx - 1
    };
    app.iam_state.policy_type_filter = types[prev_idx].to_string();
    app.iam_state.policies.reset();
}

// ── Expand / collapse ─────────────────────────────────────────────────────────

pub fn expand_row_users(app: &mut App) {
    if !step_page(app, Step::Expand) && !app.iam_state.users.is_expanded() {
        app.iam_state.users.toggle_expand();
    }
}

pub fn expand_row_roles(app: &mut App) {
    if !step_page(app, Step::Expand)
        && app.iam_state.current_role.is_none()
        && !app.iam_state.roles.is_expanded()
    {
        app.iam_state.roles.expand();
    }
}

pub fn expand_row_groups(app: &mut App) {
    if !step_page(app, Step::Expand) && !app.iam_state.groups.is_expanded() {
        app.iam_state.groups.expand();
    }
}

pub fn prev_pane_users(app: &mut App) {
    if !crate::iam::page::close_policy(app) && !step_page(app, Step::Collapse) {
        app.iam_state.users.collapse();
    }
}

pub fn prev_pane_roles(app: &mut App) {
    if !crate::iam::page::close_policy(app)
        && !step_page(app, Step::Collapse)
        && app.iam_state.current_role.is_none()
    {
        app.iam_state.roles.collapse();
    }
}

pub fn prev_pane_groups(app: &mut App) {
    if !crate::iam::page::close_policy(app) && !step_page(app, Step::Collapse) {
        app.iam_state.groups.collapse();
    }
}

pub fn collapse_row_users(app: &mut App) {
    if !step_page(app, Step::Collapse) {
        app.iam_state.users.collapse();
    }
}

pub fn collapse_row_roles(app: &mut App) {
    if !step_page(app, Step::Collapse) && app.iam_state.current_role.is_none() {
        app.iam_state.roles.collapse();
    }
}

pub fn collapse_row_groups(app: &mut App) {
    if !step_page(app, Step::Collapse) {
        app.iam_state.groups.collapse();
    }
}

// ── Go back ───────────────────────────────────────────────────────────────────

pub fn go_back_users(app: &mut App) {
    if crate::iam::page::close_policy(app) {
        return;
    }
    app.iam_state.current_user = None;
    crate::iam::page::close(&mut app.iam_state);
    app.update_current_tab_breadcrumb();
}

pub fn go_back_groups(app: &mut App) {
    if crate::iam::page::close_policy(app) {
        return;
    }
    app.iam_state.current_group = None;
    crate::iam::page::close(&mut app.iam_state);
    app.update_current_tab_breadcrumb();
}

pub fn go_back_roles(app: &mut App) {
    if crate::iam::page::close_policy(app) {
        return;
    }
    if app.iam_state.current_role.is_some() {
        app.iam_state.current_role = None;
        crate::iam::page::close(&mut app.iam_state);
        app.update_current_tab_breadcrumb();
    }
}

// ── Detail tabs ───────────────────────────────────────────────────────────────

pub fn next_detail_tab_roles(app: &mut App) {
    app.iam_state.role_tab = app.iam_state.role_tab.next();
}

pub fn prev_detail_tab_roles(app: &mut App) {
    app.iam_state.role_tab = app.iam_state.role_tab.prev();
}

pub fn next_detail_tab_users(app: &mut App) {
    app.iam_state.user_tab = app.iam_state.user_tab.next();
}

pub fn prev_detail_tab_users(app: &mut App) {
    app.iam_state.user_tab = app.iam_state.user_tab.prev();
}

pub fn next_detail_tab_groups(app: &mut App) {
    app.iam_state.group_tab = app.iam_state.group_tab.next();
}

pub fn prev_detail_tab_groups(app: &mut App) {
    app.iam_state.group_tab = app.iam_state.group_tab.prev();
}

// ── Select item ───────────────────────────────────────────────────────────────

/// Enter on the Permissions tab: open the document of the selected policy.
fn open_selected_policy(app: &mut App) {
    if app.view_mode == crate::app::ViewMode::PolicyView {
        return;
    }
    let filtered = filtered_iam_policies(app);
    if let Some(policy) = app.iam_state.policies.get_selected(&filtered).cloned() {
        crate::iam::page::open_policy(app, &policy);
    }
}

pub fn select_item_users(app: &mut App) {
    if app.iam_state.current_user.is_some() {
        if app.iam_state.user_tab == UserTab::Permissions {
            open_selected_policy(app);
        }
    } else {
        let filtered = filtered_iam_users(app);
        if let Some(user) = app.iam_state.users.get_selected(&filtered) {
            app.iam_state.current_user = Some(user.user_name.clone());
            app.iam_state.user_tab = UserTab::Permissions;
            crate::iam::page::request(app);
            app.update_current_tab_breadcrumb();
        }
    }
}

pub fn select_item_roles(app: &mut App) {
    if app.iam_state.current_role.is_some() {
        if app.iam_state.role_tab == RoleTab::Permissions {
            open_selected_policy(app);
        }
    } else {
        let filtered = filtered_iam_roles(app);
        if let Some(role) = app.iam_state.roles.get_selected(&filtered) {
            app.iam_state.current_role = Some(role.role_name.clone());
            app.iam_state.role_tab = RoleTab::Permissions;
            crate::iam::page::request(app);
            app.update_current_tab_breadcrumb();
        }
    }
}

pub fn select_item_groups(app: &mut App) {
    if app.iam_state.current_group.is_none() {
        let filtered = filtered_iam_groups(app);
        if let Some(group) = app.iam_state.groups.get_selected(&filtered) {
            app.iam_state.current_group = Some(group.group_name.clone());
            app.iam_state.group_tab = GroupTab::Users;
            crate::iam::page::request(app);
            app.update_current_tab_breadcrumb();
        }
    } else if app.iam_state.group_tab == GroupTab::Permissions {
        open_selected_policy(app);
    }
}

// ── Yank ──────────────────────────────────────────────────────────────────────

pub fn yank_users(app: &App) {
    // In policy view, copy the policy document JSON
    if app.view_mode == crate::app::ViewMode::PolicyView {
        if !app.iam_state.policy_document.is_empty() {
            app.clipboard.request_text(&app.iam_state.policy_document);
        }
        return;
    }
    if app.iam_state.current_user.is_some() {
        if let Some(user_name) = &app.iam_state.current_user {
            if let Some(user) = app
                .iam_state
                .users
                .items
                .iter()
                .find(|u| u.user_name == *user_name)
            {
                app.clipboard.request_text(&user.arn);
            }
        }
    } else {
        let filtered = filtered_iam_users(app);
        if let Some(user) = app.iam_state.users.get_selected(&filtered) {
            app.clipboard.request_text(&user.arn);
        }
    }
}

pub fn yank_roles(app: &App) {
    // In policy view, copy the policy document JSON
    if app.view_mode == crate::app::ViewMode::PolicyView {
        if !app.iam_state.policy_document.is_empty() {
            app.clipboard.request_text(&app.iam_state.policy_document);
        }
        return;
    }
    if app.iam_state.current_role.is_some() {
        if let Some(role_name) = &app.iam_state.current_role {
            if let Some(role) = app
                .iam_state
                .roles
                .items
                .iter()
                .find(|r| r.role_name == *role_name)
            {
                app.clipboard.request_text(&role.arn);
            }
        }
    } else {
        let filtered = filtered_iam_roles(app);
        if let Some(role) = app.iam_state.roles.get_selected(&filtered) {
            app.clipboard.request_text(&role.arn);
        }
    }
}

pub fn yank_groups(app: &App) {
    // In policy view, copy the policy document JSON
    if app.view_mode == crate::app::ViewMode::PolicyView {
        if !app.iam_state.policy_document.is_empty() {
            app.clipboard.request_text(&app.iam_state.policy_document);
        }
        return;
    }
    // The ARN ListGroups read, path included.
    let filtered;
    let group = match &app.iam_state.current_group {
        Some(name) => app
            .iam_state
            .groups
            .items
            .iter()
            .find(|g| &g.group_name == name),
        None => {
            filtered = filtered_iam_groups(app);
            app.iam_state.groups.get_selected(&filtered)
        }
    };
    if let Some(group) = group.filter(|g| !g.arn.is_empty()) {
        app.clipboard.request_text(&group.arn);
    }
}

// ── Column preferences ────────────────────────────────────────────────────────

pub fn toggle_column_users(app: &mut App) {
    crate::preferences::bindings::activate_for(app, crate::app::Service::IamUsers);
}

pub fn toggle_column_roles(app: &mut App) {
    crate::preferences::bindings::activate_for(app, crate::app::Service::IamRoles);
}

pub fn toggle_column_groups(app: &mut App) {
    crate::preferences::bindings::activate_for(app, crate::app::Service::IamUserGroups);
}

// ── Prefs cycling ─────────────────────────────────────────────────────────────

pub fn next_preferences_users(app: &mut App) {
    crate::preferences::bindings::move_section_for(app, crate::app::Service::IamUsers, true);
}

pub fn prev_preferences_users(app: &mut App) {
    crate::preferences::bindings::move_section_for(app, crate::app::Service::IamUsers, false);
}

pub fn next_preferences_roles(app: &mut App) {
    crate::preferences::bindings::move_section_for(app, crate::app::Service::IamRoles, true);
}

pub fn prev_preferences_roles(app: &mut App) {
    crate::preferences::bindings::move_section_for(app, crate::app::Service::IamRoles, false);
}

pub fn next_preferences_groups(app: &mut App) {
    crate::preferences::bindings::move_section_for(app, crate::app::Service::IamUserGroups, true);
}

pub fn prev_preferences_groups(app: &mut App) {
    crate::preferences::bindings::move_section_for(app, crate::app::Service::IamUserGroups, false);
}

pub fn column_selector_max_users(app: &App) -> usize {
    crate::preferences::bindings::model_for(app, crate::app::Service::IamUsers).max_index()
}

pub fn column_count_users(app: &App) -> usize {
    crate::preferences::bindings::model_for(app, crate::app::Service::IamUsers).column_count()
}

pub fn column_selector_max_roles(app: &App) -> usize {
    crate::preferences::bindings::model_for(app, crate::app::Service::IamRoles).max_index()
}

pub fn column_count_roles(app: &App) -> usize {
    crate::preferences::bindings::model_for(app, crate::app::Service::IamRoles).column_count()
}

pub fn column_selector_max_groups(app: &App) -> usize {
    crate::preferences::bindings::model_for(app, crate::app::Service::IamUserGroups).max_index()
}

pub fn column_count_groups(app: &App) -> usize {
    crate::preferences::bindings::model_for(app, crate::app::Service::IamUserGroups).column_count()
}

// ── Breadcrumb / console URL ──────────────────────────────────────────────────

pub fn breadcrumb_users(app: &App) -> Vec<String> {
    let mut parts = vec!["IAM".to_string(), "Users".to_string()];
    if let Some(user_name) = &app.iam_state.current_user {
        parts.push(user_name.clone());
        if let Some(policy_name) = &app.iam_state.current_policy {
            parts.push(policy_name.clone());
        }
    }
    parts
}

pub fn breadcrumb_roles(app: &App) -> Vec<String> {
    let mut parts = vec!["IAM".to_string(), "Roles".to_string()];
    if let Some(role_name) = &app.iam_state.current_role {
        parts.push(role_name.clone());
        if let Some(policy_name) = &app.iam_state.current_policy {
            parts.push(policy_name.clone());
        }
    }
    parts
}

pub fn breadcrumb_groups(app: &App) -> Vec<String> {
    let mut parts = vec!["IAM".to_string(), "User Groups".to_string()];
    if let Some(group_name) = &app.iam_state.current_group {
        parts.push(group_name.clone());
        if let Some(policy_name) = &app.iam_state.current_policy {
            parts.push(policy_name.clone());
        }
    }
    parts
}

pub fn console_url_users(app: &App) -> String {
    use crate::iam;
    if let Some(user_name) = &app.iam_state.current_user {
        let section = match app.iam_state.user_tab {
            UserTab::Permissions => "permissions",
            UserTab::Groups => "groups",
            UserTab::Tags => "tags",
            UserTab::SecurityCredentials => "security_credentials",
            UserTab::LastAccessed => "access_advisor",
        };
        iam::console_url_user_detail(&app.aws.config.region, user_name, section)
    } else {
        iam::console_url_users(&app.aws.config.region)
    }
}

pub fn console_url_roles(app: &App) -> String {
    use crate::iam;
    if let Some(policy_name) = &app.iam_state.current_policy {
        if let Some(role_name) = &app.iam_state.current_role {
            return iam::console_url_role_policy(&app.aws.config.region, role_name, policy_name);
        }
    }
    if let Some(role_name) = &app.iam_state.current_role {
        let section = match app.iam_state.role_tab {
            RoleTab::Permissions => "permissions",
            RoleTab::TrustRelationships => "trust_relationships",
            RoleTab::Tags => "tags",
            RoleTab::LastAccessed => "access_advisor",
        };
        iam::console_url_role_detail(&app.aws.config.region, role_name, section)
    } else {
        iam::console_url_roles(&app.aws.config.region)
    }
}

pub fn console_url_groups(app: &App) -> String {
    use crate::iam;
    iam::console_url_groups(&app.aws.config.region)
}
