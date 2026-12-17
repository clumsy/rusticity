//! App-level tests for Organizations › AWS accounts: registration, the
//! console columns, filter, fresh-only refresh and failure, console and
//! CLI; then the account page: Details from the fresh read only, the
//! Policies and Tags tabs, and a failed section or page read. No test makes
//! an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

const PROD_ARN: &str = "arn:aws:organizations::999999999999:account/o-abc123/111111111111";

fn prod() -> Account {
    Account {
        id: "111111111111".into(),
        name: "prod".into(),
        arn: PROD_ARN.into(),
        email: "prod@example.com".into(),
        state: "ACTIVE".into(),
        joined_method: "CREATED".into(),
        joined: "2026-12-01 10:00:00 (UTC)".into(),
    }
}

fn dev() -> Account {
    Account {
        id: "222222222222".into(),
        name: "dev".into(),
        arn: "arn:aws:organizations::999999999999:account/o-abc123/222222222222".into(),
        email: "dev@example.com".into(),
        state: "PENDING_CLOSURE".into(),
        joined_method: "INVITED".into(),
        joined: "2026-12-02 10:00:00 (UTC)".into(),
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::OrganizationsAccounts;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.organizations_state.list.rows.items = vec![prod(), dev()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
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
    let list = &app.organizations_state.list;
    list.filtered().iter().map(|a| a.name.clone()).collect()
}

#[test]
fn the_list_follows_opensearch_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("Organizations › AWS accounts"),
        at("OpenSearch › Domains") + 1
    );
    assert_eq!(
        Service::OrganizationsAccounts.name(),
        "Organizations › AWS accounts"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "organizations".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::OrganizationsAccounts);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "Organizations > AWS accounts");
}

#[test]
fn accounts_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::OrganizationsAccounts);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.organizations_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["dev", "prod"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("AWS accounts (2)") && text.contains("Account name ↑"),
        "{text}"
    );
    for cell in ["Active", "Pending closure", "Created", "Invited"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(!text.contains(PROD_ARN), "the ARN is hidden: {text}");
    assert_eq!(STATES.style("Active").fg, Some(Color::Green));
    assert_eq!(STATES.style("Pending closure").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Suspended").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.organizations_state.list.rows.filter = "pending".into();
    assert_eq!(names(&app), ["dev"]);
    app.organizations_state.list.rows.filter = "o-abc123/111111111111".into();
    assert_eq!(names(&app), ["prod"], "hidden columns match too");
    app.organizations_state.list.rows.filter = "joined method:invited".into();
    assert_eq!(names(&app), ["dev"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.organizations_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.organizations_state;
    let what = "Organizations accounts read";
    let denied = async {
        Err(anyhow::anyhow!(
            "AWSOrganizationsNotInUseException: organizations:ListAccounts"
        ))
    };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("organizations:ListAccounts") && !text.contains("prod@example.com"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list_in_the_home_region() {
    let app = app();
    let url = "https://console.aws.amazon.com/organizations/v2/home/accounts";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws organizations list-accounts ")
            && line.contains("--region='us-east-1'"),
        "an Ohio session asks us-east-1: {line}"
    );
}

/// The page read of `prod`: fresh values the row does not have.
fn detail() -> AccountDetail {
    AccountDetail {
        account: Account {
            email: "ops+prod@example.com".into(),
            ..prod()
        },
        parent: Ok(("Workloads".into(), "ou-ab12-34cd56ef".into())),
        policies: Some(Ok(vec![
            AttachedPolicy {
                id: "p-FullAWSAccess".into(),
                name: "FullAWSAccess".into(),
                arn: "arn:aws:organizations::aws:policy/service_control_policy/p-FullAWSAccess"
                    .into(),
                kind: "SERVICE_CONTROL_POLICY".into(),
                aws_managed: true,
                description: "Allows everything".into(),
            },
            AttachedPolicy {
                id: "p-tag5678".into(),
                name: "CostCenter".into(),
                arn: "arn:aws:organizations::999999999999:policy/o-abc123/tag_policy/p-tag5678"
                    .into(),
                kind: "TAG_POLICY".into(),
                aws_managed: false,
                description: String::new(),
            },
        ])),
        delegated: Ok(vec!["config.amazonaws.com".into()]),
        tags: Some(Ok(vec![("team".into(), "core".into())])),
    }
}

/// The page of `prod`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<AccountDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "organizations:account:111111111111");
    let view = app
        .organizations_state
        .view
        .as_mut()
        .expect("Enter opens it");
    let what = "Organizations account read failed";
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
    assert_eq!(
        app.breadcrumbs(),
        "Organizations > AWS accounts > prod",
        "named by its name"
    );
    let text = screen(&app);
    for field in [
        "Account name: prod",
        "Account ID: 111111111111",
        "Status: Active",
        "Email: ops+prod@example.com",
        "Joined method: Created",
        "Parent: Workloads (ou-ab12-34cd56ef)",
        "Delegated administrator for: config.amazonaws.com",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Policies ⋮ Tags") && text.contains("Policies (2)"),
        "{text}"
    );
    assert!(
        text.contains("Service control policy")
            && text.contains("Tag policy")
            && text.contains("Allows everything"),
        "{text}"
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
    assert!(text.contains("Account name: prod"), "{text}");
    assert!(text.contains("Email: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(AccountDetail {
        parent: Err("Organizations ListParents: AccessDenied".into()),
        policies: Some(Err(
            "Organizations ListPoliciesForTarget: AccessDenied".into()
        )),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("ListPoliciesForTarget"), "{text}");
    assert!(text.contains("Parent: unavailable"), "{text}");
    assert!(
        text.contains("Account ID: 111111111111"),
        "the details stay"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("team"), "the tags stay: {text}");

    let denied = "AccessDenied: organizations:DescribeAccount";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Email: unavailable"), "{text}");
    assert!(!text.contains("FullAWSAccess"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_account() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://console.aws.amazon.com/organizations/v2/home/accounts/111111111111";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(PROD_ARN));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        ("list-policies-for-target", r#""TargetId":"111111111111""#),
        ("list-tags-for-resource", r#""ResourceId":"111111111111""#),
    ] {
        let text = line(&app);
        let start = format!("aws organizations {operation} ");
        assert!(
            text.starts_with(&start)
                && text.contains(input)
                && text.contains("--region='us-east-1'"),
            "{text}"
        );
        press(&mut app, KeyCode::Tab);
    }
}

#[test]
fn a_china_session_reads_its_organization_from_ningxia() {
    let mut app = app();
    app.aws.config.region = "cn-north-1".into();
    let url = "https://console.amazonaws.cn/organizations/v2/home/accounts";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.contains("--region='cn-northwest-1'"), "{line}");
}
