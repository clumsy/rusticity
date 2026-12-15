//! Ctrl+G opens the AWS Config timeline of the selected resource in a new
//! tab, in the Region whose Config records it; the events read a page at a
//! time and show what changed. No test makes an AWS request: each read is
//! finished with a fixture.
use super::*;
use crate::app::{App, Service, Tab};
use crate::keymap::{handle_key, Mode};
use crate::tab_runtime::{self, TabId};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::configservice::{ConfigItem, Relationship};
use std::time::Duration;

const SG_ARN: &str = "arn:aws:ec2:us-east-2:123456789012:security-group/sg-1";

fn ctrl_g(app: &mut App) {
    let key = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).expect("Ctrl+G is bound");
    assert_eq!(action, Action::OpenConfigTimeline);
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

fn security_groups() -> App {
    let mut app = tab(Service::VpcSecurityGroups);
    app.security_groups_state.list.rows.items = vec![rusticity_core::vpc::SecurityGroup {
        name: "web".into(),
        group_id: "sg-1".into(),
        group_name: "web-sg".into(),
        arn: SG_ARN.into(),
        ..Default::default()
    }]
    .into();
    crate::vpc::security_groups::mark_loaded(&mut app);
    app
}

fn item(at: i64, status: &str, description: &str) -> ConfigItem {
    ConfigItem {
        capture_time: chrono::DateTime::from_timestamp(at, 0),
        status: status.into(),
        arn: SG_ARN.into(),
        configuration: format!(r#"{{"description":"{description}"}}"#),
        relationships: vec![Relationship {
            name: "Is contained in Vpc".into(),
            resource_type: "AWS::EC2::VPC".into(),
            resource_id: "vpc-1".into(),
            resource_name: String::new(),
        }],
        ..Default::default()
    }
}

/// Events as a read returns them: each with its changes since the next.
fn events(items: Vec<ConfigItem>) -> Vec<Event> {
    let mut events: Vec<Event> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let changes = items
            .get(i + 1)
            .filter(|_| item.status == "OK")
            .and_then(|previous| rusticity_core::configservice::changes(previous, item));
        events.push(Event {
            item: item.clone(),
            changes,
        });
    }
    events
}

fn sg() -> ConfigResource {
    ConfigResource {
        resource_type: "AWS::EC2::SecurityGroup".into(),
        resource_id: "sg-1".into(),
    }
}

/// Finish the read on screen with `rows`, found as `found`, and `next`.
async fn finish(app: &mut App, rows: Vec<Event>, found: Option<ConfigResource>, more: bool) {
    let state = &mut app.config_timeline_state;
    state.found_for_test(found.map(Timeline::new));
    assert!(state.inventory.start_for_test(async move {
        Ok(Page {
            rows,
            next: more.then(|| MORE.to_string()),
        })
    }));
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(app).await;
}

#[tokio::test]
async fn a_security_group_opens_its_timeline_in_a_new_tab_of_its_region() {
    let mut app = security_groups();
    let groups_tab = app.tabs[0].id;
    assert!(screen(&app).contains("^t/^g history"), "the hint shows");
    ctrl_g(&mut app);

    assert_eq!(app.tabs.len(), 2, "a new tab");
    assert_eq!(app.current_tab, 1);
    assert_eq!(app.current_service, Service::ConfigTimeline);
    assert_eq!(app.aws.config.region, "us-east-2");
    assert_eq!(app.tab_region(groups_tab), "us-east-2", "the groups stay");
    let target = app.config_timeline_state.target.clone().unwrap();
    assert_eq!(target.label, "Security group sg-1 (web)");
    assert_eq!(target.find.types, ["AWS::EC2::SecurityGroup"]);
    assert_eq!(target.find.ids, ["sg-1"], "never its Name tag");
    assert!(matches!(
        tab_runtime::status_for(&app, app.tabs[1].id),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(
        app.tabs[1].breadcrumb,
        "Config > Resource timeline > Security group sg-1 (web)"
    );

    let rows = events(vec![
        item(30, "OK", "api"),
        item(20, "OK", "web"),
        item(10, "ResourceDiscovered", "web"),
    ]);
    finish(&mut app, rows, Some(sg()), true).await;
    assert_eq!(app.config_timeline_state.found, Found::Recorded(sg()));
    let text = screen(&app);
    assert!(
        text.contains("Configuration events of Security group sg-1 (web) (3+)"),
        "{text}"
    );
    for cell in [
        "Capture time",
        "Event",
        "Configuration changes",
        "Relationship changes",
        "1970-01-01 00:00:30 (UTC)",
        "Configuration change",
        "Resource discovered",
        "[1] ...",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(
        !text.contains("^g") && !text.contains("^t"),
        "no history of the timeline"
    );
    assert!(text.contains("⏎ / ←→ toggle"), "Enter expands: {text}");

    // An expanded event shows what changed.
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(
        text.contains("configuration.description: web → api"),
        "{text}"
    );
}

#[tokio::test]
async fn the_console_link_and_the_cli_name_the_resource_as_config_records_it() {
    let mut app = security_groups();
    ctrl_g(&mut app);
    // Not found yet: the console Resources page, and no command.
    assert!(app
        .get_console_url()
        .ends_with("/config/home?region=us-east-2#/resources"));
    assert!(crate::cli_command::invocation(&app).is_err());
    finish(
        &mut app,
        events(vec![item(10, "OK", "web")]),
        Some(sg()),
        false,
    )
    .await;
    assert_eq!(
        app.get_console_url(),
        "https://us-east-2.console.aws.amazon.com/config/home?region=us-east-2\
         #/timeline/AWS%3A%3AEC2%3A%3ASecurityGroup/sg-1"
    );
    let command = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        command.starts_with("aws configservice get-resource-config-history")
            && command.contains("AWS::EC2::SecurityGroup")
            && command.contains("sg-1")
            && command.contains("--region='us-east-2'"),
        "{command}"
    );
    // Back to the oldest event read, a second before it: not every week
    // Config keeps.
    assert!(
        command.contains(r#""earlierTime":"1970-01-01T00:00:09Z""#),
        "{command}"
    );
}

#[tokio::test]
async fn a_resource_config_has_no_record_of_says_so() {
    let mut app = security_groups();
    ctrl_g(&mut app);
    finish(&mut app, Vec::new(), None, false).await;
    assert_eq!(app.config_timeline_state.found, Found::NotRecorded);
    let text = screen(&app);
    assert!(
        text.contains("AWS Config has no record of this resource in this Region."),
        "{text}"
    );
    let error = crate::cli_command::invocation(&app).err().unwrap();
    assert!(error.contains("has no record"), "{error}");
}

#[tokio::test]
async fn moving_past_the_last_event_reads_the_next_ones() {
    let mut app = security_groups();
    ctrl_g(&mut app);
    let rows = events(vec![item(30, "OK", "b"), item(20, "OK", "a")]);
    finish(&mut app, rows, Some(sg()), true).await;
    press(&mut app, KeyCode::Down);
    assert_eq!(app.config_timeline_state.table.rows.selected, 1);
    assert!(!app.config_timeline_state.inventory.is_busy());
    // Down on the last event read: past it, where the next ones read.
    press(&mut app, KeyCode::Down);
    let state = &app.config_timeline_state;
    assert_eq!(state.table.rows.selected, 2);
    assert!(state.inventory.is_busy(), "the next events are queued");
    let more = events(vec![item(10, "ResourceDiscovered", "a")]);
    let state = &mut app.config_timeline_state;
    assert!(state.inventory.start_for_test(async move {
        Ok(Page {
            rows: more,
            next: None,
        })
    }));
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(&mut app).await;
    let state = &app.config_timeline_state;
    assert_eq!(state.table.rows.items.len(), 3, "appended, none dropped");
    assert_eq!(state.table.rows.selected, 2, "on the first new event");
    let text = screen(&app);
    assert!(text.contains("Configuration events of Security group sg-1 (web) (3)"));
    assert!(!text.contains("..."), "{text}");
    // No page after the last: Down stays on it.
    press(&mut app, KeyCode::Down);
    assert_eq!(app.config_timeline_state.table.rows.selected, 2);
    assert!(!app.config_timeline_state.inventory.is_busy());
}

#[tokio::test]
async fn a_read_past_the_last_event_that_brings_none_returns_to_it() {
    let mut app = security_groups();
    ctrl_g(&mut app);
    let rows = events(vec![item(30, "OK", "b"), item(20, "OK", "a")]);
    finish(&mut app, rows, Some(sg()), true).await;
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    assert_eq!(app.config_timeline_state.table.rows.selected, 2);
    // Weeks with no events: nothing yet, and more may remain.
    let state = &mut app.config_timeline_state;
    assert!(state.inventory.start_for_test(async {
        Ok(Page {
            rows: Vec::new(),
            next: Some(MORE.to_string()),
        })
    }));
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(&mut app).await;
    let state = &app.config_timeline_state;
    assert_eq!(state.table.rows.selected, 1, "on the last event");
    assert!(!state.inventory.is_busy(), "a key reads on, not the poll");
    assert!(screen(&app).contains("(2+)"));
}

#[tokio::test]
async fn a_read_with_nothing_to_show_goes_on_until_events_arrive() {
    let mut app = security_groups();
    ctrl_g(&mut app);
    // A quiet stretch of history: nothing yet, more to read.
    finish(&mut app, Vec::new(), Some(sg()), true).await;
    assert!(queue_more(&mut app), "the next read is queued at once");
    assert!(!queue_more(&mut app), "one read at a time");
    // Events on screen wait for a key past the last one.
    let mut app = security_groups();
    ctrl_g(&mut app);
    finish(
        &mut app,
        events(vec![item(10, "OK", "a")]),
        Some(sg()),
        true,
    )
    .await;
    assert!(!queue_more(&mut app));
}

#[tokio::test]
async fn esc_cancels_a_running_read_and_ctrl_r_reads_again() {
    let mut app = security_groups();
    ctrl_g(&mut app);
    press(&mut app, KeyCode::Esc);
    let state = &app.config_timeline_state;
    assert!(!state.inventory.is_busy());
    assert_eq!(state.load_status(), ReadStatus::Failed);
    app.handle_action(Action::Refresh);
    assert!(app.config_timeline_state.inventory.is_busy());
    assert!(
        app.config_timeline_state.target.is_some(),
        "the same resource"
    );
}

#[tokio::test]
async fn a_role_reads_in_the_region_in_use_and_is_found_by_its_name() {
    let mut app = tab(Service::IamRoles);
    app.iam_state.roles.items = vec![crate::iam::IamRole {
        role_name: "Admin".into(),
        arn: "arn:aws:iam::123456789012:role/Admin".into(),
        ..Default::default()
    }]
    .into();
    crate::iam::inventory::mark_loaded(&mut app, Service::IamRoles);
    ctrl_g(&mut app);
    assert_eq!(app.current_service, Service::ConfigTimeline);
    assert_eq!(app.aws.config.region, "us-east-2");
    let target = app.config_timeline_state.target.clone().unwrap();
    assert_eq!(target.label, "Role Admin");
    assert_eq!(target.find.name.as_deref(), Some("Admin"));
}

#[tokio::test]
async fn a_bucket_reads_in_its_own_region() {
    let mut app = tab(Service::S3Buckets);
    app.s3_state.buckets.items = vec![crate::s3::Bucket {
        name: "logs".into(),
        region: "eu-west-1".into(),
        creation_date: String::new(),
    }]
    .into();
    crate::s3::inventory::mark_loaded(&mut app);
    ctrl_g(&mut app);
    assert_eq!(app.aws.config.region, "eu-west-1");
    assert_eq!(
        app.config_timeline_state.target.as_ref().unwrap().find.ids,
        ["logs"]
    );
}

#[test]
fn a_kind_config_does_not_record_has_no_timeline_key() {
    let mut app = tab(Service::CloudWatchLogGroups);
    app.log_groups_state.log_groups.items = vec![rusticity_core::LogGroup {
        name: "/aws/lambda/web".into(),
        creation_time: None,
        stored_bytes: None,
        retention_days: None,
        log_class: None,
        arn: None,
        log_group_arn: None,
        deletion_protection_enabled: None,
        kms_key_id: None,
        metric_filter_count: None,
        ..Default::default()
    }]
    .into();
    crate::cw::log_group_inventory::mark_loaded(&mut app);
    assert!(crate::cloudtrail::history::available(&app), "Ctrl+T works");
    assert!(!available(&app));
    let text = screen(&app);
    assert!(
        text.contains("^t event history") && !text.contains("^g"),
        "{text}"
    );
    ctrl_g(&mut app);
    assert_eq!(app.tabs.len(), 1, "nothing opens");
    assert_eq!(app.current_service, Service::CloudWatchLogGroups);
}

#[test]
fn a_bucket_whose_region_was_not_read_has_no_timeline_key() {
    let mut app = tab(Service::S3Buckets);
    app.s3_state.buckets.items = vec![crate::s3::Bucket {
        name: "logs".into(),
        region: String::new(),
        creation_date: String::new(),
    }]
    .into();
    crate::s3::inventory::mark_loaded(&mut app);
    assert!(!available(&app));
    ctrl_g(&mut app);
    assert_eq!(app.tabs.len(), 1, "nothing opens");
}

#[tokio::test]
async fn an_entered_page_opens_the_timeline_of_its_resource() {
    let mut app = security_groups();
    press(&mut app, KeyCode::Enter);
    assert!(crate::vpc::page::detail_active::<
        crate::vpc::security_groups::Tables,
    >(&app));
    assert!(available(&app), "{}", screen(&app));
    ctrl_g(&mut app);
    assert_eq!(app.current_service, Service::ConfigTimeline);
    assert_eq!(
        app.config_timeline_state.target.as_ref().unwrap().label,
        "Security group sg-1 (web)"
    );
}

#[tokio::test]
async fn another_region_in_the_timeline_tab_drops_its_resource() {
    let mut app = security_groups();
    ctrl_g(&mut app);
    let other = app.aws.in_region("eu-west-1");
    tab_runtime::set_current_context(&mut app, other);
    assert!(app.config_timeline_state.target.is_none());
    let text = screen(&app);
    assert!(
        text.contains("Ctrl+G on a resource opens its AWS Config timeline in a new tab."),
        "{text}"
    );
}

#[test]
fn ctrl_g_opens_a_timeline_only_from_the_normal_mode() {
    let key = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL);
    assert_eq!(
        handle_key(key, Mode::Normal),
        Some(Action::OpenConfigTimeline)
    );
    assert_ne!(
        handle_key(key, Mode::FilterInput),
        Some(Action::OpenConfigTimeline)
    );
    // The shared detail views pass it on, as they pass on Ctrl+T.
    assert!(crate::elb::global(&Action::OpenConfigTimeline));
    // The main loop takes a plain `g` as the start of `g n` / `g p`, never
    // Ctrl+G.
    assert!(!crate::keymap::starts_tab_chord(&key, Mode::Normal));
    let g = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE);
    assert!(crate::keymap::starts_tab_chord(&g, Mode::Normal));
    assert!(!crate::keymap::starts_tab_chord(&g, Mode::FilterInput));
}
