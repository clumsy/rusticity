//! App-level tests for EC2 › Volumes: registration, the console columns,
//! filter, fresh-only refresh and failure, console and CLI; then the volume
//! page: Details from the fresh read only, the Attachments, Status checks
//! and Tags tabs, a failed status or page read, bookmarks, Event history,
//! Config, related resources and an ARN open. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::ebs::{VolumeAction, VolumeEvent, VolumeHealth};
use rusticity_core::finder::{Resource, ResourceKind};

const DATA: &str = "arn:aws:ec2:us-east-2:123456789012:volume/vol-0data";

fn volume(id: &str, name: &str, size: i32, state: &str) -> Volume {
    Volume {
        id: id.into(),
        name: name.into(),
        arn: format!("arn:aws:ec2:us-east-2:123456789012:volume/{id}"),
        volume_type: "gp3".into(),
        size: Some(size),
        iops: Some(3000),
        throughput: Some(125),
        state: state.into(),
        zone: "us-east-2a".into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
        encrypted: Some(true),
        ..Default::default()
    }
}

fn data() -> Volume {
    Volume {
        attachments: vec![VolumeAttachment {
            instance: "i-0web".into(),
            device: "/dev/xvdf".into(),
            state: "attached".into(),
            attached: "2026-12-01 11:00:00 (UTC)".into(),
            delete_on_termination: Some(false),
            associated_resource: "arn:aws:ecs:x".into(),
            owning_service: "ecs.amazonaws.com".into(),
            ebs_card_index: Some(1),
            trim_state: "trimmed".into(),
        }],
        tags: vec![
            ("Name".into(), "data".into()),
            ("team".into(), "web".into()),
        ],
        ..volume("vol-0data", "data", 100, "in-use")
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::Ec2Volumes;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.ebs_state.list.rows.items = vec![
        data(),
        Volume {
            encrypted: Some(false),
            ..volume("vol-0spare", "", 8, "available")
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

fn ids(app: &App) -> Vec<String> {
    let list = &app.ebs_state.list;
    list.filtered().iter().map(|v| v.id.clone()).collect()
}

fn cell(column: &str, volume: &Volume) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(volume))
}

#[test]
fn the_list_follows_auto_scaling_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert_eq!(at("EC2 › Volumes"), at("EC2 › Auto Scaling groups") + 1);
    assert_eq!(Service::Ec2Volumes.name(), "EC2 › Volumes");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "volumes".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::Ec2Volumes);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "EC2 > Volumes");
}

#[test]
fn every_console_column_reads_in_console_order() {
    let headers: Vec<&str> = COLUMNS.iter().map(|(header, _)| *header).collect();
    assert_eq!(
        headers,
        [
            "Name",
            "Volume ID",
            "Outposts ARN",
            "Type",
            "Size",
            "IOPS",
            "Throughput",
            "Owner ID",
            "Snapshot ID",
            "Source volume ID",
            "Created",
            "Availability Zone",
            "Configuration",
            "Standby Availability Zone",
            "Replication data state",
            "Failover readiness",
            "TRIM On Attach",
            "Volume state",
            "Attached resources",
            "Status check",
            "Initialization state",
            "Encryption",
            "KMS key ID",
            "KMS key alias",
            "Fast snapshot restored",
            "Multi-Attach enabled",
            "Managed",
            "Operator",
            "ARN",
        ],
        "the console's, without Alarm status, which CloudWatch holds"
    );
    let volume = Volume {
        outpost_arn: "arn:aws:outposts:us-east-2:123456789012:outpost/op-1".into(),
        owner: "123456789012".into(),
        source_volume: "vol-0orig".into(),
        configuration: "multi-az-1".into(),
        standby_zones: vec!["us-east-2c".into()],
        replication: "catching-up".into(),
        failover: "not-ready".into(),
        trim_on_attach: "enabled".into(),
        status: "insufficient-data".into(),
        initialized: Some(45),
        kms_alias: "ebs-data".into(),
        fast_restored: Some(true),
        managed: Some(true),
        operator: "eks.amazonaws.com".into(),
        ..data()
    };
    let cell = |header: &str| {
        let (_, read) = COLUMNS.iter().find(|(h, _)| *h == header).unwrap();
        read(&volume)
    };
    for (header, text) in [
        (
            "Outposts ARN",
            "arn:aws:outposts:us-east-2:123456789012:outpost/op-1",
        ),
        ("Owner ID", "123456789012"),
        ("Source volume ID", "vol-0orig"),
        ("Configuration", "Multi-AZ"),
        ("Standby Availability Zone", "us-east-2c"),
        ("Replication data state", "Catching up"),
        ("Failover readiness", "Not ready"),
        ("TRIM On Attach", "Enabled"),
        ("Status check", "Insufficient data"),
        ("Initialization state", "Initializing (45%)"),
        ("KMS key alias", "ebs-data"),
        ("Fast snapshot restored", "Yes"),
        ("Managed", "Yes"),
        ("Operator", "eks.amazonaws.com"),
    ] {
        assert_eq!(cell(header), text, "{header}");
    }
    let done = Volume {
        initialized: Some(100),
        ..data()
    };
    let (_, read) = COLUMNS
        .iter()
        .find(|(h, _)| *h == "Initialization state")
        .unwrap();
    assert_eq!(read(&done), "Completed");
    assert_eq!(read(&data()), "", "no status read for it");
    assert_eq!(STATES.style("Not ready").fg, Some(Color::Red));
    assert_eq!(STATES.style("In sync").fg, Some(Color::Green));
}

#[test]
fn volumes_show_the_console_columns_by_name() {
    let app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::Ec2Volumes);
    let columns: Vec<_> = model.columns().map(|c| c.id.to_string()).collect();
    assert_eq!(columns.len(), COLUMNS.len(), "every column");
    assert_eq!(app.ebs_state.list.visible, SHOWN);
    assert_eq!(ids(&app), ["vol-0data", "vol-0spare"], "named first");
    let text = screen(&app);
    assert!(
        text.contains("Volumes (2)") && text.contains("Name ↑"),
        "{text}"
    );
    let (data, spare) = (data(), app.ebs_state.list.rows.items[1].clone());
    for (column, volume, expected) in [
        ("Size", &data, "100 GiB"),
        ("Throughput", &data, "125 MiB/s"),
        ("Volume state", &data, "In-use"),
        ("Volume state", &spare, "Available"),
        ("Attached resources", &data, "i-0web (/dev/xvdf): attached"),
        ("Attached resources", &spare, "-"),
        ("Encryption", &data, "Encrypted"),
        ("Encryption", &spare, "Not encrypted"),
    ] {
        assert_eq!(cell(column, volume), expected, "{column} of {}", volume.id);
    }
    assert_eq!(STATES.style("In-use").fg, Some(Color::Green));
    assert_eq!(STATES.style("Creating").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Error").fg, Some(Color::Red));
}

#[test]
fn the_filter_matches_every_column_and_sizes_sort_as_numbers() {
    let mut app = app();
    app.ebs_state.list.rows.filter = "i-0web".into();
    assert_eq!(ids(&app), ["vol-0data"]);
    app.ebs_state.list.rows.filter = "volume state:available".into();
    assert_eq!(ids(&app), ["vol-0spare"]);
    app.ebs_state.list.rows.filter.clear();
    app.ebs_state.list.sort = crate::sort::Choice {
        column: Some("Size"),
        direction: crate::common::SortDirection::Asc,
    };
    assert_eq!(
        ids(&app),
        ["vol-0spare", "vol-0data"],
        "8 GiB, then 100 GiB"
    );
}

#[tokio::test]
async fn refresh_clears_rows_and_a_failed_read_never_restores_them() {
    let mut app = app();
    app.handle_action(Action::Refresh);
    assert!(app.ebs_state.list.rows.items.is_empty());
    let scope = scope(&app);
    let state = &mut app.ebs_state;
    let what = "EBS volumes read";
    let denied = async {
        Err(anyhow::anyhow!(
            "UnauthorizedOperation: ec2:DescribeVolumes"
        ))
    };
    state.drive(&scope, what, denied).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    assert_eq!(state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(
        text.contains("ec2:DescribeVolumes") && !text.contains("vol-0spare"),
        "{text}"
    );
}

#[test]
fn ctrl_o_y_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/ec2/home?region=us-east-2#Volumes:";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws ec2 describe-volumes "), "{line}");
}

/// The page read of `vol-0data`: fresh values the row does not have.
fn detail() -> VolumeDetail {
    VolumeDetail {
        volume: Volume {
            size: Some(200),
            kms_key: "arn:aws:kms:us-east-2:123456789012:key/k1".into(),
            snapshot: "snap-0base".into(),
            multi_attach: Some(false),
            source_volume: "vol-0orig".into(),
            kms_alias: "ebs-data".into(),
            initialization_rate: Some(200),
            ..data()
        },
        health: Ok(VolumeHealth {
            status: "ok".into(),
            checks: vec![
                ("io-enabled".into(), "passed".into()),
                ("io-performance".into(), "not-applicable".into()),
            ],
            initialized: Some(45),
            replication: "in-sync".into(),
            failover: "ready".into(),
            events: vec![VolumeEvent {
                kind: "potential-data-inconsistency".into(),
                id: "evol-1".into(),
                description: "Check the data".into(),
                not_before: "2026-12-01 10:00:00 (UTC)".into(),
                not_after: "2026-12-02 10:00:00 (UTC)".into(),
            }],
            actions: vec![VolumeAction {
                code: "enable-volume-io".into(),
                description: "Enable I/O".into(),
                event_type: "io-enabled".into(),
                event_id: "evol-1".into(),
            }],
        }),
    }
}

/// The page of `vol-0data`, its read finished with `result`. Boxed: the
/// app is large, and a test future holding several overflows the stack.
async fn entered(result: Result<VolumeDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "ebs:volume:vol-0data");
    let view = app.ebs_state.view.as_mut().expect("Enter opens it");
    let what = "EBS volume read failed";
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
    assert_eq!(app.breadcrumbs(), "EC2 > Volumes > data", "by its name");
    let text = screen(&app);
    for field in [
        "Volume ID: vol-0data",
        "Size: 200 GiB",
        "Volume state: In-use",
        "Volume status: Ok",
        "Encryption: Encrypted",
        "KMS key ID: k1",
        "KMS key ARN: arn:aws:kms:us-east-2:123456789012:key/k1",
        "Source volume ID: vol-0orig",
        "Replication data state: In sync",
        "Failover readiness: Ready",
        "Initialization state: Initializing (45%)",
        "Volume initialization rate: 200 MiB/s",
        "KMS key alias: ebs-data",
        "Attached resources: i-0web (/dev/xvdf): attached",
        "Snapshot ID: snap-0base",
        "Multi-Attach enabled: No",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(
        text.contains("Attachments (1) ⋮ Status checks (2) ⋮ Events (1) ⋮ Actions (1) ⋮ Tags (2)")
            && text.contains("Attachments (1)"),
        "{text}"
    );
    assert!(text.contains("/dev/xvdf"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Status checks (2)") && text.contains("I/O enabled"),
        "{text}"
    );
    assert!(text.contains("Not applicable"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Events (1)") && text.contains("Potential data inconsistency"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("Actions (1)") && text.contains("Enable volume io"),
        "{text}"
    );
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("Tags (2)") && text.contains("team"), "{text}");
}

#[tokio::test]
async fn a_page_shows_only_the_id_and_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(
        text.contains("Volume ID: vol-0data") && text.contains("Name: data"),
        "{text}"
    );
    assert!(
        text.contains("Size: …"),
        "nothing else from the row: {text}"
    );
}

#[tokio::test]
async fn a_failed_status_leaves_the_page_and_a_failed_read_fails_it() {
    let mut app = entered(Ok(VolumeDetail {
        health: Err("EC2 DescribeVolumeStatus: UnauthorizedOperation".into()),
        ..detail()
    }))
    .await;
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("DescribeVolumeStatus"), "{text}");
    assert!(text.contains("Size: 200 GiB"), "the details stay");

    let denied = "UnauthorizedOperation: ec2:DescribeVolumes";
    let app = entered(Err(denied.into())).await;
    let text = screen(&app);
    assert!(text.contains("Size: unavailable"), "{text}");
    assert!(!text.contains("/dev/xvdf"));
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_entered_volume() {
    let mut app = entered(Ok(detail())).await;
    let url = "https://us-east-2.console.aws.amazon.com/ec2/home?region=us-east-2#VolumeDetails:volumeId=vol-0data";
    assert_eq!(app.get_console_url(), url);
    assert_eq!(selected_arn(&app).as_deref(), Some(DATA));
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    for operation in [
        "describe-volumes",
        "describe-volume-status",
        "describe-volume-status",
        "describe-volume-status",
        "describe-volumes",
    ] {
        let text = line(&app);
        let start = format!("aws ec2 {operation} ");
        assert!(
            text.starts_with(&start) && text.contains("vol-0data"),
            "{text}"
        );
        press(&mut app, KeyCode::Tab);
    }
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn volumes_are_bookmarkable_targets_of_event_history_and_config() {
    let mut list = Box::new(app());
    press(&mut list, KeyCode::Down);
    let page = Box::pin(entered(Ok(detail()))).await;
    let spare = "arn:aws:ec2:us-east-2:123456789012:volume/vol-0spare";
    for (app, id, name, arn) in [
        (&list, "vol-0spare", "", spare),
        (&page, "vol-0data", "data", DATA),
    ] {
        let selected = crate::finder::related::selected(app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.arn.as_str()
            ),
            (ResourceKind::Volume, id, name, arn),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(app));
        let (_, names, region) = crate::cloudtrail::history::target(app).unwrap();
        assert_eq!(names, [id], "EC2 calls take the ID");
        assert_eq!(region, "us-east-2");
        assert!(
            crate::config_timeline::available(app),
            "Config records them"
        );
    }
}

#[tokio::test]
async fn a_volume_arn_opens_its_page_once_the_list_is_in() {
    let target = Resource::from_arn(DATA).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::Volume, "vol-0data")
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
    assert_eq!(app.current_service, Service::Ec2Volumes);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.ebs_state.pending.as_deref(), Some("vol-0data"));
    let scope = scope(&app);
    let state = &mut app.ebs_state;
    let what = "EBS volumes read";
    let volumes = vec![volume("vol-0spare", "", 8, "available"), data()];
    state.drive(&scope, what, async { Ok(volumes) }).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.ebs_state.view.as_ref().expect("its page");
    assert_eq!(view.source.name, "data");
    assert_eq!(app.ebs_state.list.rows.items.len(), 1, "only its row");
}

#[tokio::test]
async fn ctrl_l_reads_what_the_volume_uses() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for mut app in [list, page] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(
            selected.id, "vol-0data",
            "the entered page, else the selected row"
        );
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
