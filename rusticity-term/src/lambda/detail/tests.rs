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
        description: String::new(),
        package_type: "Zip".into(),
        runtime: "python3.12".into(),
        architecture: "X86_64".into(),
        code_size: 0,
        code_sha256: String::new(),
        memory_mb: 128,
        timeout_seconds: 3,
        last_modified: String::new(),
    }
}

fn version(number: &str) -> Version {
    Version {
        version: number.into(),
        aliases: String::new(),
        description: format!("row-{number}"),
        last_modified: String::new(),
        architecture: String::new(),
        ..Default::default()
    }
}

fn alias(name: &str, versions: &str) -> Alias {
    Alias {
        name: name.into(),
        versions: versions.into(),
        description: String::new(),
        ..Default::default()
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

fn layer(name: &str, version: u32) -> rusticity_core::lambda::LambdaLayerDetail {
    rusticity_core::lambda::LambdaLayerDetail {
        arn: format!("arn:aws:lambda:us-east-1:123456789012:layer:{name}:{version}"),
        compatible_runtimes: vec!["python3.12".into(), "python3.11".into()],
        compatible_architectures: vec!["arm64".into()],
    }
}

/// The configuration read of `fn-a`.
fn detail() -> LambdaFunctionDetail {
    LambdaFunctionDetail {
        description: "Order API".into(),
        package_type: "Zip".into(),
        runtime: "Python312".into(),
        handler: "app.handler".into(),
        architecture: "Arm64".into(),
        code_size: 2048,
        code_sha256: "abc=".into(),
        memory_mb: Some(256),
        timeout_seconds: Some(15),
        ephemeral_storage_mb: Some(1024),
        snap_start: "PublishedVersions".into(),
        kms_key_arn: "arn:aws:kms:us-east-1:123456789012:key/1234".into(),
        runtime_version_arn: "arn:aws:lambda:us-east-1::runtime:abc".into(),
        last_modified: "2026-11-20 10:00:00 (UTC)".into(),
        application: Ok(Some("orders-app".into())),
        runtime_update: Ok(Some("Function update".into())),
        layers: Ok(vec![layer("shared", 3), layer("tools", 1)]),
        function_url: None,
        settings: Default::default(),
        extras: None,
    }
}

/// One Lambda tab that just entered `fn-a`: its configuration read runs.
fn entering() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    push_tab(&mut app);
    app.lambda_state.table.items = vec![function("fn-a")].into();
    crate::lambda::inventory::mark_loaded(&mut app);
    app.handle_action(Action::Select);
    assert_eq!(app.lambda_state.current_function.as_deref(), Some("fn-a"));
    app
}

/// `entering`, with its configuration read finished.
async fn entered() -> App {
    let mut app = entering();
    finish_config(&mut app, Ok(detail())).await;
    app
}

/// Finish the configuration read on screen with `result`.
async fn finish_config(app: &mut App, result: Result<LambdaFunctionDetail, String>) {
    let scope = config_scope(app);
    let read = app.lambda_state.detail.config.as_mut().unwrap();
    let (started, _) = read
        .drive(&scope, "Function read failed", move || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    settle(app).await;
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

/// The screen text cut into its rows, for a readable failure.
fn lines(text: &str) -> String {
    text.chars()
        .collect::<Vec<_>>()
        .chunks(200)
        .map(|row| row.iter().collect::<String>().trim_end().to_string())
        .collect::<Vec<_>>()
        .join("\n")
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
    let mut app = entered().await;
    assert_eq!(
        tab_status(&app.lambda_state),
        None,
        "the Code tab owns no table read"
    );
    assert!(app.lambda_state.load_status().is_ready());
    app.lambda_state.version_table.items = vec![version("old")].into();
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
    assert!(app.lambda_state.load_status().is_ready());
    assert_eq!(app.lambda_state.version_table.items.len(), 2);
    let text = screen(&app);
    assert!(text.contains("Versions (2)") && text.contains("row-2"));
}

#[tokio::test]
async fn failure_shows_its_error_and_refresh_reads_again_with_no_rows() {
    let mut app = entered().await;
    tab_to(&mut app, DetailTab::Aliases);
    let tx = start_aliases(&mut app);
    tx.send(Err("AccessDeniedException".into())).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(app.lambda_state.load_status(), ReadStatus::Failed);
    assert!(screen(&app).contains("AccessDeniedException"));

    app.lambda_state.alias_table.items = vec![alias("stale", "1")].into();
    app.handle_action(Action::Refresh);
    assert!(loading(&app));
    assert!(app.lambda_state.alias_table.items.is_empty());
    assert_eq!(error(&app.lambda_state), None);
    assert!(!screen(&app).contains("AccessDeniedException"));
}

#[tokio::test]
async fn esc_cancels_a_busy_read_and_a_second_esc_leaves_the_function() {
    let mut app = entered().await;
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
    let mut app = entered().await;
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
    // Boxed: two apps and their reads overflow a test thread's stack.
    let mut app = Box::new(Box::pin(entered()).await);
    tab_to(&mut app, DetailTab::Versions);
    let tx = start_versions(&mut app);
    app.lambda_state.current_function = Some("fn-b".into());
    tx.send(Ok(vec![version("1")])).unwrap();
    Box::pin(settle(&mut app)).await;
    assert!(app.lambda_state.version_table.items.is_empty());

    let mut app = Box::new(Box::pin(entered()).await);
    tab_to(&mut app, DetailTab::Aliases);
    let tx = start_aliases(&mut app);
    app.aws.config.region = "eu-west-1".into();
    tx.send(Ok(vec![alias("live", "1")])).unwrap();
    Box::pin(settle(&mut app)).await;
    assert!(app.lambda_state.alias_table.items.is_empty());
}

#[tokio::test]
async fn monitor_shows_no_chart_until_a_fresh_read_fills_it() {
    let mut app = entered().await;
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

    // Ctrl+R reads the configuration and the charts again.
    app.handle_action(Action::Refresh);
    assert!(app.lambda_state.metric_data_invocations.is_empty());
    start_metrics(&mut app, Err("Throttling".into())).await;
    finish_config(&mut app, Ok(detail())).await;
    assert_eq!(app.lambda_state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(text.contains("Throttling") && !text.contains("Invocations"));
}

#[tokio::test]
async fn version_pages_read_their_own_metrics_and_aliases() {
    let mut app = entered().await;
    tab_to(&mut app, DetailTab::Versions);
    let tx = start_versions(&mut app);
    tx.send(Ok(vec![version("2"), version("1")])).unwrap();
    settle(&mut app).await;
    app.handle_action(Action::Select);
    assert_eq!(app.lambda_state.current_version.as_deref(), Some("2"));
    assert_eq!(app.lambda_state.version_detail_tab, VersionDetailTab::Code);
    assert_eq!(tab_status(&app.lambda_state), None);
    assert!(
        format!("{:?}", config_scope(&app)).contains("lambda:fn-a:config:2"),
        "the version reads its own configuration"
    );
    finish_config(&mut app, Ok(detail())).await;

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
    // Boxed: the app is large, and this future holds it across the poll.
    let mut app = Box::new(Box::pin(entered()).await);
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
    assert!(Box::pin(tab_runtime::poll(&mut app)).await);
    assert!(tab_runtime::status_for(&app, owner).is_ready());
    assert!(
        app.lambda_state.current_function.is_none(),
        "focus never moves"
    );
}

#[tokio::test]
async fn code_and_configuration_show_only_what_the_read_returned() {
    let mut app = entering();
    let text = screen(&app);
    assert!(text.contains("Loading…"), "{text}");
    for never in [
        "Handler",
        "Auto",
        "Key alias",
        "Ephemeral storage",
        "Application",
    ] {
        assert!(!text.contains(never), "{never} before the read");
    }

    finish_config(&mut app, Ok(detail())).await;
    let text = screen(&app);
    for value in [
        "Application: orders-app",
        "Handler: app.handler",
        "Update runtime version: Function update",
        "Runtime version ARN: arn:aws:lambda:us-east-1::runtime:abc",
        "AWS KMS key ARN: arn:aws:kms:us-east-1:123456789012:key/1234",
        "Layers (2)",
        "python3.12, python3",
        "shared",
    ] {
        assert!(text.contains(value), "{value}: {}", lines(&text));
    }
    for never in ["Key alias", "Status:", "Revision"] {
        assert!(!text.contains(never), "{never} is never read");
    }

    tab_to(&mut app, DetailTab::Configuration);
    let text = screen(&app);
    for value in [
        "Description: Order API",
        "SnapStart: PublishedVersions",
        "Ephemeral storage",
    ] {
        assert!(text.contains(value), "{value}");
    }
    assert!(!text.contains("SnapStart: None"));
}

#[tokio::test]
async fn layer_keys_move_within_the_layers_the_read_returned() {
    let mut app = entered().await;
    app.handle_action(Action::NextItem);
    app.handle_action(Action::NextItem);
    assert_eq!(
        app.lambda_state.layer_selected, 1,
        "stops on the last layer"
    );
    app.handle_action(Action::NextPane);
    assert_eq!(app.lambda_state.layer_expanded, Some(1));

    let mut app = entering();
    finish_config(
        &mut app,
        Ok(LambdaFunctionDetail {
            layers: Ok(vec![]),
            ..detail()
        }),
    )
    .await;
    app.handle_action(Action::NextItem);
    app.handle_action(Action::NextPane);
    assert_eq!(app.lambda_state.layer_selected, 0);
    assert_eq!(app.lambda_state.layer_expanded, None, "nothing to expand");
    assert!(screen(&app).contains("No layers."));
}

#[tokio::test]
async fn a_function_with_no_stack_shows_no_application_and_failures_say_so() {
    let mut app = entering();
    finish_config(
        &mut app,
        Ok(LambdaFunctionDetail {
            application: Ok(None),
            layers: Err("AccessDeniedException: layer".into()),
            runtime_update: Err("AccessDeniedException".into()),
            ..detail()
        }),
    )
    .await;
    let text = screen(&app);
    assert!(!text.contains("Application"), "{text}");
    assert!(text.contains("Update runtime version: unavailable"));
    assert!(text.contains("AccessDeniedException: layer"));

    let mut app = entering();
    finish_config(&mut app, Err("ResourceNotFoundException".into())).await;
    assert_eq!(app.lambda_state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(text.contains("ResourceNotFoundException") && !text.contains("Handler"));
}

#[tokio::test]
async fn an_alias_page_reads_its_function_url() {
    let mut app = entered().await;
    tab_to(&mut app, DetailTab::Aliases);
    let tx = start_aliases(&mut app);
    tx.send(Ok(vec![alias("live", "1")])).unwrap();
    settle(&mut app).await;
    app.handle_action(Action::Select);
    assert_eq!(app.lambda_state.current_alias.as_deref(), Some("live"));
    assert!(format!("{:?}", config_scope(&app)).contains("lambda:fn-a:config:live"));
    assert!(screen(&app).contains("Function URL: …"));

    finish_config(
        &mut app,
        Ok(LambdaFunctionDetail {
            function_url: Some(Ok(Some("https://abc.lambda-url.us-east-1.on.aws/".into()))),
            ..detail()
        }),
    )
    .await;
    let text = screen(&app);
    assert!(text.contains("Function URL: https://abc.lambda-url.us-east-1.on.aws/"));
    assert!(text.contains("Application: orders-app"));

    app.handle_action(Action::Refresh);
    finish_config(
        &mut app,
        Ok(LambdaFunctionDetail {
            function_url: Some(Ok(None)),
            ..detail()
        }),
    )
    .await;
    assert!(screen(&app).contains("Function URL: -"), "read and absent");
}

#[tokio::test]
async fn refresh_reads_the_configuration_again_with_nothing_older_shown() {
    let mut app = entered().await;
    assert!(screen(&app).contains("app.handler"));
    app.handle_action(Action::Refresh);
    assert!(loading(&app));
    assert_eq!(label(&app.lambda_state), "function configuration");
    let text = screen(&app);
    assert!(!text.contains("app.handler") && text.contains("Loading…"));
    // Esc cancels the read, then leaves the function.
    app.handle_action(Action::GoBack);
    assert!(app.lambda_state.current_function.is_some());
    app.handle_action(Action::GoBack);
    assert!(app.lambda_state.current_function.is_none());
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
        ..Default::default()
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
        ..Default::default()
    });
    let order: Vec<_> = alias_rows(aliases.into())
        .into_iter()
        .map(|a| a.name)
        .collect();
    assert_eq!(order, ["beta", "prod"]);
}

#[tokio::test]
async fn the_function_page_shows_its_state_settings_and_extras() {
    use rusticity_core::lambda::detail::{
        LambdaAsyncInvoke, LambdaFunctionExtras, LambdaProvisioned, LambdaSettings, LambdaTrigger,
    };
    use rusticity_core::policy::Statement;
    let mut app = entering();
    finish_config(
        &mut app,
        Ok(LambdaFunctionDetail {
            settings: LambdaSettings {
                state: "Active".into(),
                last_update_status: "Successful".into(),
                role: "arn:aws:iam::123456789012:role/orders".into(),
                environment_keys: vec!["A".into(), "TOKEN".into()],
                vpc_id: "vpc-1".into(),
                tracing_mode: "Active".into(),
                ..Default::default()
            },
            extras: Some(LambdaFunctionExtras {
                reserved_concurrency: Ok(Some(5)),
                async_invoke: Ok(Some(LambdaAsyncInvoke {
                    maximum_retry_attempts: Some(1),
                    ..Default::default()
                })),
                function_url: Err("denied".into()),
                policy: Ok(vec![Statement {
                    sid: "s3".into(),
                    effect: "Allow".into(),
                    principal: "Service: s3.amazonaws.com".into(),
                    action: "lambda:InvokeFunction".into(),
                    resource: "arn:aws:lambda:us-east-1:123456789012:function:orders".into(),
                    condition: String::new(),
                }]),
                provisioned: Ok(vec![LambdaProvisioned {
                    arn: "arn:aws:lambda:us-east-1:123456789012:function:orders:live".into(),
                    requested: Some(2),
                    allocated: Some(2),
                    available: Some(2),
                    status: "READY".into(),
                }]),
                code_signing: Ok(None),
                recursion: Ok(Some("Terminate".into())),
                triggers: Ok(vec![LambdaTrigger {
                    source_arn: "arn:aws:sqs:us-east-1:123456789012:in".into(),
                    state: "Enabled".into(),
                    batch_size: Some(10),
                }]),
            }),
            ..detail()
        }),
    )
    .await;
    let text = screen(&app);
    assert!(text.contains("State: Active"), "{text}");
    assert!(text.contains("Last update status: Successful"), "{text}");
    tab_to(&mut app, DetailTab::Configuration);
    let text = screen(&app);
    for field in [
        "Execution role: arn:aws:iam::123456789012:role/orders",
        "Environment variables: A, TOKEN",
        "VPC: vpc-1",
        "Reserved concurrency: 5",
        "Retry attempts: 1",
        "Function URL: unavailable",
        "Triggers: arn:aws:sqs:us-east-1:123456789012:in (Enabled)",
        "Provisioned concurrency: live: 2 of 2 allocated (Ready)",
        "Recursive loop detection: Terminate",
        "Resource-based policy statements (1)",
        "Service: s3.amazonaws.com",
        "● Allow",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        !text.contains("function:orders "),
        "no Resource column: {text}"
    );
}

#[tokio::test]
async fn a_long_general_configuration_pane_scrolls() {
    use ratatui::{backend::TestBackend, Terminal};
    let mut app = entered().await;
    tab_to(&mut app, DetailTab::Configuration);
    let draw = |app: &App| {
        let mut terminal = Terminal::new(TestBackend::new(60, 24)).unwrap();
        terminal.draw(|f| crate::ui::render(f, app)).unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    };
    assert!(draw(&app).contains("Description: Order API"));
    assert!(
        app.lambda_state.config_scroll_max.get() > 0,
        "the pane overflows"
    );
    for _ in 0..30 {
        app.handle_action(Action::ScrollDown);
    }
    assert_eq!(
        app.lambda_state.config_scroll,
        app.lambda_state.config_scroll_max.get()
    );
    assert!(!draw(&app).contains("Description: Order API"));
    for _ in 0..30 {
        app.handle_action(Action::ScrollUp);
    }
    assert!(draw(&app).contains("Description: Order API"));
}
