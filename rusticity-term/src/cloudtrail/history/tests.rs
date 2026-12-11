//! Ctrl+T opens the CloudTrail Event history of the selected resource in a
//! new tab, in the Region that records it. No test makes an AWS request.
use super::*;
use crate::app::{App, Service, Tab};
use crate::async_read::ReadStatus;
use crate::inventory_read::Page;
use crate::keymap::{handle_key, Mode};
use crate::tab_runtime::{self, TabId};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use std::time::Duration;

const ROLE: &str = "arn:aws:iam::123456789012:role/Admin";

fn ctrl_t(app: &mut App) {
    let key = KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).expect("Ctrl+T is bound");
    assert_eq!(action, Action::OpenEventHistory);
    app.handle_action(action);
}

fn press(app: &mut App, code: KeyCode) {
    let action = handle_key(KeyEvent::new(code, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 30)).unwrap();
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

/// A tab of `service` in us-east-2, as the service picker opens one.
fn tab(service: Service) -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.tabs.push(Tab {
        id: TabId::new(),
        service,
        title: service.name().into(),
        breadcrumb: service.name().into(),
    });
    app.current_tab = 0;
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    app
}

fn roles() -> App {
    let mut app = tab(Service::IamRoles);
    app.iam_state.roles.items = vec![crate::iam::IamRole {
        role_name: "Admin".into(),
        arn: ROLE.into(),
        ..Default::default()
    }]
    .into();
    crate::iam::inventory::mark_loaded(&mut app, Service::IamRoles);
    app
}

fn lookup(app: &App) -> Option<(String, Vec<String>)> {
    match &app.cloudtrail_state.lookup {
        Some(EventLookup::Resource { label, names }) => Some((label.clone(), names.clone())),
        _ => None,
    }
}

/// The open history read answers with no events.
async fn no_events(app: &mut App) {
    assert!(app.cloudtrail_state.inventory.start_for_test(async {
        Ok(Page {
            rows: Vec::new(),
            next: None,
        })
    }));
    tokio::time::sleep(Duration::from_millis(10)).await;
    crate::cloudtrail::inventory::poll(app).await;
}

#[tokio::test]
async fn a_role_opens_its_history_in_a_new_tab_of_us_east_1() {
    let mut app = roles();
    let roles_tab = app.tabs[0].id;
    // A role has a Config timeline too: one hint for both.
    assert!(screen(&app).contains("^t/^g history"), "the hint shows");
    ctrl_t(&mut app);

    assert_eq!(app.tabs.len(), 2, "a new tab");
    assert_eq!(app.current_tab, 1);
    assert_eq!(app.current_service, Service::CloudTrailEvents);
    // IAM records its events in US East (N. Virginia).
    assert_eq!(app.aws.config.region, "us-east-1");
    assert_eq!(app.tab_region(roles_tab), "us-east-2", "the roles stay");
    assert_eq!(
        lookup(&app),
        Some(("Role Admin".into(), vec!["Admin".into(), ROLE.into()]))
    );
    let id = app.tabs[1].id;
    assert!(matches!(
        tab_runtime::status_for(&app, id),
        ReadStatus::Loading { .. }
    ));
    no_events(&mut app).await;
    let text = screen(&app);
    assert!(text.contains("CloudTrail Events of Role Admin"), "{text}");
    assert!(!text.contains("^t"), "no history of the history");
    assert!(
        text.contains("No events of this resource in this Region in the last 90 days."),
        "{text}"
    );
}

#[tokio::test]
async fn an_instance_reads_its_id_in_its_own_region() {
    let mut app = tab(Service::Ec2Instances);
    app.ec2_state.table.items = vec![crate::ec2::Instance {
        instance_id: "i-0abc".into(),
        name: "web".into(),
        ..Default::default()
    }]
    .into();
    let scope = crate::async_read::ReadScope::from_app(&app, "inventory:ec2");
    app.ec2_state.inventory.mark_loaded(scope);
    ctrl_t(&mut app);
    assert_eq!(app.current_service, Service::CloudTrailEvents);
    assert_eq!(app.aws.config.region, "us-east-2");
    // Its Name tag shows in the title but is never looked up.
    assert_eq!(
        lookup(&app),
        Some(("Instance i-0abc (web)".into(), vec!["i-0abc".into()]))
    );
}

#[tokio::test]
async fn its_filter_narrows_the_history_and_refresh_keeps_it() {
    let mut app = roles();
    ctrl_t(&mut app);
    let opened = lookup(&app);
    let event = |name: &str, id: &str| crate::cloudtrail::CloudTrailEvent {
        event_name: name.into(),
        event_id: id.into(),
        ..Default::default()
    };
    let rows = vec![event("GetRole", "1"), event("AttachRolePolicy", "2")];
    assert!(app
        .cloudtrail_state
        .inventory
        .start_for_test(async move { Ok(Page { rows, next: None }) }));
    tokio::time::sleep(Duration::from_millis(10)).await;
    crate::cloudtrail::inventory::poll(&mut app).await;
    press(&mut app, KeyCode::Char('i'));
    for c in "attach".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(lookup(&app), opened, "still the history of the role");
    let text = screen(&app);
    assert!(
        text.contains("AttachRolePolicy") && !text.contains("GetRole"),
        "{text}"
    );
    app.handle_action(Action::Refresh);
    assert_eq!(lookup(&app), opened);
}

#[tokio::test]
async fn a_bucket_reads_the_history_of_its_own_region() {
    let mut app = tab(Service::S3Buckets);
    app.s3_state.buckets.items = vec![crate::s3::Bucket {
        name: "logs".into(),
        region: "eu-west-1".into(),
        creation_date: String::new(),
    }]
    .into();
    crate::s3::inventory::mark_loaded(&mut app);
    ctrl_t(&mut app);
    assert_eq!(app.aws.config.region, "eu-west-1");
    assert_eq!(
        lookup(&app),
        Some(("Bucket logs".into(), vec!["logs".into()]))
    );
}

#[test]
fn a_bucket_whose_region_was_not_read_has_no_history_key() {
    // S3 records its events in the Region of the bucket, which may not be
    // this one: no history of this Region is shown as the history of it.
    let mut app = tab(Service::S3Buckets);
    app.s3_state.buckets.items = vec![crate::s3::Bucket {
        name: "logs".into(),
        region: String::new(),
        creation_date: String::new(),
    }]
    .into();
    crate::s3::inventory::mark_loaded(&mut app);
    assert!(!available(&app));
    assert!(!screen(&app).contains("^t"));
    ctrl_t(&mut app);
    assert_eq!(app.tabs.len(), 1, "nothing opens");
}

#[test]
fn a_list_without_resources_has_no_history_key() {
    let mut app = tab(Service::EventBridgeEventBuses);
    app.eventbridge_state.buses.rows.items = vec![rusticity_core::EventBus {
        name: "default".into(),
        arn: "arn:aws:events:us-east-2:123456789012:event-bus/default".into(),
        ..Default::default()
    }]
    .into();
    assert!(!available(&app));
    assert!(!screen(&app).contains("^t"));
    ctrl_t(&mut app);
    assert_eq!(app.tabs.len(), 1, "nothing opens");
    assert_eq!(app.current_service, Service::EventBridgeEventBuses);
}

#[test]
fn a_resource_whose_names_were_not_read_has_no_history_key() {
    // A topic is named by its ARN only; without it there is nothing to look up.
    let mut app = tab(Service::SnsTopics);
    app.sns_state.topics.items = vec![rusticity_core::SnsTopic {
        name: "orders".into(),
        arn: String::new(),
        ..Default::default()
    }]
    .into();
    assert!(!available(&app));
}
