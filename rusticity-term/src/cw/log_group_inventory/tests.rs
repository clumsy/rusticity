use super::*;
use crate::app::Tab;
use crate::async_read::ReadStatus;
use crate::tab_runtime::{self, status_for, TabId};

fn group(name: &str) -> LogGroup {
    LogGroup {
        name: name.into(),
        creation_time: None,
        stored_bytes: None,
        retention_days: None,
        log_class: None,
        arn: None,
        log_group_arn: None,
        deletion_protection_enabled: None,
        kms_key_id: None,
        metric_filter_count: None,
    }
}

fn app_with_tab() -> (App, TabId) {
    let mut app = App::new_without_client("t".into(), Some("us-east-1".into()));
    let id = TabId::new();
    app.tabs.push(Tab {
        id,
        service: Service::CloudWatchLogGroups,
        title: Service::CloudWatchLogGroups.name().into(),
        breadcrumb: Service::CloudWatchLogGroups.name().into(),
    });
    app.current_service = Service::CloudWatchLogGroups;
    app.service_selected = true;
    app.view_mode = ViewMode::List;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    (app, id)
}

async fn finish(app: &mut App, rows: Vec<LogGroup>) {
    assert!(app
        .log_groups_state
        .inventory
        .start_for_test(async move { Ok(rows) }));
    tokio::task::yield_now().await;
    assert!(tab_runtime::poll(app).await);
}

#[tokio::test]
async fn a_read_closes_the_entered_group_it_replaces() {
    let (mut app, id) = app_with_tab();
    finish(&mut app, vec![group("/aws/lambda/a")]).await;
    app.view_mode = ViewMode::Detail;
    app.log_groups_state.tags.items = vec![("k".into(), "v".into())].into();
    request(&mut app);
    assert_eq!(app.view_mode, ViewMode::List);
    assert!(app.log_groups_state.log_groups.items.is_empty());
    assert!(app.log_groups_state.tags.items.is_empty());
    assert!(matches!(status_for(&app, id), ReadStatus::Loading { .. }));
}

#[tokio::test]
async fn refresh_in_an_entered_group_leaves_the_list_alone() {
    let (mut app, id) = app_with_tab();
    finish(&mut app, vec![group("/aws/lambda/a")]).await;
    app.view_mode = ViewMode::Detail;
    assert!(!handle_action(&mut app, &Action::Refresh));
    assert!(!handle_action(&mut app, &Action::GoBack));
    assert_eq!(app.log_groups_state.log_groups.items.len(), 1);
    assert!(status_for(&app, id).is_ready());
}

#[tokio::test]
async fn esc_with_nothing_to_cancel_falls_through() {
    let (mut app, _) = app_with_tab();
    finish(&mut app, vec![group("/aws/lambda/a")]).await;
    assert!(!handle_action(&mut app, &Action::GoBack));
}

#[tokio::test]
async fn retry_from_the_error_dialog_reads_again() {
    let (mut app, id) = app_with_tab();
    finish(&mut app, vec![group("/aws/lambda/a")]).await;
    app.mode = Mode::ErrorModal;
    app.error_message = Some("Throttling".into());
    assert!(handle_action(&mut app, &Action::RetryLoad));
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.error_message.is_none());
    assert!(matches!(status_for(&app, id), ReadStatus::Loading { .. }));
}
