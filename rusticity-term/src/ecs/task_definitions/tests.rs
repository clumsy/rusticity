//! App-level tests for ECS › Task definitions: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the family page: Details of the latest revision from the fresh read
//! only, the Containers, Revisions and Tags tabs, a failed read,
//! bookmarks, Event history, related resources and an ARN open. A container
//! shows variable names, never values. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const WEB_2: &str = "arn:aws:ecs:us-east-2:999999999999:task-definition/web:2";
const WEB_1: &str = "arn:aws:ecs:us-east-2:999999999999:task-definition/web:1";
const BATCH_7: &str = "arn:aws:ecs:us-east-2:999999999999:task-definition/batch:7";

fn web() -> TaskDefinitionFamily {
    TaskDefinitionFamily {
        family: "web".into(),
        latest_revision: 2,
        latest_arn: WEB_2.into(),
        revisions: vec![
            Revision {
                revision: 2,
                arn: WEB_2.into(),
            },
            Revision {
                revision: 1,
                arn: WEB_1.into(),
            },
        ],
    }
}

fn batch() -> TaskDefinitionFamily {
    TaskDefinitionFamily {
        family: "batch".into(),
        latest_revision: 7,
        latest_arn: BATCH_7.into(),
        revisions: vec![Revision {
            revision: 7,
            arn: BATCH_7.into(),
        }],
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::EcsTaskDefinitions;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.ecs_task_definitions_state.list.rows.items = vec![web(), batch()].into();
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

fn families(app: &App) -> Vec<String> {
    let list = &app.ecs_task_definitions_state.list;
    list.filtered().iter().map(|t| t.family.clone()).collect()
}

#[test]
fn the_list_follows_ecs_clusters_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("ECS › Task definitions"), at("ECS › Clusters") + 1);
    assert_eq!(Service::EcsTaskDefinitions.name(), "ECS › Task definitions");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "ecs › task".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::EcsTaskDefinitions);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "ECS > Task definitions");
}

#[test]
fn families_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::EcsTaskDefinitions);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.ecs_task_definitions_state.list.visible, SHOWN);
    assert_eq!(families(&app), ["batch", "web"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Task definitions (2)") && text.contains("Task definition ↑"),
        "{text}"
    );
    assert!(!text.contains(WEB_2), "the ARN is in Preferences: {text}");
}

#[test]
fn the_filter_matches_every_column() {
    let mut app = app();
    app.ecs_task_definitions_state.list.rows.filter = "web".into();
    assert_eq!(families(&app), ["web"]);
    app.ecs_task_definitions_state.list.rows.filter = "batch:7".into();
    assert_eq!(families(&app), ["batch"], "hidden columns match too");
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.ecs_task_definitions_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.ecs_task_definitions_state;
    let what = "ECS task definitions read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: ecs:ListTaskDefinitions")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(text.contains("ecs:ListTaskDefinitions"), "{text}");
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/ecs/v2/task-definitions?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(BATCH_7));
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws ecs list-task-definitions ")
            && line.contains(r#""status":"ACTIVE""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of `web`: its latest revision described.
fn detail() -> TaskDefinitionDetail {
    TaskDefinitionDetail {
        family: web(),
        arn: WEB_2.into(),
        status: "ACTIVE".into(),
        compatibilities: vec!["EC2".into(), "FARGATE".into()],
        launch_types: vec!["FARGATE".into()],
        network_mode: "awsvpc".into(),
        cpu: "512".into(),
        memory: "1024".into(),
        operating_system: "LINUX".into(),
        architecture: "ARM64".into(),
        task_role: "arn:aws:iam::999999999999:role/web-task".into(),
        execution_role: "arn:aws:iam::999999999999:role/web-exec".into(),
        created: "2026-12-01T10:00:00Z".into(),
        containers: vec![Container {
            name: "app".into(),
            image: "999999999999.dkr.ecr.us-east-2.amazonaws.com/web:2".into(),
            cpu: 256,
            memory: Some(512),
            memory_reservation: Some(256),
            ports: vec!["8080/tcp".into()],
            essential: Some(true),
            log_driver: "awslogs".into(),
            log_group: "/ecs/web".into(),
            environment: vec!["STAGE".into()],
            secrets: vec!["arn:aws:secretsmanager:us-east-2:999999999999:secret:db-AbCd".into()],
        }],
        tags: vec![("team".into(), "web".into())],
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<TaskDefinitionDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "ecs:task-definition:web");
    let view = app
        .ecs_task_definitions_state
        .view
        .as_mut()
        .expect("Enter opens it");
    assert_eq!(view.source.family, "web");
    let what = "ECS task definition read failed";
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
    assert_eq!(app.breadcrumbs(), "ECS > Task definitions > web");
    let text = screen(&app);
    for field in [
        "Task definition family: web",
        "Latest revision: 2",
        "Status: Active",
        "Compatibilities: EC2, FARGATE",
        "Network mode: awsvpc",
        "Task CPU: 512",
        "Operating system/Architecture: Linux/ARM64",
        "Task role: arn:aws:iam::999999999999:role/web-task",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Containers (1) ⋮ Revisions (2) ⋮ Tags (1)"),
        "{text}"
    );
    for cell in [
        "app",
        "512 / 256",
        "8080/tcp",
        "/ecs/web",
        "STAGE",
        "secret:db-AbCd",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains(WEB_1) && text.contains(WEB_2), "{text}");
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("team"));
}

#[tokio::test]
async fn a_page_shows_only_the_family_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Task definition family: web"), "{text}");
    assert!(text.contains("Network mode: …"), "nothing read yet: {text}");
}

#[tokio::test]
async fn a_failed_read_fails_the_page() {
    let app = entered(Err("AccessDenied: ecs:DescribeTaskDefinition".into())).await;
    let text = screen(&app);
    assert!(text.contains("Network mode: unavailable"), "{text}");
    assert!(!text.contains("/ecs/web"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_family() {
    let app = entered(Ok(detail())).await;
    let url =
        "https://us-east-2.console.aws.amazon.com/ecs/v2/task-definitions/web?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WEB_2));
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws ecs describe-task-definition ")
            && line.contains(WEB_2)
            && line.contains(r#""include":["TAGS"]"#),
        "{line}"
    );
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn task_definitions_are_bookmarkable_targets_of_event_history() {
    let mut list = Box::new(app());
    press(&mut list, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, id, name, names) in [
        (&list, "web", "web", ["web", WEB_2]),
        (&page, "web", "web", ["web", WEB_2]),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::EcsTaskDefinition, id, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, found, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(found, names);
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn ctrl_l_reads_what_the_task_definition_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, id) in [(list, "batch"), (page, "web")] {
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
fn a_task_definition_found_by_its_arn_copies_its_describe_call() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(WEB_2).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws ecs describe-task-definition ")
            && line.contains(&format!(r#""taskDefinition":"{WEB_2}""#))
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn a_task_definition_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WEB_2).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::EcsTaskDefinition, "web")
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
    assert_eq!(app.current_service, Service::EcsTaskDefinitions);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(
        app.ecs_task_definitions_state.pending.as_deref(),
        Some("web")
    );
    let scope = scope(&app);
    let state = &mut app.ecs_task_definitions_state;
    let what = "ECS task definitions read";
    state
        .drive(&scope, what, async { Ok(vec![web(), batch()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app
        .ecs_task_definitions_state
        .view
        .as_ref()
        .expect("its page");
    assert_eq!(<Tables as crate::vpc::page::Page>::id(&view.source), "web");
    assert_eq!(app.breadcrumbs(), "ECS > Task definitions > web");
}
