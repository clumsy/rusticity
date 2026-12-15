use super::*;
use crate::keymap::handle_key;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

fn entered() -> Box<App> {
    let mut app = Box::new(App::new_without_client(
        "test".into(),
        Some("us-east-1".into()),
    ));
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.current_service = Service::CloudWatchLogGroups;
    app.view_mode = ViewMode::Detail;
    app.log_groups_state.log_groups.items = vec![rusticity_core::LogGroup {
        name: "/aws/app".into(),
        ..Default::default()
    }]
    .into();
    app
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn press(app: &mut App, code: KeyCode) {
    let action = handle_key(KeyEvent::new(code, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

#[test]
fn tab_walks_log_streams_metric_filters_subscription_filters_tags() {
    let mut app = entered();
    let mut seen = Vec::new();
    for _ in 0..4 {
        seen.push(app.log_groups_state.detail_tab);
        press(&mut app, KeyCode::Tab);
    }
    assert_eq!(
        seen,
        [
            DetailTab::LogStreams,
            DetailTab::MetricFilters,
            DetailTab::SubscriptionFilters,
            DetailTab::Tags
        ]
    );
}

#[test]
fn the_metric_filters_tab_shows_each_column_and_the_subscription_tab_its_own() {
    let mut app = entered();
    app.log_groups_state.detail_tab = DetailTab::MetricFilters;
    let scope = ReadScope::from_app(&app, "cw:metric-filters:/aws/app");
    app.log_groups_state.filters.metric_read = Some(DetailRead::ready(scope, Vec::new()));
    app.log_groups_state.filters.metric.rows.items = vec![MetricFilter {
        name: "errors".into(),
        pattern: "ERROR".into(),
        metric_namespace: "App".into(),
        metric_name: "Errors".into(),
        metric_value: "1".into(),
        unit: "Count".into(),
        ..Default::default()
    }]
    .into();
    let text = screen(&app);
    for cell in [
        "Metric filters",
        "errors",
        "ERROR",
        "App",
        "Errors",
        "Count",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    app.log_groups_state.detail_tab = DetailTab::SubscriptionFilters;
    let scope = ReadScope::from_app(&app, "cw:subscription-filters:/aws/app");
    app.log_groups_state.filters.subscription_read = Some(DetailRead::ready(scope, Vec::new()));
    app.log_groups_state.filters.subscription.rows.items = vec![SubscriptionFilter {
        name: "to-kinesis".into(),
        destination_arn: "arn:aws:kinesis:us-east-1:1:stream/s".into(),
        distribution: "ByLogStream".into(),
        ..Default::default()
    }]
    .into();
    let text = screen(&app);
    for cell in [
        "Subscription filters",
        "to-kinesis",
        "arn:aws:kinesis:us-east-1:1:stream/s",
        "By log stream",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
}

#[test]
fn a_failed_read_shows_its_error_on_the_tab_only() {
    let mut app = entered();
    app.log_groups_state.detail_tab = DetailTab::MetricFilters;
    let scope = ReadScope::from_app(&app, "cw:metric-filters:/aws/app");
    let mut read = DetailRead::requested(scope);
    read.cancel();
    app.log_groups_state.filters.metric_read = Some(read);
    let text = screen(&app);
    assert!(text.contains("Cancelled"), "{text}");
    assert!(
        text.contains("Log group details") || text.contains("/aws/app"),
        "{text}"
    );
}

#[test]
fn leaving_the_tab_drops_the_reads() {
    let mut app = entered();
    app.log_groups_state.filters.metric_read =
        Some(DetailRead::requested(ReadScope::from_app(&app, "x")));
    app.log_groups_state.detail_tab = DetailTab::LogStreams;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    assert!(runtime.block_on(poll(&mut app)));
    assert!(app.log_groups_state.filters.metric_read.is_none());
}

#[test]
fn preferences_and_sort_follow_the_filters_tab_on_screen() {
    let mut app = entered();
    app.log_groups_state.detail_tab = DetailTab::MetricFilters;
    let labels = |app: &App| {
        crate::preferences::bindings::model_for(app, Service::CloudWatchLogGroups)
            .columns()
            .map(|c| c.label.clone())
            .collect::<Vec<_>>()
    };
    let metric = labels(&app);
    assert!(
        metric.contains(&"Metric namespace".to_string()),
        "{metric:?}"
    );
    assert!(!metric.contains(&"Log stream".to_string()), "{metric:?}");
    assert!(crate::sort::tables::choose(
        &mut app,
        Service::CloudWatchLogGroups,
        "Filter name"
    ));
    app.log_groups_state.detail_tab = DetailTab::SubscriptionFilters;
    let sub = labels(&app);
    assert!(sub.contains(&"Destination ARN".to_string()), "{sub:?}");
    assert!(!sub.contains(&"Metric namespace".to_string()), "{sub:?}");
}
