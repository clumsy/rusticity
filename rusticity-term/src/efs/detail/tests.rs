use super::*;
use crate::app::Tab;
use crate::efs::fs::FileSystem;
use crate::tab_runtime::{self, TabId};
use tokio::sync::oneshot;

type Reply = oneshot::Sender<Result<TabData, String>>;

/// An EFS tab with `fs-1` read, entered on its Metered size tab.
fn entered() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.tabs.push(Tab {
        id: TabId::new(),
        service: Service::EfsFileSystems,
        title: "EFS › File Systems".into(),
        breadcrumb: "EFS › File Systems".into(),
    });
    app.current_tab = 0;
    app.current_service = Service::EfsFileSystems;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    app.efs_state.file_systems.items = vec![FileSystem {
        file_system_id: "fs-1".into(),
        name: "shared".into(),
        ..Default::default()
    }]
    .into();
    crate::efs::inventory::mark_loaded(&mut app);
    app.handle_action(Action::Select);
    assert_eq!(app.efs_state.current_file_system.as_deref(), Some("fs-1"));
    app
}

fn show(app: &mut App, tab: DetailTab) {
    while app.efs_state.detail_tab != tab {
        crate::efs::actions::next_detail_tab(app);
    }
}

/// Queue the read of the tab on screen and start it with a stand-in for AWS.
async fn start(app: &mut App) -> Reply {
    request(app);
    let (id, kind) = shown(&app.efs_state).expect("a tab with a read");
    let scope = scope(app, &id, kind);
    let (tx, rx) = oneshot::channel::<Result<TabData, String>>();
    let read = app.efs_state.tab_read.as_mut().unwrap();
    let (started, done) = read
        .drive(&scope, "File system read failed", move || async move {
            rx.await.unwrap().map(Box::new)
        })
        .await;
    assert!(started && !done);
    tx
}

async fn settle(app: &mut App) -> bool {
    tokio::time::sleep(Duration::from_millis(10)).await;
    poll(app).await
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
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

fn access_point(id: &str) -> EfsAccessPoint {
    EfsAccessPoint {
        access_point_id: id.into(),
        name: format!("{id}-name"),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_tab_with_a_read_shows_only_a_fresh_one() {
    let mut app = entered();
    assert!(
        tab_status(&app.efs_state).is_none(),
        "Metered size has no read"
    );
    show(&mut app, DetailTab::AccessPoints);
    let tx = start(&mut app).await;
    assert!(matches!(
        app.efs_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let text = screen(&app);
    assert!(text.contains("Loading…") && text.contains("Loading access points"));

    tx.send(Ok(TabData::AccessPoints(vec![access_point("fsap-1")])))
        .unwrap();
    assert!(settle(&mut app).await);
    assert!(app.efs_state.load_status().is_ready());
    assert!(screen(&app).contains("fsap-1"));
}

#[tokio::test]
async fn leaving_a_tab_drops_its_rows_and_coming_back_reads_again() {
    let mut app = entered();
    show(&mut app, DetailTab::AccessPoints);
    let tx = start(&mut app).await;
    tx.send(Ok(TabData::AccessPoints(vec![access_point("fsap-1")])))
        .unwrap();
    settle(&mut app).await;

    show(&mut app, DetailTab::Network);
    show(&mut app, DetailTab::Replication);
    show(&mut app, DetailTab::MeteredSize);
    // Leaving drops the read and its rows at once, before any poll.
    assert!(app.efs_state.tab_read.is_none());
    assert!(app.efs_state.access_points.items.is_empty());

    show(&mut app, DetailTab::AccessPoints);
    assert!(app.efs_state.access_points.items.is_empty());
    let _tx = start(&mut app).await;
    assert!(!screen(&app).contains("fsap-1"));
}

#[tokio::test]
async fn a_failed_policy_read_never_claims_there_is_no_policy() {
    let mut app = entered();
    show(&mut app, DetailTab::FileSystemPolicy);
    let tx = start(&mut app).await;
    tx.send(Err("AccessDeniedException".into())).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(app.efs_state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(text.contains("AccessDeniedException"));
    assert!(!text.contains("No file system policy attached"));

    let tx = start(&mut app).await;
    tx.send(Ok(TabData::Policy(None))).unwrap();
    settle(&mut app).await;
    assert!(screen(&app).contains("No file system policy attached"));
}

#[tokio::test]
async fn monitoring_charts_wait_for_their_read() {
    let mut app = entered();
    show(&mut app, DetailTab::Monitoring);
    let tx = start(&mut app).await;
    assert!(app.efs_state.is_metrics_loading());
    assert!(screen(&app).contains("Loading metrics"));
    tx.send(Ok(TabData::Metrics(Box::new(EfsMonitoringData {
        client_connections: vec![(1, 3.0)],
        ..Default::default()
    }))))
    .unwrap();
    settle(&mut app).await;
    assert!(!app.efs_state.is_metrics_loading());
    assert_eq!(app.efs_state.metric_client_connections, [(1, 3.0)]);
    assert!(screen(&app).contains("Throughput utilization"));
}

#[tokio::test]
async fn esc_cancels_the_tab_read_then_goes_back() {
    let mut app = entered();
    show(&mut app, DetailTab::Network);
    let _tx = start(&mut app).await;
    app.handle_action(Action::GoBack);
    assert!(
        app.efs_state.current_file_system.is_some(),
        "first Esc cancels"
    );
    assert_eq!(app.efs_state.load_status(), ReadStatus::Failed);
    assert!(screen(&app).contains("Cancelled"));
    app.handle_action(Action::GoBack);
    assert!(app.efs_state.current_file_system.is_none());
}

#[tokio::test]
async fn refresh_reads_the_list_and_the_tab_again() {
    let mut app = entered();
    show(&mut app, DetailTab::AccessPoints);
    let tx = start(&mut app).await;
    tx.send(Ok(TabData::AccessPoints(vec![access_point("fsap-1")])))
        .unwrap();
    settle(&mut app).await;

    app.handle_action(Action::Refresh);
    assert!(app.efs_state.file_systems.items.is_empty());
    assert!(app.efs_state.access_points.items.is_empty());
    assert!(matches!(
        app.efs_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let text = screen(&app);
    assert!(text.contains("Loading…") && !text.contains("fsap-1"));
}

#[tokio::test]
async fn the_lifecycle_tab_shows_the_rules_and_the_backup_status() {
    let mut app = entered();
    show(&mut app, DetailTab::LifecycleManagement);
    let tx = start(&mut app).await;
    assert!(screen(&app).contains("Loading lifecycle management"));
    tx.send(Ok(TabData::Lifecycle(EfsLifecycle {
        transition_to_ia: "AFTER_30_DAYS".into(),
        transition_to_archive: String::new(),
        transition_to_standard: "AFTER_1_ACCESS".into(),
        backup: Ok("ENABLED".into()),
    })))
    .unwrap();
    assert!(settle(&mut app).await);
    let text = screen(&app);
    for field in [
        "Transition into IA: 30 days since last access",
        "Transition into Archive: None",
        "Transition into Standard: On first access",
        "Automatic backups: Enabled",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
    let tx = start(&mut app).await;
    tx.send(Ok(TabData::Lifecycle(EfsLifecycle {
        transition_to_ia: String::new(),
        transition_to_archive: String::new(),
        transition_to_standard: String::new(),
        backup: Err("EFS DescribeBackupPolicy: denied".into()),
    })))
    .unwrap();
    settle(&mut app).await;
    let text = screen(&app);
    assert!(text.contains("Automatic backups: EFS DescribeBackupPolicy: denied"));
}
