//! The APIs list on the shared spec table: filter on every column, the
//! default order, Enter into an API and back, and Preferences. No AWS
//! request.
use super::api::RestApi;
use crate::app::{App, Service};
use crate::keymap::{handle_key, Action, Mode};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

fn api(id: &str, name: &str, protocol: &str) -> RestApi {
    RestApi {
        id: id.into(),
        name: name.into(),
        description: format!("{name} description"),
        protocol_type: protocol.into(),
        endpoint_configuration: "REGIONAL".into(),
        // GetRestApis returns a status; GetApis returns none.
        status: if protocol == "REST" {
            "AVAILABLE".into()
        } else {
            String::new()
        },
        ..Default::default()
    }
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-1".into()));
    app.current_service = Service::ApiGatewayApis;
    app.service_selected = true;
    app.mode = Mode::Normal;
    app.apig_state.list.rows.items = vec![
        api("b2", "orders", "HTTP"),
        api("a1", "billing", "REST"),
        api("c3", "chat", "WEBSOCKET"),
    ]
    .into();
    super::inventory::mark_loaded(&mut app);
    app
}

fn press(app: &mut App, key: KeyCode) {
    let action = handle_key(KeyEvent::new(key, KeyModifiers::NONE), app.mode).unwrap();
    app.handle_action(action);
}

fn screen(app: &App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 30)).unwrap();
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

fn names(app: &App) -> Vec<String> {
    crate::ui::apig::filtered_apis(app)
        .iter()
        .map(|a| a.name.clone())
        .collect()
}

#[test]
fn every_column_shows_by_name_order_with_console_labels() {
    let app = app();
    assert_eq!(names(&app), ["billing", "chat", "orders"]);
    let text = screen(&app);
    assert!(
        text.contains("APIs (3)") && text.contains("Name ↑"),
        "{text}"
    );
    for header in [
        "Description",
        "ID",
        "Protocol",
        "API endpoint type",
        "Created",
        "Security policy",
        "API status",
    ] {
        assert!(text.contains(header), "{header}");
    }
    assert!(text.contains("WEBSOCKET") && text.contains("Regional"));
    let row = |name: &str| {
        text.lines()
            .find(|line| line.contains(&format!(" {name} ")))
            .unwrap()
            .to_string()
    };
    // The emoji takes two cells on screen.
    assert!(row("billing").contains("✅") && row("billing").contains("Available"));
    assert!(
        !row("billing").contains(crate::ui::palette::DOT),
        "the icon marks the state, so no dot goes before it: {}",
        row("billing")
    );
    for name in ["chat", "orders"] {
        assert!(!row(name).contains("Available"), "{name}: none read");
    }
}

#[test]
fn the_filter_matches_every_column_not_only_the_name() {
    let mut app = app();
    press(&mut app, KeyCode::Char('i'));
    for c in "websocket".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    assert_eq!(names(&app), ["chat"]);
    assert_eq!(app.apig_state.list.rows.filter, "websocket");
    app.apig_state.list.rows.filter = "a1".into();
    assert_eq!(names(&app), ["billing"], "the API ID");
    app.apig_state.list.rows.filter = "orders description".into();
    assert_eq!(names(&app), ["orders"], "the description");
}

#[test]
fn enter_opens_the_selected_api_and_esc_returns_to_the_same_list() {
    let mut app = app();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let entered = app.apig_state.current_api.as_ref().unwrap();
    assert_eq!(entered.name, "chat");
    // The tree keys are its own: the list selection does not move.
    press(&mut app, KeyCode::Down);
    assert_eq!(app.apig_state.list.rows.selected, 1);
    app.handle_action(Action::GoBack);
    assert!(app.apig_state.current_api.is_none());
    assert_eq!(names(&app), ["billing", "chat", "orders"]);
    assert_eq!(app.apig_state.list.rows.selected, 1);
}

#[test]
fn preferences_and_sort_by_list_every_column() {
    let mut app = app();
    let model = crate::preferences::bindings::model_for(&app, Service::ApiGatewayApis);
    assert_eq!(model.column_count(), 11);
    app.apig_state.list.toggle_sort("ID");
    assert_eq!(names(&app), ["billing", "orders", "chat"]);
    app.apig_state
        .list
        .visible
        .retain(|id| *id != "Security policy");
    assert!(!screen(&app).contains("Security policy"));
    // An entered API keeps its own route or resource columns.
    press(&mut app, KeyCode::Enter);
    let model = crate::preferences::bindings::model_for(&app, Service::ApiGatewayApis);
    assert_ne!(model.column_count(), 11);
}
