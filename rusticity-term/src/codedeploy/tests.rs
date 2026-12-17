//! App-level tests for CodeDeploy › Applications: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the application page: Details from the fresh read only, the Deployment
//! groups, Deployments and Tags tabs, a failed section or page read,
//! bookmarks, Event history, related resources and an ARN open. No test
//! makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const WEB_ARN: &str = "arn:aws:codedeploy:us-east-2:999999999999:application:web";

fn web() -> Application {
    Application {
        name: "web".into(),
        id: "id-web".into(),
        arn: WEB_ARN.into(),
        compute_platform: "Server".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn api() -> Application {
    Application {
        name: "api".into(),
        id: "id-api".into(),
        arn: "arn:aws:codedeploy:us-east-2:999999999999:application:api".into(),
        compute_platform: "ECS".into(),
        created: "2026-12-02 10:00:00 (UTC)".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::CodeDeployApplications;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.codedeploy_state.list.rows.items = vec![web(), api()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(300, 50)).unwrap();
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
    let list = &app.codedeploy_state.list;
    list.filtered().iter().map(|a| a.name.clone()).collect()
}

#[test]
fn the_list_follows_codeconnections_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("CodeDeploy › Applications"),
        at("CodeConnections › Connections") + 1
    );
    assert_eq!(
        Service::CodeDeployApplications.name(),
        "CodeDeploy › Applications"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "codedeploy".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::CodeDeployApplications);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "CodeDeploy > Applications");
}

#[test]
fn applications_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::CodeDeployApplications);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.codedeploy_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["api", "web"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Applications (2)") && text.contains("Name ↑"),
        "{text}"
    );
    for cell in ["ECS", "EC2/On-premises", "2026-12-01 10:00:00 (UTC)"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(!text.contains(WEB_ARN), "the ARN is hidden: {text}");
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.codedeploy_state.list.rows.filter = "ecs".into();
    assert_eq!(names(&app), ["api"]);
    app.codedeploy_state.list.rows.filter = "application:web".into();
    assert_eq!(names(&app), ["web"], "hidden columns match too");
    app.codedeploy_state.list.rows.filter = "application id:id-api".into();
    assert_eq!(names(&app), ["api"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.codedeploy_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.codedeploy_state;
    let what = "CodeDeploy applications read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: codedeploy:ListApplications")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("codedeploy:ListApplications") && !text.contains("EC2/On-premises"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/codesuite/codedeploy/applications?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws deploy list-applications ") && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of `web`: fresh values the row does not have.
fn detail() -> ApplicationDetail {
    ApplicationDetail {
        application: Application {
            linked_to_github: true,
            ..web()
        },
        groups: Some(Ok(vec![DeploymentGroup {
            name: "prod".into(),
            id: "g-prod".into(),
            deployment_config: "CodeDeployDefault.OneAtATime".into(),
            service_role: "arn:aws:iam::999999999999:role/deploy".into(),
            last_status: "FAILED".into(),
            last_attempted: "2026-12-03 10:00:00 (UTC)".into(),
            auto_scaling_groups: vec!["web-asg".into()],
            ..Default::default()
        }])),
        deployments: Some(Ok(vec![Deployment {
            id: "d-ABC123".into(),
            status: "IN_PROGRESS".into(),
            group: "prod".into(),
            config: "CodeDeployDefault.OneAtATime".into(),
            created: "2026-12-03 10:00:00 (UTC)".into(),
            completed: String::new(),
        }]
        .into())),
        revisions: Some(Ok(vec![Revision {
            kind: "S3".into(),
            location: "s3://builds/web.zip".into(),
            description: "release".into(),
            groups: vec!["prod".into()],
            registered: "2026-12-01 10:00:00 (UTC)".into(),
            first_used: "2026-12-02 10:00:00 (UTC)".into(),
            last_used: "2026-12-03 10:00:00 (UTC)".into(),
        }]
        .into())),
        tags: Some(Ok(vec![("team".into(), "web".into())])),
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<ApplicationDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "codedeploy:application:web");
    let view = app.codedeploy_state.view.as_mut().expect("Enter opens it");
    let what = "CodeDeploy application read failed";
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
    assert_eq!(app.breadcrumbs(), "CodeDeploy > Applications > web");
    let text = screen(&app);
    for field in [
        "Application name: web",
        "Compute platform: EC2/On-premises",
        "Application ID: id-web",
        "Linked to GitHub: Yes",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Deployment groups ⋮ Deployments ⋮ Revisions ⋮ Tags")
            && text.contains("Deployment groups (1)"),
        "{text}"
    );
    for cell in ["prod", "CodeDeployDefault.OneAtATime", "Failed", "web-asg"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in ["Deployments (1)", "d-ABC123", "In progress", "prod"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in [
        "Revisions (1)",
        "s3://builds/web.zip",
        "Amazon S3",
        "release",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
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
    assert!(text.contains("Application name: web"), "{text}");
    assert!(
        text.contains("Application ID: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(ApplicationDetail {
        groups: Some(Err("CodeDeploy ListDeploymentGroups: AccessDenied".into())),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListDeploymentGroups"), "{text}");
    assert!(text.contains("Application ID: id-web"), "the details stay");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("d-ABC123"), "{text}");

    let app = entered(Err("AccessDenied: codedeploy:GetApplication".into())).await;
    let text = screen(&app);
    assert!(text.contains("Application ID: unavailable"), "{text}");
    assert!(!text.contains("web-asg"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_application() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/codesuite/codedeploy/applications/web?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WEB_ARN));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("list-deployment-groups", r#""applicationName":"web""#),
        ("list-deployments", r#""applicationName":"web""#),
        ("list-application-revisions", r#""sortBy":"lastUsedTime""#),
        ("list-tags-for-resource", WEB_ARN),
    ] {
        let text = line(&app);
        let start = format!("aws deploy {operation} ");
        assert!(text.starts_with(&start) && text.contains(input), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn applications_are_bookmarkable_targets_of_event_history() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, name) in [(&list, "api"), (&page, "web")] {
        let selected = crate::finder::related::selected(app).unwrap();
        let found = (
            selected.kind,
            selected.id.as_str(),
            selected.name.as_str(),
            selected.region.as_str(),
        );
        assert_eq!(
            found,
            (ResourceKind::CodeDeployApplication, name, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names[0], name);
        assert!(names[1].ends_with(&format!(":{name}")), "{names:?}");
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn an_application_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WEB_ARN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::CodeDeployApplication, "web")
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
    assert_eq!(app.current_service, Service::CodeDeployApplications);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.codedeploy_state.pending.as_deref(), Some("web"));
    let scope = scope(&app);
    let state = &mut app.codedeploy_state;
    let what = "CodeDeploy applications read";
    state
        .drive(&scope, what, async { Ok(vec![api(), web()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.codedeploy_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "web");
    assert_eq!(
        app.codedeploy_state.list.rows.items.len(),
        1,
        "only its row"
    );
    assert_eq!(app.breadcrumbs(), "CodeDeploy > Applications > web");
}

#[test]
fn an_application_found_by_its_arn_copies_get_application() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(WEB_ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws deploy get-application ")
            && line.contains(r#""applicationName":"web""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_application_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, name) in [(list, "api"), (page, "web")] {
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
async fn deployments_read_up_to_their_cap_show_a_plus_after_the_count() {
    let full = detail();
    let rows = full.deployments.clone().unwrap().unwrap().rows;
    let mut app = entered(Ok(ApplicationDetail {
        deployments: Some(Ok(rusticity_core::pagination::Capped {
            rows,
            complete: false,
        })),
        ..full
    }))
    .await;
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Deployments (1+)"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Revisions (1)") && !text.contains("Revisions (1+)"),
        "{text}"
    );
}
