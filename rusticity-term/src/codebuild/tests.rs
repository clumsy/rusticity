//! App-level tests for CodeBuild › Build projects: registration, the
//! console columns, filter, fresh-only refresh and failure, console and
//! CLI; then the project page: Details from the fresh read only, the Build
//! history and Tags tabs, a failed builds or page read, bookmarks, Event
//! history, Config, related resources and an ARN open. No test makes an AWS
//! request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::codebuild::{BuildArtifact, BuildPhase, BuildReport};
use rusticity_core::finder::{Resource, ResourceKind};

const WEB: &str = "arn:aws:codebuild:us-east-2:123456789012:project/web-build";

fn project(name: &str, source_type: &str, location: &str) -> Project {
    Project {
        name: name.into(),
        arn: format!("arn:aws:codebuild:us-east-2:123456789012:project/{name}"),
        source_type: source_type.into(),
        location: location.into(),
        description: format!("Builds {name}"),
        modified: "2026-12-02 10:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::CodeBuildProjects;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.codebuild_state.list.rows.items = vec![
        project("web-build", "GITHUB", "https://github.com/acme/web.git"),
        project("api-build", "CODEPIPELINE", ""),
    ]
    .into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 45)).unwrap();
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
    let list = &app.codebuild_state.list;
    list.filtered().iter().map(|p| p.name.clone()).collect()
}

#[test]
fn the_list_follows_codeartifact_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("CodeBuild › Build projects"),
        at("CodeArtifact › Repositories") + 1
    );
    assert_eq!(
        Service::CodeBuildProjects.name(),
        "CodeBuild › Build projects"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "codebuild".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::CodeBuildProjects);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "CodeBuild > Build projects");
}

#[test]
fn projects_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::CodeBuildProjects);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.codebuild_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["api-build", "web-build"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Build projects (2)") && text.contains("Name ↑"),
        "{text}"
    );
    assert!(
        text.contains("GitHub") && text.contains("AWS CodePipeline"),
        "{text}"
    );
    assert_eq!(source("NO_SOURCE"), "No source");
    let duration = |s| crate::ui::duration::seconds(Some(s));
    assert_eq!(duration(125), "2m 5s");
    assert_eq!(duration(45), "45s");
    assert_eq!(duration(120), "2m");
    assert_eq!(STATES.style("Succeeded").fg, Some(Color::Green));
    assert_eq!(STATES.style("In progress").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Failed").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.codebuild_state.list.rows.filter = "acme/web".into();
    assert_eq!(names(&app), ["web-build"]);
    app.codebuild_state.list.rows.filter = "project/api-build".into();
    assert_eq!(names(&app), ["api-build"], "hidden columns match too");
    app.codebuild_state.list.rows.filter = "source provider:github".into();
    assert_eq!(names(&app), ["web-build"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.codebuild_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.codebuild_state;
    let what = "CodeBuild projects read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: codebuild:ListProjects")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("codebuild:ListProjects") && !text.contains("acme/web"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url =
        "https://us-east-2.console.aws.amazon.com/codesuite/codebuild/projects?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws codebuild list-projects "), "{line}");
}

fn build(number: i64, status: &str, duration: Option<i64>) -> ProjectBuild {
    ProjectBuild {
        id: format!("web-build:b{number}"),
        number: Some(number),
        status: status.into(),
        source_version: "1a2b3c".into(),
        initiator: "GitHub-Hookshot".into(),
        started: "2026-12-03 10:00:00 (UTC)".into(),
        completed: "2026-12-03 10:02:05 (UTC)".into(),
        duration,
        ..Default::default()
    }
}

fn filter(kind: &str, pattern: &str, exclude: bool) -> rusticity_core::codebuild::WebhookFilter {
    rusticity_core::codebuild::WebhookFilter {
        filter_type: kind.into(),
        pattern: pattern.into(),
        exclude,
    }
}

/// The page read of `web-build`: fresh values the row does not have.
fn detail() -> ProjectDetail {
    ProjectDetail {
        project: Project {
            image: "aws/codebuild/standard:7.0".into(),
            compute_type: "BUILD_GENERAL1_SMALL".into(),
            environment_type: "LINUX_CONTAINER".into(),
            service_role: "arn:aws:iam::123456789012:role/codebuild".into(),
            timeout_minutes: Some(60),
            artifacts_type: "NO_ARTIFACTS".into(),
            tags: vec![("team".into(), "web".into())],
            webhook: Some(rusticity_core::codebuild::Webhook {
                build_type: "BUILD".into(),
                filter_groups: vec![
                    vec![
                        filter("EVENT", "PUSH", false),
                        filter("HEAD_REF", "^refs/heads/main$", false),
                    ],
                    vec![filter("FILE_PATH", "docs/", true)],
                ],
                ..Default::default()
            }),
            config: rusticity_core::codebuild::ProjectConfig {
                privileged: Some(true),
                concurrent_build_limit: Some(2),
                subnets: vec!["subnet-1".into(), "subnet-2".into()],
                buildspec_inline: true,
                log_group: "/codebuild/web".into(),
                ..Default::default()
            },
            ..project("web-build", "GITHUB", "https://github.com/acme/web.git")
        },
        builds: Some(Ok(vec![
            build(9, "SUCCEEDED", Some(125)),
            build(10, "IN_PROGRESS", None),
        ])),
        batches: Some(Ok(vec![rusticity_core::codebuild::ProjectBatch {
            id: "web-build:x1".into(),
            number: Some(3),
            status: "FAILED".into(),
            initiator: "alice".into(),
            duration: Some(300),
            ..Default::default()
        }])),
        builds_next: None,
        batches_next: None,
    }
}

/// The page of `web-build`, its read finished with `result`. Boxed: the
/// app is large, and a test future holding several overflows the stack.
async fn entered(result: Result<ProjectDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "codebuild:project:web-build");
    let view = app.codebuild_state.view.as_mut().expect("Enter opens it");
    let what = "CodeBuild project read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = view.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await);
    app
}

#[tokio::test]
async fn the_details_and_tabs_show_the_fresh_read_newest_build_first() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(app.breadcrumbs(), "CodeBuild > Build projects > web-build");
    let text = screen(&app);
    for field in [
        "Name: web-build",
        "Source provider: GitHub",
        "Repository: https://github.com/acme/web.git",
        "Image: aws/codebuild/standard:7.0",
        "Service role: arn:aws:iam::123456789012:role/codebuild",
        "Timeout: 60 minutes",
        "Queued timeout: -",
        "Artifacts: No artifacts",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Build history ⋮ Batch history ⋮ Project details ⋮ Build triggers ⋮ Tags")
            && text.contains("Build history (2)"),
        "{text}"
    );
    assert!(
        text.contains("2m 5s") && text.contains("2026-12-03 10:02:05 (UTC)"),
        "{text}"
    );
    let view = app.codebuild_state.view.as_ref().unwrap();
    let order: Vec<_> = view.builds.filtered().iter().map(|b| b.number).collect();
    assert_eq!(order, [Some(10), Some(9)], "newest first, 10 after 9");
    assert_eq!(view.builds.visible, BUILDS_SHOWN, "the console columns");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Batch history (1)") && text.contains("web-build:x1") && text.contains("5m"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Project details (") && text.contains("Concurrent build limit"),
        "{text}"
    );
    let view = app.codebuild_state.view.as_ref().unwrap();
    let value = |field: &str| {
        let rows = view.settings.filtered();
        rows.iter()
            .find(|s| s.field == field)
            .unwrap()
            .value
            .clone()
    };
    assert_eq!(value("Concurrent build limit"), "2");
    assert_eq!(value("Privileged"), "Yes");
    assert_eq!(value("Subnets"), "subnet-1, subnet-2");
    assert_eq!(value("Buildspec"), "Use inline buildspec", "never its text");
    assert_eq!(value("Group name"), "/codebuild/web");
    assert_eq!(value("Webhook"), "Enabled");
    assert_eq!(value("Build type"), "Single build");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Build triggers (3)")
            && text.contains("^refs/heads/main$")
            && text.contains("Don't start a build under these conditions"),
        "{text}"
    );
    let view = app.codebuild_state.view.as_ref().unwrap();
    let groups: Vec<_> = view.triggers.filtered().iter().map(|t| t.group).collect();
    assert_eq!(groups, [1, 1, 2], "by group, in API order");
    let sections: Vec<_> = view.settings.filtered().iter().map(|s| s.section).collect();
    let mut seen = sections.clone();
    seen.dedup();
    assert_eq!(
        seen,
        [
            "Project configuration",
            "Source",
            "Primary source webhook events",
            "Environment",
            "Buildspec",
            "Artifacts",
            "Logs"
        ],
        "in console order, no batch section without batch builds"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Name: web-build"), "{text}");
    assert!(text.contains("Image: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn failed_builds_leave_the_page_and_a_failed_read_fails_it() {
    let app = entered(Ok(ProjectDetail {
        builds: Some(Err("CodeBuild ListBuildsForProject: AccessDenied".into())),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListBuildsForProject"), "{text}");
    assert!(text.contains("Timeout: 60 minutes"), "the details stay");

    let denied = "AccessDenied: codebuild:BatchGetProjects";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Image: unavailable"), "{text}");
    assert!(!text.contains("GitHub-Hookshot"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_project() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/codesuite/codebuild/projects/web-build/history?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WEB));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("list-builds-for-project", r#""projectName":"web-build""#),
        (
            "list-build-batches-for-project",
            r#""projectName":"web-build""#,
        ),
        ("batch-get-projects", r#""names":["web-build"]"#),
        ("batch-get-projects", r#""names":["web-build"]"#),
        ("batch-get-projects", r#""names":["web-build"]"#),
    ] {
        let text = line(&app);
        let start = format!("aws codebuild {operation} ");
        assert!(text.starts_with(&start) && text.contains(input), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

fn build_detail() -> BuildDetail {
    BuildDetail {
        build: ProjectBuild {
            arn: "arn:aws:codebuild:us-east-2:123456789012:build/web-build:b10".into(),
            current_phase: "BUILD".into(),
            ..build(10, "IN_PROGRESS", None)
        },
        project: "web-build".into(),
        source_type: "GITHUB".into(),
        location: "https://github.com/acme/web.git".into(),
        requested_version: "main".into(),
        image: "aws/codebuild/standard:7.0".into(),
        log_group: "/aws/codebuild/web-build".into(),
        log_stream: "b10".into(),
        phases: vec![
            BuildPhase {
                name: "SUBMITTED".into(),
                status: "SUCCEEDED".into(),
                duration: Some(0),
                ..Default::default()
            },
            BuildPhase {
                name: "PROVISIONING".into(),
                status: "SUCCEEDED".into(),
                duration: Some(42),
                ..Default::default()
            },
            BuildPhase {
                name: "BUILD".into(),
                ..Default::default()
            },
        ],
        artifacts: vec![BuildArtifact {
            location: "arn:aws:s3:::acme-out/site.zip".into(),
            sha256: "abc123".into(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn report() -> BuildReport {
    BuildReport {
        name: "web-tests:r1".into(),
        arn: "arn:aws:codebuild:us-east-2:123456789012:report/web-tests:r1".into(),
        kind: "TEST".into(),
        status: "FAILED".into(),
        duration_ms: Some(2500),
        total: Some(10),
        passed: Some(8),
        failed: Some(2),
        line_coverage: Some(85.31),
        ..Default::default()
    }
}

fn page(reports: Result<Vec<BuildReport>, String>) -> BuildPage {
    BuildPage {
        build: build_detail(),
        reports,
    }
}

/// The newest build of `web-build` entered from Build history, its read
/// finished with `result`.
async fn built(result: Result<BuildPage, String>) -> Box<App> {
    let mut app = Box::pin(entered(Ok(detail()))).await;
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "codebuild:build:web-build:b10");
    let build = build_of_mut(&mut app).expect("Enter opens the build");
    let what = "CodeBuild build read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = build.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await);
    app
}

#[tokio::test]
async fn enter_on_a_build_opens_its_status_phases_artifacts_and_logs() {
    let mut app = built(Ok(page(Ok(vec![report()])))).await;
    assert_eq!(
        app.breadcrumbs(),
        "CodeBuild > Build projects > web-build > web-build:b10"
    );
    let text = screen(&app);
    for field in [
        "Build ID: web-build:b10",
        "Status: In progress",
        "Current phase: BUILD",
        "Resolved source version: 1a2b3c",
        "Phase details ⋮ Artifacts ⋮ Reports ⋮ Logs",
        "Phase details (3)",
        "PROVISIONING",
        "42s",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    let build = build_of(&app).unwrap();
    let order: Vec<_> = build
        .phases
        .filtered()
        .iter()
        .map(|p| p.name.clone())
        .collect();
    assert_eq!(order, ["SUBMITTED", "PROVISIONING", "BUILD"], "as they ran");
    let url = "https://us-east-2.console.aws.amazon.com/codesuite/codebuild/123456789012/projects/web-build/build/web-build%3Ab10/?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws codebuild batch-get-builds ") && line.contains("web-build:b10"),
        "{line}"
    );

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Artifacts (1)") && text.contains("Primary") && text.contains("abc123"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in ["Reports (1)", "web-tests:r1", "Test", "2s", "85.3%"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws codebuild batch-get-reports ")
            && line.contains("report/web-tests:r1"),
        "{line}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("/aws/codebuild/web-build"), "{text}");
    let enter = handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), app.mode);
    assert!(
        crate::finder::navigation::opens(&app, enter),
        "the event loop opens it"
    );
    press(&mut app, KeyCode::Enter);
    let pending = app
        .resource_finder
        .pending_open
        .clone()
        .expect("its log group");
    assert_eq!(
        (pending.kind, pending.id.as_str(), pending.region.as_str()),
        (
            ResourceKind::LogGroup,
            "/aws/codebuild/web-build",
            "us-east-2"
        )
    );

    press(&mut app, KeyCode::Esc);
    assert!(build_of(&app).is_none(), "Esc goes back to the project");
    assert_eq!(app.breadcrumbs(), "CodeBuild > Build projects > web-build");
    assert!(screen(&app).contains("Build history (2)"));
}

#[tokio::test]
async fn a_failed_build_read_fails_only_the_build_page() {
    let app = built(Err("AccessDenied: codebuild:BatchGetBuilds".into())).await;
    let text = screen(&app);
    assert!(text.contains("Status: unavailable"), "{text}");

    let mut app = built(Ok(page(Err(
        "CodeBuild BatchGetReports: AccessDenied".into()
    ))))
    .await;
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("BatchGetReports") && text.contains("Status: In progress"),
        "the build stays: {text}"
    );
    let app = built(Err("AccessDenied: codebuild:BatchGetBuilds".into())).await;
    let text = screen(&app);
    assert!(
        text.contains("Build ID: web-build:b10") && text.contains("Status: unavailable"),
        "{text}"
    );
    assert!(text.contains("codebuild:BatchGetBuilds"), "{text}");
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn projects_are_bookmarkable_targets_of_event_history_and_config() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    let api = "arn:aws:codebuild:us-east-2:123456789012:project/api-build";
    for (app, name, arn) in [(&list, "api-build", api), (&page, "web-build", WEB)] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.arn.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::BuildProject, name, arn, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [name, arn]);
        assert_eq!(region, "us-east-2");
        assert!(
            crate::config_timeline::available(app),
            "Config records them"
        );
    }
}

#[tokio::test]
async fn a_project_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WEB).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::BuildProject, "web-build")
    );
    let mut app = Box::new(App::new_without_client(
        "beta".into(),
        Some("eu-west-1".into()),
    ));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::CodeBuildProjects);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.codebuild_state.pending.as_deref(), Some("web-build"));
    let scope = scope(&app);
    let state = &mut app.codebuild_state;
    let what = "CodeBuild projects read";
    let projects = vec![
        project("api-build", "CODEPIPELINE", ""),
        project("web-build", "GITHUB", "https://github.com/acme/web.git"),
    ];
    state.drive(&scope, what, async { Ok(projects) }).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.codebuild_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "web-build");
    assert_eq!(app.codebuild_state.list.rows.items.len(), 1, "only its row");
}

#[tokio::test]
async fn ctrl_l_reads_what_the_project_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, name) in [(list, "api-build"), (page, "web-build")] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(selected.id, name, "the entered page, else the selected row");
        assert!(crate::finder::State::related_available(&app));
        assert!(
            screen(&app).contains("^l related"),
            "the status bar says so"
        );
        press_ctrl(&mut app, 'l');
        assert_eq!(app.mode, Mode::ResourceFinder);
        assert_eq!(app.resource_finder.related_source.as_ref(), Some(&selected));
    }
}

#[tokio::test]
async fn m_reads_one_more_page_of_the_build_history_and_esc_cancels_it() {
    let mut app = entered(Ok(ProjectDetail {
        builds_next: Some("2:tok".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("Build history (2+)"), "{text}");
    let busy = |app: &App| {
        app.codebuild_state
            .view
            .as_ref()
            .unwrap()
            .builds_more
            .is_busy()
    };
    assert!(!busy(&app));
    press(&mut app, KeyCode::Char('m'));
    assert!(busy(&app), "the read of the next page is queued");
    press(&mut app, KeyCode::Esc);
    assert!(!busy(&app), "Esc cancels it");
    assert!(app.codebuild_state.view.is_some(), "and stays on the page");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('m'));
    let view = app.codebuild_state.view.as_ref().unwrap();
    assert!(
        !view.batches_more.is_busy(),
        "Batch history has no next page"
    );
    let text = screen(&app);
    assert!(text.contains("Batch history (1)"), "{text}");
}
