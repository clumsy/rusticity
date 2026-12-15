//! App-level tests for SES › Identities: registration, the console
//! columns, filter, fresh-only refresh and failure, console and CLI; then
//! the identity page: Details from the fresh read only, the DNS records
//! and Tags tabs, a failed page read, bookmarks, Event history, related
//! resources and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const EXAMPLE: &str = "arn:aws:ses:us-east-2:123456789012:identity/example.com";

fn example() -> Identity {
    Identity {
        name: "example.com".into(),
        arn: EXAMPLE.into(),
        kind: "DOMAIN".into(),
        status: "SUCCESS".into(),
        sending: true,
    }
}

fn ops() -> Identity {
    Identity {
        name: "ops@example.org".into(),
        arn: "arn:aws:ses:us-east-2:123456789012:identity/ops@example.org".into(),
        kind: "EMAIL_ADDRESS".into(),
        status: "PENDING".into(),
        sending: false,
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::SesIdentities;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.ses_state.list.rows.items = vec![ops(), example()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 45)).unwrap();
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
    let list = &app.ses_state.list;
    list.filtered().iter().map(|i| i.name.clone()).collect()
}

fn cell(column: &str, identity: &Identity) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(identity))
}

#[test]
fn the_list_follows_secrets_manager_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("SES › Identities"), at("Secrets Manager › Secrets") + 1);
    assert_eq!(Service::SesIdentities.name(), "SES › Identities");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "ses identities".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::SesIdentities);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "SES > Identities");
}

#[test]
fn identities_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::SesIdentities);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.ses_state.list.visible, SHOWN);
    assert_eq!(names(&app), ["example.com", "ops@example.org"], "by name");
    let text = screen(&app);
    assert!(
        text.contains("Identities (2)") && text.contains("Identity ↑"),
        "{text}"
    );
    let (example, ops) = (example(), ops());
    for (column, identity, expected) in [
        ("Identity type", &example, "Domain"),
        ("Identity type", &ops, "Email address"),
        ("Identity status", &example, "Verified"),
        ("Identity status", &ops, "Pending"),
        ("Sending", &ops, "Disabled"),
    ] {
        assert_eq!(
            cell(column, identity),
            expected,
            "{column} of {}",
            identity.name
        );
    }
    assert_eq!(STATES.style("Verified").fg, Some(Color::Green));
    assert_eq!(STATES.style("Pending").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Failed").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.ses_state.list.rows.filter = "email address".into();
    assert_eq!(names(&app), ["ops@example.org"]);
    app.ses_state.list.rows.filter = "identity/example.com".into();
    assert_eq!(names(&app), ["example.com"], "hidden columns match too");
    app.ses_state.list.rows.filter = "identity status:verified".into();
    assert_eq!(names(&app), ["example.com"]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.ses_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.ses_state;
    let what = "SES identities read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: ses:ListEmailIdentities")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("ses:ListEmailIdentities") && !text.contains("ops@example.org"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/ses/home?region=us-east-2#/identities";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws sesv2 list-email-identities "),
        "{line}"
    );
}

/// The page read of `example.com`: fresh values the row does not have.
fn detail() -> IdentityDetail {
    IdentityDetail {
        identity: example(),
        feedback_forwarding: true,
        dkim_signing: true,
        dkim_status: "SUCCESS".into(),
        dkim_origin: "AWS_SES".into(),
        dkim_key_length: "RSA_2048_BIT".into(),
        dkim_next_key_length: "RSA_2048_BIT".into(),
        dkim_last_generated: "2023-11-14 22:13:20 (UTC)".into(),
        region: "us-east-2".into(),
        mail_from: "mail.example.com".into(),
        mail_from_status: "PENDING".into(),
        mail_from_failure: "USE_DEFAULT_VALUE".into(),
        configuration_set: String::new(),
        dkim_records: ["tok1", "tok2", "tok3"]
            .map(|token| DnsRecord {
                name: format!("{token}._domainkey.example.com"),
                kind: "CNAME".into(),
                value: format!("{token}.dkim.amazonses.com"),
            })
            .to_vec(),
        tags: vec![("team".into(), "mail".into())],
    }
}

/// The page of `example.com`, its read finished with `result`. Boxed: the
/// app is large, and a test future holding several overflows the stack.
async fn entered(result: Result<IdentityDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "ses:identity:example.com");
    let view = app.ses_state.view.as_mut().expect("Enter opens it");
    let what = "SES identity read failed";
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
    assert_eq!(app.breadcrumbs(), "SES > Identities > example.com");
    let text = screen(&app);
    for field in [
        "Identity: example.com",
        "Identity type: Domain",
        "Identity status: Verified",
        "Verified for sending: Yes",
        "DKIM signing: Enabled",
        "DKIM signing key: Easy DKIM, RSA 2048-bit",
        "AWS Region: us-east-2",
        "Next signing key length: RSA 2048-bit",
        "Last key generated: 2023-11-14 22:13:20 (UTC)",
        "MAIL FROM domain: mail.example.com",
        "MAIL FROM status: Pending",
        "Behavior on MX failure: Use default value",
        "Configuration set: -",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("DNS records (3) ⋮ Tags (1)")
            && text.contains("DNS records (3)")
            && text.contains("tok1._domainkey.example.com")
            && text.contains("tok1.dkim.amazonses.com"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[tokio::test]
async fn a_page_shows_only_the_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Identity: example.com"), "{text}");
    assert!(
        text.contains("DKIM signing: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn a_failed_read_fails_the_page() {
    let denied = "AccessDenied: ses:GetEmailIdentity";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("DKIM signing: unavailable"), "{text}");
    assert!(!text.contains("tok1"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_identity() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/ses/home?region=us-east-2#/identities/example.com";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(EXAMPLE));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for (operation, input) in [
        (
            "get-email-identity",
            r#""EmailIdentity":"example.com""#.to_string(),
        ),
        (
            "list-tags-for-resource",
            format!(r#""ResourceArn":"{EXAMPLE}""#),
        ),
    ] {
        let text = line(&app);
        let start = format!("aws sesv2 {operation} ");
        assert!(text.starts_with(&start) && text.contains(&input), "{text}");
        press(&mut app, KeyCode::Tab);
    }
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn identities_are_bookmarkable_targets_of_event_history() {
    let mut list = Box::new(app());
    press(&mut list, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    let ops = "arn:aws:ses:us-east-2:123456789012:identity/ops@example.org";
    for (app, name, arn) in [
        (&list, "ops@example.org", ops),
        (&page, "example.com", EXAMPLE),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.arn.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::SesIdentity, name, arn, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [name, arn]);
        assert_eq!(region, "us-east-2");
        assert!(
            !crate::config_timeline::available(app),
            "Config records no identity"
        );
    }
}

#[tokio::test]
async fn an_identity_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(EXAMPLE).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::SesIdentity, "example.com")
    );
    let mut app = Box::new(App::new_without_client(
        "beta".into(),
        Some("eu-west-1".into()),
    ));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::SesIdentities);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.ses_state.pending.as_deref(), Some("example.com"));
    let scope = scope(&app);
    let state = &mut app.ses_state;
    let what = "SES identities read";
    state
        .drive(&scope, what, async { Ok(vec![ops(), example()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.ses_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "example.com");
    assert_eq!(app.ses_state.list.rows.items.len(), 1, "only its row");
}

#[test]
fn an_identity_found_by_its_arn_copies_get_email_identity() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(EXAMPLE).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws sesv2 get-email-identity ")
            && line.contains(r#""EmailIdentity":"example.com""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_identity_uses() {
    let mut list = Box::new(app());
    press(&mut list, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, name) in [(list, "ops@example.org"), (page, "example.com")] {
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
