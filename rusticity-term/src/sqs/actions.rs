use crate::app::{App, ViewMode};
use crate::common::{CyclicEnum, InputFocus};
use crate::ui::sqs::{
    filtered_eventbridge_pipes, filtered_lambda_triggers, filtered_subscriptions, filtered_tags,
    QueueDetailTab as SqsQueueDetailTab, FILTER_CONTROLS, SUBSCRIPTION_FILTER_CONTROLS,
};

// ── Filter helpers ────────────────────────────────────────────────────────────

pub fn get_active_filter_mut(app: &mut App) -> Option<&mut String> {
    if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::LambdaTriggers
    {
        Some(&mut app.sqs_state.triggers.filter)
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::EventBridgePipes
    {
        Some(&mut app.sqs_state.pipes.filter)
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::Tagging
    {
        Some(&mut app.sqs_state.tags.filter)
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::SnsSubscriptions
    {
        Some(&mut app.sqs_state.subscriptions.filter)
    } else {
        Some(&mut app.sqs_state.queues.filter)
    }
}

pub fn apply_filter_reset(app: &mut App) {
    app.sqs_state.queues.reset();
}

pub fn is_pagination_focused(app: &App) -> bool {
    app.sqs_state.input_focus == InputFocus::Pagination
}

pub fn next_filter_focus(app: &mut App) {
    if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::SnsSubscriptions
    {
        app.sqs_state.input_focus = app.sqs_state.input_focus.next(SUBSCRIPTION_FILTER_CONTROLS);
    } else {
        app.sqs_state.input_focus = app.sqs_state.input_focus.next(FILTER_CONTROLS);
    }
}

pub fn prev_filter_focus(app: &mut App) {
    if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::SnsSubscriptions
    {
        app.sqs_state.input_focus = app.sqs_state.input_focus.prev(SUBSCRIPTION_FILTER_CONTROLS);
    } else {
        app.sqs_state.input_focus = app.sqs_state.input_focus.prev(FILTER_CONTROLS);
    }
}

/// Cycle the subscription region dropdown in FilterInput mode.
pub fn next_item_filter_input(app: &mut App) {
    use crate::ui::sqs::SUBSCRIPTION_REGION;
    if app.sqs_state.input_focus == SUBSCRIPTION_REGION {
        let regions = crate::app::AwsRegion::all();
        app.sqs_state.subscription_region_selected =
            (app.sqs_state.subscription_region_selected + 1).min(regions.len() - 1);
        app.sqs_state.subscriptions.reset();
    }
}

pub fn prev_item_filter_input(app: &mut App) {
    use crate::ui::sqs::SUBSCRIPTION_REGION;
    if app.sqs_state.input_focus == SUBSCRIPTION_REGION {
        app.sqs_state.subscription_region_selected =
            app.sqs_state.subscription_region_selected.saturating_sub(1);
        app.sqs_state.subscriptions.reset();
    }
}

// ── Navigation ────────────────────────────────────────────────────────────────

pub fn next_item(app: &mut App) {
    if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::LambdaTriggers
    {
        let filtered = filtered_lambda_triggers(app);
        if !filtered.is_empty() {
            app.sqs_state.triggers.next_item(filtered.len());
        }
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::EventBridgePipes
    {
        let filtered = filtered_eventbridge_pipes(app);
        if !filtered.is_empty() {
            app.sqs_state.pipes.next_item(filtered.len());
        }
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::Tagging
    {
        let filtered = filtered_tags(app);
        if !filtered.is_empty() {
            app.sqs_state.tags.next_item(filtered.len());
        }
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::SnsSubscriptions
    {
        let filtered = filtered_subscriptions(app);
        if !filtered.is_empty() {
            app.sqs_state.subscriptions.next_item(filtered.len());
        }
    } else {
        let shown = crate::ui::sqs::visible_queues(app).len();
        let selected = app.sqs_state.queues.selected;
        if shown == 0 || selected >= shown {
            // Nothing shown yet, or the next page is loading.
        } else if selected + 1 == shown && crate::sqs::inventory::step_past_end(app) {
            // Down on the last row read moves onto the next page.
        } else {
            app.sqs_state.queues.next_item(shown);
        }
    }
}

pub fn prev_item(app: &mut App) {
    if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::LambdaTriggers
    {
        app.sqs_state.triggers.prev_item();
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::EventBridgePipes
    {
        app.sqs_state.pipes.prev_item();
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::Tagging
    {
        app.sqs_state.tags.prev_item();
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::SnsSubscriptions
    {
        app.sqs_state.subscriptions.prev_item();
    } else {
        app.sqs_state.queues.prev_item();
    }
}

/// ScrollDown in detail view (policy scroll or monitoring).
pub fn scroll_down_detail(app: &mut App) {
    if app.sqs_state.current_queue.is_some() {
        if app.sqs_state.detail_tab == SqsQueueDetailTab::Monitoring {
            app.sqs_state.monitoring_scroll = (app.sqs_state.monitoring_scroll + 1).min(8);
        } else {
            let lines = policy_lines(app);
            let max_scroll = lines.saturating_sub(1);
            app.sqs_state.policy_scroll = (app.sqs_state.policy_scroll + 1).min(max_scroll);
        }
    }
}

/// ScrollDown fast (Ctrl+D) in detail view.
pub fn scroll_down_fast(app: &mut App) {
    if app.sqs_state.current_queue.is_some() {
        if app.sqs_state.detail_tab == SqsQueueDetailTab::Monitoring {
            app.sqs_state.monitoring_scroll = (app.sqs_state.monitoring_scroll + 1).min(8);
        } else {
            let lines = policy_lines(app);
            let max_scroll = lines.saturating_sub(1);
            app.sqs_state.policy_scroll = (app.sqs_state.policy_scroll + 10).min(max_scroll);
        }
    }
}

/// ScrollUp fast (Ctrl+U) in detail view.
pub fn scroll_up_fast(app: &mut App) {
    if app.sqs_state.current_queue.is_some() {
        if app.sqs_state.detail_tab == SqsQueueDetailTab::Monitoring {
            app.sqs_state.monitoring_scroll = app.sqs_state.monitoring_scroll.saturating_sub(1);
        } else {
            app.sqs_state.policy_scroll = app.sqs_state.policy_scroll.saturating_sub(10);
        }
    }
}

pub fn page_down_normal(app: &mut App) {
    let shown = crate::ui::sqs::visible_queues(app).len();
    let selected = app.sqs_state.queues.selected;
    if selected >= shown {
        return; // the next page is loading
    }
    if selected + 10 >= shown && crate::sqs::inventory::step_past_end(app) {
        return;
    }
    app.sqs_state.queues.page_down(shown);
}

pub fn page_up_normal(app: &mut App) {
    app.sqs_state.queues.page_up();
}

pub fn go_to_page(app: &mut App, page: usize) {
    let filtered_count = crate::ui::sqs::visible_queues(app).len();
    let read_pages = filtered_count.div_ceil(app.sqs_state.queues.page_size.value());
    if page == read_pages + 1 && crate::sqs::inventory::step_past_end(app) {
        return; // the page after the ones read
    }
    app.sqs_state.queues.goto_page(page, filtered_count);
}

// ── Expand / collapse ─────────────────────────────────────────────────────────

pub fn expand_row(app: &mut App) {
    if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::LambdaTriggers
    {
        app.sqs_state.triggers.toggle_expand();
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::EventBridgePipes
    {
        app.sqs_state.pipes.toggle_expand();
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::Tagging
    {
        app.sqs_state.tags.toggle_expand();
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::SnsSubscriptions
    {
        app.sqs_state.subscriptions.toggle_expand();
    } else {
        app.sqs_state.queues.expand();
    }
}

pub fn prev_pane(app: &mut App) {
    if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::LambdaTriggers
    {
        app.sqs_state.triggers.collapse();
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::EventBridgePipes
    {
        app.sqs_state.pipes.collapse();
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::Tagging
    {
        app.sqs_state.tags.collapse();
    } else if app.sqs_state.current_queue.is_some()
        && app.sqs_state.detail_tab == SqsQueueDetailTab::SnsSubscriptions
    {
        app.sqs_state.subscriptions.collapse();
    } else {
        app.sqs_state.queues.collapse();
    }
}

pub fn collapse_row(app: &mut App) {
    app.sqs_state.queues.collapse();
}

// ── Detail tabs ───────────────────────────────────────────────────────────────

/// The tab read follows the tab on screen (see `crate::sqs::detail`).
pub fn next_detail_tab(app: &mut App) {
    app.sqs_state.detail_tab = app.sqs_state.detail_tab.next();
    crate::sqs::detail::show(app);
}

pub fn prev_detail_tab(app: &mut App) {
    app.sqs_state.detail_tab = app.sqs_state.detail_tab.prev();
    crate::sqs::detail::show(app);
}

/// Lines of the access policy on the Queue policies tab.
fn policy_lines(app: &App) -> usize {
    app.sqs_state
        .queue()
        .map_or(0, |queue| queue.policy.lines().count())
}

// ── Select / go back ──────────────────────────────────────────────────────────

pub fn select_item(app: &mut App) {
    if app.sqs_state.current_queue.is_none() {
        let filtered = crate::ui::sqs::visible_queues(app);
        if let Some(queue) = app.sqs_state.queues.get_selected(&filtered) {
            app.sqs_state.current_queue = Some(queue.url.clone());
            app.sqs_state.policy_scroll = 0;
            crate::sqs::detail::show(app);
        }
    }
}

pub fn go_back(app: &mut App) {
    app.sqs_state.current_queue = None;
    app.view_mode = ViewMode::List;
    app.update_current_tab_breadcrumb();
}

// ── Column preferences ────────────────────────────────────────────────────────

pub fn column_selector_max(app: &App) -> usize {
    crate::preferences::bindings::model_for(app, crate::app::Service::SqsQueues).max_index()
}

pub fn column_count(app: &App) -> usize {
    crate::preferences::bindings::model_for(app, crate::app::Service::SqsQueues).column_count()
}

pub fn toggle_column(app: &mut App) {
    crate::preferences::bindings::activate_for(app, crate::app::Service::SqsQueues);
}

// ── Breadcrumb / console URL ──────────────────────────────────────────────────

pub fn breadcrumb() -> Vec<String> {
    vec!["SQS".to_string(), "Queues".to_string()]
}

pub fn console_url(app: &App) -> String {
    use crate::sqs::{console_url_queue_detail, console_url_queues};
    if let Some(queue_url) = &app.sqs_state.current_queue {
        console_url_queue_detail(&app.aws.config.region, queue_url)
    } else {
        console_url_queues(&app.aws.config.region)
    }
}

pub fn yank(app: &App) {
    if let Some(queue_url) = &app.sqs_state.current_queue {
        app.clipboard.request_text(queue_url);
    } else {
        let filtered = crate::ui::sqs::visible_queues(app);
        if let Some(q) = app.sqs_state.queues.get_selected(&filtered) {
            app.clipboard.request_text(&q.url);
        }
    }
}
