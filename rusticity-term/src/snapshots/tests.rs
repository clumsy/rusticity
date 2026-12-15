//! App-level tests for EC2 › Snapshots: registration, the console columns,
//! filter, console and CLI; then the snapshot page: Details from the fresh
//! read only, the Permissions and Tags tabs and a failed permissions read.
//! No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

fn snapshot(id: &str, name: &str, state: &str, gib: i32) -> Snapshot {
    Snapshot {
        id: id.into(),
        name: name.into(),
        arn: format!("arn:aws:ec2:us-east-2::snapshot/{id}"),
        volume_size: Some(gib),
        full_size: Some(i64::from(gib) * 1024 * 1024 * 1024 / 2),
        description: "nightly".into(),
        tier: "standard".into(),
        state: state.into(),
        started: "2026-12-01 10:00:00 (UTC)".into(),
        progress: "100%".into(),
        encrypted: Some(true),
        kms_key: "arn:aws:kms:us-east-2:123456789012:key/k1".into(),
        owner: "123456789012".into(),
        volume: "vol-0data".into(),
        ..Default::default()
    }
}

fn data() -> Snapshot {
    Snapshot {
        tags: vec![
            ("Name".into(), "data".into()),
            ("team".into(), "web".into()),
        ],
        ..snapshot("snap-0data", "data", "completed", 100)
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::Ec2Snapshots;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.snapshots_state.list.rows.items = vec![
        data(),
        Snapshot {
            encrypted: Some(false),
            tier: "archive".into(),
            ..snapshot("snap-0small", "", "pending", 8)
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
    let mut terminal = Terminal::new(TestBackend::new(240, 45)).unwrap();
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
    let list = &app.snapshots_state.list;
    list.filtered().iter().map(|s| s.id.clone()).collect()
}

fn cell(column: &str, snapshot: &Snapshot) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(snapshot))
}

#[test]
fn the_list_is_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert!(at("EC2 › Snapshots") > at("EC2 › Volumes"));
    assert_eq!(Service::Ec2Snapshots.name(), "EC2 › Snapshots");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "ec2 › snap".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::Ec2Snapshots);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "EC2 > Snapshots");
}

#[test]
fn the_columns_follow_the_console_and_hide_what_it_hides() {
    let headers: Vec<&str> = COLUMNS.iter().map(|(header, _)| *header).collect();
    assert_eq!(
        headers,
        [
            "Name",
            "Snapshot ID",
            "Full snapshot size",
            "Volume size",
            "Description",
            "Storage tier",
            "Snapshot status",
            "Started",
            "Progress",
            "Encryption",
            "KMS key ID",
            "Owner",
            "Volume ID",
            "Outposts ARN",
            "Restore expiry time",
            "ARN",
        ]
    );
    let app = app();
    assert_eq!(app.snapshots_state.list.visible, SHOWN);
    assert!(!SHOWN.contains(&"ARN"));
    let (data, small) = (data(), app.snapshots_state.list.rows.items[1].clone());
    for (column, snapshot, expected) in [
        ("Full snapshot size", &data, "50.00 GiB"),
        ("Volume size", &data, "100 GiB"),
        ("Storage tier", &small, "Archive"),
        ("Snapshot status", &data, "Completed"),
        ("Encryption", &data, "Encrypted"),
        ("Encryption", &small, "Not encrypted"),
        ("ARN", &data, "arn:aws:ec2:us-east-2::snapshot/snap-0data"),
    ] {
        assert_eq!(cell(column, snapshot), expected, "{column}");
    }
    let tiny = Snapshot {
        full_size: Some(3 * 1024 * 1024),
        ..data
    };
    assert_eq!(cell("Full snapshot size", &tiny), "3.00 MiB");
    assert_eq!(STATES.style("Completed").fg, Some(Color::Green));
    assert_eq!(STATES.style("Pending").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Error").fg, Some(Color::Red));
    let text = screen(&app);
    assert!(
        text.contains("Snapshots (2)") && text.contains("Name ↑"),
        "{text}"
    );
}

#[test]
fn the_filter_matches_every_column_and_sizes_sort_as_numbers() {
    let mut app = app();
    assert_eq!(ids(&app), ["snap-0data", "snap-0small"], "named first");
    app.snapshots_state.list.rows.filter = "archive".into();
    assert_eq!(ids(&app), ["snap-0small"]);
    app.snapshots_state.list.rows.filter.clear();
    app.snapshots_state.list.sort = crate::sort::Choice {
        column: Some("Volume size"),
        direction: crate::common::SortDirection::Desc,
    };
    assert_eq!(ids(&app), ["snap-0data", "snap-0small"], "100 GiB, then 8");
}

#[test]
fn ctrl_o_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/ec2/home?region=us-east-2#Snapshots:visibility=owned-by-me";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws ec2 describe-snapshots "), "{line}");
    assert!(line.contains("self"), "{line}");
}

#[test]
fn y_copies_the_arn_of_the_selected_row() {
    // The list scope reads the list; the page reads under its own key.
    let _ = scope(&app());
    assert_eq!(
        selected_arn(&app()).as_deref(),
        Some("arn:aws:ec2:us-east-2::snapshot/snap-0data")
    );
}

fn detail() -> SnapshotDetail {
    SnapshotDetail {
        snapshot: Snapshot {
            sse_type: "sse-kms".into(),
            ..data()
        },
        permissions: Ok(vec![Permission {
            kind: "Account ID".into(),
            value: "210987654321".into(),
        }]),
    }
}

/// The page of `snap-0data` (the first row), its
/// read finished with `result`.
async fn entered(result: Result<SnapshotDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "snapshot:snapshot:snap-0data");
    let view = app.snapshots_state.view.as_mut().expect("Enter opens it");
    let what = "EC2 snapshot read failed";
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
    assert_eq!(app.breadcrumbs(), "EC2 > Snapshots > data");
    let text = screen(&app);
    for field in [
        "Snapshot ID: snap-0data",
        "Snapshot status: Completed",
        "Volume size: 100 GiB",
        "Full snapshot size: 50.00 GiB",
        "Encryption: Encrypted",
        "KMS key ID: k1",
        "KMS key ARN: arn:aws:kms:us-east-2:123456789012:key/k1",
        "Encryption type: Sse kms",
        "Volume ID: vol-0data",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Permissions (1) ⋮ Tags (2)") && text.contains("210987654321"),
        "{text}"
    );
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws ec2 describe-snapshot-attribute "),
        "{line}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("team"), "{text}");
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws ec2 describe-snapshots "), "{line}");
    let url = "https://us-east-2.console.aws.amazon.com/ec2/home?region=us-east-2#SnapshotDetails:snapshotId=snap-0data";
    assert_eq!(app.get_console_url(), url);
}

#[tokio::test]
async fn a_failed_permissions_read_leaves_the_details_and_tags() {
    let failed = SnapshotDetail {
        permissions: Err("EC2 DescribeSnapshotAttribute: UnauthorizedOperation".into()),
        ..detail()
    };
    let mut app = entered(Ok(failed)).await;
    let text = screen(&app);
    assert!(
        text.contains("DescribeSnapshotAttribute") && text.contains("Snapshot status: Completed"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    assert!(screen(&app).contains("team"));
}
