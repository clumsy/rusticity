use crate::app::App;
use crate::aws::Region;
#[cfg(test)]
use crate::common::PageSize;
use crate::common::{
    filter_by_fields, format_bytes, format_duration_seconds, format_unix_timestamp,
    render_dropdown, CyclicEnum, InputFocus, SortDirection,
};
use crate::keymap::Mode::{self, FilterInput};
use crate::sqs::pipe::Column as PipeColumn;
use crate::sqs::queue::{Column as SqsColumn, Queue};
use crate::sqs::sub::{Column as SubscriptionColumn, SnsSubscription};
use crate::sqs::tag::{Column as TagColumn, QueueTag};
use crate::sqs::trigger::Column as TriggerColumn;
use crate::sqs::{EventBridgePipe, LambdaTrigger};
use crate::table::TableState;
use crate::ui::filter::{
    render_filter_bar, render_simple_filter, FilterConfig, FilterControl, SimpleFilterConfig,
};
use crate::ui::monitoring::{render_monitoring_tab, MetricChart};
use crate::ui::table::{expanded_from_columns, Column, TableConfig};
use crate::ui::{
    calculate_dynamic_height, format_title, labeled_field, render_fields_with_dynamic_columns,
    render_pagination_text, render_tabs, titled_block,
};
use ratatui::widgets::*;

pub const FILTER_CONTROLS: &[InputFocus] = &[InputFocus::Filter, InputFocus::Pagination];
pub const SUBSCRIPTION_REGION: InputFocus = InputFocus::Dropdown("SubscriptionRegion");
pub const SUBSCRIPTION_FILTER_CONTROLS: &[InputFocus] = &[
    InputFocus::Filter,
    SUBSCRIPTION_REGION,
    InputFocus::Pagination,
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum QueueDetailTab {
    QueuePolicies,
    Monitoring,
    SnsSubscriptions,
    LambdaTriggers,
    EventBridgePipes,
    DeadLetterQueue,
    Tagging,
    Encryption,
    DeadLetterQueueRedriveTasks,
}

impl QueueDetailTab {
    pub fn all() -> Vec<QueueDetailTab> {
        vec![
            QueueDetailTab::QueuePolicies,
            QueueDetailTab::Monitoring,
            QueueDetailTab::SnsSubscriptions,
            QueueDetailTab::LambdaTriggers,
            QueueDetailTab::EventBridgePipes,
            QueueDetailTab::DeadLetterQueue,
            QueueDetailTab::Tagging,
            QueueDetailTab::Encryption,
            QueueDetailTab::DeadLetterQueueRedriveTasks,
        ]
    }

    pub fn name(&self) -> &'static str {
        match self {
            QueueDetailTab::QueuePolicies => "Queue policies",
            QueueDetailTab::Monitoring => "Monitoring",
            QueueDetailTab::SnsSubscriptions => "SNS subscriptions",
            QueueDetailTab::LambdaTriggers => "Lambda triggers",
            QueueDetailTab::EventBridgePipes => "EventBridge Pipes",
            QueueDetailTab::Tagging => "Tagging",
            QueueDetailTab::Encryption => "Encryption",
            QueueDetailTab::DeadLetterQueueRedriveTasks => "Dead-letter queue redrive tasks",
            QueueDetailTab::DeadLetterQueue => "Dead-letter queue",
        }
    }
}

impl CyclicEnum for QueueDetailTab {
    const ALL: &'static [Self] = &[
        QueueDetailTab::QueuePolicies,
        QueueDetailTab::Monitoring,
        QueueDetailTab::SnsSubscriptions,
        QueueDetailTab::LambdaTriggers,
        QueueDetailTab::EventBridgePipes,
        QueueDetailTab::DeadLetterQueue,
        QueueDetailTab::Tagging,
        QueueDetailTab::Encryption,
        QueueDetailTab::DeadLetterQueueRedriveTasks,
    ];
}

#[derive(Debug, Clone)]
pub struct State {
    /// Chosen in Preferences; see `crate::sort::Choice`.
    pub sort: crate::sort::Choice,
    pub queues: TableState<Queue>,
    /// Tab-owned background read backing `queues`.
    pub(crate) inventory: crate::inventory_read::PagedInventory<Queue>,
    /// The name prefix ListQueues was given, set by Enter in the filter.
    pub queue_prefix: String,
    pub triggers: TableState<LambdaTrigger>,
    pub trigger_visible_column_ids: Vec<String>,
    pub trigger_column_ids: Vec<String>,
    pub pipes: TableState<EventBridgePipe>,
    pub pipe_visible_column_ids: Vec<String>,
    pub pipe_column_ids: Vec<String>,
    pub tags: TableState<QueueTag>,
    pub tag_visible_column_ids: Vec<String>,
    pub tag_column_ids: Vec<String>,
    pub subscriptions: TableState<SnsSubscription>,
    pub subscription_visible_column_ids: Vec<String>,
    pub subscription_column_ids: Vec<String>,
    pub subscription_region_filter: String,
    pub subscription_region_selected: usize,
    pub input_focus: InputFocus,
    pub current_queue: Option<String>,
    pub detail_tab: QueueDetailTab,
    pub policy_scroll: usize,
    pub metric_data: Vec<(i64, f64)>, // (timestamp, value) for ApproximateAgeOfOldestMessage
    pub metric_data_delayed: Vec<(i64, f64)>, // (timestamp, value) for ApproximateNumberOfMessagesDelayed
    pub metric_data_not_visible: Vec<(i64, f64)>, // (timestamp, value) for ApproximateNumberOfMessagesNotVisible
    pub metric_data_visible: Vec<(i64, f64)>, // (timestamp, value) for ApproximateNumberOfMessagesVisible
    pub metric_data_empty_receives: Vec<(i64, f64)>, // (timestamp, value) for NumberOfEmptyReceives
    pub metric_data_messages_deleted: Vec<(i64, f64)>, // (timestamp, value) for NumberOfMessagesDeleted
    pub metric_data_messages_received: Vec<(i64, f64)>, // (timestamp, value) for NumberOfMessagesReceived
    pub metric_data_messages_sent: Vec<(i64, f64)>, // (timestamp, value) for NumberOfMessagesSent
    pub metric_data_sent_message_size: Vec<(i64, f64)>, // (timestamp, value) for SentMessageSize
    pub monitoring_scroll: usize,
    /// The redrive tasks of the queue, newest first.
    pub(crate) redrive_tasks: Vec<rusticity_core::sqs::MessageMoveTask>,
    /// The read of the tab on screen (see `crate::sqs::detail`).
    pub(crate) tab_read: Option<crate::elb::DetailRead<crate::sqs::detail::TabData>>,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    /// Tab indicator status: the read of the tab on screen once the list
    /// read that fills the page is done, else the list read.
    pub(crate) fn load_status(&self) -> crate::async_read::ReadStatus {
        let list = self.inventory.status(&self.queues);
        match crate::sqs::detail::read_status(self) {
            Some(tab) if list.is_ready() => tab,
            _ => list,
        }
    }

    pub fn new() -> Self {
        let trigger_column_ids: Vec<String> = TriggerColumn::ids()
            .into_iter()
            .map(|s| s.to_string())
            .collect();
        let pipe_column_ids: Vec<String> = PipeColumn::ids()
            .into_iter()
            .map(|s| s.to_string())
            .collect();
        let tag_column_ids: Vec<String> = TagColumn::ids()
            .into_iter()
            .map(|s| s.to_string())
            .collect();
        let subscription_column_ids: Vec<String> = SubscriptionColumn::ids()
            .into_iter()
            .map(|s| s.to_string())
            .collect();
        Self {
            sort: Default::default(),
            queues: TableState::new(),
            inventory: Default::default(),
            queue_prefix: String::new(),
            triggers: TableState::new(),
            trigger_visible_column_ids: trigger_column_ids.clone(),
            trigger_column_ids,
            pipes: TableState::new(),
            pipe_visible_column_ids: pipe_column_ids.clone(),
            pipe_column_ids,
            tags: TableState::new(),
            tag_visible_column_ids: tag_column_ids.clone(),
            tag_column_ids,
            subscriptions: TableState::new(),
            subscription_visible_column_ids: subscription_column_ids.clone(),
            subscription_column_ids,
            subscription_region_filter: String::new(),
            subscription_region_selected: 0,
            input_focus: InputFocus::Filter,
            current_queue: None,
            detail_tab: QueueDetailTab::QueuePolicies,
            policy_scroll: 0,
            metric_data: Vec::new(),
            metric_data_delayed: Vec::new(),
            metric_data_not_visible: Vec::new(),
            metric_data_visible: Vec::new(),
            metric_data_empty_receives: Vec::new(),
            metric_data_messages_deleted: Vec::new(),
            metric_data_messages_received: Vec::new(),
            metric_data_messages_sent: Vec::new(),
            metric_data_sent_message_size: Vec::new(),
            monitoring_scroll: 0,
            redrive_tasks: Vec::new(),
            tab_read: None,
        }
    }
}

impl State {
    /// A Monitoring read is queued or running.
    pub(crate) fn is_metrics_loading(&self) -> bool {
        crate::sqs::detail::metrics_busy(self)
    }

    pub(crate) fn clear_metrics(&mut self) {
        self.metric_data.clear();
        self.metric_data_delayed.clear();
        self.metric_data_not_visible.clear();
        self.metric_data_visible.clear();
        self.metric_data_empty_receives.clear();
        self.metric_data_messages_deleted.clear();
        self.metric_data_messages_received.clear();
        self.metric_data_messages_sent.clear();
        self.metric_data_sent_message_size.clear();
    }

    /// The entered queue, from the fresh list read.
    pub(crate) fn queue(&self) -> Option<&Queue> {
        let url = self.current_queue.as_ref()?;
        self.queues.items.iter().find(|q| &q.url == url)
    }
}

/// The queues whose name starts with the free text, the prefix ListQueues
/// is sent (see [`queue_prefix`]), with each `column:value` term in its
/// column.
pub fn filtered_queues<'a>(queues: &'a [Queue], filter: &str) -> Vec<&'a Queue> {
    let terms = crate::column_filter::of::<Queue, _>(filter, SqsColumn::all());
    let prefix = terms.free().to_lowercase();
    let mut rows: Vec<&Queue> = queues
        .iter()
        .filter(|q| prefix.is_empty() || q.name.to_lowercase().starts_with(&prefix))
        .collect();
    terms.retain(&mut rows, |row, column| column.render(row).0);
    rows
}

/// The name prefix Enter sends to ListQueues: the filter text outside its
/// `column:value` terms, which filter the rows read.
pub(crate) fn queue_prefix(filter: &str) -> String {
    crate::column_filter::of::<Queue, _>(filter, SqsColumn::all())
        .free()
        .trim()
        .to_string()
}

/// The queue list as shown: prefix filter, then the chosen order.
pub fn visible_queues(app: &App) -> Vec<&Queue> {
    let order = app
        .sqs_state
        .sort
        .order(default_sort(), &app.sqs_visible_column_ids);
    let table = &app.sqs_state.queues;
    table.ordered(crate::table::order_key((&table.filter, order)), |items| {
        let mut rows = filtered_queues(items, &table.filter);
        crate::sort::apply(&mut rows, order, |row, id| {
            crate::sort::cell(SqsColumn::from_id(id), row)
        });
        rows
    })
}

pub fn filtered_lambda_triggers(app: &App) -> Vec<&LambdaTrigger> {
    let terms = crate::column_filter::of::<LambdaTrigger, _>(
        &app.sqs_state.triggers.filter,
        TriggerColumn::all(),
    );
    let mut filtered = filter_by_fields(&app.sqs_state.triggers.items, terms.free(), |t| {
        [&t.uuid, &t.arn]
    });
    terms.retain(&mut filtered, |row, column| column.render(row).0);

    filtered.sort_by(|a, b| a.last_modified.cmp(&b.last_modified));
    filtered
}

pub fn filtered_tags(app: &App) -> Vec<&QueueTag> {
    let terms =
        crate::column_filter::of::<QueueTag, _>(&app.sqs_state.tags.filter, TagColumn::all());
    let mut filtered = filter_by_fields(&app.sqs_state.tags.items, terms.free(), |t| {
        [&t.key, &t.value]
    });
    terms.retain(&mut filtered, |row, column| column.render(row).0);

    filtered.sort_by(|a, b| a.value.cmp(&b.value));
    filtered
}

pub fn filtered_subscriptions(app: &App) -> Vec<&SnsSubscription> {
    let region_filter = if app.sqs_state.subscription_region_filter.is_empty() {
        &app.aws.config.region
    } else {
        &app.sqs_state.subscription_region_filter
    };

    let terms = crate::column_filter::of::<SnsSubscription, _>(
        &app.sqs_state.subscriptions.filter,
        SubscriptionColumn::all(),
    );
    let mut filtered: Vec<_> =
        filter_by_fields(&app.sqs_state.subscriptions.items, terms.free(), |s| {
            [&s.subscription_arn, &s.topic_arn]
        })
        .into_iter()
        .filter(|s| s.subscription_arn.contains(region_filter))
        .collect();
    terms.retain(&mut filtered, |row, column| column.render(row).0);

    filtered.sort_by(|a, b| a.subscription_arn.cmp(&b.subscription_arn));
    filtered
}

pub fn filtered_eventbridge_pipes(app: &App) -> Vec<&EventBridgePipe> {
    let terms = crate::column_filter::of::<EventBridgePipe, _>(
        &app.sqs_state.pipes.filter,
        PipeColumn::all(),
    );
    let mut filtered = filter_by_fields(&app.sqs_state.pipes.items, terms.free(), |p| {
        [&p.name, &p.target]
    });
    terms.retain(&mut filtered, |row, column| column.render(row).0);

    filtered.sort_by(|a, b| a.last_modified.cmp(&b.last_modified));
    filtered
}

/// In-line read of the queues whose name starts with `prefix`, for a finder
/// open; the tab read is `crate::sqs::inventory`.
pub async fn load_sqs_queues(app: &mut App, prefix: &str) -> anyhow::Result<()> {
    let queues = app.aws.sqs_client.list_queues(prefix).await?;
    app.sqs_state.queues.items = queue_rows(queues).into();
    Ok(())
}

/// Map the core queue list onto table rows; shared by the in-line and the
/// tab-owned background read.
pub(crate) fn queue_rows(queues: Vec<rusticity_core::sqs::SqsQueue>) -> Vec<Queue> {
    queues
        .into_iter()
        .map(|q| Queue {
            name: q.name,
            url: q.url,
            queue_type: q.queue_type,
            created_timestamp: q.created_timestamp,
            messages_available: q.messages_available,
            messages_in_flight: q.messages_in_flight,
            encryption: q.encryption,
            content_based_deduplication: q.content_based_deduplication,
            last_modified_timestamp: q.last_modified_timestamp,
            visibility_timeout: q.visibility_timeout,
            message_retention_period: q.message_retention_period,
            maximum_message_size: q.maximum_message_size,
            delivery_delay: q.delivery_delay,
            receive_message_wait_time: q.receive_message_wait_time,
            high_throughput_fifo: q.high_throughput_fifo,
            deduplication_scope: q.deduplication_scope,
            fifo_throughput_limit: q.fifo_throughput_limit,
            dead_letter_queue: q.dead_letter_queue,
            messages_delayed: q.messages_delayed,
            redrive_allow_policy: q.redrive_allow_policy,
            redrive_policy: q.redrive_policy,
            kms_data_key_reuse_period: q.kms_data_key_reuse_period,
            policy: crate::ui::document::text(&q.policy),
        })
        .collect()
}

pub fn render_queues(frame: &mut ratatui::Frame, app: &App, area: ratatui::prelude::Rect) {
    use ratatui::widgets::Clear;

    frame.render_widget(Clear, area);

    if app.sqs_state.current_queue.is_some() {
        render_queue_detail(frame, app, area);
    } else {
        render_queue_list(frame, app, area);
    }
}

fn render_queue_detail(frame: &mut ratatui::Frame, app: &App, area: ratatui::prelude::Rect) {
    use ratatui::prelude::*;
    use ratatui::widgets::Clear;

    frame.render_widget(Clear, area);

    let queue = app.sqs_state.queue();
    if queue.is_none() {
        // The list is reading again: the page waits for a fresh row.
        let state = &app.sqs_state;
        let status = state.inventory.status(&state.queues);
        if !crate::ui::loading::render(frame, area, status, "queue", state.inventory.error()) {
            let url = state.current_queue.as_deref().unwrap_or_default();
            frame.render_widget(
                Paragraph::new(format!("Queue {url} no longer exists.")),
                area,
            );
        }
        return;
    }

    let details_height = queue.map_or(3, |q| {
        let lines = render_details_fields(q);
        calculate_dynamic_height(&lines, area.width.saturating_sub(4)) + 2
    });

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(details_height), // Details (dynamic)
            Constraint::Length(1),              // Tabs
            Constraint::Min(0),                 // Tab content
        ])
        .split(area);

    // Details pane
    if let Some(q) = queue {
        let lines = render_details_fields(q);
        let block = titled_block("Details");
        let inner = block.inner(chunks[0]);
        frame.render_widget(block, chunks[0]);
        render_fields_with_dynamic_columns(frame, inner, lines);
    }

    // Tabs
    // Tabs - generated from QueueDetailTab::all()
    let tabs: Vec<(&str, QueueDetailTab)> = QueueDetailTab::all()
        .into_iter()
        .map(|tab| (tab.name(), tab))
        .collect();

    render_tabs(frame, chunks[1], &tabs, &app.sqs_state.detail_tab);

    // Tab content
    match app.sqs_state.detail_tab {
        QueueDetailTab::QueuePolicies => {
            render_queue_policies_tab(frame, app, chunks[2]);
        }
        QueueDetailTab::Monitoring if render_tab_read(frame, app, chunks[2], "metrics") => {}
        QueueDetailTab::Monitoring => {
            let age_max: f64 = app
                .sqs_state
                .metric_data
                .iter()
                .map(|(_, v)| v)
                .fold(f64::NEG_INFINITY, |a, &b| a.max(b));
            let age_label = format!(
                "Age [max: {}]",
                if age_max.is_finite() {
                    format!("{:.0}s", age_max)
                } else {
                    "--".to_string()
                }
            );

            render_monitoring_tab(
                frame,
                chunks[2],
                &[
                    MetricChart {
                        title: "Approximate age of oldest message",
                        data: &app.sqs_state.metric_data,
                        y_axis_label: "Seconds",
                        x_axis_label: Some(age_label),
                        ..Default::default()
                    },
                    MetricChart {
                        title: "Approximate number of messages delayed",
                        data: &app.sqs_state.metric_data_delayed,
                        y_axis_label: "Count",
                        x_axis_label: None,
                        ..Default::default()
                    },
                    MetricChart {
                        title: "Approximate number of messages not visible",
                        data: &app.sqs_state.metric_data_not_visible,
                        y_axis_label: "Count",
                        x_axis_label: None,
                        ..Default::default()
                    },
                    MetricChart {
                        title: "Approximate number of messages visible",
                        data: &app.sqs_state.metric_data_visible,
                        y_axis_label: "Count",
                        x_axis_label: None,
                        ..Default::default()
                    },
                    MetricChart {
                        title: "Number of empty receives",
                        data: &app.sqs_state.metric_data_empty_receives,
                        y_axis_label: "Count",
                        x_axis_label: None,
                        ..Default::default()
                    },
                    MetricChart {
                        title: "Number of messages deleted",
                        data: &app.sqs_state.metric_data_messages_deleted,
                        y_axis_label: "Count",
                        x_axis_label: None,
                        ..Default::default()
                    },
                    MetricChart {
                        title: "Number of messages received",
                        data: &app.sqs_state.metric_data_messages_received,
                        y_axis_label: "Count",
                        x_axis_label: None,
                        ..Default::default()
                    },
                    MetricChart {
                        title: "Number of messages sent",
                        data: &app.sqs_state.metric_data_messages_sent,
                        y_axis_label: "Count",
                        x_axis_label: None,
                        ..Default::default()
                    },
                    MetricChart {
                        title: "Sent message size",
                        data: &app.sqs_state.metric_data_sent_message_size,
                        y_axis_label: "Bytes",
                        x_axis_label: None,
                        ..Default::default()
                    },
                ],
                &[],
                &[],
                &[],
                app.sqs_state.monitoring_scroll,
            );
        }
        QueueDetailTab::SnsSubscriptions => {
            render_subscriptions_tab(frame, app, chunks[2]);
        }
        QueueDetailTab::LambdaTriggers => {
            render_lambda_triggers_tab(frame, app, chunks[2]);
        }
        QueueDetailTab::EventBridgePipes => {
            render_eventbridge_pipes_tab(frame, app, chunks[2]);
        }
        QueueDetailTab::DeadLetterQueue => {
            render_dead_letter_queue_tab(frame, app, chunks[2]);
        }
        QueueDetailTab::Tagging => {
            render_tags_tab(frame, app, chunks[2]);
        }
        QueueDetailTab::Encryption => {
            render_encryption_tab(frame, app, chunks[2]);
        }
        QueueDetailTab::DeadLetterQueueRedriveTasks => {
            render_dlq_redrive_tasks_tab(frame, app, chunks[2]);
        }
    }
}

fn render_details_fields(queue: &Queue) -> Vec<ratatui::text::Line<'static>> {
    let max_msg_size = queue
        .maximum_message_size
        .split_whitespace()
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .map(format_bytes)
        .unwrap_or_else(|| queue.maximum_message_size.clone());

    let retention_period = queue
        .message_retention_period
        .parse::<i32>()
        .ok()
        .map(format_duration_seconds)
        .unwrap_or_else(|| queue.message_retention_period.clone());

    let visibility_timeout = queue
        .visibility_timeout
        .parse::<i32>()
        .ok()
        .map(format_duration_seconds)
        .unwrap_or_else(|| queue.visibility_timeout.clone());

    let delivery_delay = queue
        .delivery_delay
        .parse::<i32>()
        .ok()
        .map(format_duration_seconds)
        .unwrap_or_else(|| queue.delivery_delay.clone());

    let receive_wait_time = queue
        .receive_message_wait_time
        .parse::<i32>()
        .ok()
        .map(format_duration_seconds)
        .unwrap_or_else(|| queue.receive_message_wait_time.clone());

    vec![
        labeled_field("Name", &queue.name),
        labeled_field("Type", &queue.queue_type),
        labeled_field(
            "ARN",
            format!(
                "arn:aws:sqs:{}:{}:{}",
                extract_region(&queue.url),
                extract_account_id(&queue.url),
                queue.name
            ),
        ),
        labeled_field("Encryption", &queue.encryption),
        labeled_field("URL", &queue.url),
        labeled_field("Dead-letter queue", &queue.dead_letter_queue),
        labeled_field("Created", format_unix_timestamp(&queue.created_timestamp)),
        labeled_field("Maximum message size", max_msg_size),
        labeled_field(
            "Last updated",
            format_unix_timestamp(&queue.last_modified_timestamp),
        ),
        labeled_field("Message retention period", retention_period),
        labeled_field("Default visibility timeout", visibility_timeout),
        labeled_field("Messages available", &queue.messages_available),
        labeled_field("Delivery delay", delivery_delay),
        labeled_field(
            "Messages in flight (not available to other consumers)",
            &queue.messages_in_flight,
        ),
        labeled_field("Receive message wait time", receive_wait_time),
        labeled_field("Messages delayed", &queue.messages_delayed),
        labeled_field(
            "Content-based deduplication",
            &queue.content_based_deduplication,
        ),
        labeled_field("High throughput FIFO", &queue.high_throughput_fifo),
        labeled_field("Deduplication scope", &queue.deduplication_scope),
        labeled_field("FIFO throughput limit", &queue.fifo_throughput_limit),
        labeled_field("Redrive allow policy", &queue.redrive_allow_policy),
    ]
}

/// Draw the state of the tab read in place of the tab until it succeeds.
/// Returns true when that state took the area.
fn render_tab_read(
    frame: &mut ratatui::Frame,
    app: &App,
    area: ratatui::prelude::Rect,
    label: &str,
) -> bool {
    crate::ui::loading::render(
        frame,
        area,
        crate::sqs::detail::tab_status(app).unwrap_or_default(),
        label,
        crate::sqs::detail::tab_error(&app.sqs_state),
    )
}

/// Keep the table headers and draw the state of the tab read in place of
/// its rows until it succeeds.
fn render_read_table<T>(
    frame: &mut ratatui::Frame,
    app: &App,
    config: TableConfig<T>,
    label: &str,
    empty: crate::ui::loading::EmptyState<'_>,
) {
    crate::ui::loading::render_table(
        frame,
        config,
        crate::sqs::detail::tab_status(app).unwrap_or_default(),
        label,
        crate::sqs::detail::tab_error(&app.sqs_state),
        empty,
    );
}

/// The access policy of the queue, from the fresh list read.
fn render_queue_policies_tab(frame: &mut ratatui::Frame, app: &App, area: ratatui::prelude::Rect) {
    let Some(queue) = app.sqs_state.queue() else {
        return;
    };
    if queue.policy.is_empty() {
        let block = titled_block("Access policy");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        frame.render_widget(Paragraph::new("This queue has no access policy."), inner);
        return;
    }
    crate::text_viewer::render(
        frame,
        app,
        area,
        &queue.policy,
        app.sqs_state.policy_scroll,
        "Access policy",
        true,
        crate::ui::Highlight::Json,
    );
}

fn render_lambda_triggers_tab(frame: &mut ratatui::Frame, app: &App, area: ratatui::prelude::Rect) {
    use ratatui::prelude::*;

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(0)])
        .split(area);

    let filtered = filtered_lambda_triggers(app);

    let columns: Vec<Box<dyn Column<LambdaTrigger>>> = app
        .sqs_state
        .trigger_visible_column_ids
        .iter()
        .filter_map(|id| TriggerColumn::from_id(id))
        .map(|col| Box::new(col) as Box<dyn Column<LambdaTrigger>>)
        .collect();

    // Pagination
    let page_size = app.sqs_state.triggers.page_size.value();
    let total_pages = filtered.len().div_ceil(page_size.max(1));
    let current_page = app.sqs_state.triggers.selected / page_size.max(1);
    let pagination = render_pagination_text(current_page, total_pages);

    // Filter at top
    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &app.sqs_state.triggers.filter,
            placeholder: "Search triggers",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.sqs_state.input_focus == InputFocus::Filter,
            is_pagination_focused: app.sqs_state.input_focus == InputFocus::Pagination,
        },
    );

    let start_idx = current_page * page_size;
    let end_idx = (start_idx + page_size).min(filtered.len());
    let paginated: Vec<_> = filtered[start_idx..end_idx].to_vec();

    let expanded_index = app.sqs_state.triggers.expanded_item.and_then(|idx| {
        if idx >= start_idx && idx < end_idx {
            Some(idx - start_idx)
        } else {
            None
        }
    });

    render_read_table(
        frame,
        app,
        TableConfig {
            area: chunks[1],
            columns: &columns,
            items: paginated,
            selected_index: app.sqs_state.triggers.selected % page_size.max(1),
            column_scroll: Some(&app.column_scroll),
            matches: crate::column_filter::marks::<LambdaTrigger, _>(
                &app.sqs_state.triggers.filter,
                TriggerColumn::all(),
            ),
            row_scroll: &app.row_scroll,
            is_active: app.mode != Mode::FilterInput,
            title: format_title(&crate::ui::title::count(
                "Lambda triggers",
                filtered.len(),
                app.sqs_state.triggers.items.len(),
                false,
            )),
            sort_column: "last_modified",
            sort_direction: SortDirection::Asc,
            expanded_index,
            get_expanded_content: Some(Box::new(|trigger: &LambdaTrigger| {
                expanded_from_columns(&columns, trigger)
            })),
        },
        "Lambda triggers",
        crate::ui::loading::EmptyState {
            no_items: "No Lambda triggers for this queue.",
            has_unfiltered_items: !app.sqs_state.triggers.items.is_empty(),
        },
    );
}

pub fn extract_region(url: &str) -> &str {
    url.split("sqs.")
        .nth(1)
        .and_then(|s| s.split('.').next())
        .unwrap_or("unknown")
}

pub fn extract_account_id(url: &str) -> &str {
    url.split('/').nth(3).unwrap_or("unknown")
}

fn render_eventbridge_pipes_tab(
    frame: &mut ratatui::Frame,
    app: &App,
    area: ratatui::prelude::Rect,
) {
    use ratatui::prelude::*;

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(0)])
        .split(area);

    let filtered = filtered_eventbridge_pipes(app);

    let columns: Vec<Box<dyn Column<EventBridgePipe>>> = app
        .sqs_state
        .pipe_visible_column_ids
        .iter()
        .filter_map(|id| PipeColumn::from_id(id))
        .map(|col| Box::new(col) as Box<dyn Column<EventBridgePipe>>)
        .collect();

    let page_size = app.sqs_state.pipes.page_size.value();
    let total_pages = filtered.len().div_ceil(page_size.max(1));
    let current_page = app.sqs_state.pipes.selected / page_size.max(1);
    let pagination = render_pagination_text(current_page, total_pages);

    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &app.sqs_state.pipes.filter,
            placeholder: "Search pipes",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.sqs_state.input_focus == InputFocus::Filter,
            is_pagination_focused: app.sqs_state.input_focus == InputFocus::Pagination,
        },
    );

    let start_idx = current_page * page_size;
    let end_idx = (start_idx + page_size).min(filtered.len());
    let paginated: Vec<_> = filtered[start_idx..end_idx].to_vec();

    let expanded_index = app.sqs_state.pipes.expanded_item.and_then(|idx| {
        if idx >= start_idx && idx < end_idx {
            Some(idx - start_idx)
        } else {
            None
        }
    });

    render_read_table(
        frame,
        app,
        TableConfig {
            area: chunks[1],
            columns: &columns,
            items: paginated,
            selected_index: app.sqs_state.pipes.selected % page_size.max(1),
            column_scroll: Some(&app.column_scroll),
            matches: crate::column_filter::marks::<EventBridgePipe, _>(
                &app.sqs_state.pipes.filter,
                PipeColumn::all(),
            ),
            row_scroll: &app.row_scroll,
            is_active: app.mode != Mode::FilterInput,
            title: format_title(&crate::ui::title::count(
                "EventBridge Pipes",
                filtered.len(),
                app.sqs_state.pipes.items.len(),
                false,
            )),
            sort_column: "last_modified",
            sort_direction: SortDirection::Asc,
            expanded_index,
            get_expanded_content: Some(Box::new(|pipe: &EventBridgePipe| {
                expanded_from_columns(&columns, pipe)
            })),
        },
        "EventBridge Pipes",
        crate::ui::loading::EmptyState {
            no_items: "No EventBridge Pipes for this queue.",
            has_unfiltered_items: !app.sqs_state.pipes.items.is_empty(),
        },
    );
}

fn render_tags_tab(frame: &mut ratatui::Frame, app: &App, area: ratatui::prelude::Rect) {
    use ratatui::prelude::*;

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(0)])
        .split(area);

    let filtered = filtered_tags(app);

    let columns: Vec<Box<dyn Column<QueueTag>>> = app
        .sqs_state
        .tag_visible_column_ids
        .iter()
        .filter_map(|id| TagColumn::from_id(id))
        .map(|col| Box::new(col) as Box<dyn Column<QueueTag>>)
        .collect();

    let page_size = app.sqs_state.tags.page_size.value();
    let total_pages = filtered.len().div_ceil(page_size.max(1));
    let current_page = app.sqs_state.tags.selected / page_size.max(1);
    let pagination = render_pagination_text(current_page, total_pages);

    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &app.sqs_state.tags.filter,
            placeholder: "Search tags",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.sqs_state.input_focus == InputFocus::Filter,
            is_pagination_focused: app.sqs_state.input_focus == InputFocus::Pagination,
        },
    );

    let start_idx = current_page * page_size;
    let end_idx = (start_idx + page_size).min(filtered.len());
    let paginated: Vec<_> = filtered[start_idx..end_idx].to_vec();

    let expanded_index = app.sqs_state.tags.expanded_item.and_then(|idx| {
        if idx >= start_idx && idx < end_idx {
            Some(idx - start_idx)
        } else {
            None
        }
    });

    render_read_table(
        frame,
        app,
        TableConfig {
            area: chunks[1],
            columns: &columns,
            items: paginated,
            selected_index: app.sqs_state.tags.selected % page_size.max(1),
            column_scroll: Some(&app.column_scroll),
            matches: crate::column_filter::marks::<QueueTag, _>(
                &app.sqs_state.tags.filter,
                TagColumn::all(),
            ),
            row_scroll: &app.row_scroll,
            is_active: app.mode != Mode::FilterInput,
            title: format_title(&crate::ui::title::count(
                "Tagging",
                filtered.len(),
                app.sqs_state.tags.items.len(),
                false,
            )),
            sort_column: "value",
            sort_direction: SortDirection::Asc,
            expanded_index,
            get_expanded_content: Some(Box::new(|tag: &QueueTag| {
                expanded_from_columns(&columns, tag)
            })),
        },
        "Tagging",
        crate::ui::loading::EmptyState {
            no_items: "No tags on this queue.",
            has_unfiltered_items: !app.sqs_state.tags.items.is_empty(),
        },
    );
}

fn render_subscriptions_tab(frame: &mut ratatui::Frame, app: &App, area: ratatui::prelude::Rect) {
    use ratatui::prelude::*;

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(0)])
        .split(area);

    let filtered = filtered_subscriptions(app);

    let columns: Vec<Box<dyn Column<SnsSubscription>>> = app
        .sqs_state
        .subscription_visible_column_ids
        .iter()
        .filter_map(|id| SubscriptionColumn::from_id(id))
        .map(|col| Box::new(col) as Box<dyn Column<SnsSubscription>>)
        .collect();

    let page_size = app.sqs_state.subscriptions.page_size.value();
    let total_pages = filtered.len().div_ceil(page_size.max(1));
    let current_page = app.sqs_state.subscriptions.selected / page_size.max(1);
    let pagination = render_pagination_text(current_page, total_pages);

    // Render filter with region dropdown
    render_subscription_filter(frame, app, chunks[0], &pagination);

    let start_idx = current_page * page_size;
    let end_idx = (start_idx + page_size).min(filtered.len());
    let paginated: Vec<_> = filtered[start_idx..end_idx].to_vec();

    let expanded_index = app.sqs_state.subscriptions.expanded_item.and_then(|idx| {
        if idx >= start_idx && idx < end_idx {
            Some(idx - start_idx)
        } else {
            None
        }
    });

    render_read_table(
        frame,
        app,
        TableConfig {
            area: chunks[1],
            columns: &columns,
            items: paginated,
            selected_index: app.sqs_state.subscriptions.selected % page_size.max(1),
            column_scroll: Some(&app.column_scroll),
            matches: crate::column_filter::marks::<SnsSubscription, _>(
                &app.sqs_state.subscriptions.filter,
                SubscriptionColumn::all(),
            ),
            row_scroll: &app.row_scroll,
            is_active: app.mode != Mode::FilterInput,
            title: format_title(&crate::ui::title::count(
                "SNS subscriptions",
                filtered.len(),
                app.sqs_state.subscriptions.items.len(),
                false,
            )),
            sort_column: "subscription_arn",
            sort_direction: SortDirection::Asc,
            expanded_index,
            get_expanded_content: Some(Box::new(|sub: &SnsSubscription| {
                expanded_from_columns(&columns, sub)
            })),
        },
        "SNS subscriptions",
        crate::ui::loading::EmptyState {
            no_items: "No SNS subscriptions in this Region for this queue.",
            has_unfiltered_items: !app.sqs_state.subscriptions.items.is_empty(),
        },
    );

    // Render region dropdown if focused (after table so it appears on top)
    if app.mode == FilterInput && app.sqs_state.input_focus == SUBSCRIPTION_REGION {
        let regions = Region::all();
        let region_codes: Vec<&str> = regions.iter().map(|r| r.code).collect();
        render_dropdown(
            frame,
            &region_codes,
            app.sqs_state.subscription_region_selected,
            chunks[0],
            pagination.len() as u16 + 3, // pagination + separator
        );
    }
}

fn render_subscription_filter(
    frame: &mut ratatui::Frame,
    app: &App,
    area: ratatui::prelude::Rect,
    pagination: &str,
) {
    let region_text = if app.sqs_state.subscription_region_filter.is_empty() {
        format!("Subscription region: {}", app.aws.config.region)
    } else {
        format!(
            "Subscription region: {}",
            app.sqs_state.subscription_region_filter
        )
    };

    render_filter_bar(
        frame,
        FilterConfig {
            filter_text: &app.sqs_state.subscriptions.filter,
            placeholder: "Search subscriptions",
            mode: app.mode,
            is_input_focused: app.sqs_state.input_focus == InputFocus::Filter,
            controls: vec![
                FilterControl {
                    text: region_text,
                    is_focused: app.sqs_state.input_focus == SUBSCRIPTION_REGION,
                },
                FilterControl {
                    text: pagination.to_string(),
                    is_focused: app.sqs_state.input_focus == InputFocus::Pagination,
                },
            ],
            area,
        },
    );
}

fn render_dead_letter_queue_tab(
    frame: &mut ratatui::Frame,
    app: &App,
    area: ratatui::prelude::Rect,
) {
    use ratatui::prelude::*;

    let queue = app
        .sqs_state
        .queues
        .items
        .iter()
        .find(|q| Some(&q.url) == app.sqs_state.current_queue.as_ref());

    if let Some(q) = queue {
        if !q.redrive_policy.is_empty() {
            if let Ok(policy) = serde_json::from_str::<serde_json::Value>(&q.redrive_policy) {
                let dlq_arn = policy
                    .get("deadLetterTargetArn")
                    .and_then(|v| v.as_str())
                    .unwrap_or("-");
                let max_receives = policy
                    .get("maxReceiveCount")
                    .and_then(|v| v.as_i64())
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "-".to_string());

                let lines = vec![
                    labeled_field("Queue", dlq_arn),
                    labeled_field("Maximum receives", &max_receives),
                ];

                let height = calculate_dynamic_height(&lines, area.width.saturating_sub(4)) + 2;

                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Length(height), Constraint::Min(0)])
                    .split(area);

                let block = titled_block("Dead-letter queue");
                let inner = block.inner(chunks[0]);
                frame.render_widget(block, chunks[0]);
                render_fields_with_dynamic_columns(frame, inner, lines);
                return;
            }
        }
    }

    // Fallback for no DLQ configured
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(0)])
        .split(area);

    let block = titled_block("Dead-letter queue");
    let inner = block.inner(chunks[0]);
    frame.render_widget(block, chunks[0]);
    frame.render_widget(Paragraph::new("No dead-letter queue configured"), inner);
}

fn render_encryption_tab(frame: &mut ratatui::Frame, app: &App, area: ratatui::prelude::Rect) {
    use ratatui::prelude::*;

    let queue = app
        .sqs_state
        .queues
        .items
        .iter()
        .find(|q| Some(&q.url) == app.sqs_state.current_queue.as_ref());

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(4), Constraint::Min(0)])
        .split(area);

    let block = titled_block("Encryption");
    let inner = block.inner(chunks[0]);
    frame.render_widget(block, chunks[0]);

    if let Some(q) = queue {
        let encryption_text = if q.encryption.is_empty() || q.encryption == "-" {
            "Server-side encryption is not enabled".to_string()
        } else {
            format!("Server-side encryption is managed by {}", q.encryption)
        };

        let mut lines = vec![ratatui::text::Line::from(encryption_text)];
        // Only a KMS-encrypted queue has a data key reuse period.
        if q.encryption == "SSE-KMS" {
            if let Ok(seconds) = q.kms_data_key_reuse_period.parse::<i32>() {
                lines.push(labeled_field(
                    "Data key reuse period",
                    format_duration_seconds(seconds),
                ));
            }
        }
        frame.render_widget(Paragraph::new(lines), inner);
    }
}

fn render_dlq_redrive_tasks_tab(
    frame: &mut ratatui::Frame,
    app: &App,
    area: ratatui::prelude::Rect,
) {
    use ratatui::prelude::*;

    if render_tab_read(frame, app, area, "redrive tasks") {
        return;
    }
    let Some(task) = app.sqs_state.redrive_tasks.first() else {
        let block = titled_block("Dead-letter queue redrive status");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        frame.render_widget(Paragraph::new("No redrive tasks for this queue."), inner);
        return;
    };
    let mut lines = vec![
        labeled_field("Name", &task.task_handle),
        labeled_field("Date started", &task.started),
    ];
    if !task.percent.is_empty() {
        lines.push(labeled_field("Percent processed", &task.percent));
    }
    lines.push(labeled_field(
        "Messages moved",
        task.messages_moved.to_string(),
    ));
    if let Some(total) = task.messages_to_move {
        lines.push(labeled_field("Messages to move", total.to_string()));
    }
    lines.push(labeled_field("Status", &task.status));
    if !task.failure_reason.is_empty() {
        lines.push(labeled_field("Failure reason", &task.failure_reason));
    }
    if !task.destination.is_empty() {
        lines.push(labeled_field("Redrive destination", &task.destination));
    }

    let height = calculate_dynamic_height(&lines, area.width.saturating_sub(4)) + 2;
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(height), Constraint::Min(0)])
        .split(area);
    let block = titled_block("Dead-letter queue redrive status");
    let inner = block.inner(chunks[0]);
    frame.render_widget(block, chunks[0]);
    render_fields_with_dynamic_columns(frame, inner, lines);
}

/// The order until a column is chosen in Sort by.
pub fn default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new(SqsColumn::Name.id(), SortDirection::Asc)
}

fn render_queue_list(frame: &mut ratatui::Frame, app: &App, area: ratatui::prelude::Rect) {
    use ratatui::prelude::*;
    use ratatui::widgets::Clear;

    frame.render_widget(Clear, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // Filter
            Constraint::Min(0),    // Table
        ])
        .split(area);

    let filtered_count = visible_queues(app).len();
    let page_size = app.sqs_state.queues.page_size.value();
    let more = app.sqs_state.queues.next_token.is_some();
    // Pages read so far, and one more while ListQueues has another page.
    let total_pages = filtered_count.div_ceil(page_size) + usize::from(more);
    let current_page = app.sqs_state.queues.selected / page_size;
    let mut pagination = render_pagination_text(current_page, total_pages);
    if more {
        pagination.push_str(" ...");
    }

    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &app.sqs_state.queues.filter,
            placeholder: "Search by queue name prefix",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.sqs_state.input_focus == InputFocus::Filter,
            is_pagination_focused: app.sqs_state.input_focus == InputFocus::Pagination,
        },
    );

    let filtered: Vec<_> = visible_queues(app);

    // The cursor is past the rows read while the next page loads.
    let start_idx = (current_page * page_size).min(filtered.len());
    let end_idx = (start_idx + page_size).min(filtered.len());
    let paginated: Vec<_> = filtered[start_idx..end_idx].to_vec();

    let count = if more {
        format!("{}+", filtered.len())
    } else {
        filtered.len().to_string()
    };
    let title = format_title(&format!("Queues ({count})"));

    let columns: Vec<Box<dyn Column<Queue>>> = app
        .sqs_visible_column_ids
        .iter()
        .filter_map(|col_id| {
            SqsColumn::from_id(col_id).map(|col| Box::new(col) as Box<dyn Column<Queue>>)
        })
        .collect();

    let expanded_index = app.sqs_state.queues.expanded_item.and_then(|idx| {
        if idx >= start_idx && idx < end_idx {
            Some(idx - start_idx)
        } else {
            None
        }
    });

    let sort_header =
        app.sqs_state
            .sort
            .header(default_sort(), &app.sqs_visible_column_ids, |id| {
                crate::sort::name::<Queue, _>(SqsColumn::from_id(id))
            });
    let config = TableConfig {
        items: paginated,
        selected_index: app.sqs_state.queues.selected % page_size,
        expanded_index,
        columns: &columns,
        sort_column: &sort_header.0,
        sort_direction: sort_header.1,
        title,
        area: chunks[1],
        get_expanded_content: Some(Box::new(|queue: &Queue| {
            expanded_from_columns(&columns, queue)
        })),
        column_scroll: Some(&app.column_scroll),
        matches: crate::column_filter::marks::<Queue, _>(
            &app.sqs_state.queues.filter,
            SqsColumn::all(),
        ),
        row_scroll: &app.row_scroll,
        is_active: app.mode != Mode::FilterInput,
    };

    crate::ui::loading::render_table(
        frame,
        config,
        app.sqs_state.load_status(),
        "Queues",
        app.sqs_state.inventory.error(),
        crate::ui::loading::EmptyState {
            no_items: "No queues in this Region.",
            has_unfiltered_items: !app.sqs_state.queues.items.is_empty(),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::prelude::Rect;

    #[test]
    fn test_sqs_state_initialization() {
        let state = State::new();
        assert_eq!(state.queues.items.len(), 0);
        assert_eq!(state.queues.selected, 0);
        assert_eq!(state.queues.filter, "");
        assert_eq!(state.queues.page_size.value(), 50);
        assert_eq!(state.input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_filtered_queues_empty_filter() {
        let queues = vec![
            Queue {
                name: "queue1".to_string(),
                url: String::new(),
                queue_type: "Standard".to_string(),
                created_timestamp: String::new(),
                messages_available: "0".to_string(),
                messages_in_flight: "0".to_string(),
                encryption: "Disabled".to_string(),
                content_based_deduplication: "Disabled".to_string(),
                last_modified_timestamp: String::new(),
                visibility_timeout: String::new(),
                message_retention_period: String::new(),
                maximum_message_size: String::new(),
                delivery_delay: String::new(),
                receive_message_wait_time: String::new(),
                high_throughput_fifo: "N/A".to_string(),
                deduplication_scope: "N/A".to_string(),
                fifo_throughput_limit: "N/A".to_string(),
                dead_letter_queue: "-".to_string(),
                messages_delayed: "0".to_string(),
                redrive_allow_policy: "-".to_string(),
                redrive_policy: "".to_string(),
                policy: String::new(),
                kms_data_key_reuse_period: String::new(),
            },
            Queue {
                name: "queue2".to_string(),
                url: String::new(),
                queue_type: "Standard".to_string(),
                created_timestamp: String::new(),
                messages_available: "0".to_string(),
                messages_in_flight: "0".to_string(),
                encryption: "Disabled".to_string(),
                content_based_deduplication: "Disabled".to_string(),
                last_modified_timestamp: String::new(),
                visibility_timeout: String::new(),
                message_retention_period: String::new(),
                maximum_message_size: String::new(),
                delivery_delay: String::new(),
                receive_message_wait_time: String::new(),
                high_throughput_fifo: "N/A".to_string(),
                deduplication_scope: "N/A".to_string(),
                fifo_throughput_limit: "N/A".to_string(),
                dead_letter_queue: "-".to_string(),
                messages_delayed: "0".to_string(),
                redrive_allow_policy: "-".to_string(),
                redrive_policy: "".to_string(),
                policy: String::new(),
                kms_data_key_reuse_period: String::new(),
            },
        ];

        let filtered = filtered_queues(&queues, "");
        assert_eq!(filtered.len(), 2);
    }

    #[test]
    fn test_filtered_queues_with_prefix() {
        let queues = vec![
            Queue {
                name: "prod-orders".to_string(),
                url: String::new(),
                queue_type: "Standard".to_string(),
                created_timestamp: String::new(),
                messages_available: "0".to_string(),
                messages_in_flight: "0".to_string(),
                encryption: "Disabled".to_string(),
                content_based_deduplication: "Disabled".to_string(),
                last_modified_timestamp: String::new(),
                visibility_timeout: String::new(),
                message_retention_period: String::new(),
                maximum_message_size: String::new(),
                delivery_delay: String::new(),
                receive_message_wait_time: String::new(),
                high_throughput_fifo: "N/A".to_string(),
                deduplication_scope: "N/A".to_string(),
                fifo_throughput_limit: "N/A".to_string(),
                dead_letter_queue: "-".to_string(),
                messages_delayed: "0".to_string(),
                redrive_allow_policy: "-".to_string(),
                redrive_policy: "".to_string(),
                policy: String::new(),
                kms_data_key_reuse_period: String::new(),
            },
            Queue {
                name: "dev-orders".to_string(),
                url: String::new(),
                queue_type: "Standard".to_string(),
                created_timestamp: String::new(),
                messages_available: "0".to_string(),
                messages_in_flight: "0".to_string(),
                encryption: "Disabled".to_string(),
                content_based_deduplication: "Disabled".to_string(),
                last_modified_timestamp: String::new(),
                visibility_timeout: String::new(),
                message_retention_period: String::new(),
                maximum_message_size: String::new(),
                delivery_delay: String::new(),
                receive_message_wait_time: String::new(),
                high_throughput_fifo: "N/A".to_string(),
                deduplication_scope: "N/A".to_string(),
                fifo_throughput_limit: "N/A".to_string(),
                dead_letter_queue: "-".to_string(),
                messages_delayed: "0".to_string(),
                redrive_allow_policy: "-".to_string(),
                redrive_policy: "".to_string(),
                policy: String::new(),
                kms_data_key_reuse_period: String::new(),
            },
        ];

        let filtered = filtered_queues(&queues, "prod");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "prod-orders");
    }

    #[test]
    fn test_filtered_queues_case_insensitive() {
        let queues = vec![Queue {
            name: "MyQueue".to_string(),
            url: String::new(),
            queue_type: "Standard".to_string(),
            created_timestamp: String::new(),
            messages_available: "0".to_string(),
            messages_in_flight: "0".to_string(),
            encryption: "Disabled".to_string(),
            content_based_deduplication: "Disabled".to_string(),
            last_modified_timestamp: String::new(),
            visibility_timeout: String::new(),
            message_retention_period: String::new(),
            maximum_message_size: String::new(),
            delivery_delay: String::new(),
            receive_message_wait_time: String::new(),
            high_throughput_fifo: "N/A".to_string(),
            deduplication_scope: "N/A".to_string(),
            fifo_throughput_limit: "N/A".to_string(),
            dead_letter_queue: "-".to_string(),
            messages_delayed: "0".to_string(),
            redrive_allow_policy: "-".to_string(),
            redrive_policy: "".to_string(),
            policy: String::new(),
            kms_data_key_reuse_period: String::new(),
        }];

        let filtered = filtered_queues(&queues, "my");
        assert_eq!(filtered.len(), 1);

        let filtered = filtered_queues(&queues, "MY");
        assert_eq!(filtered.len(), 1);
    }

    #[test]
    fn test_pagination_page_size() {
        let state = State::new();
        assert_eq!(state.queues.page_size.value(), 50);
    }

    #[test]
    fn test_state_initialization_has_no_made_up_policy() {
        let state = State::new();
        assert_eq!(state.policy_scroll, 0);
        assert_eq!(state.current_queue, None);
        assert!(state.queue().is_none());
    }

    #[test]
    fn test_policy_is_indented_for_reading() {
        assert_eq!(
            crate::ui::document::text(r#"{"Version":"2012-10-17"}"#),
            "{\n  \"Version\": \"2012-10-17\"\n}"
        );
        assert_eq!(crate::ui::document::text(""), "");
        assert_eq!(crate::ui::document::text("not json"), "not json");
    }

    #[test]
    fn test_extract_region() {
        let url = "https://sqs.us-east-1.amazonaws.com/123456789012/MyQueue";
        assert_eq!(extract_region(url), "us-east-1");

        let url2 = "https://sqs.eu-west-2.amazonaws.com/987654321098/TestQueue";
        assert_eq!(extract_region(url2), "eu-west-2");
    }

    #[test]
    fn test_extract_account_id() {
        let url = "https://sqs.us-east-1.amazonaws.com/123456789012/MyQueue";
        assert_eq!(extract_account_id(url), "123456789012");

        let url2 = "https://sqs.eu-west-2.amazonaws.com/987654321098/TestQueue";
        assert_eq!(extract_account_id(url2), "987654321098");
    }

    #[test]
    fn test_timestamp_column_width() {
        use SqsColumn as Column;
        // Timestamps are 27 characters: "YYYY-MM-DD HH:MM:SS (UTC)"
        assert!(Column::Created.width() >= 27);
        assert!(Column::LastUpdated.width() >= 27);
    }

    #[test]
    fn test_message_retention_period_formatting() {
        // Test that 345600 seconds formats to days
        let seconds = 345600;
        let formatted = format_duration_seconds(seconds);
        // 345600 seconds = 4 days
        assert_eq!(formatted, "4d");
    }

    #[test]
    fn test_queue_detail_tab_navigation() {
        let tab = QueueDetailTab::QueuePolicies;
        assert_eq!(tab.next(), QueueDetailTab::Monitoring);
        assert_eq!(tab.prev(), QueueDetailTab::DeadLetterQueueRedriveTasks);

        let tab = QueueDetailTab::Monitoring;
        assert_eq!(tab.next(), QueueDetailTab::SnsSubscriptions);
        assert_eq!(tab.prev(), QueueDetailTab::QueuePolicies);

        let tab = QueueDetailTab::SnsSubscriptions;
        assert_eq!(tab.next(), QueueDetailTab::LambdaTriggers);
        assert_eq!(tab.prev(), QueueDetailTab::Monitoring);

        let tab = QueueDetailTab::LambdaTriggers;
        assert_eq!(tab.next(), QueueDetailTab::EventBridgePipes);
        assert_eq!(tab.prev(), QueueDetailTab::SnsSubscriptions);

        let tab = QueueDetailTab::EventBridgePipes;
        assert_eq!(tab.next(), QueueDetailTab::DeadLetterQueue);
        assert_eq!(tab.prev(), QueueDetailTab::LambdaTriggers);

        let tab = QueueDetailTab::DeadLetterQueue;
        assert_eq!(tab.next(), QueueDetailTab::Tagging);
        assert_eq!(tab.prev(), QueueDetailTab::EventBridgePipes);

        let tab = QueueDetailTab::Tagging;
        assert_eq!(tab.next(), QueueDetailTab::Encryption);
        assert_eq!(tab.prev(), QueueDetailTab::DeadLetterQueue);

        let tab = QueueDetailTab::Encryption;
        assert_eq!(tab.next(), QueueDetailTab::DeadLetterQueueRedriveTasks);
        assert_eq!(tab.prev(), QueueDetailTab::Tagging);

        let tab = QueueDetailTab::DeadLetterQueueRedriveTasks;
        assert_eq!(tab.next(), QueueDetailTab::QueuePolicies);
        assert_eq!(tab.prev(), QueueDetailTab::Encryption);

        let tab = QueueDetailTab::QueuePolicies;
        assert_eq!(tab.prev(), QueueDetailTab::DeadLetterQueueRedriveTasks);
    }

    #[test]
    fn test_queue_detail_tab_all() {
        let tabs = QueueDetailTab::all();
        assert_eq!(tabs.len(), 9);
        assert_eq!(tabs[0], QueueDetailTab::QueuePolicies);
        assert_eq!(tabs[1], QueueDetailTab::Monitoring);
        assert_eq!(tabs[2], QueueDetailTab::SnsSubscriptions);
        assert_eq!(tabs[3], QueueDetailTab::LambdaTriggers);
        assert_eq!(tabs[4], QueueDetailTab::EventBridgePipes);
        assert_eq!(tabs[5], QueueDetailTab::DeadLetterQueue);
        assert_eq!(tabs[6], QueueDetailTab::Tagging);
        assert_eq!(tabs[7], QueueDetailTab::Encryption);
        assert_eq!(tabs[8], QueueDetailTab::DeadLetterQueueRedriveTasks);
    }

    #[test]
    fn test_queue_detail_tab_names() {
        assert_eq!(QueueDetailTab::QueuePolicies.name(), "Queue policies");
        assert_eq!(QueueDetailTab::SnsSubscriptions.name(), "SNS subscriptions");
        assert_eq!(QueueDetailTab::LambdaTriggers.name(), "Lambda triggers");
        assert_eq!(QueueDetailTab::EventBridgePipes.name(), "EventBridge Pipes");
        assert_eq!(QueueDetailTab::Tagging.name(), "Tagging");
        assert_eq!(QueueDetailTab::DeadLetterQueue.name(), "Dead-letter queue");
    }

    #[test]
    fn test_trigger_column_all() {
        assert_eq!(TriggerColumn::all().len(), 4);
    }

    #[test]
    fn test_trigger_column_ids() {
        let ids = TriggerColumn::ids();
        assert_eq!(ids.len(), 4);
        assert!(ids.contains(&"column.sqs.trigger.uuid"));
        assert!(ids.contains(&"column.sqs.trigger.arn"));
        assert!(ids.contains(&"column.sqs.trigger.status"));
        assert!(ids.contains(&"column.sqs.trigger.last_modified"));
    }

    #[test]
    fn test_trigger_column_from_id() {
        assert_eq!(
            TriggerColumn::from_id("column.sqs.trigger.uuid"),
            Some(TriggerColumn::Uuid)
        );
        assert_eq!(
            TriggerColumn::from_id("column.sqs.trigger.arn"),
            Some(TriggerColumn::Arn)
        );
        assert_eq!(
            TriggerColumn::from_id("column.sqs.trigger.status"),
            Some(TriggerColumn::Status)
        );
        assert_eq!(
            TriggerColumn::from_id("column.sqs.trigger.last_modified"),
            Some(TriggerColumn::LastModified)
        );
        assert_eq!(TriggerColumn::from_id("invalid"), None);
    }

    #[test]
    fn test_trigger_status_rendering() {
        use Column;

        let trigger = LambdaTrigger {
            uuid: "test-uuid".to_string(),
            arn: "arn:aws:lambda:us-east-1:123456789012:function:test".to_string(),
            status: "Enabled".to_string(),
            last_modified: "1609459200".to_string(),
        };

        let (text, style) = TriggerColumn::Status.render(&trigger);
        assert_eq!(text, "✅ Enabled");
        assert_eq!(style.fg, Some(ratatui::style::Color::Green));
    }

    #[test]
    fn test_trigger_timestamp_rendering() {
        use Column;

        let trigger = LambdaTrigger {
            uuid: "test-uuid".to_string(),
            arn: "arn:aws:lambda:us-east-1:123456789012:function:test".to_string(),
            status: "Enabled".to_string(),
            last_modified: "1609459200".to_string(),
        };

        let (text, _) = TriggerColumn::LastModified.render(&trigger);
        assert!(text.contains("2021-01-01"));
        assert!(text.contains("(UTC)"));
    }

    #[test]
    fn test_state_initializes_trigger_columns() {
        let state = State::new();
        assert_eq!(state.trigger_column_ids.len(), 4);
        assert_eq!(state.trigger_visible_column_ids.len(), 4);
        assert_eq!(state.trigger_column_ids, state.trigger_visible_column_ids);
    }

    #[test]
    fn test_trigger_state_has_filter() {
        let mut state = State::new();
        state.detail_tab = QueueDetailTab::LambdaTriggers;
        state.triggers.filter = "test-filter".to_string();

        // Verify filter is set
        assert_eq!(state.triggers.filter, "test-filter");
        assert_eq!(state.detail_tab, QueueDetailTab::LambdaTriggers);
    }

    #[test]
    fn test_trigger_filtering() {
        let triggers = [
            LambdaTrigger {
                uuid: "uuid-123".to_string(),
                arn: "arn:aws:lambda:us-east-1:123:function:test1".to_string(),
                status: "Enabled".to_string(),
                last_modified: "1609459200".to_string(),
            },
            LambdaTrigger {
                uuid: "uuid-456".to_string(),
                arn: "arn:aws:lambda:us-east-1:123:function:test2".to_string(),
                status: "Enabled".to_string(),
                last_modified: "1609459200".to_string(),
            },
        ];

        // Filter by UUID
        let filtered: Vec<_> = triggers.iter().filter(|t| t.uuid.contains("123")).collect();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].uuid, "uuid-123");

        // Filter by ARN
        let filtered: Vec<_> = triggers
            .iter()
            .filter(|t| t.arn.contains("test2"))
            .collect();
        assert_eq!(filtered.len(), 1);
        assert_eq!(
            filtered[0].arn,
            "arn:aws:lambda:us-east-1:123:function:test2"
        );
    }

    #[test]
    fn test_trigger_pagination() {
        let mut state = State::new();
        state.triggers.items = (0..10)
            .map(|i| LambdaTrigger {
                uuid: format!("uuid-{}", i),
                arn: format!("arn:aws:lambda:us-east-1:123:function:test{}", i),
                status: "Enabled".to_string(),
                last_modified: "1609459200".to_string(),
            })
            .collect();

        assert_eq!(state.triggers.items.len(), 10);
        assert_eq!(state.triggers.page_size.value(), 50); // Default page size
    }

    #[test]
    fn test_trigger_column_visibility() {
        let mut state = State::new();

        // All columns visible by default
        assert_eq!(state.trigger_visible_column_ids.len(), 4);

        // Remove a column
        state.trigger_visible_column_ids.remove(0);
        assert_eq!(state.trigger_visible_column_ids.len(), 3);

        // Add it back
        state
            .trigger_visible_column_ids
            .push(state.trigger_column_ids[0].clone());
        assert_eq!(state.trigger_visible_column_ids.len(), 4);
    }

    #[test]
    fn test_trigger_page_size_options() {
        let mut state = State::new();

        // Default is 50
        assert_eq!(state.triggers.page_size, PageSize::Fifty);

        // Can change to other sizes
        state.triggers.page_size = PageSize::Ten;
        assert_eq!(state.triggers.page_size.value(), 10);

        state.triggers.page_size = PageSize::TwentyFive;
        assert_eq!(state.triggers.page_size.value(), 25);

        state.triggers.page_size = PageSize::OneHundred;
        assert_eq!(state.triggers.page_size.value(), 100);
    }

    #[test]
    fn test_trigger_loading_state() {
        let mut state = State::new();

        // Initially not loading
        assert!(!state.triggers.loading);

        // Can set to loading
        state.triggers.loading = true;
        assert!(state.triggers.loading);

        // Can clear loading
        state.triggers.loading = false;
        assert!(!state.triggers.loading);
    }

    #[test]
    fn test_trigger_sort_by_last_modified() {
        let mut triggers = [
            LambdaTrigger {
                uuid: "uuid-2".to_string(),
                arn: "arn2".to_string(),
                status: "Enabled".to_string(),
                last_modified: "1609459300".to_string(), // Later
            },
            LambdaTrigger {
                uuid: "uuid-1".to_string(),
                arn: "arn1".to_string(),
                status: "Enabled".to_string(),
                last_modified: "1609459200".to_string(), // Earlier
            },
        ];

        // Sort ascending (oldest first)
        triggers.sort_by(|a, b| a.last_modified.cmp(&b.last_modified));

        assert_eq!(triggers[0].uuid, "uuid-1");
        assert_eq!(triggers[1].uuid, "uuid-2");
    }

    #[test]
    fn test_trigger_pagination_calculation() {
        let mut state = State::new();

        // Add 25 triggers
        state.triggers.items = (0..25)
            .map(|i| LambdaTrigger {
                uuid: format!("uuid-{}", i),
                arn: format!("arn{}", i),
                status: "Enabled".to_string(),
                last_modified: "1609459200".to_string(),
            })
            .collect();

        // With page size 10, should have 3 pages
        state.triggers.page_size = PageSize::Ten;
        let page_size = state.triggers.page_size.value();
        let total_pages = state.triggers.items.len().div_ceil(page_size);
        assert_eq!(total_pages, 3);

        // Page 0: items 0-9
        let current_page = 0;
        let start_idx = current_page * page_size;
        let end_idx = (start_idx + page_size).min(state.triggers.items.len());
        assert_eq!(start_idx, 0);
        assert_eq!(end_idx, 10);

        // Page 2: items 20-24
        let current_page = 2;
        let start_idx = current_page * page_size;
        let end_idx = (start_idx + page_size).min(state.triggers.items.len());
        assert_eq!(start_idx, 20);
        assert_eq!(end_idx, 25);
    }

    #[test]
    fn test_monitoring_metric_data_with_values() {
        let mut state = State::new();
        // Mock obfuscated metric data
        state.metric_data = vec![
            (1700000000, 0.0),
            (1700000060, 5.0),
            (1700000120, 10.0),
            (1700000180, 0.0),
        ];
        assert_eq!(state.metric_data.len(), 4);
        assert_eq!(state.metric_data[0], (1700000000, 0.0));
        assert_eq!(state.metric_data[1], (1700000060, 5.0));
    }

    #[test]
    fn test_monitoring_all_metrics_initialized() {
        let state = State::new();
        assert!(state.metric_data.is_empty());
        assert!(state.metric_data_delayed.is_empty());
        assert!(state.metric_data_not_visible.is_empty());
        assert!(state.metric_data_visible.is_empty());
        assert!(state.metric_data_empty_receives.is_empty());
        assert!(state.metric_data_messages_deleted.is_empty());
        assert!(state.metric_data_messages_received.is_empty());
        assert!(state.metric_data_messages_sent.is_empty());
        assert!(state.metric_data_sent_message_size.is_empty());
        assert_eq!(state.monitoring_scroll, 0);
    }

    #[test]
    fn test_monitoring_scroll_pages() {
        let mut state = State::new();
        assert_eq!(state.monitoring_scroll, 0);

        // Scroll to page 1
        state.monitoring_scroll = 1;
        assert_eq!(state.monitoring_scroll, 1);

        // Scroll to page 2
        state.monitoring_scroll = 2;
        assert_eq!(state.monitoring_scroll, 2);
    }

    #[test]
    fn test_monitoring_delayed_metrics() {
        let mut state = State::new();
        state.metric_data_delayed = vec![(1700000000, 1.0), (1700000060, 2.0)];
        assert_eq!(state.metric_data_delayed.len(), 2);
        assert_eq!(state.metric_data_delayed[0].1, 1.0);
    }

    #[test]
    fn test_monitoring_not_visible_metrics() {
        let mut state = State::new();
        state.metric_data_not_visible = vec![(1700000000, 3.0), (1700000060, 4.0)];
        assert_eq!(state.metric_data_not_visible.len(), 2);
        assert_eq!(state.metric_data_not_visible[1].1, 4.0);
    }

    #[test]
    fn test_monitoring_visible_metrics() {
        let mut state = State::new();
        state.metric_data_visible = vec![(1700000000, 5.0), (1700000060, 6.0)];
        assert_eq!(state.metric_data_visible.len(), 2);
        assert_eq!(state.metric_data_visible[0].1, 5.0);
    }

    #[test]
    fn test_monitoring_empty_receives_metrics() {
        let mut state = State::new();
        state.metric_data_empty_receives = vec![(1700000000, 10.0), (1700000060, 15.0)];
        assert_eq!(state.metric_data_empty_receives.len(), 2);
        assert_eq!(state.metric_data_empty_receives[0].1, 10.0);
    }

    #[test]
    fn test_monitoring_messages_deleted_metrics() {
        let mut state = State::new();
        state.metric_data_messages_deleted = vec![(1700000000, 20.0), (1700000060, 25.0)];
        assert_eq!(state.metric_data_messages_deleted.len(), 2);
        assert_eq!(state.metric_data_messages_deleted[0].1, 20.0);
    }

    #[test]
    fn test_monitoring_messages_received_metrics() {
        let mut state = State::new();
        state.metric_data_messages_received = vec![(1700000000, 30.0), (1700000060, 35.0)];
        assert_eq!(state.metric_data_messages_received.len(), 2);
        assert_eq!(state.metric_data_messages_received[0].1, 30.0);
    }

    #[test]
    fn test_monitoring_messages_sent_metrics() {
        let mut state = State::new();
        state.metric_data_messages_sent = vec![(1700000000, 40.0), (1700000060, 45.0)];
        assert_eq!(state.metric_data_messages_sent.len(), 2);
        assert_eq!(state.metric_data_messages_sent[0].1, 40.0);
    }

    #[test]
    fn test_monitoring_sent_message_size_metrics() {
        let mut state = State::new();
        state.metric_data_sent_message_size = vec![(1700000000, 1024.0), (1700000060, 2048.0)];
        assert_eq!(state.metric_data_sent_message_size.len(), 2);
        assert_eq!(state.metric_data_sent_message_size[0].1, 1024.0);
    }

    #[test]
    fn test_trigger_expand_collapse() {
        let mut state = State::new();

        // Initially no item expanded
        assert_eq!(state.triggers.expanded_item, None);

        // Expand item 0
        state.triggers.expanded_item = Some(0);
        assert_eq!(state.triggers.expanded_item, Some(0));

        // Collapse (set to None)
        state.triggers.expanded_item = None;
        assert_eq!(state.triggers.expanded_item, None);
    }

    #[test]
    fn test_trigger_filter_visibility() {
        let mut state = State::new();

        // Filter starts empty
        assert!(state.triggers.filter.is_empty());

        // Can set filter
        state.triggers.filter = "test".to_string();
        assert_eq!(state.triggers.filter, "test");

        // Can clear filter
        state.triggers.filter.clear();
        assert!(state.triggers.filter.is_empty());
    }

    #[test]
    fn test_pipe_column_ids_have_correct_prefix() {
        for col in PipeColumn::all() {
            assert!(
                col.id().starts_with("column.sqs.pipe."),
                "PipeColumn ID '{}' should start with 'column.sqs.pipe.'",
                col.id()
            );
        }
    }

    #[test]
    fn test_tags_sorted_by_value() {
        let mut state = State::new();
        state.tags.items = vec![
            QueueTag {
                key: "env".to_string(),
                value: "prod".to_string(),
            },
            QueueTag {
                key: "team".to_string(),
                value: "backend".to_string(),
            },
            QueueTag {
                key: "app".to_string(),
                value: "api".to_string(),
            },
        ]
        .into();

        let mut sorted = state.tags.items.clone();
        sorted.sort_by(|a, b| a.value.cmp(&b.value));

        assert_eq!(sorted[0].value, "api");
        assert_eq!(sorted[1].value, "backend");
        assert_eq!(sorted[2].value, "prod");
    }

    #[test]
    fn test_tags_initialization() {
        let state = State::new();
        assert_eq!(state.tags.items.len(), 0);
        assert_eq!(state.tag_column_ids.len(), 2);
        assert_eq!(state.tag_visible_column_ids.len(), 2);
    }

    #[test]
    fn test_queue_tag_structure() {
        let tag = QueueTag {
            key: "Environment".to_string(),
            value: "Production".to_string(),
        };
        assert_eq!(tag.key, "Environment");
        assert_eq!(tag.value, "Production");
    }

    #[test]
    fn test_tags_table_state() {
        let mut state = State::new();
        state.tags.items = vec![
            QueueTag {
                key: "Env".to_string(),
                value: "prod".to_string(),
            },
            QueueTag {
                key: "Team".to_string(),
                value: "backend".to_string(),
            },
        ]
        .into();
        assert_eq!(state.tags.items.len(), 2);
        assert_eq!(state.tags.selected, 0);
        assert_eq!(state.tags.filter, "");
    }

    #[test]
    fn test_tags_filtering() {
        let tags = [
            QueueTag {
                key: "Environment".to_string(),
                value: "production".to_string(),
            },
            QueueTag {
                key: "Team".to_string(),
                value: "backend".to_string(),
            },
            QueueTag {
                key: "Project".to_string(),
                value: "api".to_string(),
            },
        ];

        // Test filtering by key
        let filtered: Vec<_> = tags
            .iter()
            .filter(|t| t.key.to_lowercase().contains("env"))
            .collect();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].key, "Environment");

        // Test filtering by value
        let filtered: Vec<_> = tags
            .iter()
            .filter(|t| t.value.to_lowercase().contains("back"))
            .collect();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].value, "backend");
    }

    #[test]
    fn test_tags_column_ids() {
        let ids = TagColumn::ids();
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[0], "column.sqs.tag.key");
        assert_eq!(ids[1], "column.sqs.tag.value");
    }

    #[test]
    fn test_tags_column_from_id() {
        assert!(TagColumn::from_id("column.sqs.tag.key").is_some());
        assert!(TagColumn::from_id("column.sqs.tag.value").is_some());
        assert!(TagColumn::from_id("invalid").is_none());
    }

    #[test]
    fn test_subscriptions_initialization() {
        let state = State::new();
        assert_eq!(state.subscriptions.items.len(), 0);
        assert_eq!(state.subscription_column_ids.len(), 2);
        assert_eq!(state.subscription_visible_column_ids.len(), 2);
        assert_eq!(state.subscription_region_filter, "");
    }

    #[test]
    fn test_subscription_column_ids() {
        let ids = SubscriptionColumn::ids();
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[0], "column.sqs.subscription.subscription_arn");
        assert_eq!(ids[1], "column.sqs.subscription.topic_arn");
    }

    #[test]
    fn test_subscription_column_from_id() {
        assert!(SubscriptionColumn::from_id("column.sqs.subscription.subscription_arn").is_some());
        assert!(SubscriptionColumn::from_id("column.sqs.subscription.topic_arn").is_some());
        assert!(SubscriptionColumn::from_id("invalid").is_none());
    }

    #[test]
    fn test_subscription_region_filter_default() {
        let state = State::new();
        // Default is empty string, which means use current region
        assert_eq!(state.subscription_region_filter, "");
    }

    #[test]
    fn test_subscription_region_filter_display() {
        let mut state = State::new();

        // When empty, should show current region
        assert_eq!(state.subscription_region_filter, "");

        // When set, should show selected region
        state.subscription_region_filter = "us-west-2".to_string();
        assert_eq!(state.subscription_region_filter, "us-west-2");
    }

    #[test]
    fn test_subscription_region_selected_index() {
        let state = State::new();
        assert_eq!(state.subscription_region_selected, 0);
    }

    #[test]
    fn test_encryption_tab_in_all() {
        let tabs = QueueDetailTab::all();
        assert!(tabs.contains(&QueueDetailTab::Encryption));
    }

    #[test]
    fn test_encryption_tab_name() {
        assert_eq!(QueueDetailTab::Encryption.name(), "Encryption");
    }

    #[test]
    fn test_encryption_tab_order() {
        let tabs = QueueDetailTab::all();
        let dlq_idx = tabs
            .iter()
            .position(|t| *t == QueueDetailTab::DeadLetterQueue)
            .unwrap();
        let tagging_idx = tabs
            .iter()
            .position(|t| *t == QueueDetailTab::Tagging)
            .unwrap();
        let encryption_idx = tabs
            .iter()
            .position(|t| *t == QueueDetailTab::Encryption)
            .unwrap();

        // Encryption should be after Tagging and DeadLetterQueue should be before Tagging
        assert!(dlq_idx < tagging_idx);
        assert!(encryption_idx > tagging_idx);
    }

    #[test]
    fn test_dlq_redrive_tasks_tab_in_all() {
        let tabs = QueueDetailTab::all();
        assert!(tabs.contains(&QueueDetailTab::DeadLetterQueueRedriveTasks));
    }

    #[test]
    fn test_dlq_redrive_tasks_tab_name() {
        assert_eq!(
            QueueDetailTab::DeadLetterQueueRedriveTasks.name(),
            "Dead-letter queue redrive tasks"
        );
    }

    #[test]
    fn test_dlq_redrive_tasks_tab_order() {
        let tabs = QueueDetailTab::all();
        let encryption_idx = tabs
            .iter()
            .position(|t| *t == QueueDetailTab::Encryption)
            .unwrap();
        let redrive_idx = tabs
            .iter()
            .position(|t| *t == QueueDetailTab::DeadLetterQueueRedriveTasks)
            .unwrap();

        // DeadLetterQueueRedriveTasks should be after Encryption (last tab)
        assert!(redrive_idx > encryption_idx);
        assert_eq!(redrive_idx, tabs.len() - 1);
    }

    #[test]
    fn test_tab_strip_matches_enum_order() {
        // This test ensures the hardcoded tab strip in render_queue_detail matches QueueDetailTab::all()
        let all_tabs = QueueDetailTab::all();
        assert_eq!(all_tabs.len(), 9);

        // Verify order matches
        assert_eq!(all_tabs[0], QueueDetailTab::QueuePolicies);
        assert_eq!(all_tabs[1], QueueDetailTab::Monitoring);
        assert_eq!(all_tabs[2], QueueDetailTab::SnsSubscriptions);
        assert_eq!(all_tabs[3], QueueDetailTab::LambdaTriggers);
        assert_eq!(all_tabs[4], QueueDetailTab::EventBridgePipes);
        assert_eq!(all_tabs[5], QueueDetailTab::DeadLetterQueue);
        assert_eq!(all_tabs[6], QueueDetailTab::Tagging);
        assert_eq!(all_tabs[7], QueueDetailTab::Encryption);
        assert_eq!(all_tabs[8], QueueDetailTab::DeadLetterQueueRedriveTasks);
    }

    #[test]
    fn test_monitoring_tab_in_all() {
        let all_tabs = QueueDetailTab::all();
        assert!(all_tabs.contains(&QueueDetailTab::Monitoring));
    }

    #[test]
    fn test_monitoring_tab_name() {
        assert_eq!(QueueDetailTab::Monitoring.name(), "Monitoring");
    }

    #[test]
    fn test_monitoring_tab_order() {
        let all_tabs = QueueDetailTab::all();
        let monitoring_index = all_tabs
            .iter()
            .position(|t| *t == QueueDetailTab::Monitoring)
            .unwrap();
        assert_eq!(monitoring_index, 1); // Should be second, after QueuePolicies
    }

    #[test]
    fn test_rounded_block_used_for_details_pane() {
        // Verify rounded_block helper creates proper bordered block
        let block = titled_block("Details");
        let area = Rect::new(0, 0, 80, 10);
        let inner = block.inner(area);
        assert_eq!(inner.width, 78); // 2 less for borders
        assert_eq!(inner.height, 8); // 2 less for borders
    }
}
