use super::*;
use crate::app::Tab;
use crate::common::CyclicEnum;
use crate::tab_runtime::{self, TabId};
use crate::ui::lambda::VersionDetailTab;
use tokio::sync::oneshot;

fn function(name: &str) -> crate::lambda::Function {
    crate::lambda::Function {
        name: name.into(),
        arn: format!("arn:aws:lambda:us-east-1:123456789012:function:{name}"),
        application: None,
        description: String::new(),
        package_type: "Zip".into(),
        runtime: "python3.12".into(),
        architecture: "X86_64".into(),
        code_size: 0,
        code_sha256: String::new(),
        memory_mb: 128,
        timeout_seconds: 3,
        last_modified: String::new(),
        layers: vec![],
    }
}

fn version(number: &str) -> Version {
    Version {
        version: number.into(),
        aliases: String::new(),
        description: format!("row-{number}"),
        last_modified: String::new(),
        architecture: String::new(),
    }
}

fn alias(name: &str, versions: &str) -> Alias {
    Alias {
        name: name.into(),
        versions: versions.into(),
        description: String::new(),
    }
}

fn push_tab(app: &mut App) -> TabId {
    let id = TabId::new();
    app.tabs.push(Tab {
        id,
        service: Service::LambdaFunctions,
        title: "Lambda › Functions".into(),
        breadcrumb: "Lambda › Functions".into(),
    });
    app.current_tab = app.tabs.len() - 1;
    app.current_service = Service::LambdaFunctions;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(app);
    id
}

/// One Lambda tab on the Code tab of `fn-a`, with fresh function rows.
fn entered() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    push_tab(&mut app);
    app.lambda_state.table.items = vec![function("fn-a")];
    crate::lambda::inventory::mark_loaded(&mut app);
    app.handle_action(Action::Select);
    assert_eq!(app.lambda_state.current_function.as_deref(), Some("fn-a"));
    app
}

fn tab_to(app: &mut App, tab: DetailTab) {
    for _ in 0..DetailTab::ALL.len() {
        if app.lambda_state.detail_tab == tab {
            return;
        }
        app.handle_action(Action::NextDetailTab);
    }
    assert_eq!(app.lambda_state.detail_tab, tab);
}

fn loading(app: &App) -> bool {
    matches!(app.lambda_state.load_status(), ReadStatus::Loading { .. })
}

type Reply<T> = oneshot::Sender<Result<Vec<T>, String>>;

fn start_versions(app: &mut App) -> Reply<Version> {
    let (tx, rx) = oneshot::channel();
    assert!(app
        .lambda_state
        .detail
        .versions
        .start_for_test(async move { rx.await.unwrap() }));
    tx
}

fn start_aliases(app: &mut App) -> Reply<Alias> {
    let (tx, rx) = oneshot::channel();
    assert!(app
        .lambda_state
        .detail
        .aliases
        .start_for_test(async move { rx.await.unwrap() }));
    tx
}

/// Start the queued Monitor read with a local result instead of CloudWatch.
async fn start_metrics(app: &mut App, result: Result<Metrics, String>) {
    let scope = scope(app, Kind::Metrics);
    let read = app.lambda_state.detail.metrics.as_mut().unwrap();
    let (started, _) = read
        .drive(&scope, "Metrics read failed", move || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
}

async fn settle(app: &mut App) -> bool {
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(app).await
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
async fn versions_tab_clears_old_rows_reads_in_the_background_and_fills_the_table() {
    let mut app = entered();
    assert_eq!(status(&app.lambda_state), None, "the Code tab owns no read");
    app.lambda_state.version_table.items = vec![version("old")];
    tab_to(&mut app, DetailTab::Versions);
    assert!(app.lambda_state.version_table.items.is_empty());
    assert!(loading(&app));
    assert!(tab_runtime::has_background_work(&app));
    assert_eq!(label(&app.lambda_state), "versions");
    let text = screen(&app);
    assert!(text.contains("Loading…") && text.contains("Loading versions"));
    assert!(!text.contains("row-old"));

    let tx = start_versions(&mut app);
    tx.send(Ok(vec![version("2"), version("1")])).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(app.lambda_state.load_status(), ReadStatus::Ready);
    assert_eq!(app.lambda_state.version_table.items.len(), 2);
    let text = screen(&app);
    assert!(text.contains("Versions (2)") && text.contains("row-2"));
}

#[tokio::test]
async fn failure_shows_its_error_and_refresh_reads_again_with_no_rows() {
    let mut app = entered();
    tab_to(&mut app, DetailTab::Aliases);
    let tx = start_aliases(&mut app);
    tx.send(Err("AccessDeniedException".into())).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(app.lambda_state.load_status(), ReadStatus::Failed);
    assert!(screen(&app).contains("AccessDeniedException"));

    app.lambda_state.alias_table.items = vec![alias("stale", "1")];
    app.handle_action(Action::Refresh);
    assert!(loading(&app));
    assert!(app.lambda_state.alias_table.items.is_empty());
    assert_eq!(error(&app.lambda_state), None);
    assert!(!screen(&app).contains("AccessDeniedException"));
}

#[tokio::test]
async fn esc_cancels_a_busy_read_and_a_second_esc_leaves_the_function() {
    let mut app = entered();
    tab_to(&mut app, DetailTab::Versions);
    let _tx = start_versions(&mut app);
    app.handle_action(Action::GoBack);
    assert_eq!(app.lambda_state.current_function.as_deref(), Some("fn-a"));
    assert_eq!(app.lambda_state.load_status(), ReadStatus::Failed);
    assert!(screen(&app).contains("Cancelled"));

    app.handle_action(Action::GoBack);
    assert_eq!(app.lambda_state.current_function, None);
    assert_eq!(status(&app.lambda_state), None);
}

#[tokio::test]
async fn leaving_a_tab_drops_its_read_so_a_late_result_never_shows() {
    let mut app = entered();
    tab_to(&mut app, DetailTab::Versions);
    let tx = start_versions(&mut app);
    app.handle_action(Action::NextDetailTab);
    assert_eq!(app.lambda_state.detail_tab, DetailTab::Code);
    // The send fails once the read is dropped; either way nothing may land.
    let _ = tx.send(Ok(vec![version("late")]));
    settle(&mut app).await;
    assert!(app.lambda_state.version_table.items.is_empty());
    assert!(!tab_runtime::has_background_work(&app));
}

#[tokio::test]
async fn a_result_for_another_function_or_aws_context_is_rejected() {
    let mut app = entered();
    tab_to(&mut app, DetailTab::Versions);
    let tx = start_versions(&mut app);
    app.lambda_state.current_function = Some("fn-b".into());
    tx.send(Ok(vec![version("1")])).unwrap();
    settle(&mut app).await;
    assert!(app.lambda_state.version_table.items.is_empty());

    let mut app = entered();
    tab_to(&mut app, DetailTab::Aliases);
    let tx = start_aliases(&mut app);
    app.aws.config.region = "eu-west-1".into();
    tx.send(Ok(vec![alias("live", "1")])).unwrap();
    settle(&mut app).await;
    assert!(app.lambda_state.alias_table.items.is_empty());
}

#[tokio::test]
async fn monitor_shows_no_chart_until_a_fresh_read_fills_it() {
    let mut app = entered();
    app.lambda_state.metric_data_invocations = vec![(1, 99.0)];
    app.lambda_state.monitoring_scroll = 3;
    tab_to(&mut app, DetailTab::Monitor);
    assert!(app.lambda_state.is_metrics_loading());
    assert!(app.lambda_state.metric_data_invocations.is_empty());
    assert_eq!(app.lambda_state.monitoring_scroll, 0);
    let text = screen(&app);
    assert!(text.contains("Loading…") && text.contains("Loading metrics"));
    assert!(!text.contains("Invocations"));

    let metrics = Metrics {
        invocations: vec![(60, 4.0)],
        errors: vec![(60, 1.0)],
        success_rate: vec![(60, 75.0)],
        ..Metrics::default()
    };
    start_metrics(&mut app, Ok(metrics)).await;
    assert!(settle(&mut app).await);
    assert!(!app.lambda_state.is_metrics_loading());
    assert_eq!(app.lambda_state.metric_data_invocations, [(60, 4.0)]);
    assert_eq!(app.lambda_state.metric_data_success_rate, [(60, 75.0)]);
    assert!(screen(&app).contains("Invocations"));

    app.handle_action(Action::Refresh);
    assert!(app.lambda_state.metric_data_invocations.is_empty());
    start_metrics(&mut app, Err("Throttling".into())).await;
    assert!(settle(&mut app).await);
    assert_eq!(app.lambda_state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(text.contains("Throttling") && !text.contains("Invocations"));
}

#[tokio::test]
async fn version_pages_read_their_own_metrics_and_aliases() {
    let mut app = entered();
    tab_to(&mut app, DetailTab::Versions);
    let tx = start_versions(&mut app);
    tx.send(Ok(vec![version("2"), version("1")])).unwrap();
    settle(&mut app).await;
    app.handle_action(Action::Select);
    assert_eq!(app.lambda_state.current_version.as_deref(), Some("2"));
    assert_eq!(app.lambda_state.version_detail_tab, VersionDetailTab::Code);
    assert_eq!(status(&app.lambda_state), None);

    app.handle_action(Action::NextDetailTab);
    assert_eq!(app.lambda_state.detail_tab, DetailTab::Monitor);
    assert!(app
        .lambda_state
        .detail
        .metrics
        .as_ref()
        .unwrap()
        .matches_scope(&scope(&app, Kind::Metrics)));
    assert!(format!("{:?}", scope(&app, Kind::Metrics)).contains("lambda:fn-a:metrics:2"));

    app.handle_action(Action::NextDetailTab);
    assert_eq!(app.lambda_state.detail_tab, DetailTab::Configuration);
    assert!(app.lambda_state.detail.metrics.is_none());
    assert!(loading(&app) && label(&app.lambda_state) == "aliases");
    let tx = start_aliases(&mut app);
    tx.send(Ok(vec![
        alias("prod-alias", "2"),
        alias("legacy-alias", "1"),
    ]))
    .unwrap();
    settle(&mut app).await;
    let text = screen(&app);
    assert!(text.contains("prod-alias") && !text.contains("legacy-alias"));

    // Back to Versions reads the list again, with nothing older on screen.
    app.handle_action(Action::GoBack);
    assert_eq!(app.lambda_state.current_version, None);
    assert_eq!(app.lambda_state.detail_tab, DetailTab::Versions);
    assert!(loading(&app) && app.lambda_state.version_table.items.is_empty());
}

#[tokio::test]
async fn a_background_tab_keeps_reading_and_finishes_on_its_own() {
    let mut app = entered();
    let owner = app.tabs[0].id;
    tab_to(&mut app, DetailTab::Aliases);
    let tx = start_aliases(&mut app);
    push_tab(&mut app);
    assert!(
        app.lambda_state.current_function.is_none(),
        "the new tab is its own"
    );
    crate::lambda::inventory::mark_loaded(&mut app);
    assert!(matches!(
        tab_runtime::status_for(&app, owner),
        ReadStatus::Loading { .. }
    ));
    tx.send(Ok(vec![alias("live", "1")])).unwrap();
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(tab_runtime::poll(&mut app).await);
    assert_eq!(tab_runtime::status_for(&app, owner), ReadStatus::Ready);
    assert!(
        app.lambda_state.current_function.is_none(),
        "focus never moves"
    );
}

#[test]
fn success_rate_counts_only_periods_with_invocations_or_errors() {
    let invocations = [(0, 10.0), (60, 0.0), (120, 4.0)];
    let errors = [(0, 1.0), (60, 0.0), (180, 2.0)];
    assert_eq!(success_rate(&invocations, &errors), [(0, 90.0)]);
}

#[test]
fn version_rows_are_newest_first_and_alias_rows_by_name() {
    use rusticity_core::lambda::{LambdaAlias, LambdaVersion};
    let versions = ["1", "10", "$LATEST", "2"].map(|v| LambdaVersion {
        version: v.into(),
        aliases: String::new(),
        description: String::new(),
        last_modified: String::new(),
        architecture: String::new(),
    });
    let order: Vec<_> = version_rows(versions.into())
        .into_iter()
        .map(|v| v.version)
        .collect();
    assert_eq!(order, ["10", "2", "1", "$LATEST"]);
    let aliases = ["prod", "beta"].map(|name| LambdaAlias {
        name: name.into(),
        versions: "1".into(),
        description: String::new(),
    });
    let order: Vec<_> = alias_rows(aliases.into())
        .into_iter()
        .map(|a| a.name)
        .collect();
    assert_eq!(order, ["beta", "prod"]);
}
