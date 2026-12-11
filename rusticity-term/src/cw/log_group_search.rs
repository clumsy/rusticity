//! The log groups the Logs Insights group search offers. As the search text
//! changes, the groups read before whose names hold it, in any case, show at
//! once; then one DescribeLogGroups page of up to 50 groups whose names start
//! with it, in its case, is read in the background and joins them. Opening
//! the list with no text reads the first 50 groups. A new text cancels the
//! read before it, and a result is taken only for the text, tab and AWS
//! context it was read for. The read belongs to the visible Insights tab.
use crate::{
    app::{App, Service},
    async_read::ReadScope,
};
use rusticity_core::CloudWatchClient;
use std::time::Duration;

/// The most groups the list offers.
const LIMIT: usize = 50;
/// One DescribeLogGroups call; bounded so a hung read surfaces.
const TIMEOUT: Duration = Duration::from_secs(30);

fn scope(app: &App, text: &str) -> ReadScope {
    ReadScope::from_app(app, format!("cw:insights-log-groups:{text}"))
}

/// The search text changed: the matches among the groups read before, then
/// a read of the groups that start with it. No text: no list.
pub(crate) fn search_changed(app: &mut App) {
    let text = app.insights_state.insights.log_group_search.clone();
    let insights = &mut app.insights_state.insights;
    insights.group_error = None;
    if text.is_empty() {
        insights.log_group_matches.clear();
        insights.show_dropdown = false;
        insights.group_read.cancel();
        return;
    }
    let lower = text.to_lowercase();
    insights.log_group_matches = app
        .log_groups_state
        .log_groups
        .items
        .iter()
        .filter(|g| g.name.to_lowercase().contains(&lower))
        .take(LIMIT)
        .map(|g| g.name.clone())
        .collect();
    insights.show_dropdown = true;
    let scope = scope(app, &text);
    app.insights_state.insights.group_read.request(scope);
}

/// The list was opened with no text: read the first groups.
pub(crate) fn opened(app: &mut App) {
    if !app.insights_state.insights.log_group_search.is_empty() {
        return;
    }
    let scope = scope(app, "");
    let insights = &mut app.insights_state.insights;
    insights.group_error = None;
    insights.group_read.request(scope);
}

/// A read is queued or running on the visible Insights tab.
pub(crate) fn busy(app: &App) -> bool {
    app.current_service == Service::CloudWatchInsights
        && app.insights_state.insights.group_read.is_busy()
}

/// Start a queued read and take a finished one into the list; called once
/// for the visible tab.
pub(crate) async fn poll(app: &mut App) -> bool {
    if app.current_service != Service::CloudWatchInsights {
        return false;
    }
    let text = app.insights_state.insights.log_group_search.clone();
    let scope = scope(app, &text);
    let config = app.aws.config.clone();
    let read = &mut app.insights_state.insights.group_read;
    let mut changed = false;
    if read.is_pending() {
        changed = read.start(async move {
            let read = CloudWatchClient::from_config(config);
            match tokio::time::timeout(TIMEOUT, read.list_log_groups_page(&text, None)).await {
                Ok(Ok((groups, _))) => Ok(groups.into_iter().map(|g| g.name).collect()),
                Ok(Err(error)) => Err(format!("{error:#}")),
                Err(_) => Err(format!(
                    "Log groups read timed out after {}s",
                    TIMEOUT.as_secs()
                )),
            }
        });
    }
    let Some(result) = read.take_ready(&scope).await else {
        return changed;
    };
    let insights = &mut app.insights_state.insights;
    match result {
        Ok(names) => {
            let mut matches = std::mem::take(&mut insights.log_group_matches);
            matches.extend(names);
            matches.sort();
            matches.dedup();
            matches.truncate(LIMIT);
            insights.dropdown_selected = insights
                .dropdown_selected
                .min(matches.len().saturating_sub(1));
            insights.log_group_matches = matches;
        }
        Err(error) => {
            let message = error.into_message("Log groups read failed");
            insights.group_error = Some(
                message
                    .chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect(),
            );
        }
    }
    true
}

#[cfg(test)]
mod tests;
