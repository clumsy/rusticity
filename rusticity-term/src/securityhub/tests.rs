//! App-level tests for Security Hub › Findings: registration, the columns,
//! severity words and colors, filter, fresh-only refresh and failure,
//! console and CLI; then the finding page: Details from the fresh read
//! only, the Resources, Remediation and Network tabs, a failed page read,
//! bookmarks, Event history, related resources and an ARN open. No test
//! makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crate::vpc::page::Page;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

const ID_A: &str = "arn:aws:securityhub:us-east-2:999999999999:subscription/aws-foundational-security-best-practices/v/1.0.0/EC2.1/finding/fa";
const ID_B: &str = "arn:aws:securityhub:us-east-2:999999999999:subscription/aws-foundational-security-best-practices/v/1.0.0/S3.1/finding/fb";

fn instance() -> Finding {
    Finding {
        id: ID_A.into(),
        generator_id: "aws-foundational-security-best-practices/v/1.0.0/EC2.1".into(),
        title: "EC2 instances should not have a public IP".into(),
        severity_label: "HIGH".into(),
        severity_score: Some(70),
        workflow_status: "NEW".into(),
        record_state: "ACTIVE".into(),
        region: "us-east-2".into(),
        account_id: "999999999999".into(),
        company: "AWS".into(),
        product: "Security Hub".into(),
        compliance_status: "FAILED".into(),
        updated: "2026-12-03 10:00:00 (UTC)".into(),
        resources: vec![FindingResource {
            resource_type: "AwsEc2Instance".into(),
            id: "arn:aws:ec2:us-east-2:999999999999:instance/i-0abc".into(),
            partition: "aws".into(),
            region: "us-east-2".into(),
        }],
        ..Default::default()
    }
}

fn bucket() -> Finding {
    Finding {
        id: ID_B.into(),
        generator_id: "aws-foundational-security-best-practices/v/1.0.0/S3.1".into(),
        title: "S3 buckets should block public access".into(),
        severity_label: "MEDIUM".into(),
        severity_score: Some(40),
        workflow_status: "NOTIFIED".into(),
        compliance_status: "NOT_AVAILABLE".into(),
        updated: "2026-12-02 10:00:00 (UTC)".into(),
        resources: vec![FindingResource {
            resource_type: "AwsS3Bucket".into(),
            id: "arn:aws:s3:::logs".into(),
            partition: "aws".into(),
            region: "us-east-2".into(),
        }],
        ..instance()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "999999999999".into();
    app.current_service = Service::SecurityHubFindings;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.securityhub_state.list.rows.items = vec![bucket(), instance()].into();
    mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(300, 50)).unwrap();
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
    let list = &app.securityhub_state.list;
    list.filtered().iter().map(|f| f.id.clone()).collect()
}

#[test]
fn the_list_follows_secrets_manager_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(
        at("Security Hub › Findings"),
        at("Secrets Manager › Secrets") + 1
    );
    assert_eq!(
        Service::SecurityHubFindings.name(),
        "Security Hub › Findings"
    );

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "security hub".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::SecurityHubFindings);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "Security Hub > Findings");
}

#[test]
fn severity_colors_by_its_word_as_guardduty_does() {
    assert_eq!(SEVERITIES.color("Critical"), Some(Color::Red));
    assert_eq!(SEVERITIES.color("High"), Some(Color::Red));
    assert_eq!(SEVERITIES.color("Medium"), Some(Color::Yellow));
    assert_eq!(SEVERITIES.color("Low"), None);
}

#[test]
fn findings_show_the_console_columns_newest_update_first_and_keep_ids_hidden() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::SecurityHubFindings);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.securityhub_state.list.visible, SHOWN);
    assert_eq!(ids(&app), [ID_A, ID_B], "by update, newest first");
    let text = screen(&app);
    assert!(
        text.contains("Findings (2)") && text.contains("Updated at ↓"),
        "{text}"
    );
    for cell in [
        "High",
        "Medium",
        "New",
        "Notified",
        "Active",
        "Failed",
        "Not available",
        "Security Hub",
        "AwsEc2Instance",
        "arn:aws:s3:::logs",
        "2026-12-03 10:00:00 (UTC)",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    for hidden in ["fa", "Generator ID"] {
        assert!(!text.contains(hidden), "{hidden} is hidden: {text}");
    }
}

#[test]
fn severity_sorts_most_severe_first_when_descending() {
    let mut app = app();
    let low = Finding {
        id: "low".into(),
        severity_label: "LOW".into(),
        severity_score: Some(10),
        ..instance()
    };
    let critical = Finding {
        id: "critical".into(),
        severity_label: "CRITICAL".into(),
        severity_score: Some(90),
        ..instance()
    };
    app.securityhub_state.list.rows.items.push(low);
    app.securityhub_state.list.rows.items.push(critical);
    let mut table = Tables::list_table();
    table.rows.items = app.securityhub_state.list.rows.items.clone();
    table.sort = Default::default();
    table.toggle_sort("Severity");
    let order: Vec<_> = table.filtered().iter().map(|f| f.id.clone()).collect();
    assert_eq!(order, ["low", ID_B, ID_A, "critical"], "ascending");
}

#[test]
fn the_filter_matches_every_column_and_column_terms() {
    let mut app = app();
    app.securityhub_state.list.rows.filter = "block public".into();
    assert_eq!(ids(&app), [ID_B]);
    app.securityhub_state.list.rows.filter = "finding/fa".into();
    assert_eq!(ids(&app), [ID_A], "hidden columns match too");
    app.securityhub_state.list.rows.filter = "severity:medium".into();
    assert_eq!(ids(&app), [ID_B]);
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.securityhub_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.securityhub_state;
    let what = "Security Hub findings read";
    let denied = async { Err(anyhow::anyhow!("AccessDenied: securityhub:GetFindings")) };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("securityhub:GetFindings") && !text.contains("AwsEc2Instance"),
        "{text}"
    );
}

#[test]
fn an_empty_list_says_security_hub_may_be_off() {
    let mut app = app();
    app.securityhub_state.list.rows.items.clear();
    mark_loaded(&mut app);
    let text = screen(&app);
    assert!(
        text.contains("Security Hub may not be turned on here"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url =
        "https://us-east-2.console.aws.amazon.com/securityhub/home?region=us-east-2#/findings";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws securityhub get-findings ")
            // Key order is the build's: test each member alone.
            && line.contains(r#""RecordState":[{"#)
            && line.contains(r#""Value":"ACTIVE""#)
            && line.contains(r#""Value":"NOTIFIED""#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

/// The page read of the bucket finding: fresh values the row does not have.
fn detail() -> Finding {
    Finding {
        description: "Buckets should block public access".into(),
        types: vec!["Software and Configuration Checks".into()],
        created: "2026-12-01 10:00:00 (UTC)".into(),
        first_observed: "2026-12-01 09:00:00 (UTC)".into(),
        last_observed: "2026-12-02 09:00:00 (UTC)".into(),
        related_requirements: vec!["CIS 2.1.5".into(), "PCI DSS 1.3.1".into()],
        recommendation_text: "Turn on block public access".into(),
        recommendation_url: "https://docs.aws.amazon.com/s3".into(),
        network: Some(FindingNetwork {
            direction: "IN".into(),
            protocol: "TCP".into(),
            source_ipv4: "198.51.100.7".into(),
            source_port: Some(4444),
            destination_port: Some(22),
            ..Default::default()
        }),
        ..bucket()
    }
}

/// The page of the bucket finding, its read finished with `result`. Boxed:
/// the app is large, and a test future holding several overflows the stack.
async fn entered(result: Result<Finding, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, format!("securityhub:finding:{ID_B}"));
    let view = app.securityhub_state.view.as_mut().expect("Enter opens it");
    let what = "Security Hub finding read failed";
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
        "Security Hub > Findings > S3 buckets should block public access"
    );
    let text = screen(&app);
    for field in [
        "Title: S3 buckets should block public access",
        "Description: Buckets should block public access",
        "Severity label: Medium",
        "Severity score: 40",
        "Types: Software and Configuration Checks",
        "Workflow status: Notified",
        "Compliance status: Not available",
        "Related requirements: CIS 2.1.5, PCI DSS 1.3.1",
        "Company: AWS",
        "First observed at: 2026-12-01 09:00:00 (UTC)",
        "Last observed at: 2026-12-02 09:00:00 (UTC)",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Resources (1) ⋮ Remediation ⋮ Network"),
        "{text}"
    );
    for cell in ["AwsS3Bucket", "arn:aws:s3:::logs", "aws", "us-east-2"] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in [
        "Recommendation text",
        "Turn on block public access",
        "Recommendation URL",
        "https://docs.aws.amazon.com/s3",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    for cell in [
        "Direction",
        "In",
        "Protocol",
        "TCP",
        "Source IPv4 address",
        "198.51.100.7",
        "Source port",
        "4444",
        "Destination port",
        "22",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    assert!(
        !text.contains("Destination IPv6"),
        "empty fields are left out"
    );
}

#[tokio::test]
async fn a_finding_without_remediation_or_network_says_so() {
    let mut app = entered(Ok(bucket())).await;
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("The finding has no remediation."));
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("The finding has no network details."));
}

#[tokio::test]
async fn a_page_shows_only_the_title_and_id_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(
        text.contains("Title: S3 buckets should block public access"),
        "{text}"
    );
    assert!(
        text.contains("Description: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn a_failed_read_fails_the_page() {
    let app = entered(Err("AccessDenied: securityhub:GetFindings".into())).await;
    let text = screen(&app);
    assert!(text.contains("Description: unavailable"), "{text}");
    assert!(!text.contains("AwsS3Bucket"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_finding() {
    let app = entered(Ok(detail())).await;
    let url =
        "https://us-east-2.console.aws.amazon.com/securityhub/home?region=us-east-2#/findings";
    assert_eq!(app.get_console_url(), url);
    let arn = selected_arn(&app).unwrap();
    assert!(
        arn.starts_with("arn:aws:securityhub:") && arn.contains("/finding/"),
        "y copies the finding ID: {arn}"
    );
    let text = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        text.starts_with("aws securityhub get-findings ")
            && text.contains(r#""Id":[{"#)
            && text.contains(r#""Value":"arn:aws:securityhub"#)
            && text.contains(r#""MaxResults":1"#),
        "{text}"
    );
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn findings_are_bookmarkable_targets_of_event_history_by_their_id() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (app, name, id) in [(&list, "fa", ID_A), (&page, "fb", ID_B)] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.region.as_str()
            ),
            (ResourceKind::SecurityHubFinding, id, name, "us-east-2"),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [id], "Security Hub calls name the finding ID");
        assert_eq!(region, "us-east-2");
    }
}

#[tokio::test]
async fn ctrl_l_reads_the_resources_the_finding_names() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for (mut app, id) in [(list, ID_A), (page, ID_B)] {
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

#[test]
fn a_finding_found_by_its_id_copies_get_findings_for_it() {
    let mut app = app();
    app.mode = Mode::ResourceFinder;
    app.resource_finder.focus = crate::finder::Focus::Table;
    app.resource_finder.rows = vec![Resource::from_arn(ID_B).unwrap()];
    let line = crate::cli_command::invocation(&app).unwrap().display;
    let input = format!(r#""Value":"{ID_B}""#);
    assert!(
        line.starts_with("aws securityhub get-findings ")
            && line.contains(&input)
            && line.contains(r#""MaxResults":1"#)
            && line.contains("--region='us-east-2'"),
        "{line}"
    );
}

#[tokio::test]
async fn a_finding_id_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(ID_B).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str(), target.name.as_str()),
        (ResourceKind::SecurityHubFinding, ID_B, "fb")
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
    assert_eq!(app.current_service, Service::SecurityHubFindings);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ID");
    assert_eq!(app.securityhub_state.pending.as_deref(), Some(ID_B));
    let scope = scope(&app);
    let state = &mut app.securityhub_state;
    let what = "Security Hub findings read";
    state
        .drive(&scope, what, async { Ok(vec![instance(), bucket()]) })
        .await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.securityhub_state.view.as_ref().expect("its page");
    assert_eq!(view.source.id, ID_B);
    assert_eq!(
        app.breadcrumbs(),
        "Security Hub > Findings > S3 buckets should block public access",
        "named by its title, not its ID"
    );
}
