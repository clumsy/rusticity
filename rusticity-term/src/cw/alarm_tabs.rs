//! The tabs of an entered alarm: Details (the page itself), History
//! (DescribeAlarmHistory) and Tags (ListTagsForResource). Each of the last
//! two is one read of its own, made when its tab is on screen and again on
//! Ctrl+R; a failed read shows its error on the tab and leaves the page.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    common::CyclicEnum,
    elb::DetailRead,
    keymap::{Action, Mode},
    spec_table::{self, Spec, Table, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{AlarmHistoryItem, AlarmsClient};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(30);

/// The console tabs of an alarm page that Rusticity reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Details,
    History,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Details, Self::History, Self::Tags];
}

impl Tab {
    pub fn name(self) -> &'static str {
        match self {
            Tab::Details => "Details",
            Tab::History => "History",
            Tab::Tags => "Tags",
        }
    }
}

/// The History columns, in console order.
pub(crate) const HISTORY_COLUMNS: Spec<AlarmHistoryItem> = &[
    ("Date", |i| i.timestamp.clone()),
    ("Type", |i| crate::ui::words::camel(&i.item_type)),
    ("Description", |i| i.summary.clone()),
    ("Contributor", |i| i.contributor.clone()),
    ("Data", |i| i.data.clone()),
];

/// The Tags columns.
pub(crate) const TAG_COLUMNS: Spec<(String, String)> =
    &[("Key", |t| t.0.clone()), ("Value", |t| t.1.clone())];

/// The tab on screen, its two tables and their reads.
pub struct State {
    pub tab: Tab,
    pub(crate) history: Table<AlarmHistoryItem>,
    pub(crate) tags: Table<(String, String)>,
    history_read: Option<DetailRead<Vec<AlarmHistoryItem>>>,
    tags_read: Option<DetailRead<Vec<(String, String)>>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            tab: Tab::Details,
            history: Table::new(HISTORY_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
            history_read: None,
            tags_read: None,
        }
    }
}

impl State {
    /// Back on Details with nothing read: no alarm outlives its page.
    pub(crate) fn clear(&mut self) {
        self.tab = Tab::Details;
        self.history_read = None;
        self.tags_read = None;
        self.history.clear();
        self.tags.clear();
    }
}

/// An alarm page is on screen.
fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::CloudWatchAlarms
        && app.alarms_state.current_alarm.is_some()
}

/// Tab and Shift+Tab move between the tabs; Ctrl+R reads the tab again; the
/// keys of a table tab are the shared ones. Esc and the global keys are the
/// page's.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) || !matches!(app.mode, Mode::Normal | Mode::FilterInput) {
        return false;
    }
    let tab = app.alarms_state.tabs.tab;
    if app.mode == Mode::Normal {
        match action {
            Action::NextDetailTab | Action::PrevDetailTab => {
                let tabs = &mut app.alarms_state.tabs;
                tabs.tab = if *action == Action::NextDetailTab {
                    tabs.tab.next()
                } else {
                    tabs.tab.prev()
                };
                return true;
            }
            Action::Refresh if tab != Tab::Details => {
                let tabs = &mut app.alarms_state.tabs;
                tabs.history_read = None;
                tabs.tags_read = None;
                return true;
            }
            Action::GoBack | Action::Select | Action::OpenColumnSelector => return false,
            _ if crate::elb::global(action) => return false,
            _ => {}
        }
    }
    if tab == Tab::Details {
        return false;
    }
    let (state, keys) = crate::elb::keys!(app, alarms_state, None);
    if tab == Tab::History {
        spec_table::input(&mut state.tabs.history, keys, action)
    } else {
        spec_table::input(&mut state.tabs.tags, keys, action)
    }
}

/// Drive the read of the tab on screen; called for the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    let tab = app.alarms_state.tabs.tab;
    let name = app.alarms_state.current_alarm.clone();
    let (Some(name), true) = (name, active(app) && tab != Tab::Details) else {
        let on_page = active(app);
        let tabs = &mut app.alarms_state.tabs;
        let held = tabs.history_read.is_some() || tabs.tags_read.is_some();
        tabs.history_read = None;
        tabs.tags_read = None;
        tabs.history.clear();
        tabs.tags.clear();
        if !on_page {
            tabs.tab = Tab::Details;
        }
        return held;
    };
    let config = app.aws.config.clone();
    if tab == Tab::History {
        let scope = ReadScope::from_app(app, format!("cw:alarm-history:{name}"));
        let tabs = &mut app.alarms_state.tabs;
        let mut changed = false;
        if !tabs
            .history_read
            .as_ref()
            .is_some_and(|read| read.matches_scope(&scope))
        {
            tabs.history.clear();
            tabs.history_read = Some(DetailRead::requested(scope.clone()));
            changed = true;
        }
        let read = tabs.history_read.as_mut().unwrap();
        let (moved, arrived) = read
            .drive(&scope, "Alarm history read failed", move || async move {
                match tokio::time::timeout(TIMEOUT, AlarmsClient::new(config).alarm_history(&name))
                    .await
                {
                    Ok(result) => result.map(Box::new).map_err(|e| format!("{e:#}")),
                    Err(_) => Err(format!(
                        "Alarm history read timed out after {}s",
                        TIMEOUT.as_secs()
                    )),
                }
            })
            .await;
        if arrived {
            tabs.history.clear();
            if let Some(rows) = read.detail() {
                tabs.history.rows.items = rows.clone().into();
            }
        }
        changed | moved
    } else {
        let arn = app
            .alarms_state
            .table
            .items
            .iter()
            .find(|alarm| alarm.name == name)
            .map(|alarm| alarm.alarm_arn.clone())
            .unwrap_or_default();
        let scope = ReadScope::from_app(app, format!("cw:alarm-tags:{name}"));
        let tabs = &mut app.alarms_state.tabs;
        let mut changed = false;
        if !tabs
            .tags_read
            .as_ref()
            .is_some_and(|read| read.matches_scope(&scope))
        {
            tabs.tags.clear();
            tabs.tags_read = Some(DetailRead::requested(scope.clone()));
            changed = true;
        }
        let read = tabs.tags_read.as_mut().unwrap();
        let (moved, arrived) = read
            .drive(&scope, "Alarm tags read failed", move || async move {
                if arn.is_empty() {
                    return Err("The alarm's ARN was not returned".to_string());
                }
                match tokio::time::timeout(TIMEOUT, AlarmsClient::new(config).alarm_tags(&arn))
                    .await
                {
                    Ok(result) => result.map(Box::new).map_err(|e| format!("{e:#}")),
                    Err(_) => Err(format!(
                        "Alarm tags read timed out after {}s",
                        TIMEOUT.as_secs()
                    )),
                }
            })
            .await;
        if arrived {
            tabs.tags.clear();
            if let Some(rows) = read.detail() {
                tabs.tags.rows.items = rows.clone().into();
            }
        }
        changed | moved
    }
}

/// The History or Tags tab on screen: its filter bar and table, or its read.
pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let tabs = &app.alarms_state.tabs;
    let style = |_: &str| Style::default();
    if tabs.tab == Tab::History {
        let (status, error) = status(tabs.history_read.as_ref());
        spec_table::render(
            frame,
            app,
            &tabs.history,
            Texts {
                title: "History",
                placeholder: "Filter history",
                no_items: "This alarm has no history.",
            },
            status,
            error,
            style,
            area,
        );
    } else {
        let (status, error) = status(tabs.tags_read.as_ref());
        spec_table::render(
            frame,
            app,
            &tabs.tags,
            Texts {
                title: "Tags",
                placeholder: "Filter tags",
                no_items: "No tags are associated with this alarm.",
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
