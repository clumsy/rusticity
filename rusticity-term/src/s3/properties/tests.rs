use super::*;
use crate::app::Tab;
use crate::tab_runtime::{self, TabId};
use rusticity_core::s3::BucketEncryption;
use std::time::Duration;

fn bucket(name: &str) -> crate::s3::Bucket {
    crate::s3::Bucket {
        name: name.into(),
        region: "us-east-1".into(),
        creation_date: "2024-05-01T10:00:00Z".into(),
    }
}

/// The read of `web`.
fn read() -> BucketProperties {
    BucketProperties {
        region: "us-east-1".into(),
        arn: "arn:aws:s3:::web".into(),
        tags: Ok(vec![("team".into(), "storefront".into())]),
        encryption: Ok(Some(BucketEncryption {
            algorithm: "aws:kms".into(),
            kms_key: "arn:aws:kms:us-east-1:123456789012:key/42".into(),
            bucket_key: Some(true),
        })),
        logging: Ok(Some("s3://logs/web/".into())),
        eventbridge: Ok(true),
        acceleration: Ok(Some("Suspended".into())),
        object_lock: Ok(false),
        requester_pays: Ok(false),
        website: Err("AccessDenied: denied".into()),
    }
}

/// One S3 tab on the Objects tab of `web`.
fn entered() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    let id = TabId::new();
    app.tabs.push(Tab {
        id,
        service: Service::S3Buckets,
        title: "S3 › Buckets".into(),
        breadcrumb: "S3 › Buckets".into(),
    });
    app.current_tab = app.tabs.len() - 1;
    app.current_service = Service::S3Buckets;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    app.s3_state.buckets.items = vec![bucket("web"), bucket("other")];
    app.s3_state.current_bucket = Some("web".into());
    app
}

/// `entered`, moved to the Properties tab: its read is queued.
fn on_properties() -> App {
    let mut app = entered();
    app.handle_action(Action::NextDetailTab);
    assert_eq!(app.s3_state.object_tab, ObjectTab::Properties);
    app
}

/// Finish the queued read with `result` instead of S3.
async fn finish(app: &mut App, result: Result<BucketProperties, String>) {
    let bucket = app.s3_state.current_bucket.clone().unwrap();
    let scope = scope(app, &bucket);
    let read = app.s3_state.properties.as_mut().unwrap();
    let (started, _) = read
        .drive(
            &scope,
            "Bucket properties read failed",
            move || async move { result.map(Box::new) },
        )
        .await;
    assert!(started);
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(app).await;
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

#[tokio::test]
async fn the_tab_shows_nothing_until_its_read_lands_then_only_read_values() {
    let mut app = on_properties();
    assert!(matches!(
        app.s3_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let text = screen(&app);
    assert!(text.contains("Loading"));
    assert!(!text.contains("Default encryption"));

    finish(&mut app, Ok(read())).await;
    assert_eq!(app.s3_state.load_status(), ReadStatus::Ready);
    let text = screen(&app);
    for shown in [
        "AWS Region: us-east-1",
        "Amazon Resource Name (ARN): arn:aws:s3:::web",
        "Tags (1)",
        "team  storefront",
        "Encryption type: Server-side encryption with AWS Key Management Service keys (SSE-KMS)",
        "Encryption key ARN: arn:aws:kms:us-east-1:123456789012:key/42",
        "Bucket Key: Enabled",
        "Destination: s3://logs/web/",
        "Send notifications to Amazon EventBridge for all events in this bucket: On",
        "Transfer acceleration: Suspended",
        "Object Lock: Disabled",
        "Requester pays: Disabled",
        "Unavailable: AccessDenied: denied",
    ] {
        assert!(text.contains(shown), "missing {shown:?} in\n{text}");
    }
    assert!(!text.contains("CloudTrail"));
    assert!(!text.contains("SSE-S3"));
}

#[tokio::test]
async fn a_bucket_without_a_configuration_reads_it_as_off() {
    let mut app = on_properties();
    let mut plain = read();
    plain.tags = Ok(vec![]);
    plain.encryption = Ok(None);
    plain.logging = Ok(None);
    plain.eventbridge = Ok(false);
    plain.acceleration = Ok(None);
    plain.website = Ok(Some("index.html".into()));
    finish(&mut app, Ok(plain)).await;
    let text = screen(&app);
    for shown in [
        "Tags (0)",
        "No tags associated with this resource.",
        "Encryption type: Disabled",
        "Server access logging: Disabled",
        "for all events in this bucket: Off",
        "Transfer acceleration: Disabled",
        "Static website hosting: Enabled",
        "Index document: index.html",
    ] {
        assert!(text.contains(shown), "missing {shown:?} in\n{text}");
    }
    assert!(!text.contains("Bucket Key"));
}

#[tokio::test]
async fn a_failed_read_says_so_and_refresh_reads_again_with_nothing_older() {
    let mut app = on_properties();
    finish(&mut app, Err("AccessDenied: no ListBucket".into())).await;
    assert_eq!(app.s3_state.load_status(), ReadStatus::Failed);
    assert!(screen(&app).contains("AccessDenied: no ListBucket"));

    app.handle_action(Action::Refresh);
    assert!(matches!(
        app.s3_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    assert_eq!(error(&app.s3_state), None);
    assert!(!screen(&app).contains("AccessDenied"));
    finish(&mut app, Ok(read())).await;
    assert!(screen(&app).contains("Tags (1)"));
    app.handle_action(Action::Refresh);
    assert!(properties(&app.s3_state).is_none());
}

#[tokio::test]
async fn esc_cancels_a_busy_read_and_a_second_esc_leaves_the_bucket() {
    let mut app = on_properties();
    app.handle_action(Action::GoBack);
    assert_eq!(app.s3_state.current_bucket.as_deref(), Some("web"));
    assert_eq!(app.s3_state.load_status(), ReadStatus::Failed);
    assert!(screen(&app).contains("Cancelled"));

    app.handle_action(Action::GoBack);
    assert_eq!(app.s3_state.current_bucket, None);
    assert!(app.s3_state.properties.is_none());
    assert_eq!(status(&app.s3_state), None);
}

#[tokio::test]
async fn leaving_the_tab_drops_the_read_and_a_result_for_another_bucket_is_rejected() {
    let mut app = on_properties();
    finish(&mut app, Ok(read())).await;
    app.handle_action(Action::NextDetailTab);
    assert_eq!(app.s3_state.object_tab, ObjectTab::Objects);
    assert!(app.s3_state.properties.is_none());

    let mut app = on_properties();
    let scope = scope(&app, "web");
    app.s3_state.current_bucket = Some("other".into());
    let read_web = app.s3_state.properties.as_mut().unwrap();
    read_web
        .drive(&scope, "Bucket properties read failed", || async {
            Ok(Box::new(read()))
        })
        .await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    // The tab now shows `other`: the result for `web` is dropped and a read
    // of `other` is queued in its place.
    poll(&mut app).await;
    assert!(properties(&app.s3_state).is_none());
    assert!(app
        .s3_state
        .properties
        .as_ref()
        .unwrap()
        .matches_scope(&super::scope(&app, "other")));

    let mut app = on_properties();
    app.aws.config.region = "eu-west-1".into();
    poll(&mut app).await;
    assert!(properties(&app.s3_state).is_none());
}

#[tokio::test]
async fn the_scroll_stops_at_the_last_line() {
    let mut app = on_properties();
    finish(&mut app, Ok(read())).await;
    app.s3_state.properties_scroll = u16::MAX;
    let text = screen(&app);
    assert!(text.contains("Unavailable: AccessDenied: denied"));
}
