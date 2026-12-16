use super::*;
use crate::{finder::Focus, keymap::handle_key};
use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-1".into()));
    app.mode = Mode::Normal;
    app.service_selected = true;
    app.current_service = Service::SnsTopics;
    app.aws.config.account_id = "123456789012".into();
    app.sns_state.topics.items =
        vec![
            rusticity_core::SnsTopic::from_arn("arn:aws:sns:us-east-1:123456789012:test").unwrap(),
        ]
        .into();
    app.tabs.push(Tab {
        id: crate::tab_runtime::TabId::new(),
        service: Service::SnsTopics,
        title: "SNS › Topics".into(),
        breadcrumb: "SNS › Topics".into(),
    });
    app
}
fn press(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    let key = KeyEvent::new(code, modifiers);
    if !super::handle_key(app, key) {
        if let Some(action) = handle_key(key, app.mode) {
            app.handle_action(action);
        }
    }
}
fn open(app: &mut App) -> u64 {
    press(app, KeyCode::Char('e'), KeyModifiers::CONTROL);
    active_id(app).unwrap()
}
fn view(app: &App) -> &View {
    app.cli_output.views.get(&active_id(app).unwrap()).unwrap()
}
fn screen(app: &App, width: u16, height: u16) -> (String, bool) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| ui::render(f, app)).unwrap();
    let buffer = terminal.backend().buffer();
    (
        buffer.content().iter().map(|c| c.symbol()).collect(),
        buffer.content().iter().any(|c| c.fg == Color::Blue),
    )
}
async fn finish(app: &mut App, id: u64, result: Result<String, String>) {
    // Other queued fixture tabs must not launch a real AWS CLI process when
    // poll advances all owners. Keep them pending on a local future instead.
    for (&other_id, other) in &mut app.cli_output.views {
        if other_id != id && other.read.is_pending() {
            other.read.start(std::future::pending());
        }
    }
    let owner = app.cli_output.views.get(&id).unwrap().owner;
    let read_scope = super::scope_for(app, owner);
    let view = app.cli_output.views.get_mut(&id).unwrap();
    // Queue a request at the view's own-owner scope and consume it with the
    // canned result, standing in for the real subprocess read.
    view.read.request(read_scope);
    assert!(view.read.start(async move { result }));
    tokio::task::yield_now().await;
    assert!(poll(app).await);
}

#[test]
fn opens_a_real_tab_with_same_command_without_changing_source() {
    let mut app = app();
    let invocation = cli_command::invocation(&app).unwrap();
    assert!(screen(&app, 180, 35).0.contains("^e CLI output"));
    let id = open(&mut app);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tabs[1].service, Service::CliOutput(id));
    assert_eq!(app.tabs[0].service, Service::SnsTopics);
    assert!(view(&app).read.is_pending());
    assert!(!view(&app).read.is_running());
    assert_eq!(
        view(&app).invocation.as_ref().unwrap().args,
        invocation.args
    );
    assert!(!app.sns_state.topics.loading);
    assert!(screen(&app, 180, 35).0.contains("Loading CLI JSON"));
    press(&mut app, KeyCode::Char('['), KeyModifiers::NONE);
    assert_eq!(app.current_service, Service::SnsTopics);
    assert!(app.cli_output.views.contains_key(&id));
    press(&mut app, KeyCode::Char(']'), KeyModifiers::NONE);
    assert_eq!(active_id(&app), Some(id));
    press(&mut app, KeyCode::Char('w'), KeyModifiers::CONTROL);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.current_service, Service::SnsTopics);
    assert!(!app.cli_output.views.contains_key(&id));
}

#[tokio::test]
async fn common_json_renderer_scrolling_and_copy_work_in_output_tab() {
    let mut app = app();
    let id = open(&mut app);
    let text =
        serde_json::to_string_pretty(&serde_json::json!({"values":(0..40).collect::<Vec<_>>()}))
            .unwrap();
    finish(&mut app, id, Ok(text.clone())).await;
    let (rendered, highlight) = screen(&app, 180, 35);
    assert!(rendered.contains("CLI output · JSON"));
    assert!(rendered.contains("values"));
    assert!(highlight);
    press(&mut app, KeyCode::Char('d'), KeyModifiers::CONTROL);
    assert_eq!(view(&app).scroll, 20);
    press(&mut app, KeyCode::Char('u'), KeyModifiers::CONTROL);
    assert_eq!(view(&app).scroll, 0);
    let buffer = Buffer::empty(Rect::new(0, 0, 1, 1));
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    assert!(app.clipboard.complete_with(&buffer, |copied| {
        assert_eq!(copied, text);
        Ok(())
    }));
    press(&mut app, KeyCode::Char('y'), KeyModifiers::CONTROL);
    assert!(app.clipboard.complete_with(&buffer, |copied| {
        assert!(copied.starts_with("aws sns list-topics"));
        Ok(())
    }));
    press(&mut app, KeyCode::Char('p'), KeyModifiers::CONTROL);
    assert!(app.clipboard.snapshot_requested());
    for (w, h) in [(20, 5), (80, 15)] {
        screen(&app, w, h);
    }
}

#[tokio::test]
async fn multiple_output_tabs_finish_in_background_and_keep_independent_results() {
    let mut app = app();
    let first = open(&mut app);
    app.cli_output.views.get_mut(&first).unwrap().read.cancel();
    press(&mut app, KeyCode::Char('['), KeyModifiers::NONE);
    let second = open(&mut app);
    app.cli_output.views.get_mut(&second).unwrap().read.cancel();
    assert_ne!(first, second);
    assert_eq!(app.tabs.len(), 3);
    finish(&mut app, first, Ok("{\"first\":1}".into())).await;
    finish(&mut app, second, Ok("{\"second\":2}".into())).await;
    assert!(view(&app).text.contains("second"));
    press(&mut app, KeyCode::Char('['), KeyModifiers::NONE);
    assert!(view(&app).text.contains("first"));
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(active_id(&app), Some(second));
    assert!(view(&app).text.contains("second"));
    assert!(!app.cli_output.views.contains_key(&first));
}

#[tokio::test]
async fn finder_result_opens_separate_output_tab_without_opening_service_resource() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = Focus::Table;
    app.resource_finder.input = "@sns test".into();
    app.resource_finder.rows = vec![rusticity_core::finder::Resource {
        kind: rusticity_core::finder::ResourceKind::Topic,
        id: "test".into(),
        name: "test".into(),
        arn: "arn:aws:sns:us-east-1:123456789012:test".into(),
        region: "us-east-1".into(),
    }];
    let id = open(&mut app);
    finish(&mut app, id, Ok("{}".into())).await;
    assert!(app.resource_finder.pending_open.is_none());
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.resource_finder.input, "@sns test");
    assert_eq!(app.tabs.len(), 2);
}

#[tokio::test]
async fn errors_refresh_and_context_changes_never_retarget_a_captured_command() {
    let mut app = app();
    let id = open(&mut app);
    finish(&mut app, id, Err("ExpiredToken\x1b".into())).await;
    assert!(view(&app).failed);
    assert!(!view(&app).text.contains('\x1b'));
    let error_screen = screen(&app, 240, 35).0;
    assert!(error_screen.contains("credentials expired"));
    assert!(error_screen.contains("Renew the credentials for this profile"));
    assert!(error_screen.contains("Ctrl+R: retry"));
    assert!(
        !view(&app).read.is_pending(),
        "No automatic credential retry"
    );
    let args = view(&app).invocation.as_ref().unwrap().args.clone();
    press(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
    assert!(view(&app).read.is_pending());
    assert_eq!(view(&app).invocation.as_ref().unwrap().args, args);
    app.aws.profile = "other".into();
    assert!(poll(&mut app).await);
    assert!(view(&app).invocation.is_none());
    assert!(!app.cli_output.busy());
    assert!(view(&app).text.contains("context changed"));
    press(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
    assert!(!app.cli_output.busy());
}

#[tokio::test]
async fn closing_output_tab_or_clearing_tabs_aborts_running_task() {
    for clear_all in [false, true] {
        let mut app = app();
        let id = open(&mut app);
        // Consume the open-time queued request with a never-completing future
        // carrying a drop guard, so dropping the view (abort-on-drop in
        // AsyncRead) is observable.
        let (tx, mut aborted) = tokio::sync::oneshot::channel::<()>();
        struct Guard(Option<tokio::sync::oneshot::Sender<()>>);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = self.0.take().unwrap().send(());
            }
        }
        let guard = Guard(Some(tx));
        let v = app.cli_output.views.get_mut(&id).unwrap();
        assert!(v.read.start(async move {
            let _guard = guard;
            std::future::pending::<Result<String, String>>().await
        }));
        tokio::task::yield_now().await;
        if clear_all {
            app.tabs.clear();
            poll(&mut app).await;
        } else {
            press(&mut app, KeyCode::Char('w'), KeyModifiers::CONTROL);
        }
        tokio::task::yield_now().await;
        assert_eq!(aborted.try_recv(), Ok(()));
        assert!(app.cli_output.views.is_empty());
    }
}

#[tokio::test]
async fn controls_do_not_open_parent_preferences_or_mutate_source_and_shortcuts_remain() {
    let mut app = app();
    open(&mut app);
    for key in [
        KeyCode::Char('i'),
        KeyCode::Char('p'),
        KeyCode::Enter,
        KeyCode::Tab,
    ] {
        press(&mut app, key, KeyModifiers::NONE);
    }
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.sns_state.topics.selected, 0);
    let key = KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL);
    assert_eq!(handle_key(key, Mode::Normal), Some(Action::OpenCliOutput));
    assert_eq!(handle_key(key, Mode::FilterInput), None);
    assert_eq!(
        handle_key(
            KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE),
            Mode::Normal
        ),
        Some(Action::ToggleExactMatch)
    );
    assert!(!app
        .service_picker
        .services
        .iter()
        .any(|name| name.contains("CLI output")));
    assert!(screen(&app, 240, 35).0.contains("Esc: cancel / back"));
    let id = active_id(&app).unwrap();
    finish(&mut app, id, Ok("{}".into())).await;
    assert!(screen(&app, 240, 35).0.contains("^w/⎋ close / cancel"));
}

#[test]
fn every_service_opens_an_independent_output_tab_or_explicit_unsupported_result() {
    for service in [
        Service::ApiGatewayApis,
        Service::CloudWatchLogGroups,
        Service::CloudWatchInsights,
        Service::CloudWatchAlarms,
        Service::CloudTrailEvents,
        Service::RdsInstances,
        Service::S3Buckets,
        Service::SnsTopics,
        Service::SqsQueues,
        Service::VpcVpcs,
        Service::Ec2Instances,
        Service::Ec2LoadBalancers,
        Service::Ec2TargetGroups,
        Service::VpcSubnets,
        Service::VpcSecurityGroups,
        Service::VpcRouteTables,
        Service::VpcInternetGateways,
        Service::VpcEndpoints,
        Service::VpcTransitGateways,
        Service::SsmParameters,
        Service::CloudFrontDistributions,
        Service::CodeConnectionsConnections,
        Service::CodeArtifactRepositories,
        Service::CodeDeployApplications,
        Service::CodeCommitRepositories,
        Service::MskClusters,
        Service::EmrClusters,
        Service::MqBrokers,
        Service::AppRunnerServices,
        Service::AppSyncApis,
        Service::BatchJobQueues,
        Service::IamPolicies,
        Service::LambdaLayers,
        Service::EcsTaskDefinitions,
        Service::GuardDutyFindings,
        Service::SecurityHubFindings,
        Service::SsmManagedNodes,
        Service::CloudWatchDashboards,
        Service::CloudWatchMetrics,
        Service::OrganizationsAccounts,
        Service::HyperPodClusters,
        Service::SageMakerEndpoints,
        Service::SesIdentities,
        Service::RedshiftClusters,
        Service::GlueJobs,
        Service::AthenaWorkgroups,
        Service::OpenSearchDomains,
        Service::WafWebAcls,
        Service::FirehoseStreams,
        Service::CodeBuildProjects,
        Service::Ec2Volumes,
        Service::Ec2Images,
        Service::Ec2Snapshots,
        Service::RdsSnapshots,
        Service::CodePipelinePipelines,
        Service::KinesisDataStreams,
        Service::CognitoUserPools,
        Service::ElastiCacheCaches,
        Service::Ec2AutoScalingGroups,
        Service::VpcElasticIps,
        Service::BedrockFoundationModels,
        Service::EcsClusters,
        Service::EksClusters,
        Service::Route53HostedZones,
        Service::VpcNatGateways,
        Service::VpcNetworkAcls,
        Service::ResourceExplorerResources,
        Service::EcrRepositories,
        Service::KmsKeys,
        Service::EfsFileSystems,
        Service::FsxFileSystems,
        Service::DynamoDbTables,
        Service::LambdaFunctions,
        Service::LambdaApplications,
        Service::CloudFormationStacks,
        Service::IamUsers,
        Service::IamRoles,
        Service::IamUserGroups,
    ] {
        let mut app = app();
        app.current_service = service;
        app.tabs[0].service = service;
        let id = open(&mut app);
        assert_eq!(app.tabs[0].service, service);
        assert_eq!(app.tabs[1].service, Service::CliOutput(id));
        assert!(view(&app).read.is_pending() || view(&app).failed);
        press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
        assert_eq!(app.current_service, service);
        assert_eq!(app.tabs.len(), 1);
    }
}

#[test]
fn shared_tab_picker_and_g_prefix_are_not_swallowed_by_output_view() {
    let mut app = app();
    let id = open(&mut app);
    assert!(!super::handle_key(
        &mut app,
        KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE)
    ));
    app.pending_key = Some('g');
    assert!(!super::handle_key(
        &mut app,
        KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE)
    ));
    app.pending_key = None;
    app.handle_action(Action::OpenTabPicker);
    assert_eq!(app.mode, Mode::TabPicker);
    assert!(app
        .tabs
        .iter()
        .any(|tab| tab.service == Service::CliOutput(id)));
}

#[tokio::test]
async fn context_change_discards_ready_cli_output_and_does_not_rerun() {
    let mut app = app();
    let id = open(&mut app);
    let read = &mut app.cli_output.views.get_mut(&id).unwrap().read;
    assert!(read.start(async { Ok("obsolete output from old context".into()) }));
    tokio::task::yield_now().await;
    app.aws.config.account_id = "999999999999".into();
    assert!(poll(&mut app).await);
    assert!(view(&app).failed);
    assert!(view(&app).text.contains("AWS context changed"));
    assert!(!view(&app).text.contains("obsolete output"));
    assert!(view(&app).invocation.is_none());
    assert!(!app.cli_output.busy());
    // Context invalidation is a single transition, not a redraw or rerun loop.
    assert!(!poll(&mut app).await);
    press(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
    assert!(!app.cli_output.busy());
}

#[tokio::test]
async fn switching_focus_to_another_tab_never_invalidates_a_cli_tab() {
    // A CLI tab is pinned to its OWN tab id, not whichever tab has focus, so a
    // background completion lands on the tab that opened it and merely viewing a
    // sibling tab never marks it "context changed".
    let mut app = app();
    let first = open(&mut app);
    let first_owner = app.cli_output.views.get(&first).unwrap().owner;
    // Return to the source tab before opening another independent CLI tab.
    press(&mut app, KeyCode::Char('['), KeyModifiers::NONE);
    let second = open(&mut app);
    let second_owner = app.cli_output.views.get(&second).unwrap().owner;
    assert_ne!(first_owner, second_owner);
    // Finish the FIRST (now background) tab while the SECOND holds focus. With
    // owner-scoping this result is accepted, not rejected as context-changed.
    finish(&mut app, first, Ok("{\"first\":1}".into())).await;
    assert!(!app.cli_output.views.get(&first).unwrap().failed);
    assert!(app
        .cli_output
        .views
        .get(&first)
        .unwrap()
        .text
        .contains("first"));
    assert!(!app
        .cli_output
        .views
        .get(&first)
        .unwrap()
        .text
        .contains("context changed"));
    // status_for reports the background tab's own completed state.
    assert!(app.cli_output.status_for(first).is_ready());
    // Finishing the focused tab works too; neither disturbs the other.
    finish(&mut app, second, Ok("{\"second\":2}".into())).await;
    assert!(app
        .cli_output
        .views
        .get(&first)
        .unwrap()
        .text
        .contains("first"));
    assert!(app
        .cli_output
        .views
        .get(&second)
        .unwrap()
        .text
        .contains("second"));
    // An unknown id is Idle, never a fabricated Ready.
    assert_eq!(
        app.cli_output.status_for(9999),
        crate::async_read::ReadStatus::Idle
    );
}

#[tokio::test]
async fn output_tab_search_jumps_scrolls_sideways_and_esc_clears_before_closing() {
    let mut app = app();
    let id = open(&mut app);
    let values: Vec<String> = (0..120).map(|i| format!("item-{i}")).collect();
    let text = serde_json::to_string_pretty(&serde_json::json!({ "values": values })).unwrap();
    finish(&mut app, id, Ok(text)).await;
    screen(&app, 180, 35);
    press(&mut app, KeyCode::Char('/'), KeyModifiers::NONE);
    assert_eq!(app.mode, Mode::ViewerSearch);
    for c in "item-100".chars() {
        press(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
    }
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.mode, Mode::Normal);
    let top = view(&app).scroll;
    assert!(
        top <= 102 && 102 < top + 33,
        "jumped to the match, scroll {top}"
    );
    assert!(screen(&app, 180, 35).0.contains("/item-100  1 of 1"));
    press(&mut app, KeyCode::Right, KeyModifiers::NONE);
    assert!(app.text_viewer_hscroll_for_test() > 0);
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(active(&app), "the first Esc clears the search");
    assert!(!screen(&app, 180, 35).0.contains("/item-100"));
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(!active(&app), "the second Esc closes the output tab");
}

#[tokio::test]
async fn a_cli_tab_keeps_its_region_when_its_source_tab_moves() {
    let mut app = app();
    app.aws.connected = true;
    let id = open(&mut app);
    // Back to the source tab, which then moves to another Region.
    press(&mut app, KeyCode::Char('['), KeyModifiers::NONE);
    assert_eq!(app.current_service, Service::SnsTopics);
    let west = app.aws.in_region("eu-west-1");
    crate::tab_runtime::set_current_context(&mut app, west);
    // The output was captured in us-east-1 and its tab still reads there.
    finish(&mut app, id, Ok("{\"east\":1}".into())).await;
    let view = app.cli_output.views.get(&id).unwrap();
    assert!(!view.failed, "{}", view.text);
    assert!(view.text.contains("east"));
}
