use super::*;
use crate::keymap::Mode;
use std::time::Duration;

fn app() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.current_service = crate::app::Service::S3Buckets;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.s3_state.current_bucket = Some("web".into());
    app.s3_state.buckets.items = vec![crate::s3::Bucket {
        name: "web".into(),
        region: "us-east-1".into(),
        creation_date: String::new(),
    }]
    .into();
    app
}

fn listing() -> VersionListing {
    let entry = |key: &str, id: &str, latest: bool| VersionEntry {
        key: key.into(),
        version_id: id.into(),
        latest,
        last_modified: "2023-11-14 22:13:20 (UTC)".into(),
        size: Some(2048),
        storage_class: "STANDARD".into(),
        ..Default::default()
    };
    VersionListing {
        entries: vec![
            VersionEntry {
                key: "logs/old/".into(),
                folder: true,
                ..Default::default()
            },
            entry("logs/a.csv", "v2", true),
            entry("logs/a.csv", "v1", false),
            VersionEntry {
                key: "logs/gone.txt".into(),
                delete_marker: true,
                version_id: "d1".into(),
                latest: true,
                ..Default::default()
            },
        ],
        truncated: false,
    }
}

fn screen(app: &App) -> String {
    use ratatui::{backend::TestBackend, Terminal};
    let mut terminal = Terminal::new(TestBackend::new(200, 40)).unwrap();
    terminal
        .draw(|frame| crate::ui::render(frame, app))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .chunks(200)
        .map(|row| {
            let line: String = row.iter().map(|cell| cell.symbol()).collect();
            line.trim_end().to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

async fn shown(app: &mut App, result: Result<VersionListing, String>) {
    let scope = scope(app);
    let read = app.s3_state.versions.read.as_mut().unwrap();
    read.drive(&scope, "Versions read failed", move || async move {
        result.map(Box::new)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(app).await;
}

#[tokio::test]
async fn v_shows_every_version_and_marker_and_v_again_restores_the_objects() {
    let mut app = app();
    app.s3_state.prefix_stack = vec!["logs/".into()];
    assert!(crate::s3::object::handle_action(
        &mut app,
        &Action::ToggleVersions
    ));
    assert!(app.s3_state.versions.on);
    shown(&mut app, Ok(listing())).await;
    let text = screen(&app);
    for expected in [
        "Versions (4)",
        "Version ID",
        "📁  old/",
        "a.csv",
        "v2 (Current version)",
        "Delete marker",
        "d1 (Current version)",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in\n{text}");
    }
    assert!(crate::s3::object::handle_action(
        &mut app,
        &Action::ToggleVersions
    ));
    assert!(!app.s3_state.versions.on && app.s3_state.versions.read.is_none());
}

#[tokio::test]
async fn enter_opens_a_folder_and_reads_it_or_the_page_of_a_key_and_the_filter_narrows() {
    let mut app = app();
    app.s3_state.prefix_stack = vec!["logs/".into()];
    handle_action(&mut app, &Action::ToggleVersions);
    shown(&mut app, Ok(listing())).await;
    assert!(handle_action(&mut app, &Action::NextItem));
    assert!(handle_action(&mut app, &Action::Select));
    assert_eq!(crate::s3::object_page::key(&app), Some("logs/a.csv"));
    app.s3_state.object_page = None;

    app.s3_state.object_filter = "gone".into();
    assert_eq!(rows(&app).len(), 1);
    app.s3_state.object_filter.clear();

    app.s3_state.versions.selected = 0;
    assert!(handle_action(&mut app, &Action::Select));
    assert_eq!(app.s3_state.prefix_stack, ["logs/", "logs/old/"]);
    assert!(app.s3_state.versions.read.is_some());
    assert!(rows(&app).is_empty(), "the folder is read afresh");
}

#[tokio::test]
async fn a_failed_read_says_so_and_leaving_the_tab_closes_the_view() {
    let mut app = app();
    handle_action(&mut app, &Action::ToggleVersions);
    shown(&mut app, Err("AccessDenied: no ListBucketVersions".into())).await;
    assert!(screen(&app).contains("AccessDenied: no ListBucketVersions"));
    app.s3_state.object_tab = ObjectTab::Properties;
    assert!(poll(&mut app).await);
    assert!(!app.s3_state.versions.on);
}

#[tokio::test]
async fn ctrl_o_y_reads_the_versions_listing_of_the_folder() {
    let mut app = app();
    app.s3_state.prefix_stack = vec!["logs/".into()];
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    assert!(line(&app).starts_with("aws s3api list-objects-v2 "));
    handle_action(&mut app, &Action::ToggleVersions);
    let text = line(&app);
    assert!(
        text.starts_with("aws s3api list-object-versions "),
        "{text}"
    );
    assert!(text.contains(r#""Prefix":"logs/""#), "{text}");
}
