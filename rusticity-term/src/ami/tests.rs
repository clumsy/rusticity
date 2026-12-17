//! App-level tests for EC2 › AMIs: registration, the console columns,
//! filter, console and CLI; then the AMI page: Details from the fresh read
//! only, the Storage, Permissions and Tags tabs and a failed permissions
//! read. No test makes an AWS request.
use super::*;
use crate::app::{App, Service};
use crate::async_read::ReadStatus;
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};

fn image(id: &str, name: &str, state: &str) -> Image {
    Image {
        id: id.into(),
        name: name.into(),
        image_name: format!("{name}-2026"),
        arn: format!("arn:aws:ec2:us-east-2::image/{id}"),
        source: format!("123456789012/{name}"),
        owner: "123456789012".into(),
        public: Some(false),
        state: state.into(),
        created: "2026-12-01 10:00:00 (UTC)".into(),
        platform_details: "Linux/UNIX".into(),
        root_device_type: "ebs".into(),
        virtualization: "hvm".into(),
        boot_mode: "uefi".into(),
        ..Default::default()
    }
}

fn web() -> Image {
    Image {
        devices: vec![
            ImageDevice {
                device: "/dev/xvda".into(),
                snapshot: "snap-0root".into(),
                size: Some(8),
                volume_type: "gp3".into(),
                iops: Some(3000),
                throughput: Some(125),
                encrypted: Some(true),
                delete_on_termination: Some(true),
                ..Default::default()
            },
            ImageDevice {
                device: "/dev/sdb".into(),
                virtual_name: "ephemeral0".into(),
                ..Default::default()
            },
        ],
        tags: vec![("Name".into(), "web".into()), ("team".into(), "web".into())],
        deprecation: "2030-01-01 00:00:00 (UTC)".into(),
        ..image("ami-0web", "web", "available")
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.aws.config.account_id = "123456789012".into();
    app.current_service = Service::Ec2Images;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.ami_state.list.rows.items = vec![
        web(),
        Image {
            public: Some(true),
            ..image("ami-0old", "", "pending")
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

fn cell(column: &str, image: &Image) -> String {
    let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
    crate::spec_table::value(&read(image))
}

#[test]
fn the_list_is_in_the_picker_and_opens_a_reading_tab() {
    let app = App::new_without_client("beta".into(), None);
    let services = &app.service_picker.services;
    let at = |name: &str| services.iter().position(|s| *s == name).unwrap();
    assert!(at("EC2 › AMIs") > at("EC2 › Volumes"));
    assert_eq!(Service::Ec2Images.name(), "EC2 › AMIs");

    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "amis".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::Ec2Images);
    crate::tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    let status = crate::tab_runtime::status_for(&app, id);
    assert!(matches!(status, ReadStatus::Loading { .. }), "{status:?}");
    assert_eq!(app.breadcrumbs(), "EC2 > AMIs");
}

#[test]
fn the_columns_follow_the_console_and_hide_what_it_hides() {
    let headers: Vec<&str> = COLUMNS.iter().map(|(header, _)| *header).collect();
    assert_eq!(
        headers,
        [
            "Name",
            "AMI name",
            "AMI ID",
            "Source",
            "Owner",
            "Visibility",
            "Status",
            "Creation date",
            "Platform",
            "Root device type",
            "Block devices",
            "Virtualization",
            "Deprecation time",
            "Boot mode",
            "ARN",
        ]
    );
    let app = app();
    assert_eq!(app.ami_state.list.visible, SHOWN);
    assert!(!SHOWN.contains(&"ARN") && !SHOWN.contains(&"Block devices"));
    let (web, old) = (web(), app.ami_state.list.rows.items[1].clone());
    for (column, image, expected) in [
        ("Visibility", &web, "Private"),
        ("Visibility", &old, "Public"),
        ("Status", &web, "Available"),
        ("Status", &old, "Pending"),
        ("Platform", &web, "Linux/UNIX"),
        (
            "Block devices",
            &web,
            "/dev/xvda=snap-0root:8:true:gp3, /dev/sdb=ephemeral0",
        ),
        ("Deprecation time", &web, "2030-01-01 00:00:00 (UTC)"),
        ("Deprecation time", &old, "-"),
        ("ARN", &web, "arn:aws:ec2:us-east-2::image/ami-0web"),
    ] {
        assert_eq!(cell(column, image), expected, "{column} of {}", image.id);
    }
    let windows = Image {
        platform_details: String::new(),
        platform: "windows".into(),
        ..web
    };
    assert_eq!(cell("Platform", &windows), "Windows");
    assert_eq!(STATES.style("Available").fg, Some(Color::Green));
    assert_eq!(STATES.style("Pending").fg, Some(Color::Yellow));
    assert_eq!(STATES.style("Failed").fg, Some(Color::Red));
    let text = screen(&app);
    assert!(
        text.contains("AMIs (2)") && text.contains("Name ↑"),
        "{text}"
    );
}

#[test]
fn the_filter_matches_every_column() {
    let mut app = app();
    let ids = |app: &App| -> Vec<String> {
        let list = &app.ami_state.list;
        list.filtered().iter().map(|i| i.id.clone()).collect()
    };
    assert_eq!(ids(&app), ["ami-0web", "ami-0old"], "named first");
    app.ami_state.list.rows.filter = "private".into();
    assert_eq!(ids(&app), ["ami-0web"]);
    app.ami_state.list.rows.filter = "status:pending".into();
    assert_eq!(ids(&app), ["ami-0old"]);
}

#[test]
fn ctrl_o_and_ctrl_y_follow_the_list() {
    let app = app();
    let url = "https://us-east-2.console.aws.amazon.com/ec2/home?region=us-east-2#Images:visibility=owned-by-me";
    assert_eq!(app.get_console_url(), url);
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(line.starts_with("aws ec2 describe-images "), "{line}");
    assert!(line.contains("self"), "{line}");
}

#[test]
fn y_copies_the_arn_of_the_selected_row() {
    // The list scope reads the list; the page reads under its own key.
    let _ = scope(&app());
    assert_eq!(
        selected_arn(&app()).as_deref(),
        Some("arn:aws:ec2:us-east-2::image/ami-0web")
    );
}

fn detail() -> ImageDetail {
    ImageDetail {
        image: Image {
            description: "the web tier".into(),
            ena_support: Some(true),
            ..web()
        },
        permissions: Some(Ok(vec![
            Permission {
                kind: "Account ID".into(),
                value: "210987654321".into(),
            },
            Permission {
                kind: "Group".into(),
                value: "all".into(),
            },
        ])),
    }
}

/// The page of `ami-0web` (the first row), its read
/// finished with `result`.
async fn entered(result: Result<ImageDetail, String>) -> Box<App> {
    let mut app = Box::new(app());
    press(&mut app, KeyCode::Enter);
    let scope = crate::async_read::ReadScope::from_app(&app, "ami:AMI:ami-0web");
    let view = app.ami_state.view.as_mut().expect("Enter opens it");
    let what = "EC2 AMI read failed";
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
    assert_eq!(app.breadcrumbs(), "EC2 > AMIs > web");
    let text = screen(&app);
    for field in [
        "AMI ID: ami-0web",
        "AMI name: web-2026",
        "Status: Available",
        "Visibility: Private",
        "Description: the web tier",
        "Enhanced networking: Enabled",
        "Deprecation time: 2030-01-01 00:00:00 (UTC)",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    assert!(text.contains("Storage ⋮ Permissions ⋮ Tags"), "{text}");
    assert!(
        text.contains("/dev/xvda") && text.contains("snap-0root") && text.contains("8 GiB"),
        "{text}"
    );
    assert!(text.contains("ephemeral0"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(
        text.contains("210987654321") && text.contains("Group"),
        "{text}"
    );
    let line = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        line.starts_with("aws ec2 describe-image-attribute "),
        "{line}"
    );
    assert!(line.contains("launchPermission"), "{line}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("team"), "{text}");
    let url = "https://us-east-2.console.aws.amazon.com/ec2/home?region=us-east-2#ImageDetails:imageId=ami-0web";
    assert_eq!(app.get_console_url(), url);
}

#[tokio::test]
async fn a_failed_permissions_read_leaves_the_other_tabs() {
    let failed = ImageDetail {
        permissions: Some(Err(
            "EC2 DescribeImageAttribute: UnauthorizedOperation".into()
        )),
        ..detail()
    };
    let mut app = entered(Ok(failed)).await;
    let text = screen(&app);
    assert!(text.contains("/dev/xvda"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("DescribeImageAttribute"), "{text}");
    press(&mut app, KeyCode::Tab);
    let text = screen(&app);
    assert!(text.contains("team"), "{text}");
}

#[tokio::test]
async fn a_page_shows_only_the_id_and_name_until_its_read_is_in() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let text = screen(&app);
    assert!(text.contains("AMI ID: ami-0web"), "{text}");
    assert!(!text.contains("Description: the web tier"), "{text}");
}

fn press_ctrl(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let action = handle_key(key, app.mode).unwrap();
    app.handle_action(action);
}

#[tokio::test]
async fn amis_are_bookmarkable_and_targets_of_event_history_and_related() {
    let list = Box::new(app());
    let page = Box::pin(entered(Ok(detail()))).await;
    for mut app in [list, page] {
        let selected = crate::finder::related::selected(&app).unwrap();
        assert_eq!(
            (
                selected.kind,
                selected.id.as_str(),
                selected.name.as_str(),
                selected.arn.as_str()
            ),
            (
                ResourceKind::Image,
                "ami-0web",
                "web",
                "arn:aws:ec2:us-east-2::image/ami-0web"
            ),
            "the entered page, else the selected row"
        );
        assert!(crate::bookmarks::available(&app));
        let (_, names, region) = crate::cloudtrail::history::target(&app).unwrap();
        assert_eq!(names, ["ami-0web"], "EC2 calls take the ID");
        assert_eq!(region, "us-east-2");
        assert!(crate::finder::State::related_available(&app));
        assert!(screen(&app).contains("^l related"));
        press_ctrl(&mut app, 'l');
        assert_eq!(app.mode, Mode::ResourceFinder);
        assert_eq!(app.resource_finder.related_source.as_ref(), Some(&selected));
    }
}

#[tokio::test]
async fn an_arn_without_an_account_opens_its_page_once_the_list_is_in() {
    let arn = "arn:aws:ec2:us-east-2::image/ami-0web";
    let target = Resource::from_arn(arn).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::Image, "ami-0web")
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
    assert_eq!(app.current_service, Service::Ec2Images);
    assert_eq!(app.aws.config.region, "us-east-2", "the Region of its ARN");
    assert_eq!(app.ami_state.pending.as_deref(), Some("ami-0web"));
    let scope = scope(&app);
    let state = &mut app.ami_state;
    let what = "EC2 AMIs read";
    let rows = vec![image("ami-0old", "", "pending"), web()];
    state.drive(&scope, what, async { Ok(rows) }).await;
    tokio::task::yield_now().await;
    state.drive(&scope, what, std::future::pending()).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.ami_state.view.as_ref().expect("its page");
    assert_eq!(view.source.id, "ami-0web");
    assert_eq!(app.ami_state.list.rows.items.len(), 1, "only its row");
}
