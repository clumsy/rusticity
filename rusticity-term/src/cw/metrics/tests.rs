//! App-level tests for CloudWatch › Metrics: registration, the console
//! columns, filter, fresh-only refresh and failure, a capped list, console
//! and CLI; then the metric page: Details, the Graph and Datapoints tabs
//! from the fresh read only, and a failed statistics read. No metric is a
//! finder target. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

fn cpu() -> Metric {
    Metric::new(
        "AWS/EC2",
        "CPUUtilization",
        vec![("InstanceId".into(), "i-1".into())],
    )
}

fn errors() -> Metric {
    Metric::new(
        "AWS/Lambda",
        "Errors",
        vec![("FunctionName".into(), "web".into())],
    )
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::CloudWatchMetrics;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.cw_metrics_state.list.rows.items = vec![errors(), cpu()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 60)).unwrap();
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

fn names(app: &App) -> Vec<String> {
    let list = &app.cw_metrics_state.list;
    list.filtered().iter().map(|m| m.name.clone()).collect()
}

#[test]
fn the_list_follows_dashboards_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("CloudWatch › Metrics"),
        at("CloudWatch › Dashboards") + 1
    );
    assert_eq!(Service::CloudWatchMetrics.name(), "CloudWatch › Metrics");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "cloudwatch › metrics".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::CloudWatchMetrics);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "CloudWatch > Metrics");
}

#[test]
fn metrics_show_namespace_name_and_dimensions_by_namespace() {
    let app = app();
    assert_eq!(app.cw_metrics_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["CPUUtilization", "Errors"], "by namespace");
    let text = screen(&app);
    assert!(
        text.contains("Metrics (2)") && text.contains("Namespace ↑"),
        "{text}"
    );
    for cell in [
        "AWS/EC2",
        "CPUUtilization",
        "InstanceId: i-1",
        "AWS/Lambda",
        "FunctionName: web",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(
        !text.contains(crate::ui::palette::DOT),
        "no cell is a state"
    );
}

#[test]
fn the_filter_matches_every_column() {
    let mut app = app();
    app.cw_metrics_state.list.rows.filter = "lambda".into();
    assert_eq!(names(&app), ["Errors"]);
    app.cw_metrics_state.list.rows.filter = "i-1".into();
    assert_eq!(names(&app), ["CPUUtilization"], "dimensions match too");
}

#[tokio::test]
async fn a_list_read_that_stops_at_its_cap_shows_a_plus_and_a_failed_read_no_rows() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.cw_metrics_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.cw_metrics_state;
    let what = "CloudWatch metrics read";
    let capped = async {
        Ok(Capped {
            rows: vec![errors(), cpu()],
            complete: false,
        })
    };
    state.drive_capped(&scope, what, capped).await;
    tokio::task::yield_now().await;
    state
        .drive_capped(&scope, what, std::future::pending())
        .await;
    assert!(screen(&app).contains("Metrics (2+)"), "{}", screen(&app));

    app.handle_action(Action::Refresh);
    let state = &mut app.cw_metrics_state;
    let denied = async { Err(anyhow::anyhow!("AccessDenied: cloudwatch:ListMetrics")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("cloudwatch:ListMetrics") && !text.contains("i-1"),
        "{text}"
    );
}

#[test]
fn ctrl_o_and_ctrl_y_follow_the_list_and_a_metric_is_no_finder_target() {
    let app = app();
    let url =
        "https://us-east-2.console.aws.amazon.com/cloudwatch/home?region=us-east-2#metricsV2:";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws cloudwatch list-metrics ") && line.contains("--region='us-east-2'"),
        "{line}"
    );
    assert!(crate::finder::related::selected(&app).is_none());
    assert!(!crate::bookmarks::available(&app));
    assert!(
        selected_arn(&app).is_none_or(|arn| arn.is_empty()),
        "a metric has no ARN to copy"
    );
}

/// Two periods of `cpu`, oldest first.
fn detail() -> MetricDetail {
    MetricDetail {
        metric: cpu(),
        points: Ok(vec![
            Point {
                time: 1_700_000_300,
                average: Some(5.0),
                minimum: Some(4.0),
                maximum: Some(6.0),
                sum: Some(10.0),
                samples: Some(2.0),
                unit: "Percent".into(),
            },
            Point {
                time: 1_700_000_600,
                average: Some(2.25),
                minimum: Some(1.0),
                maximum: Some(3.5),
                sum: Some(4.5),
                samples: Some(2.0),
                unit: "Percent".into(),
            },
        ]),
    }
}

/// The page of `cpu`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<MetricDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Enter);
    let key = format!("cloudwatch:metric:{}", cpu().id);
    let scope = crate::async_read::ReadScope::from_app(&app, &key);
    let view = app.cw_metrics_state.view.as_mut().expect("Enter opens it");
    assert_eq!(view.source, cpu(), "the first by namespace");
    let what = "CloudWatch metric read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = view.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await);
    app
}

#[tokio::test]
async fn the_details_graph_and_datapoints_show_the_fresh_read() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(app.breadcrumbs(), "CloudWatch > Metrics > CPUUtilization");
    let text = screen(&app);
    for field in [
        "Namespace: AWS/EC2",
        "Metric name: CPUUtilization",
        "Dimensions: InstanceId: i-1",
        "Unit: Percent",
        "Datapoints: 2",
        "Period: 5m",
        "Time range: Last 3 hours",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Graph ⋮ Datapoints (2)"),
        "charts are no rows to count: {text}"
    );
    assert!(
        text.contains("Average") && !text.contains("Sample count"),
        "{text}"
    );
    for _ in 0..4 {
        press(&mut app, KeyCode::Down);
    }
    let text = screen(&app);
    assert!(text.contains("Sample count"), "the charts scroll: {text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Datapoints (2)") && text.contains("Time ↓"),
        "{text}"
    );
    for cell in ["2023-11-14 22:23:20 (UTC)", "2.25", "3.5", "4.5", "Percent"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
}

#[tokio::test]
async fn a_page_shows_only_what_the_row_names_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Metric name: CPUUtilization"), "{text}");
    assert!(text.contains("Unit: …"), "nothing read yet: {text}");
}

#[tokio::test]
async fn a_failed_statistics_read_fails_both_tabs_and_keeps_the_details() {
    let mut app = entered(Ok(MetricDetail {
        points: Err("CloudWatch GetMetricStatistics: AccessDenied".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("GetMetricStatistics"), "{text}");
    assert!(
        text.contains("Metric name: CPUUtilization"),
        "the details stay"
    );
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("GetMetricStatistics"));
}

#[tokio::test]
async fn ctrl_o_and_ctrl_y_point_at_the_entered_metric() {
    let app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/cloudwatch/home?region=us-east-2#metricsV2:graph=~(metrics~(~(~'AWS*2fEC2~'CPUUtilization~'InstanceId~'i-1))~region~'us-east-2~stat~'Average~period~300)";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws cloudwatch list-metrics ")
            && line.contains(r#""Namespace":"AWS/EC2""#)
            && line.contains(r#""MetricName":"CPUUtilization""#)
            && line.contains(r#""Dimensions":[{"Name":"InstanceId","Value":"i-1"}]"#),
        "{line}"
    );
}

#[test]
fn link_text_writes_what_the_console_writes() {
    assert_eq!(link_text("AWS/EC2"), "'AWS*2fEC2");
    assert_eq!(link_text("a b"), "'a*20b");
    assert_eq!(link_text("$x"), "'!x");
    assert_eq!(stat(Some(2.0)), "2");
    assert_eq!(stat(Some(2.256)), "2.26");
    assert_eq!(stat(None), "");
}
