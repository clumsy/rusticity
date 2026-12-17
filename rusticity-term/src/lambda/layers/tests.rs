//! App-level tests for Lambda › Layers: registration, the console columns,
//! filter, fresh-only refresh and failure, console and CLI; then the layer
//! page: Details from the newest version's fresh read only, the Versions
//! and Permissions tabs, a failed section or page read, bookmarks, Event
//! history, related resources and an ARN open. No test makes an AWS
//! request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};
use rusticity_core::lambda::layers::VersionContent;

const DEPS_ARN: &str = "arn:aws:lambda:us-east-2:999999999999:layer:deps";
const TOOLS_ARN: &str = "arn:aws:lambda:us-east-2:999999999999:layer:tools";

fn deps() -> Layer {
    Layer {
        name: "deps".into(),
        arn: DEPS_ARN.into(),
        latest_version: Some(3),
        version_arn: format!("{DEPS_ARN}:3"),
        runtimes: vec!["python3.12".into(), "python3.13".into()],
        architectures: vec!["arm64".into()],
        description: "shared deps".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
    }
}

fn tools() -> Layer {
    Layer {
        name: "tools".into(),
        arn: TOOLS_ARN.into(),
        latest_version: Some(1),
        version_arn: format!("{TOOLS_ARN}:1"),
        runtimes: vec!["nodejs22.x".into()],
        architectures: vec!["x86_64".into()],
        description: "cli tools".into(),
        created: "2026-11-01 10:00:00 (UTC)".into(),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::LambdaLayers;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.lambda_layers_state.list.rows.items = vec![tools(), deps()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(240, 60)).unwrap();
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
    let list = &app.lambda_layers_state.list;
    list.filtered().iter().map(|l| l.name.clone()).collect()
}

#[test]
fn the_list_follows_lambda_applications_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("Lambda › Layers"), at("Lambda › Applications") + 1);
    assert_eq!(Service::LambdaLayers.name(), "Lambda › Layers");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "lambda › layers".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::LambdaLayers);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "Lambda > Layers");
}

#[test]
fn layers_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::LambdaLayers);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.lambda_layers_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["deps", "tools"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Layers (2)") && text.contains("Name ↑"),
        "{text}"
    );
    for cell in [
        "python3.12, python3.13",
        "arm64",
        "shared deps",
        "nodejs22.x",
        "2026-12-01 10:00:00 (UTC)",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(
        !text.contains(DEPS_ARN),
        "the ARN is in Preferences: {text}"
    );
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.lambda_layers_state.list.rows.filter = "nodejs".into();
    assert_eq!(names(&app), ["tools"]);
    app.lambda_layers_state.list.rows.filter = "layer:deps".into();
    assert_eq!(names(&app), ["deps"], "hidden columns match too");
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.lambda_layers_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.lambda_layers_state;
    let what = "Lambda layers read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: lambda:ListLayers")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("lambda:ListLayers") && !text.contains("shared deps"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/lambda/home?region=us-east-2#/layers";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(DEPS_ARN));
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws lambda list-layers ") && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of `deps`: its versions, content and policy.
fn detail() -> LayerDetail {
    LayerDetail {
        layer: deps(),
        license: "MIT".into(),
        versions: vec![
            LayerVersion {
                version: 3,
                arn: format!("{DEPS_ARN}:3"),
                created: "2026-12-01 10:00:00 (UTC)".into(),
                runtimes: vec!["python3.13".into()],
                architectures: vec!["arm64".into()],
                description: "newest".into(),
                license: "MIT".into(),
            },
            LayerVersion {
                version: 2,
                arn: format!("{DEPS_ARN}:2"),
                created: "2026-11-15 10:00:00 (UTC)".into(),
                description: "older".into(),
                ..Default::default()
            },
        ],
        content: Ok(VersionContent {
            code_size: Some(2048),
            code_sha256: "abc123=".into(),
            signing_profile_version_arn: String::new(),
            signing_job_arn: String::new(),
        }),
        policy: Some(Ok(vec![Statement {
            sid: "share".into(),
            effect: "Allow".into(),
            principal: "111111111111".into(),
            action: "lambda:GetLayerVersion".into(),
            resource: format!("{DEPS_ARN}:3"),
            ..Default::default()
        }])),
    }
}

/// The page of `deps`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<LayerDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "lambda:layer:deps");
    let view = app
        .lambda_layers_state
        .view
        .as_mut()
        .expect("Enter opens it");
    assert_eq!(view.source.name, "deps", "the first by name");
    let what = "Lambda layer read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = view.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await);
    app
}

#[tokio::test]
async fn the_details_and_tabs_show_the_fresh_read() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(app.breadcrumbs(), "Lambda > Layers > deps");
    let text = screen(&app);
    for field in [
        "Layer name: deps",
        "Latest version: 3",
        "License: MIT",
        "SHA-256: abc123=",
        "Signing job ARN: -",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(text.contains("Versions ⋮ Permissions"), "{text}");
    for cell in ["newest", "older", "2026-11-15 10:00:00 (UTC)"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in ["share", "111111111111", "lambda:GetLayerVersion"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Layer name: deps"), "{text}");
    assert!(text.contains("License: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(LayerDetail {
        content: Err("Lambda GetLayerVersion: AccessDenied".into()),
        policy: Some(Err("Lambda GetLayerVersionPolicy: AccessDenied".into())),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("SHA-256: unavailable"), "{text}");
    assert!(text.contains("License: MIT"), "the rest stays: {text}");
    assert!(text.contains("newest"), "{text}");
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("GetLayerVersionPolicy"));

    let app = entered(Err("AccessDenied: lambda:ListLayerVersions".into())).await;
    let text = screen(&app);
    assert!(text.contains("License: unavailable"), "{text}");
    assert!(!text.contains("newest"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_layer() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/lambda/home?region=us-east-2#/layers/deps/versions/3";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(DEPS_ARN));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    let text = line(&app);
    assert!(
        text.starts_with("aws lambda list-layer-versions ") && text.contains(DEPS_ARN),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = line(&app);
    assert!(
        text.starts_with("aws lambda get-layer-version-policy ")
            && text.contains(r#""VersionNumber":3"#),
        "{text}"
    );
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn layers_are_bookmarkable_targets_of_event_history() {
    let mut list = Box::new(app());
    press(&mut list, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, id, name, names) in [
        (&list, "tools", "tools", ["tools", TOOLS_ARN]),
        (&page, "deps", "deps", ["deps", DEPS_ARN]),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::LambdaLayer, id, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, found, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(found, names);
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn ctrl_l_reads_what_the_layer_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, id) in [(list, "deps"), (page, "deps")] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(selected.id, id, "the entered page, else the selected row");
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

#[test]
fn a_layer_found_by_its_arn_copies_its_describe_call() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(DEPS_ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws lambda list-layer-versions ")
            && line.contains(r#""LayerName":"deps""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn a_layer_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(DEPS_ARN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::LambdaLayer, "deps")
    );
    let mut app = Box::new(App::new_without_client(
        "beta".into(),
        Some("eu-west-1".into()),
    ));
    app.aws.config.account_id = "999999999999".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::LambdaLayers);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.lambda_layers_state.pending.as_deref(), Some("deps"));
    let scope = scope(&app);
    let state = &mut app.lambda_layers_state;
    let what = "Lambda layers read";
    state
        .drive(&scope, what, async { Ok(vec![tools(), deps()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.lambda_layers_state.view.as_ref().expect("its page");
    assert_eq!(<Tables as crate::vpc::page::Page>::id(&view.source), "deps");
    assert_eq!(app.breadcrumbs(), "Lambda > Layers > deps");
}
