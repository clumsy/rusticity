//! App-level tests for GuardDuty › Findings: registration, the columns,
//! severity words and colors, filter, fresh-only refresh and failure,
//! console and CLI; then the finding page: Details from the fresh read
//! only, the Resource and Action tabs, a failed section or page read. No
//! test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crate::vpc::page::Page;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

const ARN_A: &str = "arn:aws:guardduty:us-east-2:999999999999:detector/d1/finding/fa";
const ARN_B: &str = "arn:aws:guardduty:us-east-2:999999999999:detector/d1/finding/fb";

fn probe() -> Finding {
    Finding {
        id: "fa".into(),
        arn: ARN_A.into(),
        detector_id: "d1".into(),
        finding_type: "Recon:EC2/Portscan".into(),
        title: "Port scan".into(),
        description: "An instance is probing ports".into(),
        severity: Some(8.9),
        account_id: "999999999999".into(),
        region: "us-east-2".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
        updated: "2026-12-03 10:00:00 (UTC)".into(),
        first_seen: "2026-12-01 10:00:00 (UTC)".into(),
        last_seen: "2026-12-03 10:00:00 (UTC)".into(),
        count: Some(12),
        archived: Some(false),
        resource_type: "Instance".into(),
        resource_id: "i-0abc".into(),
        resource_arn: "arn:aws:ec2:us-east-2:999999999999:instance/i-0abc".into(),
    }
}

fn leak() -> Finding {
    Finding {
        id: "fb".into(),
        arn: ARN_B.into(),
        finding_type: "UnauthorizedAccess:IAMUser/ConsoleLogin".into(),
        severity: Some(5.0),
        last_seen: "2026-12-02 10:00:00 (UTC)".into(),
        count: Some(3),
        resource_type: "AccessKey".into(),
        resource_id: "AKIAX".into(),
        ..probe()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::GuardDutyFindings;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.guardduty_state.list.rows.items = vec![leak(), probe()].into();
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

fn ids(app: &App) -> Vec<String> {
    let list = &app.guardduty_state.list;
    list.filtered().iter().map(|f| f.id.clone()).collect()
}

#[test]
fn the_list_follows_glue_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("GuardDuty › Findings"), at("Glue › ETL jobs") + 1);
    assert_eq!(Service::GuardDutyFindings.name(), "GuardDuty › Findings");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "guardduty".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::GuardDutyFindings);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "GuardDuty > Findings");
}

#[test]
fn severity_is_a_word_from_the_number_and_colors_by_it() {
    for (number, word) in [
        (Some(9.0), "Critical"),
        (Some(8.9), "High"),
        (Some(7.0), "High"),
        (Some(6.9), "Medium"),
        (Some(4.0), "Medium"),
        (Some(3.9), "Low"),
        (Some(0.5), "Low"),
        (None, ""),
    ] {
        assert_eq!(severity(number), word, "{number:?}");
    }
    assert_eq!(SEVERITIES.color("Critical"), Some(Color::Red));
    assert_eq!(SEVERITIES.color("High"), Some(Color::Red));
    assert_eq!(SEVERITIES.color("Medium"), Some(Color::Yellow));
    assert_eq!(SEVERITIES.color("Low"), None);
}

#[test]
fn findings_show_the_columns_newest_activity_first_and_keep_the_rest_hidden() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::GuardDutyFindings);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.guardduty_state.list.visible, SHOWN);
    assert_eq!(ids(&app), ["fa", "fb"], "by last seen, newest first");
    let text = screen(&app);
    assert!(
        text.contains("Findings (2)") && text.contains("Last seen ↓"),
        "{text}"
    );
    for cell in [
        "Recon:EC2/Portscan",
        "High",
        "Medium",
        "Instance: i-0abc",
        "AccessKey: AKIAX",
        "999999999999",
        "2026-12-03 10:00:00 (UTC)",
        "12",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    for hidden in ["Port scan", ARN_A] {
        assert!(!text.contains(hidden), "{hidden} is hidden: {text}");
    }
}

#[test]
fn severity_and_count_sort_as_numbers() {
    let mut app = app();
    let more = Finding {
        id: "fc".into(),
        arn: "arn:aws:guardduty:us-east-2:999999999999:detector/d1/finding/fc".into(),
        severity: Some(10.0),
        count: Some(100),
        last_seen: "2026-12-01 10:00:00 (UTC)".into(),
        ..probe()
    };
    app.guardduty_state.list.rows.items.push(more);
    let mut table = Tables::list_table();
    table.rows.items = app.guardduty_state.list.rows.items.clone();
    for (column, expected) in [
        ("Severity", ["fb", "fa", "fc"]),
        ("Count", ["fb", "fa", "fc"]),
    ] {
        table.sort = Default::default();
        table.toggle_sort(column);
        let order: Vec<_> = table.filtered().iter().map(|f| f.id.clone()).collect();
        assert_eq!(order, expected, "{column}");
    }
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.guardduty_state.list.rows.filter = "portscan".into();
    assert_eq!(ids(&app), ["fa"]);
    app.guardduty_state.list.rows.filter = "finding/fb".into();
    assert_eq!(ids(&app), ["fb"], "hidden columns match too");
    app.guardduty_state.list.rows.filter = "severity:medium".into();
    assert_eq!(ids(&app), ["fb"]);
}

#[tokio::test]
async fn a_read_that_stops_at_its_cap_shows_a_plus_after_the_count() {
    use rusticity_core::pagination::Capped;
    let mut app = app();
    app.handle_action(Action::Refresh);
    let scope = scope(&app);
    let state = &mut app.guardduty_state;
    let what = "GuardDuty findings read";
    let capped = |complete| async move {
        Ok(Capped {
            rows: vec![probe(), leak()],
            complete,
        })
    };
    state.drive_capped(&scope, what, capped(false)).await;
    tokio::task::yield_now().await;
    state
        .drive_capped(&scope, what, std::future::pending())
        .await;
    assert!(screen(&app).contains("Findings (2+)"), "{}", screen(&app));

    app.handle_action(Action::Refresh);
    let state = &mut app.guardduty_state;
    state.drive_capped(&scope, what, capped(true)).await;
    tokio::task::yield_now().await;
    state
        .drive_capped(&scope, what, std::future::pending())
        .await;
    let text = screen(&app);
    assert!(
        text.contains("Findings (2)") && !text.contains("(2+)"),
        "{text}"
    );
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.guardduty_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.guardduty_state;
    let what = "GuardDuty findings read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: guardduty:ListFindings")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("guardduty:ListFindings") && !text.contains("Recon:EC2"),
        "{text}"
    );
}

#[test]
fn an_empty_list_says_guardduty_may_be_off() {
    let mut app = app();
    app.guardduty_state.list.rows.items.clear();
    mark_loaded(&mut app);
    let text = screen(&app);
    assert!(text.contains("GuardDuty is not turned on"), "{text}");
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let mut app = app();
    let url = "https://us-east-2.console.aws.amazon.com/guardduty/home?region=us-east-2#/findings";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws guardduty list-findings ")
            && line.contains(r#""DetectorId":"d1""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
    app.guardduty_state.list.rows.items.clear();
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws guardduty list-detectors "), "{line}");
}

/// The page read of `fb`: fresh values the row does not have.
fn detail() -> FindingDetail {
    let rows = |pairs: &[(&str, &str)]| {
        Ok(pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect())
    };
    FindingDetail {
        finding: Finding {
            title: "Console login from a new place".into(),
            description: "A console login came from an unusual location".into(),
            ..leak()
        },
        resource: rows(&[
            ("resourceType", "AccessKey"),
            ("accessKeyDetails.userName", "alex"),
            ("accessKeyDetails.userType", "IAMUser"),
        ]),
        action: rows(&[
            ("actionType", "AWS_API_CALL"),
            ("awsApiCallAction.api", "ConsoleLogin"),
            (
                "awsApiCallAction.remoteIpDetails.country.countryName",
                "Nowhere",
            ),
        ]),
    }
}

/// The page of `fb`, its read finished with `result`. Boxed: the app is
/// large, and a test future holding several overflows the stack.
async fn entered(result: Result<FindingDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, format!("guardduty:finding:{ARN_B}"));
    let view = app.guardduty_state.view.as_mut().expect("Enter opens it");
    let what = "GuardDuty finding read failed";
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
    assert_eq!(app.breadcrumbs(), "GuardDuty > Findings > fb");
    let text = screen(&app);
    for field in [
        "Finding ID: fb",
        "Title: Console login from a new place",
        "Severity: Medium",
        "Severity number: 5",
        "Account ID: 999999999999",
        "Count: 3",
        "Archived: No",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(text.contains("Resource ⋮ Action"), "{text}");
    for cell in ["accessKeyDetails.userName", "alex", "IAMUser"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in [
        "awsApiCallAction.api",
        "ConsoleLogin",
        "awsApiCallAction.remoteIpDetails.country.countryName",
        "Nowhere",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
}

#[tokio::test]
async fn a_page_shows_only_the_id_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("Finding ID: fb"), "{text}");
    assert!(text.contains("Title: …"), "nothing from the row: {text}");
}

#[tokio::test]
async fn failed_sections_leave_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(FindingDetail {
        resource: Err("GuardDuty GetFindings: the answer could not be read".into()),
        ..detail()
    }))
    .await;
    let text = screen(&app);
    assert!(text.contains("the answer could not be read"), "{text}");
    assert!(text.contains("Finding ID: fb"), "the details stay");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("ConsoleLogin"), "{text}");

    let app = entered(Err("AccessDenied: guardduty:GetFindings".into())).await;
    let text = screen(&app);
    assert!(text.contains("Title: unavailable"), "{text}");
    assert!(!text.contains("ConsoleLogin"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_finding() {
    let app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/guardduty/home?region=us-east-2#/findings?search=id%3Dfb";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(ARN_B));
    let text = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        text.starts_with("aws guardduty get-findings ")
            && text.contains(r#""DetectorId":"d1""#)
            && text.contains(r#""FindingIds":["fb"]"#),
        "{text}"
    );
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn findings_are_bookmarkable_targets_of_event_history() {
    use rusticity_core::finder::ResourceKind;
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    // The list opens on the newest, `fa`; the page is `fb`.
    for (app, id) in [(&list, "fa"), (&page, "fb")] {
        let arn = format!("arn:aws:guardduty:us-east-2:999999999999:detector/d1/finding/{id}");
        let selected = crate::finder::related::selected(app).unwrap();
        let found = (
            selected.kind,
            selected.id.as_str(),
            selected.name.as_str(),
            selected.region.as_str(),
        );
        assert_eq!(
            found,
            (
                ResourceKind::GuardDutyFinding,
                arn.as_str(),
                id,
                "us-east-2"
            ),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [id.to_string(), arn]);
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn a_finding_arn_opens_its_page_once_the_list_is_in() {
    use rusticity_core::finder::{Resource, ResourceKind};
    let target = Resource::from_arn(ARN_B).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::GuardDutyFinding, ARN_B)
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
    assert_eq!(app.current_service, Service::GuardDutyFindings);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.guardduty_state.pending.as_deref(), Some(ARN_B));
    let scope = scope(&app);
    let state = &mut app.guardduty_state;
    let what = "GuardDuty findings read";
    state
        .drive(&scope, what, async { Ok(vec![probe(), leak()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.guardduty_state.view.as_ref().expect("its page");
    assert_eq!(view.source.id, "fb");
    assert_eq!(app.guardduty_state.list.rows.items.len(), 1, "only its row");
    assert_eq!(app.breadcrumbs(), "GuardDuty > Findings > fb");
}

#[test]
fn a_finding_found_by_its_arn_copies_get_findings() {
    use rusticity_core::finder::Resource;
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(ARN_B).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws guardduty get-findings ")
            && line.contains(r#""DetectorId":"d1""#)
            && line.contains(r#""FindingIds":["fb"]"#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn ctrl_l_reads_what_the_finding_is_about() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, id) in [(list, "fa"), (page, "fb")] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(selected.name, id, "the entered page, else the selected row");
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
