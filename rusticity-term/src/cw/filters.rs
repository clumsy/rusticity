//! The Metric filters and Subscription filters tabs of an entered log group.
//! Each tab is one read of its own (DescribeMetricFilters,
//! DescribeSubscriptionFilters) on the spec table every newer page shares,
//! made when the tab is on screen and again on Ctrl+R. A failed read shows
//! its error on the tab and leaves the rest of the page.
use crate::{
    app::{App, Service, ViewMode},
    async_read::{ReadScope, ReadStatus},
    elb::DetailRead,
    keymap::{Action, Mode},
    spec_table::{self, Spec, Table, Texts},
    ui::cw::logs::DetailTab,
};
use ratatui::prelude::*;
use rusticity_core::{CloudWatchClient, MetricFilter, SubscriptionFilter};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(30);

fn time(value: Option<chrono::DateTime<chrono::Utc>>) -> String {
    value
        .map(|t| crate::common::format_timestamp(&t))
        .unwrap_or_default()
}

/// The Metric filters columns, in console order.
pub(crate) const METRIC_COLUMNS: Spec<MetricFilter> = &[
    ("Filter name", |f| f.name.clone()),
    ("Filter pattern", |f| f.pattern.clone()),
    ("Metric namespace", |f| f.metric_namespace.clone()),
    ("Metric name", |f| f.metric_name.clone()),
    ("Metric value", |f| f.metric_value.clone()),
    ("Default value", |f| {
        f.default_value.clone().unwrap_or_default()
    }),
    ("Unit", |f| crate::ui::words::sentence(&f.unit)),
    ("Dimensions", |f| f.dimensions.clone()),
    ("Creation time", |f| time(f.created)),
];

/// The Subscription filters columns, in console order.
pub(crate) const SUBSCRIPTION_COLUMNS: Spec<SubscriptionFilter> = &[
    ("Filter name", |f| f.name.clone()),
    ("Destination ARN", |f| f.destination_arn.clone()),
    ("Role ARN", |f| f.role_arn.clone()),
    ("Filter pattern", |f| f.pattern.clone()),
    ("Distribution", |f| crate::ui::words::camel(&f.distribution)),
    ("Creation time", |f| time(f.created)),
];

/// The two tables and their reads, in the state of the log groups page.
pub struct State {
    pub(crate) metric: Table<MetricFilter>,
    pub(crate) subscription: Table<SubscriptionFilter>,
    metric_read: Option<DetailRead<Vec<MetricFilter>>>,
    subscription_read: Option<DetailRead<Vec<SubscriptionFilter>>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            metric: Table::new(METRIC_COLUMNS),
            subscription: Table::new(SUBSCRIPTION_COLUMNS),
            metric_read: None,
            subscription_read: None,
        }
    }
}

impl State {
    /// Nothing read, nothing shown: no entered group outlives its page.
    pub(crate) fn clear(&mut self) {
        self.metric_read = None;
        self.subscription_read = None;
        self.metric.clear();
        self.subscription.clear();
    }
}

/// A filters tab of an entered log group is on screen.
fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::CloudWatchLogGroups
        && app.view_mode == ViewMode::Detail
        && matches!(
            app.log_groups_state.detail_tab,
            DetailTab::MetricFilters | DetailTab::SubscriptionFilters
        )
}

/// The table of the filters tab on screen, for preferences and sort.
pub(crate) fn table(app: &App) -> Option<&dyn spec_table::AnyTable> {
    if !active(app) {
        return None;
    }
    let filters = &app.log_groups_state.filters;
    Some(
        if app.log_groups_state.detail_tab == DetailTab::MetricFilters {
            &filters.metric as &dyn spec_table::AnyTable
        } else {
            &filters.subscription
        },
    )
}

pub(crate) fn table_mut(app: &mut App) -> Option<&mut dyn spec_table::AnyTable> {
    if !active(app) {
        return None;
    }
    let filters = &mut app.log_groups_state.filters;
    Some(
        if app.log_groups_state.detail_tab == DetailTab::MetricFilters {
            &mut filters.metric as &mut dyn spec_table::AnyTable
        } else {
            &mut filters.subscription
        },
    )
}

/// Ctrl+R reads the tab again; every key of the tab's table is the shared
/// one. Tab, Esc and the global keys are the page's.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) || !matches!(app.mode, Mode::Normal | Mode::FilterInput) {
        return false;
    }
    if app.mode == Mode::Normal {
        match action {
            Action::Refresh => {
                app.log_groups_state.filters.clear();
                return true;
            }
            Action::NextDetailTab
            | Action::PrevDetailTab
            | Action::GoBack
            | Action::Select
            | Action::OpenColumnSelector => return false,
            _ if crate::elb::global(action) => return false,
            _ => {}
        }
    }
    let metric = app.log_groups_state.detail_tab == DetailTab::MetricFilters;
    let (state, keys) = crate::elb::keys!(app, log_groups_state, None);
    let filters = &mut state.filters;
    if metric {
        spec_table::input(&mut filters.metric, keys, action)
    } else {
        spec_table::input(&mut filters.subscription, keys, action)
    }
}

/// Drive the read of the tab on screen; called for the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    if !active(app) {
        let filters = &mut app.log_groups_state.filters;
        let held = filters.metric_read.is_some() || filters.subscription_read.is_some();
        filters.clear();
        return held;
    }
    let Some(name) = crate::ui::cw::logs::selected_log_group(app).map(|g| g.name.clone()) else {
        return false;
    };
    let config = app.aws.config.clone();
    if app.log_groups_state.detail_tab == DetailTab::MetricFilters {
        let scope = ReadScope::from_app(app, format!("cw:metric-filters:{name}"));
        let filters = &mut app.log_groups_state.filters;
        let mut changed = false;
        if !filters
            .metric_read
            .as_ref()
            .is_some_and(|read| read.matches_scope(&scope))
        {
            filters.metric.clear();
            filters.metric_read = Some(DetailRead::requested(scope.clone()));
            changed = true;
        }
        let read = filters.metric_read.as_mut().unwrap();
        let (moved, arrived) = read
            .drive(&scope, "Metric filters read failed", move || async move {
                match tokio::time::timeout(
                    TIMEOUT,
                    CloudWatchClient::from_config(config).list_metric_filters(&name),
                )
                .await
                {
                    Ok(result) => result.map(Box::new).map_err(|e| format!("{e:#}")),
                    Err(_) => Err(format!(
                        "Metric filters read timed out after {}s",
                        TIMEOUT.as_secs()
                    )),
                }
            })
            .await;
        if arrived {
            filters.metric.clear();
            if let Some(rows) = read.detail() {
                filters.metric.rows.items = rows.clone().into();
            }
        }
        changed | moved
    } else {
        let scope = ReadScope::from_app(app, format!("cw:subscription-filters:{name}"));
        let filters = &mut app.log_groups_state.filters;
        let mut changed = false;
        if !filters
            .subscription_read
            .as_ref()
            .is_some_and(|read| read.matches_scope(&scope))
        {
            filters.subscription.clear();
            filters.subscription_read = Some(DetailRead::requested(scope.clone()));
            changed = true;
        }
        let read = filters.subscription_read.as_mut().unwrap();
        let (moved, arrived) = read
            .drive(
                &scope,
                "Subscription filters read failed",
                move || async move {
                    match tokio::time::timeout(
                        TIMEOUT,
                        CloudWatchClient::from_config(config).list_subscription_filters(&name),
                    )
                    .await
                    {
                        Ok(result) => result.map(Box::new).map_err(|e| format!("{e:#}")),
                        Err(_) => Err(format!(
                            "Subscription filters read timed out after {}s",
                            TIMEOUT.as_secs()
                        )),
                    }
                },
            )
            .await;
        if arrived {
            filters.subscription.clear();
            if let Some(rows) = read.detail() {
                filters.subscription.rows.items = rows.clone().into();
            }
        }
        changed | moved
    }
}

/// The tab on screen: its filter bar and table, or its read.
pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let filters = &app.log_groups_state.filters;
    let style = |_: &str| Style::default();
    if app.log_groups_state.detail_tab == DetailTab::MetricFilters {
        let (status, error) = status(filters.metric_read.as_ref());
        spec_table::render(
            frame,
            app,
            &filters.metric,
            Texts {
                title: "Metric filters",
                placeholder: "Filter metric filters",
                no_items: "This log group has no metric filters.",
            },
            status,
            error,
            style,
            area,
        );
    } else {
        let (status, error) = status(filters.subscription_read.as_ref());
        spec_table::render(
            frame,
            app,
            &filters.subscription,
            Texts {
                title: "Subscription filters",
                placeholder: "Filter subscription filters",
                no_items: "This log group has no subscription filters.",
            },
            status,
            error,
            style,
            area,
        );
    }
}

fn status<D: Send + 'static>(read: Option<&DetailRead<D>>) -> (ReadStatus, Option<&str>) {
    // Not requested yet: the next poll does, so show it loading.
    read.map_or(
        (
            ReadStatus::Loading {
                started: std::time::Instant::now(),
            },
            None,
        ),
        |read| (read.status(), read.error()),
    )
}

#[cfg(test)]
mod tests;
