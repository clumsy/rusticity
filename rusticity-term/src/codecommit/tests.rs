//! App-level tests for CodeCommit › Repositories: registration, the
//! console columns, filter, fresh-only refresh and failure, console and
//! CLI; then the repository page: Details from the fresh read only, the
//! Branches, Pull requests and Tags tabs, and a failed section or page
//! read. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

const WEB_ARN: &str = "arn:aws:codecommit:us-east-2:999999999999:web";

fn web() -> Repository {
    Repository {
        name: "web".into(),
        id: "id-web".into(),
        arn: WEB_ARN.into(),
        description: "The site".into(),
        default_branch: "main".into(),
        last_modified: "2026-12-01 10:00:00 (UTC)".into(),
        created: "2026-11-01 10:00:00 (UTC)".into(),
        clone_url_http: "https://git-codecommit.us-east-2.amazonaws.com/v1/repos/web".into(),
        clone_url_ssh: "ssh://git-codecommit.us-east-2.amazonaws.com/v1/repos/web".into(),
        kms_key_id: "alias/aws/codecommit".into(),
    }
}

fn api() -> Repository {
    Repository {
        name: "api".into(),
        id: "id-api".into(),
        arn: "arn:aws:codecommit:us-east-2:999999999999:api".into(),
        description: "The backend".into(),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::CodeCommitRepositories;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.codecommit_state.list.rows.items = vec![web(), api()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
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
    let list = &app.codecommit_state.list;
    list.filtered().iter().map(|r| r.name.clone()).collect()
}

#[test]
fn the_list_follows_codebuild_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("CodeCommit › Repositories"),
        at("CodeBuild › Build projects") + 1
    );
    assert_eq!(
        Service::CodeCommitRepositories.name(),
        "CodeCommit › Repositories"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "codecommit".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::CodeCommitRepositories);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "CodeCommit > Repositories");
}

#[test]
fn repositories_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::CodeCommitRepositories);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.codecommit_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["api", "web"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Repositories (2)") && text.contains("Name ↑"),
        "{text}"
    );
    for cell in ["The site", "The backend", "2026-12-01 10:00:00 (UTC)"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(!text.contains(WEB_ARN), "the ARN is hidden: {text}");
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.codecommit_state.list.rows.filter = "backend".into();
    assert_eq!(names(&app), ["api"]);
    app.codecommit_state.list.rows.filter = "999999999999:web".into();
    assert_eq!(names(&app), ["web"], "hidden columns match too");
    app.codecommit_state.list.rows.filter = "default branch:main".into();
    assert_eq!(names(&app), ["web"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.codecommit_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.codecommit_state;
    let what = "CodeCommit repositories read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: codecommit:ListRepositories")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("codecommit:ListRepositories") && !text.contains("The site"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/codesuite/codecommit/repositories?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws codecommit list-repositories ")
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of `web`: fresh values the row does not have.
fn detail() -> RepositoryDetail {
    RepositoryDetail {
        repository: Repository {
            description: "The public site".into(),
            ..web()
        },
        branches: Ok(vec![
            Branch {
                name: "dev".into(),
                commit_id: "bbb222".into(),
                default: false,
            },
            Branch {
                name: "main".into(),
                commit_id: "aaa111".into(),
                default: true,
            },
        ]),
        pull_requests: Ok(vec![PullRequest {
            id: "7".into(),
            title: "Fix the footer".into(),
            status: "OPEN".into(),
            author_arn: "arn:aws:iam::999999999999:user/alex".into(),
            created: "2026-12-01 10:00:00 (UTC)".into(),
            last_activity: "2026-12-02 10:00:00 (UTC)".into(),
            source: "refs/heads/dev".into(),
            destination: "refs/heads/main".into(),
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
    let scope = crate::async_read::ReadScope::from_app(&app, "codecommit:repository:web");
    let view = app.codecommit_state.view.as_mut().expect("Enter opens it");
    let what = "CodeCommit repository read failed";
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
    assert_eq!(app.breadcrumbs(), "CodeCommit > Repositories > web");
    let text = screen(&app);
    for field in [
        "Repository name: web",
        "Description: The public site",
        "Default branch: main",
        "Repository ID: id-web",
        "Encryption key: alias/aws/codecommit",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Branches ⋮ Pull requests ⋮ Tags") && text.contains("Branches (2)"),
        "{text}"
    );
    assert!(text.contains("aaa111") && text.contains("bbb222"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in [
        "Pull requests (1)",
        "Fix the footer",
        "Open",
        "alex",
        "dev",
        "main",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(!text.contains("refs/heads"), "{text}");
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
        branches: Err("CodeCommit ListBranches: AccessDenied".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListBranches"), "{text}");
    assert!(text.contains("Repository ID: id-web"), "the details stay");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Fix the footer"), "{text}");

    let app = entered(Err("AccessDenied: codecommit:GetRepository".into())).await;
    let text = screen(&app);
    assert!(text.contains("Description: unavailable"), "{text}");
    assert!(!text.contains("aaa111"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_repository() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/codesuite/codecommit/repositories/web/browse?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WEB_ARN));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("list-branches", r#""repositoryName":"web""#),
        ("list-pull-requests", r#""pullRequestStatus":"OPEN""#),
        ("list-tags-for-resource", WEB_ARN),
    ] {
        let text = line(&app);
        let start = format!("aws codecommit {operation} ");
        assert!(text.starts_with(&start) && text.contains(input), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}
