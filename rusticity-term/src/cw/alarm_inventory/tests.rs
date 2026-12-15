use super::*;
use crate::app::{Tab, ViewMode};
use crate::tab_runtime::{self, TabId};
use tokio::sync::oneshot;

fn alarm(name: &str) -> Alarm {
    Alarm {
        name: name.into(),
        state: "OK".into(),
        metric_name: "CPUUtilization".into(),
        namespace: "AWS/EC2".into(),
        statistic: "Average".into(),
        period: 300,
        comparison_operator: "GreaterThanThreshold".into(),
        threshold: 80.0,
        dimensions: "InstanceId=i-0abc".into(),
        ..Default::default()
    }
}

fn data(name: &str) -> AlarmData {
    AlarmData {
        name: name.into(),
        state: "OK".into(),
        state_updated: String::new(),
        description: String::new(),
        metric_name: "CPUUtilization".into(),
        namespace: "AWS/EC2".into(),
        statistic: "Average".into(),
        period: 300,
        comparison: String::new(),
        threshold: 0.0,
        actions_enabled: false,
        state_reason: String::new(),
        resource: String::new(),
        dimensions: String::new(),
        expression: String::new(),
        alarm_type: "Metric".into(),
        cross_account: String::new(),
        alarm_arn: String::new(),
        datapoints_to_alarm: 1,
        evaluation_periods: 1,
        treat_missing_data: String::new(),
        evaluate_low_sample_percentile: String::new(),
        sub_metrics: Vec::new(),
        ..Default::default()
    }
}

/// A new Alarms tab; its first read is queued by the tab runtime.
fn opened() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.tabs.push(Tab {
        id: TabId::new(),
        service: Service::CloudWatchAlarms,
        title: "CloudWatch › Alarms".into(),
        breadcrumb: "CloudWatch › Alarms".into(),
    });
    app.current_tab = 0;
    app.current_service = Service::CloudWatchAlarms;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    request(&mut app);
    app
}

fn start(app: &mut App) -> oneshot::Sender<Result<Vec<Alarm>, String>> {
    let (tx, rx) = oneshot::channel();
    assert!(app
        .alarms_state
        .inventory
        .start_for_test(async move { rx.await.unwrap() }));
    tx
}

async fn settle(app: &mut App) -> bool {
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(app).await
}

/// `opened` with `names` read, and the first alarm entered.
async fn entered(names: &[&str]) -> App {
    let mut app = opened();
    let tx = start(&mut app);
    tx.send(Ok(names.iter().map(|n| alarm(n)).collect()))
        .unwrap();
    settle(&mut app).await;
    app.handle_action(Action::Select);
    assert_eq!(app.view_mode, ViewMode::Detail);
    app
}

/// Start the queued chart read with a stand-in for AWS.
async fn start_chart(app: &mut App) -> oneshot::Sender<Result<Vec<(i64, f64)>, String>> {
    let (_, target) = track_metrics(app);
    let (scope, _) = target.expect("an entered alarm with its row");
    let (tx, rx) = oneshot::channel::<Result<Vec<(i64, f64)>, String>>();
    let read = app.alarms_state.metrics.as_mut().unwrap();
    let (started, done) = read
        .drive(&scope, "Alarm metrics read failed", move || async move {
            rx.await.unwrap().map(Box::new)
        })
        .await;
    assert!(started && !done);
    tx
}

fn screen(app: &App) -> String {
    use ratatui::{backend::TestBackend, Terminal};
    let mut terminal = Terminal::new(TestBackend::new(200, 40)).unwrap();
    terminal
        .draw(|frame| crate::ui::render(frame, app))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

#[tokio::test]
async fn the_list_reads_in_the_background_by_name() {
    let mut app = opened();
    assert!(matches!(
        app.alarms_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert!(tab_runtime::has_background_work(&app));
    let text = screen(&app);
    assert!(text.contains("Loading…") && text.contains("Loading CloudWatch alarms"));

    let tx = start(&mut app);
    tx.send(Ok(alarm_rows(vec![data("zeta"), data("alpha")])))
        .unwrap();
    assert!(settle(&mut app).await);
    assert!(app.alarms_state.load_status().is_ready());
    let names: Vec<_> = app
        .alarms_state
        .table
        .items
        .iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(names, ["alpha", "zeta"]);
    assert!(screen(&app).contains("Alarms (2)"));
}

#[tokio::test]
async fn esc_cancels_refresh_clears_and_a_failure_shows_no_rows() {
    let mut app = opened();
    let _tx = start(&mut app);
    app.handle_action(Action::GoBack);
    assert_eq!(app.alarms_state.load_status(), ReadStatus::Failed);
    assert!(screen(&app).contains("Cancelled"));

    app.alarms_state.table.items = vec![alarm("stale-alarm")].into();
    app.handle_action(Action::Refresh);
    assert!(app.alarms_state.table.items.is_empty());
    let tx = start(&mut app);
    tx.send(Err("AccessDenied".into())).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(app.alarms_state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(text.contains("AccessDenied") && !text.contains("stale-alarm"));
}

#[tokio::test]
async fn an_entered_alarm_charts_only_a_fresh_read() {
    let mut app = entered(&["cpu-high"]).await;
    assert!(matches!(
        metrics_status(&app.alarms_state),
        ReadStatus::Loading { .. }
    ));
    let text = screen(&app);
    assert!(text.contains("Loading…") && text.contains("Loading metrics"));

    let tx = start_chart(&mut app).await;
    tx.send(Ok(vec![(1_700_000_000, 50.0), (1_700_000_300, 60.0)]))
        .unwrap();
    assert!(settle(&mut app).await);
    assert!(metrics_status(&app.alarms_state).is_ready());
    assert_eq!(metric_data(&app.alarms_state).map(<[_]>::len), Some(2));
    assert!(!screen(&app).contains("Loading…"));

    // Leaving drops the chart; entering again reads it again.
    app.handle_action(Action::GoBack);
    assert!(app.alarms_state.metrics.is_none());
    app.handle_action(Action::Select);
    assert!(metric_data(&app.alarms_state).is_none());
    assert!(matches!(
        metrics_status(&app.alarms_state),
        ReadStatus::Loading { .. }
    ));
}

#[tokio::test]
async fn a_failed_chart_shows_its_error_and_no_chart() {
    let mut app = entered(&["cpu-high"]).await;
    let tx = start_chart(&mut app).await;
    tx.send(Err("Throttling: rate exceeded".into())).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(app.alarms_state.load_status(), ReadStatus::Failed);
    assert!(screen(&app).contains("Throttling: rate exceeded"));
    // The details pane still shows the fresh row.
    assert!(screen(&app).contains("cpu-high"));
}

#[tokio::test]
async fn esc_cancels_the_chart_then_goes_back() {
    let mut app = entered(&["cpu-high"]).await;
    let _tx = start_chart(&mut app).await;
    app.handle_action(Action::GoBack);
    assert_eq!(app.view_mode, ViewMode::Detail, "first Esc cancels");
    assert_eq!(metrics_status(&app.alarms_state), ReadStatus::Failed);
    assert!(screen(&app).contains("Cancelled"));
    app.handle_action(Action::GoBack);
    assert_eq!(app.view_mode, ViewMode::List);
    assert!(app.alarms_state.current_alarm.is_none());
}

#[tokio::test]
async fn refresh_on_an_alarm_reads_the_list_then_its_chart_again() {
    let mut app = entered(&["cpu-high"]).await;
    let tx = start_chart(&mut app).await;
    tx.send(Ok(vec![(1, 1.0)])).unwrap();
    settle(&mut app).await;

    app.handle_action(Action::Refresh);
    assert!(app.alarms_state.table.items.is_empty());
    assert!(metric_data(&app.alarms_state).is_none());
    assert!(screen(&app).contains("Loading…"));
    assert!(screen(&app).contains("Loading CloudWatch alarms"));

    let tx = start(&mut app);
    tx.send(Ok(vec![alarm("cpu-high")])).unwrap();
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(poll_list(&mut app).await);
    // With the fresh row on hand the chart is read again.
    let (changed, target) = track_metrics(&mut app);
    assert!(changed && target.is_some());
    assert!(matches!(
        metrics_status(&app.alarms_state),
        ReadStatus::Loading { .. }
    ));
}

#[tokio::test]
async fn an_aws_context_change_drops_rows_and_the_entered_alarm() {
    let mut app = entered(&["cpu-high"]).await;
    app.aws.config.region = "eu-west-1".into();
    assert!(poll(&mut app).await);
    assert!(app.alarms_state.current_alarm.is_none());
    assert!(app.alarms_state.metrics.is_none());
    assert!(app.alarms_state.table.items.is_empty());
}

#[tokio::test]
async fn a_read_keeps_going_on_a_tab_left_for_another_service() {
    let mut app = opened();
    let tx = start(&mut app);
    // Open another service in a new tab; the alarms read keeps running.
    app.tabs.push(Tab {
        id: TabId::new(),
        service: Service::CloudTrailEvents,
        title: "CloudTrail › Event History".into(),
        breadcrumb: "CloudTrail › Event History".into(),
    });
    app.current_tab = 1;
    app.current_service = Service::CloudTrailEvents;
    tab_runtime::sync_active(&mut app);
    tx.send(Ok(vec![alarm("cpu-high")])).unwrap();
    tokio::time::sleep(Duration::from_millis(10)).await;
    // Driving every tab: CloudTrail starts its own (unanswered) read here.
    app.cloudtrail_state.inventory = Default::default();
    Box::pin(tab_runtime::poll(&mut app)).await;
    let alarms_tab = app.tabs[0].id;
    assert!(tab_runtime::status_for(&app, alarms_tab).is_ready());
}

#[test]
fn the_chart_period_keeps_the_window_within_the_datapoint_limit() {
    // 72 hours over 1,440 points needs at least 180 s: the next standard
    // period is 5 minutes, unless the alarm period is longer.
    assert_eq!(chart_period(60), 300);
    assert_eq!(chart_period(300), 300);
    assert_eq!(chart_period(3600), 3600);
}

#[test]
fn dimensions_parse_back_from_the_list_text() {
    assert_eq!(
        dimensions("InstanceId=i-0abc, AutoScalingGroupName=web"),
        [
            ("InstanceId".to_string(), "i-0abc".to_string()),
            ("AutoScalingGroupName".to_string(), "web".to_string())
        ]
    );
    assert!(dimensions("").is_empty());
    assert!(dimensions("=orphan").is_empty());
}
