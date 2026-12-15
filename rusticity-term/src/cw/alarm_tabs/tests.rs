use super::*;
use crate::keymap::handle_key;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

fn entered() -> Box<App> {
    let mut app = Box::new(App::new_without_client(
        "test".into(),
        Some("us-east-1".into()),
    ));
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.current_service = Service::CloudWatchAlarms;
    app.alarms_state.table.items = vec![crate::cw::Alarm {
        name: "web-cpu".into(),
        alarm_arn: "arn:aws:cloudwatch:us-east-1:1:alarm:web-cpu".into(),
        state: "OK".into(),
        ..Default::default()
    }]
    .into();
    app.alarms_state.current_alarm = Some("web-cpu".into());
    app
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 70)).unwrap();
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

fn press(app: &mut App, code: KeyCode) {
    let action = handle_key(KeyEvent::new(code, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

#[test]
fn tab_walks_details_history_tags_and_back() {
    let mut app = entered();
    let mut seen = Vec::new();
    for _ in 0..4 {
        seen.push(app.alarms_state.tabs.tab);
        press(&mut app, KeyCode::Tab);
    }
    assert_eq!(seen, [Tab::Details, Tab::History, Tab::Tags, Tab::Details]);
}

#[test]
fn the_history_and_tags_tabs_show_their_rows() {
    let mut app = entered();
    app.alarms_state.tabs.tab = Tab::History;
    let scope = ReadScope::from_app(&app, "cw:alarm-history:web-cpu");
    app.alarms_state.tabs.history_read = Some(DetailRead::ready(scope, Vec::new()));
    app.alarms_state.tabs.history.rows.items = vec![AlarmHistoryItem {
        timestamp: "2026-12-01 10:00:00 (UTC)".into(),
        item_type: "StateUpdate".into(),
        summary: "Alarm updated from OK to ALARM".into(),
        ..Default::default()
    }]
    .into();
    let text = screen(&app);
    for cell in [
        "History (1)",
        "2026-12-01 10:00:00 (UTC)",
        "State update",
        "Alarm updated from OK to ALARM",
    ] {
        assert!(text.contains(cell), "{cell}: {text}");
    }
    app.alarms_state.tabs.tab = Tab::Tags;
    let scope = ReadScope::from_app(&app, "cw:alarm-tags:web-cpu");
    app.alarms_state.tabs.tags_read = Some(DetailRead::ready(scope, Vec::new()));
    app.alarms_state.tabs.tags.rows.items =
        crate::ui::tags::tag_rows(&[("team".into(), "web".into())]).into();
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[test]
fn leaving_the_alarm_drops_the_tab_and_its_reads() {
    let mut app = entered();
    app.alarms_state.tabs.tab = Tab::Tags;
    app.alarms_state.tabs.tags_read = Some(DetailRead::requested(ReadScope::from_app(&app, "x")));
    app.alarms_state.current_alarm = None;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    assert!(runtime.block_on(poll(&mut app)));
    assert_eq!(app.alarms_state.tabs.tab, Tab::Details);
    assert!(app.alarms_state.tabs.tags_read.is_none());
}
