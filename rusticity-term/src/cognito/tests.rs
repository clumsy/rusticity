//! App-level tests for Cognito › User pools: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the pool page: Details from the fresh read only, the App clients, Groups
//! and Tags tabs, a failed clients or page read, bookmarks, Event history,
//! Config, related resources and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const WEB_ID: &str = "us-east-2_Web123";
const WEB: &str = "arn:aws:cognito-idp:us-east-2:123456789012:userpool/us-east-2_Web123";

fn pool(name: &str, id: &str) -> UserPool {
    UserPool {
        id: id.into(),
        name: name.into(),
        arn: format!("arn:aws:cognito-idp:us-east-2:123456789012:userpool/{id}"),
        created: "2026-12-01 10:00:00 (UTC)".into(),
        last_modified: "2026-12-02 11:00:00 (UTC)".into(),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::CognitoUserPools;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.cognito_state.list.rows.items = vec![
        pool("web", WEB_ID),
        UserPool {
            last_modified: "2026-12-05 09:00:00 (UTC)".into(),
            ..pool("admin", "us-east-2_Adm456")
        },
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
    let mut terminal = Terminal::new(TestBackend::new(200, 70)).unwrap();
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
    let list = &app.cognito_state.list;
    list.filtered().iter().map(|p| p.name.clone()).collect()
}

#[test]
fn the_list_follows_codepipeline_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("Cognito › User pools"),
        at("CodePipeline › Pipelines") + 1
    );
    assert_eq!(Service::CognitoUserPools.name(), "Cognito › User pools");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "cognito".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::CognitoUserPools);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "Cognito > User pools");
}

#[test]
fn pools_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::CognitoUserPools);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.cognito_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["admin", "web"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("User pools (2)") && text.contains("User pool name ↑"),
        "{text}"
    );
    assert!(text.contains(WEB_ID) && text.contains("2026-12-05 09:00:00 (UTC)"));
    assert!(!text.contains("arn:aws:cognito-idp"), "the ARN is hidden");
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.cognito_state.list.rows.filter = "Adm456".into();
    assert_eq!(names(&app), ["admin"]);
    app.cognito_state.list.rows.filter = "userpool/us-east-2_Web".into();
    assert_eq!(names(&app), ["web"], "hidden columns match too");
    app.cognito_state.list.rows.filter = "last updated time:2026-12-05".into();
    assert_eq!(names(&app), ["admin"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.cognito_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.cognito_state;
    let what = "Cognito user pools read";
    let denied = async { Err(anyhow::anyhow!("NotAuthorized: cognito-idp:ListUserPools")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    let shown = text.contains("cognito-idp:ListUserPools");
    assert!(shown && !text.contains(WEB_ID), "{text}");
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/cognito/v2/idp/user-pools?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    let list = "aws cognito-idp list-user-pools ";
    assert!(
        line.starts_with(list) && line.contains(r#""MaxResults":60"#),
        "{line}"
    );
}

/// The page read of `web`: fresh values the row does not have.
fn detail() -> UserPoolDetail {
    UserPoolDetail {
        pool: UserPool {
            last_modified: "2026-12-06 12:00:00 (UTC)".into(),
            ..pool("web", WEB_ID)
        },
        tier: "ESSENTIALS".into(),
        estimated_users: 42,
        mfa: "OPTIONAL".into(),
        deletion_protection: "ACTIVE".into(),
        sign_in: vec!["email".into(), "phone_number".into()],
        verified: vec!["email".into()],
        domain: "web-login".into(),
        custom_domain: String::new(),
        min_password_length: Some(12),
        settings: PoolSettings {
            case_sensitive: Some(false),
            required_attributes: vec!["email".into()],
            custom_attributes: vec!["custom:team".into()],
            self_sign_up: Some(true),
            verify_before_update: vec!["email".into()],
            require_numbers: Some(true),
            require_symbols: Some(false),
            require_uppercase: Some(true),
            temporary_password_days: Some(7),
            device_challenge_on_new: Some(true),
            device_only_on_prompt: Some(true),
            recovery: vec!["verified_email".into(), "verified_phone_number".into()],
            email_account: "DEVELOPER".into(),
            email_from: "no-reply@example.com".into(),
            threat_protection: "AUDIT".into(),
            lambda_triggers: vec![(
                "PreSignUp",
                "arn:aws:lambda:us-east-2:123456789012:function:gate".into(),
            )],
            ..Default::default()
        },
        tags: vec![("team".into(), "web".into())],
        clients: Some(Ok(vec![
            AppClient {
                name: "web-app".into(),
                id: "1abc".into(),
            },
            AppClient {
                name: "admin".into(),
                id: "2abc".into(),
            },
        ])),
        groups: Some(Ok(vec![
            PoolGroup {
                name: "readers".into(),
                ..Default::default()
            },
            PoolGroup {
                name: "admins".into(),
                description: "Admins".into(),
                precedence: Some(10),
                role_arn: "arn:aws:iam::123456789012:role/admins".into(),
                ..Default::default()
            },
            PoolGroup {
                name: "editors".into(),
                precedence: Some(9),
                ..Default::default()
            },
        ])),
        identity_providers: Some(Ok(vec![IdentityProvider {
            name: "Google".into(),
            provider_type: "Google".into(),
            ..Default::default()
        }])),
        resource_servers: Some(Ok(vec![ResourceServer {
            name: "api".into(),
            identifier: "https://api".into(),
            scopes: vec!["read".into(), "write".into()],
        }])),
        mfa_methods: Some(Ok(vec![
            MfaMethod {
                name: "SMS message",
                enabled: true,
            },
            MfaMethod {
                name: "Email message",
                enabled: false,
            },
        ])),
    }
}

/// The page of `web`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<UserPoolDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let key = format!("cognito:pool:{WEB_ID}");
    let scope = crate::async_read::ReadScope::from_app(&app, &key);
    let view = app.cognito_state.view.as_mut().expect("Enter opens it");
    let what = "Cognito user pool read failed";
    let read = || async move { result.map(Box::new) };
    let (started, _) = view.read.drive(&scope, what, read).await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(poll(&mut app).await);
    app
}

#[tokio::test]
async fn the_details_and_tabs_show_the_fresh_read() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(app.breadcrumbs(), "Cognito > User pools > web");
    let text = screen(&app);
    for field in [
        "User pool name: web",
        "User pool ID: us-east-2_Web123",
        "Feature plan: Essentials",
        "Estimated number of users: 42",
        "Sign-in identifiers: Email, Phone number",
        "Verified attributes: Email",
        "MFA enforcement: Optional",
        "Password minimum length: 12 characters",
        "Deletion protection: Active",
        "Domain: https://web-login.auth.us-east-2.amazoncognito.com",
        "Custom domain: -",
        // Too long for two columns, so it goes on the row below.
        "Token signing key URL:",
        "https://cognito-idp.us-east-2.amazonaws.com/us-east-2_Web123/.well-known/jwks.json",
        "Case sensitivity of user names: Case insensitive",
        "Required attributes: email",
        "Custom attributes: custom:team",
        "Allow users to sign themselves up: Enabled",
        "Attribute change verification: Email",
        "Password requires: Numbers, Uppercase letters",
        "Temporary password validity: 7 days",
        "Device tracking: User opt-in",
        "Account recovery: Verified email, Verified phone number",
        "Email provider: Send email with Amazon SES",
        "FROM email address: no-reply@example.com",
        "Threat protection: Audit",
        "Lambda triggers: Pre sign up: gate",
        "Last updated time: 2026-12-06 12:00:00 (UTC)",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("App clients ⋮ Groups ⋮ Identity providers ⋮ Resource servers ⋮ MFA ⋮ Tags")
            && text.contains("App clients (2)"),
        "{text}"
    );
    assert!(text.contains("web-app") && text.contains("2abc"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Groups (3)") && text.contains("Admins"),
        "{text}"
    );
    let groups = &app.cognito_state.view.as_ref().unwrap().groups;
    let order: Vec<_> = groups.filtered().iter().map(|g| g.name.clone()).collect();
    assert_eq!(order, ["admins", "editors", "readers"], "by name");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Identity providers (1)") && text.contains("Google"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Resource servers (1)") && text.contains("read, write"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("MFA (2)") && text.contains("SMS message") && text.contains("Disabled"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[test]
fn groups_sort_by_precedence_as_numbers() {
    let mut tables = <Tables as page::Page>::new();
    tables.groups.rows.items = detail().groups.unwrap().unwrap().into();
    tables.groups.sort = crate::sort::Choice {
        column: Some("Precedence"),
        direction: crate::common::SortDirection::Asc,
    };
    let order: Vec<_> = tables
        .groups
        .filtered()
        .iter()
        .map(|g| g.name.clone())
        .collect();
    assert_eq!(order, ["editors", "admins", "readers"], "9, 10, then none");
}

#[tokio::test]
async fn a_page_shows_only_the_name_and_id_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("User pool name: web"), "{text}");
    assert!(text.contains("User pool ID: us-east-2_Web123"), "{text}");
    assert!(
        text.contains("Last updated time: …"),
        "nothing else from the row: {text}"
    );
}

#[tokio::test]
async fn failed_clients_leave_the_page_and_a_failed_read_fails_it() {
    let app = entered(Ok(UserPoolDetail {
        clients: Some(Err("Cognito ListUserPoolClients: NotAuthorized".into())),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListUserPoolClients"), "{text}");
    assert!(
        text.contains("Estimated number of users: 42"),
        "the details stay"
    );

    let denied = "NotAuthorized: cognito-idp:DescribeUserPool";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Feature plan: unavailable"), "{text}");
    assert!(!text.contains("web-app"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_pool() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/cognito/v2/idp/user-pools/us-east-2_Web123/overview?region=us-east-2";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(WEB));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    let pool = r#""UserPoolId":"us-east-2_Web123""#;
    for operation in [
        "list-user-pool-clients",
        "list-groups",
        "list-identity-providers",
        "list-resource-servers",
        "get-user-pool-mfa-config",
        "describe-user-pool",
    ] {
        let text = line(&app);
        let start = format!("aws cognito-idp {operation} ");
        assert!(text.starts_with(&start) && text.contains(pool), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

#[test]
fn a_domain_is_the_cognito_url_in_the_region_of_its_pool() {
    assert_eq!(
        domain("cn-north-1_X", "login"),
        "https://login.auth.cn-north-1.amazoncognito.com.cn"
    );
    assert_eq!(domain(WEB_ID, ""), "");
    assert_eq!(mfa("OFF"), "No MFA");
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn pools_are_bookmarkable_targets_of_event_history_and_config() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    let admin = "arn:aws:cognito-idp:us-east-2:123456789012:userpool/us-east-2_Adm456";
    for (app, id, name, arn) in [
        (&list, "us-east-2_Adm456", "admin", admin),
        (&page, WEB_ID, "web", WEB),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::UserPool, id, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [id, arn]);
        assert_eq!(region, "us-east-2");
        assert!(
            crate::config_timeline::available(app),
            "Config records them"
        );
    }
}

#[tokio::test]
async fn a_pool_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(WEB).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::UserPool, WEB_ID)
    );
    let mut app = App::new_without_client("beta".into(), Some("eu-west-1".into()));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::CognitoUserPools);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.cognito_state.pending.as_deref(), Some(WEB_ID));
    let scope = scope(&app);
    let state = &mut app.cognito_state;
    let what = "Cognito user pools read";
    let pools = vec![pool("admin", "us-east-2_Adm456"), pool("web", WEB_ID)];
    state.drive(&scope, what, async { Ok(pools) }).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.cognito_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "web");
    assert_eq!(app.cognito_state.list.rows.items.len(), 1, "only its row");
}

#[tokio::test]
async fn ctrl_l_reads_what_the_pool_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, id) in [(list, "us-east-2_Adm456"), (page, WEB_ID)] {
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
