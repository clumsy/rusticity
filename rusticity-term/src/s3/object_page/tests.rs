use super::*;
use crate::{app::Service, keymap::Mode, s3::Object};
use rusticity_core::s3::{
    object_properties::{MetadataEntry, ObjectAcl, ObjectVersionRow},
    properties::AclGrant,
};
use std::time::Duration;

fn app() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.current_service = Service::S3Buckets;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.s3_state.current_bucket = Some("web".into());
    app.s3_state.buckets.items = vec![crate::s3::Bucket {
        name: "web".into(),
        region: "us-east-1".into(),
        creation_date: String::new(),
    }]
    .into();
    app.s3_state.objects = vec![Object {
        key: "data/a b.csv".into(),
        size: 2048,
        last_modified: String::new(),
        is_prefix: false,
        storage_class: "STANDARD".into(),
    }];
    app
}

fn read() -> ObjectProperties {
    ObjectProperties {
        region: "us-east-1".into(),
        last_modified: "2023-11-14 22:13:20 (UTC)".into(),
        size: Some(2048),
        content_type: "text/csv".into(),
        etag: "abc123".into(),
        version_id: "v2".into(),
        storage_class: "STANDARD".into(),
        encryption: "aws:kms".into(),
        kms_key: "arn:aws:kms:us-east-1:123456789012:key/1".into(),
        bucket_key: Some(true),
        checksums: vec![("SHA-256".into(), "c2hhMjU2".into())],
        metadata: vec![MetadataEntry {
            kind: "User defined".into(),
            key: "x-amz-meta-owner".into(),
            value: "data-team".into(),
        }],
        lock_mode: "GOVERNANCE".into(),
        lock_until: String::new(),
        legal_hold: "ON".into(),
        replication_status: "COMPLETE".into(),
        expiration: String::new(),
        tags: Ok(vec![("team".into(), "web".into())]),
        acl: Ok(ObjectAcl {
            owner: "alice".into(),
            grants: vec![
                AclGrant {
                    grantee: "Bucket owner (your AWS account)".into(),
                    permission: "FULL_CONTROL".into(),
                },
                AclGrant {
                    grantee: "Everyone (public access)".into(),
                    permission: "READ".into(),
                },
            ],
        }),
        versions: Err("AccessDenied: no versions".into()),
    }
}

fn screen(app: &App) -> String {
    use ratatui::{backend::TestBackend, Terminal};
    let mut terminal = Terminal::new(TestBackend::new(200, 60)).unwrap();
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

/// The page of the one object, its read finished with `result`.
async fn opened(result: Result<ObjectProperties, String>) -> App {
    let mut app = app();
    assert!(crate::s3::object::handle_action(&mut app, &Action::Select));
    let key = key(&app).unwrap().to_string();
    let scope = scope(&app, &key);
    let page = app.s3_state.object_page.as_mut().unwrap();
    let (started, _) = page
        .read
        .drive(&scope, "Object read failed", move || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(&mut app).await;
    app
}

#[tokio::test]
async fn the_page_shows_the_overview_properties_permissions_and_versions() {
    let mut app = opened(Ok(read())).await;
    let text = screen(&app);
    for shown in [
        "Properties ⋮ Permissions ⋮ Versions",
        "Owner: alice",
        "AWS Region: us-east-1",
        "Size: 2.05 KB",
        "Type: csv",
        "S3 URI: s3://web/data/a b.csv",
        "Amazon Resource Name (ARN): arn:aws:s3:::web/data/a b.csv",
        "Entity tag (Etag): abc123",
        "Object URL: https://web.s3.us-east-1.amazonaws.com/data/a%20b.csv",
        "Storage class: Standard",
        "Encryption key ARN: arn:aws:kms:us-east-1:123456789012:key/1",
        "Bucket Key: Enabled",
        "SHA-256: c2hhMjU2",
        "team  web",
        "User defined  x-amz-meta-owner  data-team",
        "Retention mode: Governance",
        "Legal hold: On",
        "Replication status: Complete",
    ] {
        assert!(text.contains(shown), "missing {shown:?} in\n{text}");
    }
    assert!(handle_action(&mut app, &Action::NextDetailTab));
    let text = screen(&app);
    assert!(
        text.contains("Bucket owner (your AWS account)  Read     Read, Write"),
        "{text}"
    );
    assert!(text.contains("Everyone (public access)"), "{text}");
    assert!(handle_action(&mut app, &Action::NextDetailTab));
    let text = screen(&app);
    assert!(
        text.contains("Unavailable: AccessDenied: no versions"),
        "{text}"
    );
    let mut with_versions = read();
    with_versions.versions = Ok(vec![
        ObjectVersionRow {
            version_id: "v2".into(),
            latest: true,
            last_modified: "2023-11-14 22:13:20 (UTC)".into(),
            size: Some(2048),
            storage_class: "STANDARD".into(),
            ..Default::default()
        },
        ObjectVersionRow {
            version_id: "v1".into(),
            delete_marker: true,
            ..Default::default()
        },
    ]);
    let lines = lines(&with_versions, Tab::Versions, "web", "data/a b.csv", 200);
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    assert!(text.contains("v2 (Current version)  Version"), "{text}");
    assert!(
        text.contains("v1                    Delete marker"),
        "{text}"
    );
}

#[tokio::test]
async fn enter_previews_esc_returns_to_the_page_and_esc_again_to_the_list() {
    let mut app = opened(Ok(read())).await;
    assert!(crate::s3::object::handle_action(&mut app, &Action::Select));
    assert!(app.s3_state.object_view.busy(), "the preview is requested");
    // The preview arrived: nothing is in flight any more.
    app.s3_state.object_view = Default::default();
    app.s3_state.object_view.preview = Some(crate::s3::object::Preview {
        key: "data/a b.csv".into(),
        content: rusticity_core::s3::object::TextPreview {
            text: "a,b".into(),
            format: rusticity_core::s3::object::TextFormat::Plain,
            truncated: false,
        },
        scroll: 0,
    });
    assert!(crate::s3::object::handle_action(&mut app, &Action::GoBack));
    assert!(app.s3_state.object_view.preview.is_none());
    assert!(app.s3_state.object_page.is_some());
    assert!(crate::s3::object::handle_action(&mut app, &Action::GoBack));
    assert!(app.s3_state.object_page.is_none());
    assert_eq!(app.s3_state.current_bucket.as_deref(), Some("web"));
}

#[tokio::test]
async fn a_failed_read_says_so_and_refresh_reads_again_and_esc_cancels_a_running_one() {
    let mut app = opened(Err("AccessDenied: no HeadObject".into())).await;
    assert_eq!(status(&app.s3_state), Some(ReadStatus::Failed));
    assert!(screen(&app).contains("AccessDenied: no HeadObject"));
    assert!(handle_action(&mut app, &Action::Refresh));
    assert!(matches!(
        status(&app.s3_state),
        Some(ReadStatus::Loading { .. })
    ));
    assert!(!screen(&app).contains("AccessDenied"));
    assert!(handle_action(&mut app, &Action::GoBack));
    assert!(app.s3_state.object_page.is_some(), "Esc cancelled the read");
    assert!(screen(&app).contains("Cancelled"));
}

#[tokio::test]
async fn the_page_closes_when_the_aws_context_or_the_tab_moves() {
    let mut app = opened(Ok(read())).await;
    app.aws.config.region = "eu-west-1".into();
    assert!(poll(&mut app).await);
    assert!(app.s3_state.object_page.is_none());

    let mut app = opened(Ok(read())).await;
    app.s3_state.object_tab = ui::s3::ObjectTab::Properties;
    assert!(poll(&mut app).await);
    assert!(app.s3_state.object_page.is_none());
}
