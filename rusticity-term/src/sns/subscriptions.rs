//! The page of an entered topic: its Subscriptions, Access policy,
//! Encryption and Tags tabs. Subscriptions has its own read; the topic
//! attributes (details, access policy, encryption) and its tags are read
//! at once on their own, each failing alone. Keys never await AWS and
//! selection/filter state in the parent Topics table is retained when this
//! view closes.
use super::subscription::Column;
use crate::{
    app::{App, Service},
    async_read::{AsyncRead, ReadScope, ReadStatus},
    common::{
        filter_by_fields, render_pagination_text, ColumnId, CyclicEnum, InputFocus, SortDirection,
    },
    elb::DetailRead,
    inventory::{self, InventoryInput},
    keymap::{Action, Mode},
    table::{TableState, TableWindow},
    ui::{
        self,
        filter::{render_simple_filter, SimpleFilterConfig},
        loading::render_table,
        table::{expanded_from_columns, TableConfig},
    },
};
use ratatui::{prelude::*, widgets::Paragraph};
use rusticity_core::{
    sns::{
        topic::{TopicAttributes, TopicDetail},
        SnsSubscription,
    },
    SnsClient, SnsTopic,
};
use std::time::Duration;

/// Bound on the read of the topic attributes and tags.
const DETAIL_TIMEOUT: Duration = Duration::from_secs(60);

/// The tabs of a topic page, in console order. Integrations (links to other
/// services, which need no read of the topic) and Active tracing are not
/// shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Subscriptions,
    AccessPolicy,
    DataProtectionPolicy,
    DeliveryPolicy,
    DeliveryStatusLogging,
    Encryption,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Subscriptions,
        Self::AccessPolicy,
        Self::DataProtectionPolicy,
        Self::DeliveryPolicy,
        Self::DeliveryStatusLogging,
        Self::Encryption,
        Self::Tags,
    ];
}

impl Tab {
    pub fn name(self) -> &'static str {
        match self {
            Self::Subscriptions => "Subscriptions",
            Self::AccessPolicy => "Access policy",
            Self::DataProtectionPolicy => "Data protection policy",
            Self::DeliveryPolicy => "Delivery policy (HTTP/S)",
            Self::DeliveryStatusLogging => "Delivery status logging",
            Self::Encryption => "Encryption",
            Self::Tags => "Tags",
        }
    }

    /// The tabs that show a JSON document in the text viewer.
    pub fn is_document(self) -> bool {
        matches!(
            self,
            Self::AccessPolicy | Self::DataProtectionPolicy | Self::DeliveryPolicy
        )
    }

    /// The tabs that show a pane of fields: no table, no document.
    pub fn is_pane(self) -> bool {
        matches!(self, Self::DeliveryStatusLogging | Self::Encryption)
    }
}

pub struct State {
    pub topic: Option<SnsTopic>,
    pub tab: Tab,
    pub table: TableState<SnsSubscription>,
    pub input_focus: InputFocus,
    pub column_ids: Vec<ColumnId>,
    pub visible_column_ids: Vec<ColumnId>,
    pub error: Option<String>,
    read: AsyncRead<Vec<SnsSubscription>>,
    /// The attributes and tags of the topic, read on their own.
    pub(crate) detail: Option<DetailRead<TopicDetail>>,
    pub tags: TableState<(String, String)>,
    pub tags_focus: InputFocus,
    pub policy_scroll: usize,
}
impl Default for State {
    fn default() -> Self {
        Self {
            topic: None,
            tab: Tab::default(),
            table: TableState::new(),
            input_focus: InputFocus::Filter,
            column_ids: Column::ids(),
            visible_column_ids: Column::default_visible_ids(),
            error: None,
            read: AsyncRead::default(),
            detail: None,
            tags: TableState::new(),
            tags_focus: InputFocus::Filter,
            policy_scroll: 0,
        }
    }
}
impl State {
    pub fn busy(&self) -> bool {
        self.read.is_busy() || self.detail.as_ref().is_some_and(DetailRead::is_busy)
    }

    /// The status of the attributes and tags read, and why it failed.
    pub(crate) fn detail_status(&self) -> (ReadStatus, Option<&str>) {
        match &self.detail {
            Some(read) => (read.status(), read.error()),
            None => (ReadStatus::Idle, None),
        }
    }

    /// The status of the tab on screen, and why it failed: a part whose own
    /// read failed is Failed while the read is Ready.
    pub(crate) fn tab_status(&self) -> (ReadStatus, Option<&str>) {
        if self.tab == Tab::Subscriptions {
            return (self.read_status(), self.error.as_deref());
        }
        let (status, error) = self.detail_status();
        let Some(detail) = self.detail.as_ref().and_then(DetailRead::detail) else {
            return (status, error);
        };
        let failed = match self.tab {
            Tab::Tags => detail.tags.as_ref().err(),
            Tab::DataProtectionPolicy => detail.data_protection.as_ref().err(),
            _ => detail.attributes.as_ref().err(),
        };
        match failed {
            Some(error) => (ReadStatus::Failed, Some(error.as_str())),
            None => (status, None),
        }
    }

    /// The attributes of the topic, once read.
    pub(crate) fn attributes(&self) -> Option<&TopicAttributes> {
        let detail = self.detail.as_ref()?.detail()?;
        detail.attributes.as_ref().ok()
    }

    /// The document of the tab on screen, once read; empty when the topic
    /// has none.
    fn document(&self) -> Option<&str> {
        let detail = self.detail.as_ref()?.detail()?;
        match self.tab {
            Tab::AccessPolicy => detail.attributes.as_ref().ok().map(|a| a.policy.as_str()),
            Tab::DeliveryPolicy => detail
                .attributes
                .as_ref()
                .ok()
                .map(|a| a.delivery_policy.as_str()),
            Tab::DataProtectionPolicy => detail.data_protection.as_deref().ok(),
            _ => None,
        }
    }

    /// Drop the shown attributes, tags and policy and queue them again.
    fn request_detail(&mut self, scope: ReadScope) {
        self.tags.items.clear();
        self.tags.reset();
        self.policy_scroll = 0;
        self.detail = Some(DetailRead::requested(scope));
    }
    /// View-facing read state, never inferred from row count. Loading from the
    /// shared read while busy; Failed when the last read failed; Ready once a
    /// read completed; Idle when no key is entered.
    pub(crate) fn read_status(&self) -> ReadStatus {
        if self.read.is_busy() {
            self.read.status()
        } else if self.error.is_some() {
            ReadStatus::Failed
        } else {
            self.read.status()
        }
    }
    pub fn close(&mut self) {
        *self = State::default();
    }
    /// Clear results immediately for a refresh of the SAME topic: drop the old
    /// rows, selection and error so nothing stale is shown while the fresh read
    /// runs. Only resource identity, filter and column preferences survive.
    fn clear_for_refresh(&mut self) {
        self.table.items.clear();
        self.table.reset();
        self.error = None;
    }
}
fn scope(app: &App, topic: &SnsTopic) -> ReadScope {
    ReadScope::from_app(app, topic.arn.clone())
}
fn detail_scope(app: &App, topic: &SnsTopic) -> ReadScope {
    ReadScope::from_app(app, format!("sns:topic:{}", topic.arn))
}

/// The document on screen (access, data protection or delivery policy), once
/// read; empty when the topic has none.
pub(crate) fn policy(app: &App) -> Option<&str> {
    let state = &app.sns_state.subscriptions;
    active(app).then(|| state.document()).flatten()
}

/// Keys of the Access policy, Encryption and Tags tabs that belong to the
/// page: Tab, the document scroll, and `y`. Table keys of Tags go to the
/// shared tags input; the text viewer takes its own. Filter keys do nothing
/// on a tab without a table.
fn handle_page_tab(app: &mut App, action: &Action) -> bool {
    let state = &mut app.sns_state.subscriptions;
    let lines = |state: &State| {
        state
            .document()
            .map_or(0, |document| document.lines().count())
    };
    match (state.tab, action) {
        (tab, Action::NextItem) if tab.is_document() => {
            let last = lines(state).saturating_sub(1);
            state.policy_scroll = (state.policy_scroll + 1).min(last);
            true
        }
        (tab, Action::PrevItem) if tab.is_document() => {
            state.policy_scroll = state.policy_scroll.saturating_sub(1);
            true
        }
        (tab, Action::PageDown | Action::ScrollDown) if tab.is_document() => {
            let last = lines(state).saturating_sub(1);
            state.policy_scroll = (state.policy_scroll + 10).min(last);
            true
        }
        (tab, Action::PageUp | Action::ScrollUp) if tab.is_document() => {
            state.policy_scroll = state.policy_scroll.saturating_sub(10);
            true
        }
        (tab, Action::Yank) if tab.is_document() => {
            match policy(app).filter(|policy| !policy.is_empty()) {
                Some(policy) => app.clipboard.request_text(policy),
                None => app.clipboard.report_failure("No policy read"),
            }
            true
        }
        (_, Action::Yank) => {
            if let Some(topic) = &state.topic {
                app.clipboard.request_text(&topic.arn);
            }
            true
        }
        (tab, Action::StartFilter) if tab.is_document() || tab.is_pane() => true,
        _ => false,
    }
}
pub fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::SnsTopics
        && app.sns_state.subscriptions.topic.is_some()
}
pub fn filtered(app: &App) -> Vec<&SnsSubscription> {
    let state = &app.sns_state.subscriptions;
    let terms = crate::column_filter::ColumnFilter::parse(
        &state.table.filter,
        Column::ALL.map(|c| (c, c.name())),
    );
    let mut rows = filter_by_fields(&state.table.items, terms.free(), |s| {
        [
            &s.protocol,
            &s.endpoint,
            &s.subscription_arn,
            &s.status,
            &s.owner,
        ]
    });
    terms.retain(&mut rows, |row, column| column.render(row).0);
    rows.sort_by(|a, b| {
        a.protocol
            .cmp(&b.protocol)
            .then_with(|| a.endpoint.cmp(&b.endpoint))
            .then_with(|| a.subscription_arn.cmp(&b.subscription_arn))
    });
    rows
}
pub fn selected(app: &App) -> Option<&SnsSubscription> {
    let rows = filtered(app);
    rows.get(app.sns_state.subscriptions.table.selected)
        .copied()
}
pub fn go_to_page(app: &mut App, page: usize) {
    let count = filtered(app).len();
    inventory::go_to_page(&mut app.sns_state.subscriptions.table, page, count);
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !app.service_selected || app.current_service != Service::SnsTopics {
        return false;
    }
    if !active(app) {
        if app.mode == Mode::Normal && *action == Action::Select {
            let rows = ui::sns::filtered_topics(app);
            let Some(topic) = app.sns_state.topics.get_selected(&rows).cloned() else {
                return true;
            };
            let scope = scope(app, &topic);
            let detail = detail_scope(app, &topic);
            let state = &mut app.sns_state.subscriptions;
            state.close();
            state.read.request(scope);
            state.request_detail(detail);
            state.topic = Some(topic);
            state.table.loading = true;
            app.page_input.clear();
            app.update_current_tab_breadcrumb();
            return true;
        }
        return false;
    }
    // The shared viewer of the access policy first: search, sideways scroll,
    // and Esc that clears a search before it goes back.
    if app.sns_state.subscriptions.tab.is_document()
        && crate::text_viewer::handle_action(app, action)
    {
        return true;
    }
    if app.mode == Mode::Normal {
        match action {
            Action::GoBack => {
                app.sns_state.subscriptions.close();
                app.page_input.clear();
                app.update_current_tab_breadcrumb();
                return true;
            }
            Action::NextDetailTab | Action::PrevDetailTab => {
                let state = &mut app.sns_state.subscriptions;
                state.tab = if *action == Action::NextDetailTab {
                    state.tab.next()
                } else {
                    state.tab.prev()
                };
                state.policy_scroll = 0;
                app.page_input.clear();
                return true;
            }
            Action::Refresh => {
                let scopes = app
                    .sns_state
                    .subscriptions
                    .topic
                    .as_ref()
                    .map(|topic| (scope(app, topic), detail_scope(app, topic)));
                let state = &mut app.sns_state.subscriptions;
                if let Some((scope, detail)) = scopes {
                    if !state.read.matches_scope(&scope) {
                        state.close();
                        app.update_current_tab_breadcrumb();
                        return true;
                    }
                    // Drop the displayed rows the instant a refresh begins so the
                    // old result is never shown during or after the fresh read.
                    state.clear_for_refresh();
                    state.read.request(scope);
                    state.request_detail(detail);
                }
                state.table.loading = true;
                return true;
            }
            _ if app.sns_state.subscriptions.tab != Tab::Subscriptions => {
                return handle_page_tab(app, action);
            }
            Action::Yank => {
                match selected(app).filter(|s| s.status == "Confirmed") {
                    Some(s) => app.clipboard.request_text(&s.subscription_arn),
                    None => app
                        .clipboard
                        .report_failure("No confirmed subscription ARN selected"),
                }
                return true;
            }
            _ => {}
        }
    }
    if app.sns_state.subscriptions.tab != Tab::Subscriptions {
        // The subscriptions table is not on screen: its keys never reach it.
        return false;
    }
    let filtered_count = filtered(app).len();
    let selected_arn = selected(app)
        .filter(|s| s.status == "Confirmed")
        .map(|s| s.subscription_arn.clone());
    let state = &mut app.sns_state.subscriptions;
    inventory::handle_action(
        InventoryInput {
            table: &mut state.table,
            focus: &mut state.input_focus,
            mode: &mut app.mode,
            page_input: &mut app.page_input,
            error_message: &mut app.error_message,
            error_scroll: &mut app.error_scroll,
            filtered_count,
            selected_arn,
            clipboard: &app.clipboard,
        },
        action,
    )
}

pub async fn poll(app: &mut App) -> bool {
    if app.sns_state.subscriptions.topic.is_none() {
        return false;
    }
    let topic = app.sns_state.subscriptions.topic.as_ref().unwrap().clone();
    let current_scope = scope(app, &topic);
    if !app
        .sns_state
        .subscriptions
        .read
        .matches_scope(&current_scope)
        || !app.service_selected
        || !matches!(
            app.current_service,
            Service::SnsTopics | Service::CliOutput(_)
        )
    {
        app.sns_state.subscriptions.close();
        return true;
    }
    let state = &mut app.sns_state.subscriptions;
    let mut changed = false;
    if state.table.loading && !state.read.is_busy() {
        // Shared InventoryInput can schedule a retry through table.loading.
        state.read.request(current_scope.clone());
    }
    if state.table.loading && state.read.is_pending() {
        let config = app.aws.config.clone();
        let topic_arn = topic.arn.clone();
        if state.read.start(async move {
            SnsClient::new(config)
                .list_subscriptions_by_topic(&topic_arn)
                .await
                .map_err(|e| format!("{e:#}"))
        }) {
            changed = true;
        }
    }
    if let Some(result) = state.read.take_ready(&current_scope).await {
        state.table.loading = false;
        match result {
            Ok(rows) => {
                state.table.items = rows.into();
                state.error = None;
                state.table.reset();
            }
            Err(error) => {
                // Never leave stale rows behind a failed read.
                state.table.items.clear();
                state.table.reset();
                state.error = Some(
                    error
                        .into_message("Subscription read failed")
                        .chars()
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .collect(),
                )
            }
        }
        changed = true;
    }
    poll_detail(app, &topic).await || changed
}

/// Drive the read of the topic attributes and tags.
/// The topic's policies as the shared document view shows them, so the
/// viewer searches and copies the text on screen.
fn documents_shown(mut detail: TopicDetail) -> TopicDetail {
    if let Ok(attributes) = &mut detail.attributes {
        attributes.policy = crate::ui::document::text(&attributes.policy);
        attributes.delivery_policy = crate::ui::document::text(&attributes.delivery_policy);
    }
    if let Ok(policy) = &mut detail.data_protection {
        *policy = crate::ui::document::text(policy);
    }
    detail
}

async fn poll_detail(app: &mut App, topic: &SnsTopic) -> bool {
    let scope = detail_scope(app, topic);
    let config = app.aws.config.clone();
    let state = &mut app.sns_state.subscriptions;
    let mut changed = false;
    if !state
        .detail
        .as_ref()
        .is_some_and(|read| read.matches_scope(&scope))
    {
        state.request_detail(scope.clone());
        changed = true;
    }
    let read = state.detail.as_mut().expect("requested above");
    let arn = topic.arn.clone();
    let (moved, arrived) = read
        .drive(&scope, "SNS topic read failed", move || async move {
            let read = SnsClient::new(config);
            match tokio::time::timeout(DETAIL_TIMEOUT, read.topic_details(&arn)).await {
                Ok(detail) => detail
                    .map(|detail| Box::new(documents_shown(detail)))
                    .map_err(|e| format!("{e:#}")),
                Err(_) => Err(format!(
                    "SNS topic read timed out after {}s",
                    DETAIL_TIMEOUT.as_secs()
                )),
            }
        })
        .await;
    if arrived {
        let tags = state
            .detail
            .as_ref()
            .and_then(DetailRead::detail)
            .and_then(|d| d.tags.as_ref().ok())
            .cloned()
            .unwrap_or_default();
        state.tags.items = tags.into();
        state.tags.reset();
    }
    changed || moved
}

/// The Details pane, in console order. Name, type and ARN come from the
/// entered row; the rest only from the fresh attributes read.
pub(crate) fn fields(
    topic: &SnsTopic,
    status: ReadStatus,
    attributes: Option<&TopicAttributes>,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let fresh = |read: fn(&TopicAttributes) -> String| {
        crate::elb::view::fresh(status, attributes, |a| value(&read(a)))
    };
    let mut fields = vec![
        ("Name", topic.name.clone()),
        ("ARN", topic.arn.clone()),
        ("Type", topic.topic_type.clone()),
        ("Display name", fresh(|a| a.display_name.clone())),
        ("Topic owner", fresh(|a| a.owner.clone())),
    ];
    if topic.topic_type == "FIFO" {
        fields.push((
            "Content-based message deduplication",
            fresh(|a| match a.content_based_deduplication {
                Some(true) => "Enabled".into(),
                Some(false) => "Disabled".into(),
                None => String::new(),
            }),
        ));
    }
    fields
}

/// The Delivery status logging tab: the roles and sample rate of each
/// protocol that has any set.
pub(crate) fn delivery_logging_fields(attributes: &TopicAttributes) -> Vec<(String, String)> {
    use crate::spec_table::value;
    attributes
        .delivery_logging
        .iter()
        .flat_map(|row| {
            [
                (
                    format!("{} success sample rate", row.protocol),
                    if row.success_sample_rate.is_empty() {
                        value("")
                    } else {
                        format!("{}%", row.success_sample_rate)
                    },
                ),
                (
                    format!("{} IAM role for successful deliveries", row.protocol),
                    value(&row.success_role),
                ),
                (
                    format!("{} IAM role for failed deliveries", row.protocol),
                    value(&row.failure_role),
                ),
            ]
        })
        .collect()
}

/// The Encryption tab: whether a KMS key encrypts the topic, and which.
pub(crate) fn encryption_fields(attributes: &TopicAttributes) -> Vec<(&'static str, String)> {
    if attributes.kms_key.is_empty() {
        vec![("Encryption", "Disabled".into())]
    } else {
        vec![
            ("Encryption", "Enabled".into()),
            ("AWS KMS key", attributes.kms_key.clone()),
        ]
    }
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.sns_state.subscriptions;
    let Some(topic) = &state.topic else { return };
    // A failed attributes read leaves those fields unavailable, not unread.
    let (detail, _) = state.detail_status();
    let attributes_status = match state.detail.as_ref().and_then(DetailRead::detail) {
        Some(d) if d.attributes.is_err() => ReadStatus::Failed,
        _ => detail,
    };
    let summary = crate::elb::view::summary(
        "Details",
        fields(topic, attributes_status, state.attributes()),
    );
    let tabs: Vec<(&str, Tab)> = Tab::ALL.iter().map(|tab| (tab.name(), *tab)).collect();
    let sections = Layout::vertical([
        Constraint::Length(summary.height(area.width)),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .split(area);
    summary.render_fill(frame, sections[0]);
    ui::render_tabs(frame, sections[1], &tabs, &state.tab);
    let body = sections[2];
    let (status, error) = state.tab_status();
    match state.tab {
        Tab::Subscriptions => render_subscriptions(frame, app, body),
        Tab::AccessPolicy | Tab::DataProtectionPolicy | Tab::DeliveryPolicy => {
            let (what, none) = match state.tab {
                Tab::DataProtectionPolicy => (
                    "data protection policy",
                    "This topic has no data protection policy.",
                ),
                Tab::DeliveryPolicy => ("delivery policy", "This topic has no delivery policy."),
                _ => ("access policy", "This topic has no access policy."),
            };
            if ui::loading::render(frame, body, status, what, error) {
                return;
            }
            match policy(app).filter(|policy| !policy.is_empty()) {
                Some(policy) => crate::text_viewer::render(
                    frame,
                    app,
                    body,
                    policy,
                    state.policy_scroll,
                    state.tab.name(),
                    true,
                    ui::Highlight::Json,
                ),
                None => frame.render_widget(
                    Paragraph::new(none).block(ui::titled_block(state.tab.name())),
                    body,
                ),
            }
        }
        Tab::DeliveryStatusLogging => {
            if ui::loading::render(frame, body, status, "delivery status logging", error) {
                return;
            }
            if let Some(attributes) = state.attributes() {
                let fields = delivery_logging_fields(attributes);
                if fields.is_empty() {
                    frame.render_widget(
                        Paragraph::new("This topic has no delivery status logging.")
                            .block(ui::titled_block("Delivery status logging")),
                        body,
                    );
                } else {
                    let pane = crate::elb::view::summary("Delivery status logging", fields);
                    let height = pane.height(body.width).min(body.height);
                    pane.render_fill(frame, Rect { height, ..body });
                }
            }
        }
        Tab::Encryption => {
            if ui::loading::render(frame, body, status, "encryption", error) {
                return;
            }
            if let Some(attributes) = state.attributes() {
                let pane = crate::elb::view::summary("Encryption", encryption_fields(attributes));
                let height = pane.height(body.width).min(body.height);
                pane.render_fill(frame, Rect { height, ..body });
            }
        }
        Tab::Tags => crate::tags::render(
            frame,
            body,
            crate::tags::TagsConfig {
                table: &state.tags,
                items: &state.tags.items,
                columns: crate::tags::columns(),
                sort: crate::tags::sort_of(app.sns_state.tags_sort).0,
                direction: crate::tags::sort_of(app.sns_state.tags_sort).1,
                window: TableWindow::SelectedPage,
                focus: state.tags_focus,
                mode: app.mode,
                row_scroll: &app.row_scroll,
                loading: false,
                read: Some((status, error)),
            },
        ),
    }
}

fn render_subscriptions(frame: &mut Frame, app: &App, body: Rect) {
    let state = &app.sns_state.subscriptions;
    let sections = Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).split(body);
    let view = state
        .table
        .prepare_view(filtered(app), TableWindow::SelectedPage);
    let pagination = render_pagination_text(view.current_page, view.total_pages);
    render_simple_filter(
        frame,
        sections[0],
        SimpleFilterConfig {
            filter_text: &state.table.filter,
            placeholder: "Search by protocol, endpoint, ARN, status, or owner",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: state.input_focus == InputFocus::Filter,
            is_pagination_focused: state.input_focus == InputFocus::Pagination,
        },
    );
    let columns: Vec<_> = state
        .visible_column_ids
        .iter()
        .filter_map(|id| Column::from_id(id))
        .map(Column::into_table_column)
        .collect();
    let expanded: Vec<_> = Column::ALL
        .into_iter()
        .map(Column::into_table_column)
        .collect();
    render_table(
        frame,
        TableConfig {
            items: view.items,
            selected_index: view.selected_index,
            expanded_index: view.expanded_index,
            columns: &columns,
            sort_column: &Column::Protocol.name(),
            sort_direction: SortDirection::Asc,
            title: ui::format_title(&crate::ui::title::count(
                "Subscriptions",
                view.total_items,
                view.read_items,
                false,
            )),
            area: sections[1],
            get_expanded_content: Some(Box::new(|s| expanded_from_columns(&expanded, s))),
            column_scroll: Some(&app.column_scroll),
            matches: crate::ui::table::Matches::text(&state.table.filter)
                .headed(Column::ALL.map(|c| c.name())),
            row_scroll: &app.row_scroll,
            is_active: app.mode == Mode::Normal,
        },
        state.read_status(),
        "Subscriptions",
        state.error.as_deref(),
        ui::loading::EmptyState {
            no_items: "No subscriptions for this topic",
            has_unfiltered_items: !state.table.items.is_empty(),
        },
    );
}
#[cfg(test)]
mod tests;
