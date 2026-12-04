//! The tabs of an entered SQS queue that need their own read (Monitoring,
//! SNS subscriptions, Lambda triggers, EventBridge Pipes, Tagging and
//! Dead-letter queue redrive tasks), each a background read owned by its
//! tab. Queue policies, Dead-letter queue and Encryption show the fresh list
//! row.
//!
//! Showing such a tab clears it and reads it; leaving the tab or the queue
//! drops the read with what it filled. Esc cancels a running read, Ctrl+R
//! reads the tab on screen again (the list rows stay), and a result is
//! accepted only for the queue, the tab (and the subscription Region) and
//! the AWS context it was requested for.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    elb::DetailRead,
    keymap::{Action, Mode},
    sqs::{EventBridgePipe, LambdaTrigger, QueueTag, SnsSubscription},
    ui::sqs::{QueueDetailTab, State},
};
use rusticity_core::{sqs::MessageMoveTask, SqsClient};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Metrics,
    /// SNS subscriptions in this Region.
    Subscriptions(String),
    Triggers,
    Pipes,
    Tags,
    RedriveTasks,
}

/// Every Monitoring chart series of a queue.
#[derive(Clone, Debug, Default)]
pub(crate) struct Metrics {
    age: Vec<(i64, f64)>,
    delayed: Vec<(i64, f64)>,
    not_visible: Vec<(i64, f64)>,
    visible: Vec<(i64, f64)>,
    empty_receives: Vec<(i64, f64)>,
    deleted: Vec<(i64, f64)>,
    received: Vec<(i64, f64)>,
    sent: Vec<(i64, f64)>,
    sent_size: Vec<(i64, f64)>,
}

/// What one tab read returned.
#[derive(Debug)]
pub(crate) enum TabData {
    Metrics(Box<Metrics>),
    Subscriptions(Vec<SnsSubscription>),
    Triggers(Vec<LambdaTrigger>),
    Pipes(Vec<EventBridgePipe>),
    Tags(Vec<QueueTag>),
    RedriveTasks(Vec<MessageMoveTask>),
}

/// The queue URL and the read of the tab on screen, if it has one.
fn shown(app: &App) -> Option<(String, Kind)> {
    let state = &app.sqs_state;
    let url = state.current_queue.clone()?;
    let kind = match state.detail_tab {
        QueueDetailTab::Monitoring => Kind::Metrics,
        QueueDetailTab::SnsSubscriptions => Kind::Subscriptions(subscription_region(app)),
        QueueDetailTab::LambdaTriggers => Kind::Triggers,
        QueueDetailTab::EventBridgePipes => Kind::Pipes,
        QueueDetailTab::Tagging => Kind::Tags,
        QueueDetailTab::DeadLetterQueueRedriveTasks => Kind::RedriveTasks,
        QueueDetailTab::QueuePolicies
        | QueueDetailTab::DeadLetterQueue
        | QueueDetailTab::Encryption => return None,
    };
    Some((url, kind))
}

/// The Region the SNS subscriptions tab lists: the one chosen in its
/// filter, else the queue Region.
pub(crate) fn subscription_region(app: &App) -> String {
    let chosen = &app.sqs_state.subscription_region_filter;
    if chosen.is_empty() {
        app.aws.config.region.clone()
    } else {
        chosen.clone()
    }
}

fn scope(app: &App, url: &str, kind: &Kind) -> ReadScope {
    ReadScope::from_app(app, format!("sqs:{url}:{kind:?}"))
}

pub fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::SqsQueues
        && app.sqs_state.current_queue.is_some()
}

/// Drop every tab read and what it filled.
fn clear(state: &mut State) {
    state.tab_read = None;
    state.triggers.items.clear();
    state.triggers.reset();
    state.pipes.items.clear();
    state.pipes.reset();
    state.tags.items.clear();
    state.tags.reset();
    state.subscriptions.items.clear();
    state.subscriptions.reset();
    state.redrive_tasks.clear();
    state.clear_metrics();
    state.monitoring_scroll = 0;
}

/// Clear the tab on screen and queue its read. Input-handler safe: the
/// tab changed, the page was entered, or what the read covers changed.
pub(crate) fn show(app: &mut App) {
    request(app);
}

fn request(app: &mut App) {
    clear(&mut app.sqs_state);
    if let Some((url, kind)) = shown(app) {
        let scope = scope(app, &url, &kind);
        app.sqs_state.tab_read = Some(DetailRead::requested(scope));
    }
}

/// Status of the read of the tab on screen, if it has one.
pub(crate) fn tab_status(app: &App) -> Option<ReadStatus> {
    read_status(&app.sqs_state)
}

/// [`tab_status`] from the queue state alone.
pub(crate) fn read_status(state: &State) -> Option<ReadStatus> {
    state.current_queue.as_ref()?;
    let has_read = !matches!(
        state.detail_tab,
        QueueDetailTab::QueuePolicies
            | QueueDetailTab::DeadLetterQueue
            | QueueDetailTab::Encryption
    );
    has_read.then(|| {
        state
            .tab_read
            .as_ref()
            .map_or(ReadStatus::Idle, DetailRead::status)
    })
}

pub(crate) fn tab_error(state: &State) -> Option<&str> {
    state.tab_read.as_ref()?.error()
}

/// Status bar label of the tab read.
pub(crate) fn label(app: &App) -> &'static str {
    match shown(app).map(|(_, kind)| kind) {
        Some(Kind::Metrics) => "metrics",
        Some(Kind::Subscriptions(_)) => "SNS subscriptions",
        Some(Kind::Triggers) => "Lambda triggers",
        Some(Kind::Pipes) => "EventBridge Pipes",
        Some(Kind::Tags) => "tags",
        Some(Kind::RedriveTasks) => "redrive tasks",
        None => "SQS queues",
    }
}

/// A Monitoring read is queued or running.
pub(crate) fn metrics_busy(state: &State) -> bool {
    state.detail_tab == QueueDetailTab::Monitoring
        && state.tab_read.as_ref().is_some_and(DetailRead::is_busy)
}

/// Esc cancels a running tab read; with nothing to cancel it goes back.
/// Ctrl+R reads the tab on screen again.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) || app.mode != Mode::Normal || shown(app).is_none() {
        return false;
    }
    match action {
        Action::GoBack => match app.sqs_state.tab_read.as_mut() {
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

/// Keep the read on the tab on screen and drive it; called for the owning
/// tab only.
pub async fn poll(app: &mut App) -> bool {
    let Some((url, kind)) = shown(app) else {
        // No tab read on screen: nothing it filled outlives it.
        if app.sqs_state.tab_read.is_some() {
            clear(&mut app.sqs_state);
            return true;
        }
        return false;
    };
    let scope = scope(app, &url, &kind);
    let mut changed = false;
    if !app
        .sqs_state
        .tab_read
        .as_ref()
        .is_some_and(|read| read.matches_scope(&scope))
    {
        // Another tab, queue or subscription Region, or the AWS context moved.
        request(app);
        changed = true;
    }
    let config = app.aws.config.clone();
    let read = app.sqs_state.tab_read.as_mut().unwrap();
    let (moved, arrived) = read
        .drive(&scope, "Queue read failed", move || async move {
            match tokio::time::timeout(TIMEOUT, read_tab(SqsClient::new(config), url, kind)).await {
                Ok(result) => result.map(Box::new).map_err(|e| format!("{e:#}")),
                Err(_) => Err(format!("Queue read timed out after {}s", TIMEOUT.as_secs())),
            }
        })
        .await;
    if arrived {
        fill(&mut app.sqs_state);
    }
    changed | moved
}

/// The queue name from its URL, as CloudWatch names the queue.
fn queue_name(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or(url)
}

async fn read_tab(client: SqsClient, url: String, kind: Kind) -> anyhow::Result<TabData> {
    Ok(match kind {
        Kind::Metrics => TabData::Metrics(Box::new(read_metrics(&client, queue_name(&url)).await?)),
        Kind::Subscriptions(region) => {
            let arn = client.get_queue_arn(&url).await?;
            let rows = client.list_queue_subscriptions(&arn, &region).await?;
            TabData::Subscriptions(
                rows.into_iter()
                    .map(|s| SnsSubscription {
                        subscription_arn: s.subscription_arn,
                        topic_arn: s.topic_arn,
                    })
                    .collect(),
            )
        }
        Kind::Triggers => {
            let arn = client.get_queue_arn(&url).await?;
            let mut rows: Vec<LambdaTrigger> = client
                .list_lambda_triggers(&arn)
                .await?
                .into_iter()
                .map(|t| LambdaTrigger {
                    uuid: t.uuid,
                    arn: t.arn,
                    status: t.status,
                    last_modified: t.last_modified,
                })
                .collect();
            // Oldest first, as the console lists them.
            rows.sort_by(|a, b| a.last_modified.cmp(&b.last_modified));
            TabData::Triggers(rows)
        }
        Kind::Pipes => {
            let arn = client.get_queue_arn(&url).await?;
            let mut rows: Vec<EventBridgePipe> = client
                .list_pipes(&arn)
                .await?
                .into_iter()
                .map(|p| EventBridgePipe {
                    name: p.name,
                    status: p.status,
                    target: p.target,
                    last_modified: p.last_modified,
                })
                .collect();
            rows.sort_by(|a, b| a.last_modified.cmp(&b.last_modified));
            TabData::Pipes(rows)
        }
        Kind::Tags => {
            let mut rows: Vec<QueueTag> = client
                .list_tags(&url)
                .await?
                .into_iter()
                .map(|t| QueueTag {
                    key: t.key,
                    value: t.value,
                })
                .collect();
            rows.sort_by(|a, b| a.value.cmp(&b.value));
            TabData::Tags(rows)
        }
        Kind::RedriveTasks => {
            let arn = client.get_queue_arn(&url).await?;
            TabData::RedriveTasks(client.list_message_move_tasks(&arn).await?)
        }
    })
}

async fn read_metrics(client: &SqsClient, name: &str) -> anyhow::Result<Metrics> {
    Ok(Metrics {
        age: client.get_queue_metrics(name).await?,
        delayed: client.get_queue_delayed_metrics(name).await?,
        not_visible: client.get_queue_not_visible_metrics(name).await?,
        visible: client.get_queue_visible_metrics(name).await?,
        empty_receives: client.get_queue_empty_receives_metrics(name).await?,
        deleted: client.get_queue_messages_deleted_metrics(name).await?,
        received: client.get_queue_messages_received_metrics(name).await?,
        sent: client.get_queue_messages_sent_metrics(name).await?,
        sent_size: client.get_queue_sent_message_size_metrics(name).await?,
    })
}

/// Put a fresh result where its tab shows it.
fn fill(state: &mut State) {
    let Some(data) = state.tab_read.as_ref().and_then(DetailRead::detail) else {
        return;
    };
    match data {
        TabData::Metrics(m) => {
            let m = (**m).clone();
            state.metric_data = m.age;
            state.metric_data_delayed = m.delayed;
            state.metric_data_not_visible = m.not_visible;
            state.metric_data_visible = m.visible;
            state.metric_data_empty_receives = m.empty_receives;
            state.metric_data_messages_deleted = m.deleted;
            state.metric_data_messages_received = m.received;
            state.metric_data_messages_sent = m.sent;
            state.metric_data_sent_message_size = m.sent_size;
        }
        TabData::Subscriptions(rows) => state.subscriptions.items = rows.clone().into(),
        TabData::Triggers(rows) => state.triggers.items = rows.clone().into(),
        TabData::Pipes(rows) => state.pipes.items = rows.clone().into(),
        TabData::Tags(rows) => state.tags.items = rows.clone().into(),
        TabData::RedriveTasks(rows) => state.redrive_tasks = rows.clone(),
    }
}

/// The tab on screen as a finished read returned `data`.
#[cfg(test)]
pub(crate) fn seed(app: &mut App, data: TabData) {
    let (url, kind) = shown(app).expect("a tab with a read");
    let scope = scope(app, &url, &kind);
    app.sqs_state.tab_read = Some(DetailRead::ready(scope, data));
    fill(&mut app.sqs_state);
}

#[cfg(test)]
mod tests;
