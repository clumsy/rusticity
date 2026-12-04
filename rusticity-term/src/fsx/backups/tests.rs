use super::*;
use crate::app::Tab;
use crate::tab_runtime::{self, TabId};
use rusticity_core::fsx::FsxFileSystem;
use tokio::sync::oneshot;

type Reply = oneshot::Sender<Result<Vec<FsxBackup>, String>>;

/// An FSx tab with `fs-1` read and entered.
fn entered() -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.tabs.push(Tab {
        id: TabId::new(),
        service: Service::FsxFileSystems,
        title: "FSx › File Systems".into(),
        breadcrumb: "FSx › File Systems".into(),
    });
    app.current_tab = 0;
    app.current_service = Service::FsxFileSystems;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    app.fsx_state.file_systems.items = vec![FsxFileSystem {
        file_system_id: "fs-1".into(),
        name: "scratch".into(),
        ..Default::default()
    }]
    .into();
    crate::fsx::inventory::mark_loaded(&mut app);
    app.handle_action(Action::Select);
    assert_eq!(app.fsx_state.current_file_system.as_deref(), Some("fs-1"));
    app
}

fn show_backups(app: &mut App) {
    while app.fsx_state.detail_tab != DetailTab::Backups {
        crate::fsx::actions::next_detail_tab(app);
    }
}

/// Queue the Backups read and start it with a stand-in for AWS.
async fn start(app: &mut App) -> Reply {
    request(app);
    let id = shown(&app.fsx_state).expect("the Backups tab");
    let scope = scope(app, &id);
    let (tx, rx) = oneshot::channel::<Result<Vec<FsxBackup>, String>>();
    let read = app.fsx_state.backups_read.as_mut().unwrap();
    let (started, done) = read
        .drive(&scope, "Backups read failed", move || async move {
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

fn backup(id: &str) -> FsxBackup {
    FsxBackup {
        backup_id: id.into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn backups_show_only_a_fresh_read_of_the_file_system() {
    let mut app = entered();
    assert!(
        status(&app.fsx_state).is_none(),
        "the first tab has no read"
    );
    show_backups(&mut app);
    let tx = start(&mut app).await;
    assert!(matches!(
        app.fsx_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let text = screen(&app);
    assert!(text.contains("Loading…") && text.contains("Loading backups"));

    tx.send(Ok(vec![backup("backup-0a1")])).unwrap();
    assert!(settle(&mut app).await);
    assert!(app.fsx_state.load_status().is_ready());
    assert!(screen(&app).contains("backup-0a1"));

    // Leaving the tab drops the rows; coming back reads again.
    crate::fsx::actions::next_detail_tab(&mut app);
    // Leaving drops the read and its rows at once, before any poll.
    assert!(app.fsx_state.backups.items.is_empty());
    assert!(app.fsx_state.backups_read.is_none());
}

#[tokio::test]
async fn a_failed_read_shows_its_error_and_no_rows() {
    let mut app = entered();
    show_backups(&mut app);
    let tx = start(&mut app).await;
    tx.send(Err("BadRequest: denied".into())).unwrap();
    assert!(settle(&mut app).await);
    assert_eq!(app.fsx_state.load_status(), ReadStatus::Failed);
    let text = screen(&app);
    assert!(text.contains("BadRequest: denied"));
    assert!(!text.contains("No backups"));
}

#[tokio::test]
async fn esc_cancels_then_goes_back_and_refresh_reads_again() {
    let mut app = entered();
    show_backups(&mut app);
    let _tx = start(&mut app).await;
    app.handle_action(Action::GoBack);
    assert!(
        app.fsx_state.current_file_system.is_some(),
        "first Esc cancels"
    );
    assert!(screen(&app).contains("Cancelled"));

    app.fsx_state.backups.items = vec![backup("stale")].into();
    app.handle_action(Action::Refresh);
    assert!(app.fsx_state.backups.items.is_empty());
    assert!(app.fsx_state.file_systems.items.is_empty());
    assert!(matches!(
        app.fsx_state.load_status(),
        ReadStatus::Loading { .. }
    ));

    // One Esc per running read (the tab, then the list), then back.
    app.handle_action(Action::GoBack);
    assert!(app.fsx_state.inventory.is_busy());
    app.handle_action(Action::GoBack);
    assert!(app.fsx_state.current_file_system.is_some());
    app.handle_action(Action::GoBack);
    assert!(app.fsx_state.current_file_system.is_none());
}
