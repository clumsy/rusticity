//! App-level tests for CodeArtifact › Repositories: registration, the
//! console columns, filter, fresh-only refresh and failure, console and
//! CLI; then the repository page: Details from the fresh read only, the
//! Packages and Tags tabs, a failed section or page read, bookmarks, Event
//! history, related resources and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const WEB_ARN: &str = "arn:aws:codeartifact:us-east-2:999999999999:repository/acme/web";

fn web() -> Repository {
    Repository {
        id: "acme/web".into(),
        name: "web".into(),
        domain: "acme".into(),
        domain_owner: "999999999999".into(),
        description: "The web repo".into(),
        arn: WEB_ARN.into(),
        administrator_account: "999999999999".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
    }
}

fn api() -> Repository {
    Repository {
        id: "acme/api".into(),
        name: "api".into(),
        domain: "acme".into(),
        domain_owner: "999999999999".into(),
        description: "The api repo".into(),
        arn: "arn:aws:codeartifact:us-east-2:999999999999:repository/acme/api".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::CodeArtifactRepositories;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.codeartifact_state.list.rows.items = vec![web(), api()].into();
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
    let list = &app.codeartifact_state.list;
    list.filtered().iter().map(|r| r.name.clone()).collect()
}

#[test]
fn the_list_follows_codebuild_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("CodeArtifact › Repositories") + 1,
        at("CodeBuild › Build projects")
    );
    assert_eq!(
        Service::CodeArtifactRepositories.name(),
        "CodeArtifact › Repositories"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "codeartifact".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::CodeArtifactRepositories);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "CodeArtifact > Repositories");
}

#[test]
fn repositories_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::CodeArtifactRepositories);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.codeartifact_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["api", "web"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Repositories (2)") && text.contains("Name ↑"),
        "{text}"
    );
    for cell in ["The web repo", "acme", "999999999999"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(!text.contains(WEB_ARN), "the ARN is hidden: {text}");
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.codeartifact_state.list.rows.filter = "api repo".into();
    assert_eq!(names(&app), ["api"]);
    app.codeartifact_state.list.rows.filter = "acme/web".into();
    assert_eq!(names(&app), ["web"], "hidden columns match too");
    app.codeartifact_state.list.rows.filter = "domain:acme".into();
    assert_eq!(names(&app), ["api", "web"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.codeartifact_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.codeartifact_state;
    let what = "CodeArtifact repositories read";
    let denied = async {
        Err(anyhow::anyhow!(
            "AccessDenied: codeartifact:ListRepositories"
        ))
    };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("codeartifact:ListRepositories") && !text.contains("The web repo"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/codesuite/codeartifact/repositories?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws codeartifact list-repositories ")
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of `web`: fresh values the row does not have.
fn detail() -> RepositoryDetail {
    RepositoryDetail {
        repository: Repository {
            description: "The public web repo".into(),
            ..web()
        },
        upstreams: vec!["npm-store".into(), "shared".into()],
        external_connections: vec![ExternalConnection {
            name: "public:npmjs".into(),
            format: "npm".into(),
            status: "AVAILABLE".into(),
        }],
        domain: Ok(rusticity_core::codeartifact::Domain {
            encryption_key: "arn:aws:kms:us-east-2:999999999999:key/abc".into(),
            status: "Active".into(),
            repository_count: 3,
            asset_size_bytes: 1048576,
            created: String::new(),
        }),
        packages: Ok(vec![Package {
            format: "npm".into(),
            namespace: "acme".into(),
            name: "widgets".into(),
            publish: "ALLOW".into(),
            upstream: "BLOCK".into(),
        }]),
        tags: Ok(vec![("team".into(), "web".into())]),
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<RepositoryDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "codeartifact:repository:acme/web");
    let view = app
        .codeartifact_state
        .view
        .as_mut()
        .expect("Enter opens it");
    let what = "CodeArtifact repository read failed";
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
    assert_eq!(app.breadcrumbs(), "CodeArtifact > Repositories > web");
    let text = screen(&app);
    for field in [
        "Repository name: web",
        "Domain: acme",
        "Domain owner: 999999999999",
        "Description: The public web repo",
        "Upstream repositories: npm-store, shared",
        "External connections: public:npmjs (npm, Available)",
        "Domain encryption key: arn:aws:kms:us-east-2:999999999999:key/abc",
        "Domain status: Active",
        "Repositories in domain: 3",
        "Domain size: 1048576 bytes",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Packages (1) ⋮ Tags (1)") && text.contains("Packages (1)"),
        "{text}"
    );
    for cell in ["widgets", "npm", "Allow", "Block"] {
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
    assert!(text.contains("Repository name: web"), "{text}");
    assert!(
        text.contains("Description: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(RepositoryDetail {
        packages: Err("CodeArtifact ListPackages: AccessDenied".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListPackages"), "{text}");
    assert!(text.contains("Domain: acme"), "the details stay");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("team"), "{text}");

    let app = entered(Err("AccessDenied: codeartifact:DescribeRepository".into())).await;
    let text = screen(&app);
    assert!(text.contains("Description: unavailable"), "{text}");
    assert!(!text.contains("widgets"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_repository() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/codesuite/codeartifact/d/999999999999/acme/r/web?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WEB_ARN));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("list-packages", r#""domain":"acme""#),
        ("list-tags-for-resource", WEB_ARN),
    ] {
        let text = line(&app);
        let start = format!("aws codeartifact {operation} ");
        assert!(text.starts_with(&start) && text.contains(input), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

#[tokio::test]
async fn repositories_are_bookmarkable_targets_of_event_history() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, name) in [(&list, "api"), (&page, "web")] {
        let selected = crate::finder::related::selected(app).unwrap();
        let found = (
            selected.kind,
            selected.id.as_str(),
            selected.region.as_str(),
        );
        assert_eq!(
            found,
            (
                ResourceKind::CodeArtifactRepository,
                format!("acme/{name}").as_str(),
                "us-east-2"
            ),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names[0], name);
        assert!(names[1].ends_with(&format!("/acme/{name}")), "{names:?}");
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn a_repository_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WEB_ARN).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::CodeArtifactRepository, "acme/web")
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
    assert_eq!(app.current_service, Service::CodeArtifactRepositories);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.codeartifact_state.pending.as_deref(), Some("acme/web"));
    let scope = scope(&app);
    let state = &mut app.codeartifact_state;
    let what = "CodeArtifact repositories read";
    state
        .drive(&scope, what, async { Ok(vec![api(), web()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.codeartifact_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "web");
    assert_eq!(
        app.codeartifact_state.list.rows.items.len(),
        1,
        "only its row"
    );
    assert_eq!(app.breadcrumbs(), "CodeArtifact > Repositories > web");
}

#[test]
fn a_repository_found_by_its_arn_copies_describe_repository() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(WEB_ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws codeartifact describe-repository ")
            && line.contains(r#""domain":"acme""#)
            && line.contains(r#""repository":"web""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_repository_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, id) in [(list, "acme/api"), (page, "acme/web")] {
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
