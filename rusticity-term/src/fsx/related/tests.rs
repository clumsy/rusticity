use super::*;
use crate::app::{Service, Tab};
use crate::keymap::{Action, Mode};
use crate::tab_runtime::{self, TabId};
use rusticity_core::fsx::FsxFileSystem;
use std::time::Duration;
use tokio::sync::oneshot;

type Reply = oneshot::Sender<Result<Vec<Vec<String>>, String>>;

/// An FSx tab with an ONTAP file system `fs-1` read and entered.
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
        file_system_type: "Ontap".into(),
        ..Default::default()
    }]
    .into();
    crate::fsx::inventory::mark_loaded(&mut app);
    app.handle_action(Action::Select);
    app
}

fn show(app: &mut App, tab: DetailTab) {
    while app.fsx_state.detail_tab != tab {
        crate::fsx::actions::next_detail_tab(app);
    }
}

async fn start(app: &mut App) -> Reply {
    request(app);
    let (id, kind) = shown(&app.fsx_state).expect("a related tab");
    let scope = scope(app, &id, kind);
    let (tx, rx) = oneshot::channel::<Result<Vec<Vec<String>>, String>>();
    let read = app.fsx_state.related_read.as_mut().unwrap();
    let (started, done) = read
        .drive(&scope, "File system read failed", move || async move {
            rx.await.unwrap().map(Box::new)
        })
        .await;
    assert!(started && !done);
    tx
}

fn screen(app: &App) -> String {
    use ratatui::{backend::TestBackend, Terminal};
    let mut terminal = Terminal::new(TestBackend::new(220, 40)).unwrap();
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

#[tokio::test]
async fn each_tab_shows_its_own_read_and_drops_it_on_leaving() {
    let mut app = entered();
    assert!(
        status(&app.fsx_state).is_none(),
        "the first tab has no read"
    );
    for (tab, header, row) in [
        (DetailTab::DataRepository, "Association ID", "dra-0a1"),
        (DetailTab::StorageVirtualMachines, "SVM name", "svm-prod"),
        (DetailTab::Volumes, "Junction path", "/vol1"),
    ] {
        show(&mut app, tab);
        let tx = start(&mut app).await;
        assert!(screen(&app).contains("Loading"), "{tab:?}");
        tx.send(Ok(vec![vec![row.into(), "x".into()]])).unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(poll(&mut app).await);
        let text = screen(&app);
        assert!(
            text.contains(header) && text.contains(row),
            "{tab:?}: {text}"
        );
        crate::fsx::actions::next_detail_tab(&mut app);
        assert!(app.fsx_state.related.items.is_empty());
        assert!(app.fsx_state.related_read.is_none() || shown(&app.fsx_state).is_some());
    }
}

#[tokio::test]
async fn a_failed_read_shows_its_error_and_no_rows() {
    let mut app = entered();
    show(&mut app, DetailTab::Volumes);
    let tx = start(&mut app).await;
    tx.send(Err("BadRequest: denied".into())).unwrap();
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(poll(&mut app).await);
    let text = screen(&app);
    assert!(text.contains("BadRequest: denied") && !text.contains("No volumes"));
}

#[tokio::test]
async fn esc_cancels_the_running_read_and_refresh_reads_again() {
    let mut app = entered();
    show(&mut app, DetailTab::StorageVirtualMachines);
    let _tx = start(&mut app).await;
    app.handle_action(Action::GoBack);
    assert!(
        app.fsx_state.current_file_system.is_some(),
        "first Esc cancels"
    );
    app.fsx_state.related.items = vec![vec!["stale".into()]].into();
    app.handle_action(Action::Refresh);
    assert!(app.fsx_state.related.items.is_empty());
    assert!(app.fsx_state.related_read.is_some());
}
