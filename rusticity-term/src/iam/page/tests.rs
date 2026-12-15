//! App-level tests for the page of an entered IAM user, role or group:
//! entering reads every tab and shows none until then, each tab shows its
//! own read or its own error, the keys and the filter move the rows of the
//! tab on screen, Sort by orders Groups and Last accessed, Esc and Ctrl+R,
//! the policy document of every page, and a context change dropping it all.
//! No test makes an AWS request: each read is finished with a fixture.
use super::*;
use crate::app::{App, Service, ViewMode};
use crate::async_read::ReadStatus;
use crate::iam::{IamGroup, IamRole, IamUser};
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::iam::page::{
    Credential, CredentialRead, Member, Membership, RoleSummary, ServiceAccess, UserSummary,
};
use rusticity_core::iam::{PolicyFacts, UserCredentials};

const ACCOUNT: &str = "123456789012";
const ADMIN_ARN: &str = "arn:aws:iam::aws:policy/AdministratorAccess";
const READ_ONLY_ARN: &str = "arn:aws:iam::aws:policy/ReadOnlyAccess";
const DOCUMENT: &str = "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": []\n}";

fn role(name: &str) -> IamRole {
    IamRole {
        role_name: name.into(),
        arn: format!("arn:aws:iam::{ACCOUNT}:role/{name}"),
        ..Default::default()
    }
}

/// The three lists, read: the user alice, the roles Admin and Deploy and the
/// group admins, whose ARN has a path.
fn app(service: Service) -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-1".into()));
    app.aws.config.account_id = ACCOUNT.into();
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.iam_state.users.items = vec![IamUser {
        user_name: "alice".into(),
        arn: format!("arn:aws:iam::{ACCOUNT}:user/alice"),
        ..Default::default()
    }]
    .into();
    app.iam_state.roles.items = vec![role("Admin"), role("Deploy")].into();
    app.iam_state.groups.items = vec![IamGroup {
        group_name: "admins".into(),
        arn: format!("arn:aws:iam::{ACCOUNT}:group/ops/admins"),
        ..Default::default()
    }]
    .into();
    for list in [Service::IamUsers, Service::IamRoles, Service::IamUserGroups] {
        crate::iam::inventory::mark_loaded(&mut app, list);
    }
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(220, 45)).unwrap();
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

fn at(day: &str) -> chrono::DateTime<chrono::Utc> {
    format!("{day}T00:00:00Z").parse().unwrap()
}

fn managed(name: &str, arn: &str) -> PagePolicy {
    PagePolicy {
        name: name.into(),
        arn: Some(arn.into()),
        facts: Some(Ok(PolicyFacts {
            description: "Provides access".into(),
            attachments: 3,
            created: Some(at("2015-02-06")),
            updated: Some(at("2024-01-01")),
        })),
        via_group: None,
    }
}

fn inline(name: &str) -> PagePolicy {
    PagePolicy {
        name: name.into(),
        arn: None,
        facts: None,
        via_group: None,
    }
}

fn service(name: &str, used: Option<&str>) -> ServiceAccess {
    ServiceAccess {
        name: name.into(),
        namespace: name.to_lowercase(),
        last_accessed: used.map(at),
        policies: vec!["AdministratorAccess".into()],
    }
}

/// What the page read of the role Admin returns: its Tags read failed.
fn role_tabs() -> Tabs {
    let admin = Entity::Role("Admin".into());
    Tabs {
        permissions: Some(Ok(vec![
            policy_row(&admin, &managed("AdministratorAccess", ADMIN_ARN)),
            policy_row(&admin, &inline("AWSRegionAdd")),
        ])),
        trust: Some(Ok(DOCUMENT.into())),
        summary: Some(rows::role_summary(
            &Ok(RoleSummary {
                trust: Ok(DOCUMENT.into()),
                last_used: Some(at("2026-03-04")),
                last_used_region: "eu-west-1".into(),
                boundary: String::new(),
            }),
            &Ok(vec![format!(
                "arn:aws:iam::{ACCOUNT}:instance-profile/Admin"
            )]),
        )),
        tags: Some(Err("AccessDenied: iam:ListRoleTags".into())),
        ..Default::default()
    }
}

type Report = Result<Vec<LastAccessedService>, String>;

/// The Access Advisor report of the role Admin: S3, Lambda (not used) and
/// EC2, in the order IAM returns them.
fn role_report() -> Report {
    Ok(vec![
        rows::service_access(&service("Amazon S3", Some("2026-01-02"))),
        rows::service_access(&service("AWS Lambda", None)),
        rows::service_access(&service("Amazon EC2", Some("2026-03-04"))),
    ])
}

/// The user alice: an inline policy, one through the group admins, three
/// groups; its Access Advisor read fails (`user_report`).
fn user_tabs() -> Tabs {
    let alice = Entity::User("alice".into());
    Tabs {
        permissions: Some(Ok(vec![
            policy_row(&alice, &inline("alice-inline")),
            policy_row(
                &alice,
                &PagePolicy {
                    via_group: Some("admins".into()),
                    ..managed("ReadOnlyAccess", READ_ONLY_ARN)
                },
            ),
        ])),
        groups: Some(Ok(vec![
            rows::membership(&Membership {
                group: "ops".into(),
                attached: Ok(vec![]),
            }),
            rows::membership(&Membership {
                group: "admins".into(),
                attached: Ok(vec!["ReadOnlyAccess".into()]),
            }),
            rows::membership(&Membership {
                group: "audit".into(),
                attached: Err("AccessDenied".into()),
            }),
        ])),
        tags: Some(Ok(vec![("team".into(), "core".into())])),
        credentials: Some(vec![
            rows::credential(&CredentialRead::Found(Credential {
                kind: "Access key",
                id: "AKIAEXAMPLE".into(),
                status: "Active".into(),
                created: Some(at("2025-01-01")),
                last_used: Some(at("2025-05-05")),
                last_used_region: "us-east-1".into(),
                last_used_service: "s3".into(),
            })),
            rows::credential(&CredentialRead::Found(Credential {
                kind: "MFA device",
                id: "arn:aws:iam::123456789012:mfa/phone".into(),
                status: String::new(),
                created: Some(at("2025-02-01")),
                last_used: None,
                last_used_region: String::new(),
                last_used_service: String::new(),
            })),
            rows::credential(&CredentialRead::Failed {
                kind: "SSH public key",
                error: "AccessDenied".into(),
            }),
        ]),
        summary: Some(rows::user_summary(&Ok(UserSummary {
            boundary: "arn:aws:iam::aws:policy/Bound".into(),
            signed_in: None,
        }))),
        ..Default::default()
    }
}

fn user_report() -> Report {
    Err("AccessDenied: iam:GenerateServiceLastAccessedDetails".into())
}

/// The group admins: two members, a managed and an inline policy; its
/// report allows no service.
fn group_tabs() -> Tabs {
    let admins = Entity::Group("admins".into());
    Tabs {
        users: Some(Ok(vec![
            rows::member(
                &Member {
                    name: "bob".into(),
                    created: Some(at("2025-05-05")),
                    signed_in: Some(at("2025-06-01")),
                },
                &UserCredentials {
                    groups: Ok(vec!["admins".into(), "dev".into()]),
                    mfa_devices: Ok(vec![]),
                    access_keys: Ok(vec![]),
                    console_access: Ok(true),
                },
                at("2025-07-01"),
            ),
            rows::member(
                &Member {
                    name: "alice".into(),
                    created: None,
                    signed_in: None,
                },
                &UserCredentials {
                    groups: Err("AccessDenied".into()),
                    mfa_devices: Ok(vec![]),
                    access_keys: Ok(vec![]),
                    console_access: Ok(false),
                },
                at("2025-07-01"),
            ),
        ])),
        permissions: Some(Ok(vec![
            policy_row(&admins, &managed("ReadOnlyAccess", READ_ONLY_ARN)),
            policy_row(&admins, &inline("admins-inline")),
        ])),
        ..Default::default()
    }
}

/// Start both reads of the page on screen: the page returns `tabs`, the
/// Access Advisor read `report`, or never when None.
async fn start(app: &mut App, tabs: Tabs, report: Option<Report>) {
    let entity = shown(app).expect("a page is entered");
    let page = scope(app, &entity);
    let advisor = access_scope(app, &entity);
    let read = app
        .iam_state
        .page
        .as_mut()
        .expect("entering reads the page");
    let (started, _) = read
        .drive(&page, "IAM page read failed", || async move {
            Ok(Box::new(tabs))
        })
        .await;
    assert!(started);
    let read = app.iam_state.access.as_mut().expect("and its report");
    let (started, _) = read
        .drive(&advisor, "Access Advisor read failed", || async move {
            match report {
                Some(report) => report.map(Box::new),
                None => std::future::pending().await,
            }
        })
        .await;
    assert!(started);
}

/// Finish both reads of the page on screen and take them in.
async fn finish(app: &mut App, tabs: Tabs, report: Report) {
    start(app, tabs, Some(report)).await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(poll(app).await);
}

/// Finish the policy document read on screen with `document`.
async fn finish_policy(app: &mut App, document: &str) {
    let source = app
        .iam_state
        .policy_source
        .clone()
        .expect("a policy is open");
    let scope = policy_scope(app, &source);
    let document = document.to_string();
    let read = app
        .iam_state
        .policy
        .as_mut()
        .expect("opening requests a read");
    let (started, _) = read
        .drive(&scope, "Policy read failed", || async move {
            Ok(Box::new(document))
        })
        .await;
    assert!(started);
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(poll(app).await);
}

/// The first page on the list of `service`, its reads finished.
async fn entered(service: Service, tabs: Tabs, report: Report) -> App {
    let mut app = app(service);
    press(&mut app, KeyCode::Enter);
    finish(&mut app, tabs, report).await;
    app
}

fn policy_names(app: &App) -> Vec<String> {
    crate::ui::iam::filtered_iam_policies(app)
        .iter()
        .map(|p| p.policy_name.clone())
        .collect()
}

fn membership_names(app: &App) -> Vec<String> {
    crate::ui::iam::filtered_memberships(app)
        .iter()
        .map(|g| g.group_name.clone())
        .collect()
}

fn services(app: &App) -> Vec<String> {
    crate::ui::iam::filtered_last_accessed(app)
        .iter()
        .map(|s| s.service.clone())
        .collect()
}

#[test]
fn entering_a_page_reads_every_tab_and_shows_none_until_then() {
    let mut app = app(Service::IamRoles);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.iam_state.current_role.as_deref(), Some("Admin"));
    assert!(matches!(
        app.iam_state.load_status(Service::IamRoles),
        ReadStatus::Loading { .. }
    ));
    for tab in [
        Part::Permissions,
        Part::Trust,
        Part::Tags,
        Part::LastAccessed,
    ] {
        assert!(
            matches!(part(&app, tab).0, ReadStatus::Loading { .. }),
            "{tab:?}"
        );
    }
    let text = screen(&app);
    assert!(text.contains("Permissions policies (_)"), "{text}");
    assert!(text.contains("Loading…"));
    assert!(!text.contains("No permissions policies."), "never empty");

    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Loading…") && !text.contains("Trust Policy"));
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Tags (_)") && !text.contains("No tags."),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Allowed services (_)"), "{text}");
    assert!(!text.contains("No services are allowed."));
}

#[tokio::test]
async fn each_role_tab_shows_its_own_read_or_its_own_error() {
    let mut app = entered(Service::IamRoles, role_tabs(), role_report()).await;
    let text = screen(&app);
    assert!(text.contains("Permissions policies (2)"), "{text}");
    for cell in [
        "AdministratorAccess",
        "AWS managed",
        "AWSRegionAdd",
        "Inline",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert_eq!(policy_names(&app), ["AdministratorAccess", "AWSRegionAdd"]);
    for field in [
        "Last activity: 2026-03-04 00:00:00 (UTC) (eu-west-1)",
        "Instance profile ARN: arn:aws:iam::123456789012:instance-profile/Admin",
        "Permissions boundary: -",
        "Link to switch roles: https://signin.aws.amazon.com/switchrole?roleName=Admin&account=123456789012",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }

    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("2012-10-17"));

    // Tags: its own read failed, and only its table says so.
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("iam:ListRoleTags"), "{text}");
    assert!(text.contains("Tags (_)") && !text.contains("No tags."));
    assert_eq!(part(&app, Part::Tags).0, ReadStatus::Failed);
    assert!(
        part(&app, Part::Permissions).0.is_ready(),
        "the others stay"
    );

    // Last accessed: the latest use first, a service not used last.
    press(&mut app, KeyCode::Tab);
    assert_eq!(services(&app), ["Amazon EC2", "Amazon S3", "AWS Lambda"]);
    let text = screen(&app);
    assert!(text.contains("Last accessed ↓"), "{text}");
    assert!(text.contains(rows::NOT_ACCESSED));
    assert!(text.contains("2026-03-04"));

    // Revoke sessions, a write in the console, is not a tab.
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.iam_state.role_tab, crate::ui::iam::RoleTab::Permissions);
    assert!(!screen(&app).contains("Revoke sessions"));
}

#[tokio::test]
async fn the_access_advisor_report_never_holds_the_other_tabs_back() {
    let mut app = app(Service::IamRoles);
    press(&mut app, KeyCode::Enter);
    start(&mut app, role_tabs(), None).await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(poll(&mut app).await);
    assert!(part(&app, Part::Permissions).0.is_ready());
    assert!(
        screen(&app).contains("AdministratorAccess"),
        "Permissions shows"
    );
    assert!(matches!(
        part(&app, Part::LastAccessed).0,
        ReadStatus::Loading { .. }
    ));
    assert!(
        matches!(
            app.iam_state.load_status(Service::IamRoles),
            ReadStatus::Loading { .. }
        ),
        "the tab still reads"
    );
    for _ in 0..3 {
        press(&mut app, KeyCode::Tab);
    }
    let text = screen(&app);
    assert!(text.contains("Allowed services (_)"), "{text}");
    assert!(text.contains("Loading…"));

    // Esc cancels the report still running, and only it.
    press(&mut app, KeyCode::Esc);
    assert!(app.iam_state.current_role.is_some());
    assert_eq!(part(&app, Part::LastAccessed).0, ReadStatus::Failed);
    assert!(part(&app, Part::Permissions).0.is_ready());
    assert!(app.iam_state.load_status(Service::IamRoles).is_ready());
}

#[tokio::test]
async fn a_user_page_reads_policies_through_its_groups_and_moves_its_own_rows() {
    use crate::ui::iam::UserTab;
    let mut app = entered(Service::IamUsers, user_tabs(), user_report()).await;
    assert_eq!(app.iam_state.current_user.as_deref(), Some("alice"));
    let text = screen(&app);
    assert!(text.contains("Group admins"), "{text}");
    assert!(text.contains("Direct"));
    assert!(text.contains("alice-inline") && text.contains("ReadOnlyAccess"));

    press(&mut app, KeyCode::Tab);
    assert_eq!(app.iam_state.user_tab, UserTab::Groups);
    assert_eq!(membership_names(&app), ["admins", "audit", "ops"]);
    let text = screen(&app);
    assert!(text.contains("User groups membership (3)"), "{text}");
    assert!(text.contains("Group name ↑"));
    assert!(text.contains(rows::UNAVAILABLE), "a group not read says so");

    // The keys move the rows of the tab on screen, not the policies.
    press(&mut app, KeyCode::Down);
    assert_eq!(app.iam_state.user_group_memberships.selected, 1);
    assert_eq!(app.iam_state.policies.selected, 0);
    press(&mut app, KeyCode::Right);
    assert_eq!(app.iam_state.user_group_memberships.expanded_item, Some(1));
    press(&mut app, KeyCode::Left);
    assert_eq!(app.iam_state.user_group_memberships.expanded_item, None);

    // So does the filter.
    press(&mut app, KeyCode::Char('i'));
    for c in "op".chars() {
        app.handle_action(Action::FilterInput(c));
    }
    assert_eq!(app.iam_state.user_group_memberships.filter, "op");
    assert!(app.iam_state.policies.filter.is_empty());
    assert_eq!(membership_names(&app), ["ops"]);
    assert_eq!(app.iam_state.user_group_memberships.selected, 0);
    press(&mut app, KeyCode::Esc);
    app.mode = Mode::Normal;
    app.iam_state.user_group_memberships.filter.clear();

    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("team"));

    press(&mut app, KeyCode::Tab);
    assert_eq!(app.iam_state.user_tab, UserTab::SecurityCredentials);
    let text = screen(&app);
    assert!(text.contains("Security credentials (3)"), "{text}");
    assert!(
        text.contains("Access key") && text.contains("AKIAEXAMPLE"),
        "{text}"
    );
    assert!(
        text.contains("us-east-1") && text.contains("Active"),
        "{text}"
    );
    assert!(text.contains("MFA device (Virtual)"), "{text}");
    assert!(text.contains(rows::UNAVAILABLE), "a kind not read says so");
    assert!(
        text.contains("Permissions boundary: arn:aws:iam::aws:policy/Bound"),
        "{text}"
    );

    press(&mut app, KeyCode::Tab);
    assert_eq!(app.iam_state.user_tab, UserTab::LastAccessed);
    let text = screen(&app);
    assert!(
        text.contains("iam:GenerateServiceLastAccessedDetails"),
        "{text}"
    );
    assert!(!text.contains("No services are allowed."));
}

#[tokio::test]
async fn a_group_page_shows_its_members_policies_and_access_advisor() {
    let mut app = entered(Service::IamUserGroups, group_tabs(), Ok(vec![])).await;
    assert_eq!(app.iam_state.group_tab, crate::ui::iam::GroupTab::Users);
    let text = screen(&app);
    assert!(text.contains("Users (2)"), "{text}");
    assert!(text.contains("2025-05-05"));
    assert!(text.contains("admins, dev"), "{text}");
    assert!(
        text.contains("2025-06-01 00:00:00 (UTC)"),
        "the last activity: {text}"
    );
    assert!(
        text.contains(rows::UNAVAILABLE),
        "a member's groups not read: {text}"
    );
    // The ARN ListGroups read, with its path.
    assert!(text.contains(&format!("arn:aws:iam::{ACCOUNT}:group/ops/admins")));
    let names: Vec<_> = crate::ui::iam::filtered_group_users(&app)
        .iter()
        .map(|u| u.user_name.clone())
        .collect();
    assert_eq!(names, ["alice", "bob"]);

    press(&mut app, KeyCode::Tab);
    assert_eq!(policy_names(&app), ["admins-inline", "ReadOnlyAccess"]);
    let text = screen(&app);
    assert!(text.contains("Permissions policies (2)"), "{text}");
    app.handle_action(Action::PageDown);
    assert_eq!(
        app.iam_state.policies.selected, 1,
        "the rows on screen page"
    );
    app.handle_action(Action::PageUp);
    assert_eq!(app.iam_state.policies.selected, 0);
    press(&mut app, KeyCode::Down);
    assert_eq!(app.iam_state.policies.selected, 1);

    // Read, and nothing was used: said so, not an unread table.
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Allowed services (0)"), "{text}");
    assert!(text.contains("No services are allowed."));
}

#[tokio::test]
async fn sort_by_orders_the_groups_and_last_accessed_tabs() {
    let mut user = entered(Service::IamUsers, user_tabs(), user_report()).await;
    press(&mut user, KeyCode::Tab);
    crate::sort_tests::sort_by(&mut user, "Attached policies");
    // An unread value sorts as a value; "-" (none attached) stays last.
    assert_eq!(membership_names(&user), ["admins", "audit", "ops"]);
    assert!(screen(&user).contains("Attached policies ↑"));
    crate::sort_tests::sort_by(&mut user, "Group name");
    crate::sort_tests::sort_by(&mut user, "Group name");
    assert_eq!(membership_names(&user), ["ops", "audit", "admins"]);

    let mut role = entered(Service::IamRoles, role_tabs(), role_report()).await;
    for _ in 0..3 {
        press(&mut role, KeyCode::Tab);
    }
    crate::sort_tests::sort_by(&mut role, "Last accessed");
    assert_eq!(
        services(&role),
        ["Amazon S3", "Amazon EC2", "AWS Lambda"],
        "oldest first, a service not used still last"
    );
    assert!(screen(&role).contains("Last accessed ↑"));
    crate::sort_tests::sort_by(&mut role, "Service");
    assert_eq!(services(&role), ["Amazon EC2", "Amazon S3", "AWS Lambda"]);
}

#[tokio::test]
async fn esc_cancels_a_running_read_then_goes_back_and_ctrl_r_reads_again() {
    let mut app = app(Service::IamRoles);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Esc);
    assert!(app.iam_state.current_role.is_some(), "Esc cancels first");
    let (status, error) = part(&app, Part::Permissions);
    assert_eq!(status, ReadStatus::Failed);
    assert!(error.unwrap().contains("Cancelled"));
    press(&mut app, KeyCode::Esc);
    assert!(app.iam_state.current_role.is_none());
    assert!(
        app.iam_state.page.is_none() && app.iam_state.access.is_none(),
        "leaving drops the reads"
    );

    press(&mut app, KeyCode::Enter);
    finish(&mut app, role_tabs(), role_report()).await;
    assert_eq!(app.iam_state.policies.items.len(), 2);
    app.handle_action(Action::Refresh);
    assert!(
        app.iam_state.policies.items.is_empty(),
        "nothing older shows"
    );
    assert!(app.iam_state.trust_policy_document.is_empty());
    assert!(matches!(
        app.iam_state.load_status(Service::IamRoles),
        ReadStatus::Loading { .. }
    ));
    finish(&mut app, role_tabs(), role_report()).await;
    press(&mut app, KeyCode::Esc);
    assert!(
        app.iam_state.current_role.is_none(),
        "nothing to cancel: back"
    );
    assert!(app.iam_state.policies.items.is_empty());
    assert!(app.iam_state.last_accessed_services.items.is_empty());
}

#[tokio::test]
async fn a_result_for_a_page_left_never_shows_on_the_next() {
    let mut app = app(Service::IamRoles);
    press(&mut app, KeyCode::Enter);
    let admin = scope(&app, &Entity::Role("Admin".into()));
    let read = app.iam_state.page.as_mut().unwrap();
    read.drive(&admin, "IAM page read failed", || async {
        Ok(Box::new(role_tabs()))
    })
    .await;
    crate::iam::actions::go_back_roles(&mut app);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.iam_state.current_role.as_deref(), Some("Deploy"));
    let deploy = Entity::Role("Deploy".into());
    finish(
        &mut app,
        Tabs {
            permissions: Some(Ok(vec![policy_row(&deploy, &inline("deploy-inline"))])),
            ..Default::default()
        },
        Ok(vec![]),
    )
    .await;
    assert_eq!(policy_names(&app), ["deploy-inline"]);
}

#[tokio::test]
async fn a_policy_opens_its_document_on_every_page() {
    for (service, tabs, report, policy) in [
        (
            Service::IamUsers,
            user_tabs(),
            user_report(),
            "alice-inline",
        ),
        (
            Service::IamRoles,
            role_tabs(),
            role_report(),
            "AdministratorAccess",
        ),
        (
            Service::IamUserGroups,
            group_tabs(),
            Ok(vec![]),
            "admins-inline",
        ),
    ] {
        let mut app = entered(service, tabs, report).await;
        if service == Service::IamUserGroups {
            press(&mut app, KeyCode::Tab);
        }
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.view_mode, ViewMode::PolicyView, "{service:?}");
        assert_eq!(app.iam_state.current_policy.as_deref(), Some(policy));
        assert!(
            matches!(
                app.iam_state.load_status(service),
                ReadStatus::Loading { .. }
            ),
            "{service:?}: the document reads"
        );
        let text = screen(&app);
        assert!(text.contains("Loading…"), "{service:?}: {text}");
        assert!(
            app.breadcrumbs().ends_with(policy),
            "{service:?}: the breadcrumb names it: {}",
            app.breadcrumbs()
        );

        finish_policy(&mut app, DOCUMENT).await;
        assert!(screen(&app).contains("Statement"), "{service:?}");
        // The shared viewer: `/` searches the document on every page.
        press(&mut app, KeyCode::Char('/'));
        assert_eq!(app.mode, Mode::ViewerSearch, "{service:?}");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.mode, Mode::Normal, "{service:?}");
        press(&mut app, KeyCode::Down);
        assert_eq!(app.iam_state.policy_scroll, 1, "{service:?}: Down scrolls");

        press(&mut app, KeyCode::Esc);
        assert_eq!(app.view_mode, ViewMode::Detail, "{service:?}");
        assert!(app.iam_state.policy.is_none() && app.iam_state.policy_document.is_empty());
        assert_eq!(
            app.iam_state.policies.items.len(),
            2,
            "the page keeps its rows"
        );
        assert!(!app.breadcrumbs().contains(policy), "{service:?}");
    }
}

#[test]
fn policy_rows_know_where_their_document_is() {
    let alice = Entity::User("alice".into());
    let admins = Entity::Group("admins".into());
    let web = Entity::Role("web".into());
    let source = |entity: &Entity, policy: &PagePolicy| policy_row(entity, policy).source;
    assert_eq!(
        source(&alice, &inline("mine")),
        Some(PolicySource::UserInline {
            user: "alice".into(),
            policy: "mine".into()
        })
    );
    let through = PagePolicy {
        via_group: Some("admins".into()),
        ..inline("shared")
    };
    assert_eq!(
        source(&alice, &through),
        Some(PolicySource::GroupInline {
            group: "admins".into(),
            policy: "shared".into()
        }),
        "an inline policy of a group lives in the group"
    );
    assert_eq!(policy_row(&alice, &through).attached_via, "Group admins");
    assert_eq!(
        source(&admins, &inline("ops")),
        Some(PolicySource::GroupInline {
            group: "admins".into(),
            policy: "ops".into()
        })
    );
    assert_eq!(
        source(&web, &inline("deploy")),
        Some(PolicySource::RoleInline {
            role: "web".into(),
            policy: "deploy".into()
        })
    );
    assert_eq!(
        source(&web, &managed("ReadOnlyAccess", READ_ONLY_ARN)),
        Some(PolicySource::Managed(READ_ONLY_ARN.into()))
    );
}

#[tokio::test]
async fn a_context_change_drops_the_page_and_its_document() {
    let mut app = entered(Service::IamRoles, role_tabs(), role_report()).await;
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.view_mode, ViewMode::PolicyView);
    // The roles list read again for another context leaves no role entered.
    app.iam_state.current_role = None;
    assert!(poll(&mut app).await);
    assert_eq!(app.view_mode, ViewMode::List);
    assert!(app.iam_state.page.is_none() && app.iam_state.policy.is_none());
    assert!(app.iam_state.current_policy.is_none());
    assert!(app.iam_state.policies.items.is_empty());
    assert!(
        crate::iam::inventory::active(&app),
        "the list owns the keys"
    );
}
