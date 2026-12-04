//! Every list in the service picker, while Ctrl+R reads it again: its table
//! title holds `(_)` in place of its count, the header keeps a placeholder
//! read time, and the status bar keeps the version. Rows come from the
//! pagination cases, so a new list is covered as soon as it is listed there.
use crate::{
    app::{App, Service, Tab},
    async_read::ReadStatus,
    keymap::{Action, Mode},
    tab_runtime::{self, status_for, TabId},
};
use ratatui::{backend::TestBackend, Terminal};

const WIDTH: u16 = 200;

fn lines(app: &App) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(WIDTH, 40)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| (0..WIDTH).map(|x| buffer[(x, y)].symbol()).collect())
        .collect()
}

/// The list with its rows, read again with Ctrl+R.
fn refreshed(service: Service, seed: fn(&mut App)) -> (App, TabId) {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.aws.config.account_id = "123456789012".into();
    let id = TabId::new();
    app.tabs.push(Tab {
        id,
        service,
        title: service.name().into(),
        breadcrumb: service.name().into(),
    });
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    seed(&mut app);
    tab_runtime::sync_active(&mut app);
    app.handle_action(Action::Refresh);
    (app, id)
}

#[test]
fn every_list_keeps_its_title_read_time_and_version_while_it_reads_again() {
    let mut failures = Vec::new();
    for (service, seed, _) in crate::inventory::pagination_tests::cases() {
        let (app, id) = refreshed(service, seed);
        // Lists not on the read lifecycle yet do not read again here.
        if !matches!(status_for(&app, id), ReadStatus::Loading { .. }) {
            continue;
        }
        let screen = lines(&app);
        let title = screen
            .iter()
            .rev()
            .find(|line| line.contains("╭─"))
            .cloned()
            .unwrap_or_default();
        // CloudTrail event history has no count in its title.
        if service != Service::CloudTrailEvents && !title.contains("(_)") {
            failures.push(format!("{}: title {}", service.name(), title.trim()));
        }
        if !screen[0].contains("Last read: ____-__-__ __:__:__ (UTC)") {
            failures.push(format!("{}: header {}", service.name(), screen[0].trim()));
        }
        let bar = screen.last().unwrap();
        if !bar.contains("RUSTICITY v") {
            failures.push(format!("{}: status bar {}", service.name(), bar.trim()));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
