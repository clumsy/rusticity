//! Lambda › Applications: the list (see `application_inventory`), then one
//! application with its stack resources. The resources are a tab-owned read
//! of the application stack: entering clears them and reads them, Esc
//! cancels, Ctrl+R reads again, and a change of the AWS context closes the
//! application.
use crate::app::App;
use crate::common::{CyclicEnum, InputFocus};
use crate::ui::lambda::{filtered_lambda_applications, filtered_resources, FILTER_CONTROLS};

// ── Navigation ────────────────────────────────────────────────────────────────

pub fn next_item(app: &mut App) {
    if app.lambda_application_state.current_application.is_some() {
        let len = filtered_resources(app).len();
        if len > 0 {
            app.lambda_application_state.resources.next_item(len);
        }
    } else {
        let filtered = filtered_lambda_applications(app);
        if !filtered.is_empty() {
            app.lambda_application_state.table.selected =
                (app.lambda_application_state.table.selected + 1).min(filtered.len() - 1);
            app.lambda_application_state.table.snap_to_page();
        }
    }
}

pub fn prev_item(app: &mut App) {
    if app.lambda_application_state.current_application.is_some() {
        app.lambda_application_state.resources.selected = app
            .lambda_application_state
            .resources
            .selected
            .saturating_sub(1);
    } else {
        app.lambda_application_state.table.selected = app
            .lambda_application_state
            .table
            .selected
            .saturating_sub(1);
        app.lambda_application_state.table.snap_to_page();
    }
}

pub fn page_down_filter_input(app: &mut App) {
    if app.lambda_application_state.current_application.is_some() {
        let page_size = app.lambda_application_state.resources.page_size.value();
        let filtered_count = filtered_resources(app).len();
        app.lambda_application_state
            .resource_input_focus
            .handle_page_down(
                &mut app.lambda_application_state.resources.selected,
                &mut app.lambda_application_state.resources.scroll_offset,
                page_size,
                filtered_count,
            );
    } else {
        let page_size = app.lambda_application_state.table.page_size.value();
        let filtered_count = filtered_lambda_applications(app).len();
        app.lambda_application_state.input_focus.handle_page_down(
            &mut app.lambda_application_state.table.selected,
            &mut app.lambda_application_state.table.scroll_offset,
            page_size,
            filtered_count,
        );
    }
}

pub fn page_down_normal(app: &mut App) {
    let len = filtered_lambda_applications(app).len();
    app.lambda_application_state.table.page_down(len);
}

pub fn page_up_filter_input(app: &mut App) {
    if app.lambda_application_state.current_application.is_some() {
        let page_size = app.lambda_application_state.resources.page_size.value();
        app.lambda_application_state
            .resource_input_focus
            .handle_page_up(
                &mut app.lambda_application_state.resources.selected,
                &mut app.lambda_application_state.resources.scroll_offset,
                page_size,
            );
    } else {
        let page_size = app.lambda_application_state.table.page_size.value();
        app.lambda_application_state.input_focus.handle_page_up(
            &mut app.lambda_application_state.table.selected,
            &mut app.lambda_application_state.table.scroll_offset,
            page_size,
        );
    }
}

pub fn page_up_normal(app: &mut App) {
    app.lambda_application_state.table.page_up();
}

pub fn expand_row(app: &mut App) {
    if app.lambda_application_state.current_application.is_some() {
        app.lambda_application_state.resources.toggle_expand();
    } else {
        app.lambda_application_state.table.expand();
    }
}

pub fn prev_pane(app: &mut App) {
    if app.lambda_application_state.current_application.is_some() {
        app.lambda_application_state.resources.collapse();
    } else if app.lambda_application_state.table.has_expanded_item() {
        app.lambda_application_state.table.collapse();
    }
}

pub fn go_to_page(app: &mut App, page: usize) {
    let filtered_count = filtered_lambda_applications(app).len();
    app.lambda_application_state
        .table
        .goto_page(page, filtered_count);
}

// ── Filter ────────────────────────────────────────────────────────────────────

pub fn apply_filter_reset(app: &mut App) {
    if app.lambda_application_state.current_application.is_some() {
        app.lambda_application_state.resources.reset();
    } else {
        app.lambda_application_state.table.reset();
    }
}

pub fn start_filter(app: &mut App) {
    if app.lambda_application_state.current_application.is_some() {
        app.lambda_application_state.resource_input_focus = InputFocus::Filter;
    } else {
        app.lambda_application_state.input_focus = InputFocus::Filter;
    }
}

pub fn is_pagination_focused(app: &App) -> bool {
    if app.lambda_application_state.current_application.is_some() {
        app.lambda_application_state.resource_input_focus == InputFocus::Pagination
    } else {
        app.lambda_application_state.input_focus == InputFocus::Pagination
    }
}

pub fn is_filter_focused(app: &App) -> bool {
    if app.lambda_application_state.current_application.is_some() {
        app.lambda_application_state.resource_input_focus == InputFocus::Filter
    } else {
        app.lambda_application_state.input_focus == InputFocus::Filter
    }
}

pub fn next_filter_focus(app: &mut App) {
    if app.lambda_application_state.current_application.is_some() {
        app.lambda_application_state.resource_input_focus = app
            .lambda_application_state
            .resource_input_focus
            .next(&FILTER_CONTROLS);
    } else {
        app.lambda_application_state.input_focus = app
            .lambda_application_state
            .input_focus
            .next(&FILTER_CONTROLS);
    }
}

pub fn prev_filter_focus(app: &mut App) {
    if app.lambda_application_state.current_application.is_some() {
        app.lambda_application_state.resource_input_focus = app
            .lambda_application_state
            .resource_input_focus
            .prev(&FILTER_CONTROLS);
    } else {
        app.lambda_application_state.input_focus = app
            .lambda_application_state
            .input_focus
            .prev(&FILTER_CONTROLS);
    }
}

// ── Actions ───────────────────────────────────────────────────────────────────

pub fn select_item(app: &mut App) {
    if app.lambda_application_state.current_application.is_some() {
        return; // already in detail view, Enter does nothing at the application level
    }
    let filtered = filtered_lambda_applications(app);
    if let Some(app_item) = app.lambda_application_state.table.get_selected(&filtered) {
        let app_name = app_item.name.clone();
        let state = &mut app.lambda_application_state;
        state.current_application = Some(app_name);
        state.detail_tab = crate::ui::lambda::ApplicationDetailTab::Overview;
        state.resources.filter.clear();
        request_resources(app);
        app.update_current_tab_breadcrumb();
    }
}

fn resources_scope(app: &App) -> crate::async_read::ReadScope {
    let name = app
        .lambda_application_state
        .current_application
        .as_deref()
        .unwrap_or_default();
    crate::async_read::ReadScope::from_app(app, format!("lambda-application:{name}"))
}

/// Clear the resources at once and queue a read of the application stack.
pub(crate) fn request_resources(app: &mut App) {
    let scope = resources_scope(app);
    let state = &mut app.lambda_application_state;
    state.resources_read.request(&mut state.resources, scope);
}

/// Esc cancels a running resources read; Ctrl+R reads them again.
pub fn handle_detail_action(app: &mut App, action: &crate::keymap::Action) -> bool {
    use crate::keymap::{Action, Mode};
    if !app.service_selected
        || app.current_service != crate::app::Service::LambdaApplications
        || app.lambda_application_state.current_application.is_none()
    {
        return false;
    }
    match (app.mode, action) {
        (Mode::Normal, Action::GoBack) => {
            let state = &mut app.lambda_application_state;
            state.resources_read.cancel(&mut state.resources)
        }
        (Mode::Normal, Action::Refresh) | (Mode::ErrorModal, Action::RetryLoad) => {
            crate::inventory::dismiss_error(app);
            request_resources(app);
            true
        }
        _ => false,
    }
}

/// Drive the resources read of the entered application.
pub async fn poll_resources(app: &mut App) -> bool {
    let Some(name) = app.lambda_application_state.current_application.clone() else {
        return false;
    };
    let scope = resources_scope(app);
    let config = app.aws.config.clone();
    let state = &mut app.lambda_application_state;
    let fetch = move || async move {
        rusticity_core::cfn::CloudFormationClient::new(config)
            .get_stack_resources(&name)
            .await
            .map(|rows| {
                rows.into_iter()
                    .map(|r| crate::lambda::Resource {
                        logical_id: r.logical_id,
                        physical_id: r.physical_id,
                        resource_type: r.resource_type,
                        last_modified: r.last_updated,
                        status: r.status,
                        module: r.module_info,
                    })
                    .collect()
            })
    };
    // None: another application or AWS context, never shown.
    state
        .resources_read
        .poll(
            &mut state.resources,
            &scope,
            "Application resources",
            std::time::Duration::from_secs(60),
            fetch,
        )
        .await
        .unwrap_or(true)
}

/// Leave the application; its resources and their read go with it.
pub fn go_back(app: &mut App) {
    let state = &mut app.lambda_application_state;
    state.current_application = None;
    state.resources_read = Default::default();
    state.resources.items.clear();
    state.resources.reset();
    app.update_current_tab_breadcrumb();
}

pub fn next_detail_tab(app: &mut App) {
    app.lambda_application_state.detail_tab = app.lambda_application_state.detail_tab.next();
}

pub fn prev_detail_tab(app: &mut App) {
    app.lambda_application_state.detail_tab = app.lambda_application_state.detail_tab.prev();
}

/// The application list refresh is owned by `lambda::application_inventory`;
/// an entered application has no read to reload.
pub fn refresh(_app: &mut App) {}

// ── Column preferences ────────────────────────────────────────────────────────

pub fn toggle_column(app: &mut App) {
    crate::preferences::bindings::activate_for(app, crate::app::Service::LambdaApplications);
}

pub fn next_preferences(app: &mut App) {
    crate::preferences::bindings::move_section_for(
        app,
        crate::app::Service::LambdaApplications,
        true,
    );
}

pub fn prev_preferences(app: &mut App) {
    crate::preferences::bindings::move_section_for(
        app,
        crate::app::Service::LambdaApplications,
        false,
    );
}

pub fn column_selector_max(app: &App) -> usize {
    crate::preferences::bindings::model_for(app, crate::app::Service::LambdaApplications)
        .max_index()
}

pub fn column_count(app: &App) -> usize {
    crate::preferences::bindings::model_for(app, crate::app::Service::LambdaApplications)
        .column_count()
}

// ── Breadcrumb / console URL ──────────────────────────────────────────────────

pub fn breadcrumb() -> Vec<String> {
    vec!["Lambda".to_string(), "Applications".to_string()]
}

pub fn console_url(app: &App) -> String {
    use crate::lambda;
    if let Some(app_name) = &app.lambda_application_state.current_application {
        lambda::console_url_application_detail(
            &app.aws.config.region,
            app_name,
            &app.lambda_application_state.detail_tab,
        )
    } else {
        lambda::console_url_applications(&app.aws.config.region)
    }
}

pub fn get_active_filter_mut(app: &mut App) -> Option<&mut String> {
    if app.lambda_application_state.current_application.is_some() {
        Some(&mut app.lambda_application_state.resources.filter)
    } else {
        Some(&mut app.lambda_application_state.table.filter)
    }
}
