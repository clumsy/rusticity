//! App-level tests for IAM › Policies: registration, the console columns,
//! type and use, filter, fresh-only refresh and failure, console and CLI;
//! then the policy page: Details from the fresh read only, the
//! Permissions, Entities attached, Tags and Policy versions tabs, and a
//! failed section or page read, bookmarks, Event history, related
//! resources and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const DEPLOY_ARN: &str = "arn:aws:iam::999999999999:policy/team/deploy";
const VIEW_ARN: &str = "arn:aws:iam::aws:policy/job-function/ViewOnlyAccess";

fn deploy() -> ManagedPolicy {
    ManagedPolicy {
        name: "deploy".into(),
        id: "ANPADEPLOY".into(),
        arn: DEPLOY_ARN.into(),
        path: "/team/".into(),
        default_version: "v2".into(),
        attachments: Some(3),
        boundaries: Some(1),
        description: String::new(),
        created: "2026-11-01 10:00:00 (UTC)".into(),
        updated: "2026-12-01 10:00:00 (UTC)".into(),
    }
}

fn view_only() -> ManagedPolicy {
    ManagedPolicy {
        name: "ViewOnlyAccess".into(),
        arn: VIEW_ARN.into(),
        path: "/job-function/".into(),
        default_version: "v9".into(),
        attachments: Some(0),
        boundaries: Some(0),
        ..Default::default()
    }
}

fn s3_read() -> ManagedPolicy {
    ManagedPolicy {
        name: "AmazonS3ReadOnlyAccess".into(),
        arn: "arn:aws:iam::aws:policy/AmazonS3ReadOnlyAccess".into(),
        path: "/".into(),
        attachments: Some(12),
        boundaries: Some(0),
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::IamPolicies;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.iam_policies_state.list.rows.items = vec![view_only(), deploy(), s3_read()].into();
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
    let list = &app.iam_policies_state.list;
    list.filtered().iter().map(|r| r.name.clone()).collect()
}

#[test]
fn the_list_follows_user_groups_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("IAM › Policies"), at("IAM › User Groups") + 1);
    assert_eq!(Service::IamPolicies.name(), "IAM › Policies");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "iam › pol".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::IamPolicies);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "IAM > Policies");
}

#[test]
fn type_and_use_read_from_the_arn_path_and_counts() {
    assert_eq!(kind(&deploy()), "Customer managed");
    assert_eq!(kind(&view_only()), "AWS managed - job function");
    assert_eq!(kind(&s3_read()), "AWS managed");
    assert_eq!(
        used_as(&deploy()),
        "Permissions policy (3), Permissions boundary (1)"
    );
    assert_eq!(used_as(&s3_read()), "Permissions policy (12)");
    let bound = ManagedPolicy {
        attachments: Some(0),
        ..deploy()
    };
    assert_eq!(used_as(&bound), "Permissions boundary (1)");
    assert_eq!(used_as(&view_only()), "None");
    assert_eq!(used_as(&ManagedPolicy::default()), "", "not returned");
}

#[test]
fn policies_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::IamPolicies);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.iam_policies_state.list.visible, SHOWN);
    assert_eq!(
        names(&app),
        ["AmazonS3ReadOnlyAccess", "deploy", "ViewOnlyAccess"],
        "by name, in any case"
    );
    let text = screen(&app);
    assert!(
        text.contains("Policies (3)") && text.contains("Policy name ↑"),
        "{text}"
    );
    for cell in [
        "Customer managed",
        "AWS managed - job function",
        "Permissions policy (12)",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(!text.contains(DEPLOY_ARN), "the ARN is hidden: {text}");
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.iam_policies_state.list.rows.filter = "customer".into();
    assert_eq!(names(&app), ["deploy"]);
    app.iam_policies_state.list.rows.filter = "999999999999:policy".into();
    assert_eq!(names(&app), ["deploy"], "hidden columns match too");
    app.iam_policies_state.list.rows.filter = "path:/job-function/".into();
    assert_eq!(names(&app), ["ViewOnlyAccess"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.iam_policies_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.iam_policies_state;
    let what = "IAM policies read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: iam:ListPolicies")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("iam:ListPolicies") && !text.contains("Customer managed"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://console.aws.amazon.com/iam/home#/policies";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws iam list-policies ") && line.contains(r#""Scope":"All""#),
        "{line}"
    );
}

/// The page read of `deploy`: fresh values the row does not have.
fn detail() -> PolicyDetail {
    PolicyDetail {
        policy: ManagedPolicy {
            description: "Ships the site".into(),
            ..deploy()
        },
        statements: Some(Ok(vec![Statement {
            sid: "ship".into(),
            effect: "Allow".into(),
            action: "s3:PutObject".into(),
            resource: "arn:aws:s3:::site/*".into(),
            ..Default::default()
        }])),
        entities: Some(Ok(vec![
            Entity {
                name: "alice".into(),
                kind: EntityKind::User,
                boundary: false,
            },
            Entity {
                name: "ci".into(),
                kind: EntityKind::Role,
                boundary: true,
            },
        ])),
        versions: Some(Ok(vec![
            Version {
                id: "v2".into(),
                default: true,
                created: "2026-12-01 10:00:00 (UTC)".into(),
            },
            Version {
                id: "v1".into(),
                default: false,
                created: "2026-11-01 10:00:00 (UTC)".into(),
            },
        ])),
        tags: Some(Ok(vec![("team".into(), "web".into())])),
    }
}

/// The page of `deploy`, its read finished with `result`. Boxed: the app
/// is large, and a test future holding several overflows the stack.
async fn entered(result: Result<PolicyDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    app.iam_policies_state.list.rows.filter = "deploy".into();
    press(&mut app, KeyCode::Enter);
    let key = format!("iam:policy:{DEPLOY_ARN}");
    let scope = crate::async_read::ReadScope::from_app(&app, &key);
    let view = app
        .iam_policies_state
        .view
        .as_mut()
        .expect("Enter opens it");
    assert_eq!(view.source.name, "deploy");
    let what = "IAM policy read failed";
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
    assert_eq!(app.breadcrumbs(), "IAM > Policies > deploy");
    let text = screen(&app);
    for field in [
        "Policy name: deploy",
        "Type: Customer managed",
        "Description: Ships the site",
        "Default version: v2",
        "Attached entities: 3",
        "Permissions boundary usage: 1",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Permissions ⋮ Entities attached ⋮ Tags ⋮ Policy versions")
            && text.contains("Permissions defined in this policy (1)"),
        "{text}"
    );
    assert!(
        text.contains("s3:PutObject") && text.contains("Allow"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in [
        "Entities attached (2)",
        "alice",
        "User",
        "Permissions policy",
        "Role",
        "Permissions boundary",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Policy versions (2)") && text.contains("v1"),
        "{text}"
    );
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    app.iam_policies_state.list.rows.filter = "deploy".into();
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Policy name: deploy"), "{text}");
    assert!(text.contains("Path: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(PolicyDetail {
        statements: Some(Err("IAM GetPolicyVersion: AccessDenied".into())),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("GetPolicyVersion"), "{text}");
    assert!(text.contains("Default version: v2"), "the details stay");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("alice"), "{text}");

    let app = entered(Err("AccessDenied: iam:GetPolicy".into())).await;
    let text = screen(&app);
    assert!(text.contains("Description: unavailable"), "{text}");
    assert!(!text.contains("s3:PutObject"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_policy() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/iam/home?region=us-east-2#/policies/details/arn%3Aaws%3Aiam%3A%3A999999999999%3Apolicy%2Fteam%2Fdeploy?section=permissions";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(DEPLOY_ARN));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("get-policy-version", r#""VersionId":"v2""#),
        ("list-entities-for-policy", DEPLOY_ARN),
        ("list-policy-tags", DEPLOY_ARN),
        ("list-policy-versions", DEPLOY_ARN),
    ] {
        let text = line(&app);
        let start = format!("aws iam {operation} ");
        assert!(text.starts_with(&start) && text.contains(input), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

const S3_ARN: &str = "arn:aws:iam::aws:policy/AmazonS3ReadOnlyAccess";

#[tokio::test]
async fn policies_are_bookmarkable_targets_of_event_history() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, arn, name) in [
        (&list, S3_ARN, "AmazonS3ReadOnlyAccess"),
        (&page, DEPLOY_ARN, "deploy"),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        let found = (
            selected.kind,
            selected.id.as_str(),
            selected.name.as_str(),
            selected.arn.as_str(),
        );
        assert_eq!(
            found,
            (ResourceKind::IamPolicy, arn, name, arn),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, _) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [arn]);
    }
}

#[tokio::test]
async fn a_policy_arn_opens_its_page_once_the_list_is_in() {
    for arn in [DEPLOY_ARN, VIEW_ARN] {
        let target = Resource::from_arn(arn).unwrap();
        assert_eq!(
            (target.kind, target.id.as_str()),
            (ResourceKind::IamPolicy, arn)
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
        assert_eq!(app.current_service, Service::IamPolicies);
        assert_eq!(app.aws.config.region, "eu-west-1", "IAM is global");
        assert_eq!(app.iam_policies_state.pending.as_deref(), Some(arn));
        let scope = scope(&app);
        let state = &mut app.iam_policies_state;
        let what = "IAM policies read";
        state
            .drive(&scope, what, async {
                Ok(vec![view_only(), deploy(), s3_read()])
            })
            .await;
        tokio::task::yield_now().await;
        state.drive(&scope, what, std::future::pending()).await;
        crate::vpc::page::open_pending::<Tables>(&mut app);
        let view = app.iam_policies_state.view.as_ref().expect("its page");
        assert_eq!(view.source.arn, arn);
        assert_eq!(
            app.iam_policies_state.list.rows.items.len(),
            1,
            "only its row"
        );
    }
}

#[test]
fn a_policy_found_by_its_arn_copies_get_policy() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(VIEW_ARN).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws iam get-policy ") && line.contains(VIEW_ARN),
        "{line}"
    );
}

#[tokio::test]
async fn ctrl_l_reads_who_the_policy_is_attached_to() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, arn) in [(list, S3_ARN), (page, DEPLOY_ARN)] {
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
