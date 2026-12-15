//! The Logs Insights group search: matches among the groups read before at
//! once, then the groups that start with the text, read in the background.
//! No test makes an AWS request; finished reads are injected.
use super::*;
use crate::app::{InsightsFocus, ViewMode};
use crate::keymap::{Action, Mode};
use rusticity_core::LogGroup;

fn group(name: &str) -> LogGroup {
    LogGroup {
        name: name.into(),
        creation_time: None,
        stored_bytes: None,
        retention_days: None,
        log_class: None,
        arn: None,
        log_group_arn: None,
        deletion_protection_enabled: None,
        kms_key_id: None,
        metric_filter_count: None,
        ..Default::default()
    }
}

/// Insights with the group search focused and two groups read before.
fn app() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.current_service = Service::CloudWatchInsights;
    app.service_selected = true;
    app.view_mode = ViewMode::InsightsResults;
    app.mode = Mode::InsightsInput;
    app.insights_state.insights.insights_focus = InsightsFocus::LogGroupSearch;
    app.log_groups_state.log_groups.items =
        vec![group("/aws/lambda/web"), group("/ecs/Web-api")].into();
    app
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_action(Action::FilterInput(c));
    }
}

/// The read on the visible tab finishes with `result`.
async fn finish(app: &mut App, result: Result<Vec<String>, String>) -> bool {
    assert!(app
        .insights_state
        .insights
        .group_read
        .start(async move { result }));
    tokio::task::yield_now().await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(app).await
}

fn screen(app: &App) -> String {
    use ratatui::{backend::TestBackend, Terminal};
    let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

fn matches(app: &App) -> Vec<&str> {
    app.insights_state
        .insights
        .log_group_matches
        .iter()
        .map(String::as_str)
        .collect()
}

#[tokio::test]
async fn typing_shows_matches_at_once_then_joins_the_groups_that_start_with_it() {
    let mut app = app();
    type_text(&mut app, "web");
    assert_eq!(
        matches(&app),
        ["/aws/lambda/web", "/ecs/Web-api"],
        "the groups read before, in any case, at once"
    );
    assert!(app.insights_state.insights.show_dropdown);
    assert!(busy(&app), "and the groups that start with it are read");
    assert!(crate::tab_runtime::has_background_work(&app));
    assert!(screen(&app).contains("Reading log groups…"));

    assert!(finish(&mut app, Ok(vec!["web-1".into(), "web-2".into()])).await);
    assert_eq!(
        matches(&app),
        ["/aws/lambda/web", "/ecs/Web-api", "web-1", "web-2"],
        "joined, by name"
    );
    assert!(!busy(&app));
    assert!(!screen(&app).contains("Reading log groups…"));
}

#[tokio::test]
async fn a_group_read_before_and_again_shows_once_and_the_list_keeps_to_50() {
    let mut app = app();
    type_text(&mut app, "/");
    let names: Vec<String> = std::iter::once("/aws/lambda/web".to_string())
        .chain((0..60).map(|i| format!("/g{i:02}")))
        .collect();
    finish(&mut app, Ok(names)).await;
    let shown = matches(&app);
    assert_eq!(shown.len(), 50);
    assert_eq!(
        shown.iter().filter(|n| **n == "/aws/lambda/web").count(),
        1,
        "once"
    );
}

#[tokio::test]
async fn a_new_text_cancels_the_read_before_it() {
    let mut app = app();
    type_text(&mut app, "we");
    // The read for `we` never starts: `web` replaced it.
    type_text(&mut app, "b");
    finish(&mut app, Ok(vec!["web-1".into()])).await;
    assert!(matches(&app).contains(&"web-1"));

    // A result for a text no longer typed is dropped.
    let mut app = self::app();
    type_text(&mut app, "web");
    assert!(app
        .insights_state
        .insights
        .group_read
        .start(async { Ok(vec!["stale".to_string()]) }));
    app.insights_state.insights.log_group_search = "other".into();
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(!poll(&mut app).await);
    assert!(!matches(&app).contains(&"stale"));
}

#[tokio::test]
async fn clearing_the_text_hides_the_list_and_reads_nothing() {
    let mut app = app();
    type_text(&mut app, "w");
    app.handle_action(Action::FilterBackspace);
    assert!(app.insights_state.insights.log_group_search.is_empty());
    assert!(matches(&app).is_empty());
    assert!(!app.insights_state.insights.show_dropdown);
    assert!(!busy(&app));
}

#[tokio::test]
async fn opening_the_list_with_no_text_reads_the_first_groups() {
    let mut app = app();
    app.log_groups_state.log_groups.items.clear();
    app.handle_action(Action::Select);
    assert!(app.insights_state.insights.show_dropdown);
    assert!(matches(&app).is_empty(), "none read before");
    assert!(busy(&app));
    finish(&mut app, Ok(vec!["/a".into(), "/b".into()])).await;
    assert_eq!(matches(&app), ["/a", "/b"]);
    let text = screen(&app);
    assert!(text.contains("/a") && text.contains("/b"), "{text}");
}

#[tokio::test]
async fn a_failed_read_says_so_and_keeps_the_matches_read_before() {
    let mut app = app();
    type_text(&mut app, "web");
    finish(
        &mut app,
        Err("CloudWatch Logs DescribeLogGroups: AccessDeniedException".into()),
    )
    .await;
    assert_eq!(matches(&app), ["/aws/lambda/web", "/ecs/Web-api"]);
    let text = screen(&app);
    assert!(
        text.contains("Log groups read failed") && text.contains("AccessDenied"),
        "{text}"
    );
    type_text(&mut app, "-");
    assert!(
        app.insights_state.insights.group_error.is_none(),
        "until the text changes"
    );
}

#[tokio::test]
async fn only_the_visible_insights_tab_reads() {
    let mut app = app();
    type_text(&mut app, "web");
    app.current_service = Service::CloudWatchLogGroups;
    assert!(!busy(&app));
    assert!(!poll(&mut app).await, "nothing starts for another service");
    assert!(app.insights_state.insights.group_read.is_pending());
}
