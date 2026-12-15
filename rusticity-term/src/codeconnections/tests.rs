//! App-level tests for CodeConnections › Connections: registration, the
//! console columns, filter, fresh-only refresh and failure, console and
//! CLI; then the connection page: Details from the fresh read only, the
//! Tags tab, a failed section or page read, bookmarks, Event history,
//! related resources and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const WEB_ARN: &str = "arn:aws:codeconnections:us-east-2:999999999999:connection/aaaa-1111";

fn web() -> Connection {
    Connection {
        name: "web".into(),
        arn: WEB_ARN.into(),
        provider: "GitHub".into(),
        status: "AVAILABLE".into(),
        owner_account: "999999999999".into(),
        host_arn: String::new(),
    }
}

fn api() -> Connection {
    Connection {
        name: "api".into(),
        arn: "arn:aws:codeconnections:us-east-2:999999999999:connection/bbbb-2222".into(),
        provider: "GitLabSelfManaged".into(),
        status: "PENDING".into(),
        owner_account: "999999999999".into(),
        host_arn: "arn:aws:codeconnections:us-east-2:999999999999:host/h-1".into(),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::CodeConnectionsConnections;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.codeconnections_state.list.rows.items = vec![web(), api()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(240, 50)).unwrap();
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
    let list = &app.codeconnections_state.list;
    list.filtered().iter().map(|c| c.name.clone()).collect()
}

#[test]
fn the_list_follows_codecommit_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("CodeConnections › Connections"),
        at("CodeCommit › Repositories") + 1
    );
    assert_eq!(
        Service::CodeConnectionsConnections.name(),
        "CodeConnections › Connections"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "codeconnections".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::CodeConnectionsConnections);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "CodeConnections > Connections");
}

#[test]
fn connections_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::CodeConnectionsConnections);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.codeconnections_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["api", "web"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Connections (2)") && text.contains("Name ↑"),
        "{text}"
    );
    for cell in [
        "GitHub",
        "GitLab self-managed",
        "Available",
        "Pending",
        WEB_ARN,
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(!text.contains("host/h-1"), "the host is hidden: {text}");
    assert_eq!(STATES.style("Available").fg, Some(Color::Green));
    assert_eq!(STATES.style("Pending").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Error").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.codeconnections_state.list.rows.filter = "pending".into();
    assert_eq!(names(&app), ["api"]);
    app.codeconnections_state.list.rows.filter = "host/h-1".into();
    assert_eq!(names(&app), ["api"], "hidden columns match too");
    app.codeconnections_state.list.rows.filter = "provider:github".into();
    assert_eq!(names(&app), ["web"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.codeconnections_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.codeconnections_state;
    let what = "CodeConnections connections read";
    let denied = async {
        Err(anyhow::anyhow!(
            "AccessDenied: codeconnections:ListConnections"
        ))
    };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("codeconnections:ListConnections") && !text.contains("GitHub"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url =
        "https://us-east-2.console.aws.amazon.com/codesuite/settings/connections?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws codeconnections list-connections ")
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of `web`: fresh values the row does not have.
fn detail() -> ConnectionDetail {
    ConnectionDetail {
        connection: Connection {
            status: "ERROR".into(),
            ..web()
        },
        host: Ok(Some(rusticity_core::codeconnections::Host {
            name: "ghes".into(),
            arn: "arn:aws:codeconnections:us-east-2:999999999999:host/h-1".into(),
            provider: "GitHubEnterpriseServer".into(),
            endpoint: "https://git.example.com".into(),
            status: "AVAILABLE".into(),
        })),
        tags: Ok(vec![("team".into(), "web".into())]),
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<ConnectionDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(
        &app,
        format!("codeconnections:connection:{WEB_ARN}"),
    );
    let view = app
        .codeconnections_state
        .view
        .as_mut()
        .expect("Enter opens it");
    let what = "CodeConnections connection read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = view.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(Box::pin(poll(&mut app)).await);
    app
}

#[tokio::test]
async fn the_details_and_tags_show_the_fresh_read() {
    let app = entered(Ok(detail())).await;
    assert_eq!(
        app.breadcrumbs(),
        "CodeConnections > Connections > web",
        "named by its name, not its ARN"
    );
    let text = screen(&app);
    for field in [
        "Connection name: web",
        "Provider: GitHub",
        "Status: Error",
        "Owner account ID: 999999999999",
        "Host name: ghes",
        "Host status: Available",
        "Provider endpoint: https://git.example.com",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Connection name: web"), "{text}");
    assert!(text.contains("Provider: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn a_failed_tag_read_leaves_the_page_and_a_failed_read_fails_it() {
    let app = entered(Ok(ConnectionDetail {
        tags: Err("CodeConnections ListTagsForResource: AccessDenied".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListTagsForResource"), "{text}");
    assert!(text.contains("Provider: GitHub"), "the details stay");

    let app = entered(Err("AccessDenied: codeconnections:GetConnection".into())).await;
    let text = screen(&app);
    assert!(text.contains("Provider: unavailable"), "{text}");
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_connection() {
    let app = entered(Ok(detail())).await;
    let url =
        "https://us-east-2.console.aws.amazon.com/codesuite/settings/connections?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WEB_ARN));
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws codeconnections list-tags-for-resource ") && line.contains(WEB_ARN),
        "{line}"
    );
}

#[tokio::test]
async fn connections_are_bookmarkable_targets_of_event_history_by_arn() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, arn) in [
        (
            &list,
            "arn:aws:codeconnections:us-east-2:999999999999:connection/bbbb-2222",
        ),
        (&page, WEB_ARN),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::CodeConnection, arn, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [arn]);
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn a_connection_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WEB_ARN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::CodeConnection, WEB_ARN)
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
    assert_eq!(app.current_service, Service::CodeConnectionsConnections);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.codeconnections_state.pending.as_deref(), Some(WEB_ARN));
    let scope = scope(&app);
    let state = &mut app.codeconnections_state;
    let what = "CodeConnections connections read";
    state
        .drive(&scope, what, async { Ok(vec![api(), web()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.codeconnections_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "web");
    assert_eq!(
        app.codeconnections_state.list.rows.items.len(),
        1,
        "only its row"
    );
}

#[test]
fn a_connection_found_by_its_arn_copies_get_connection() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(WEB_ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    let input = format!(r#""ConnectionArn":"{WEB_ARN}""#);
    assert!(
        line.starts_with("aws codeconnections get-connection ")
            && line.contains(&input)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_connection_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, arn) in [
        (
            list,
            "arn:aws:codeconnections:us-east-2:999999999999:connection/bbbb-2222",
        ),
        (page, WEB_ARN),
    ] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(selected.id, arn, "the entered page, else the selected row");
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
