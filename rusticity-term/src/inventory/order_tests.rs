//! Every list in the service picker orders its rows when it draws them first,
//! and never again while the cursor moves or pages: rows are ordered again
//! only when they, the filter or the sort change. A list that orders without
//! the shared cache shows here as one that orders nothing.
use super::pagination_tests::cases;
use crate::{
    app::{App, Service},
    keymap::{handle_key, Mode},
    table::ORDERS,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};

/// Lists that keep the order their rows arrived in, and offer no Sort by:
/// CloudTrail reads its events newest first one page at a time, and S3
/// buckets are a tree of prefixes. Every other list orders its rows.
pub(crate) const UNSORTED: &[Service] = &[Service::CloudTrailEvents, Service::S3Buckets];

fn press(app: &mut App, code: KeyCode) {
    if let Some(action) = handle_key(KeyEvent::new(code, KeyModifiers::NONE), app.mode) {
        app.handle_action(action);
    }
}

fn orders(run: impl FnOnce()) -> usize {
    ORDERS.with(|orders| orders.set(0));
    run();
    ORDERS.with(|orders| orders.get())
}

#[test]
fn moving_through_a_list_never_orders_it_again() {
    let mut failures = Vec::new();
    for (service, seed, _) in cases() {
        let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
        app.current_service = service;
        app.service_selected = true;
        app.mode = Mode::Normal;
        seed(&mut app);
        let mut terminal = Terminal::new(TestBackend::new(200, 40)).unwrap();
        let mut draw = |app: &App| {
            terminal.draw(|f| crate::ui::render(f, app)).unwrap();
        };
        let first = orders(|| draw(&app));
        let expected = usize::from(!UNSORTED.contains(&service));
        if first != expected {
            failures.push(format!(
                "{}: the first draw ordered {first} times",
                service.name()
            ));
        }
        let moving = orders(|| {
            for code in [KeyCode::Down; 30].into_iter().chain([
                KeyCode::PageDown,
                KeyCode::PageUp,
                KeyCode::Up,
            ]) {
                press(&mut app, code);
                draw(&app);
            }
        });
        if moving != 0 {
            failures.push(format!("{}: moving ordered {moving} times", service.name()));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// Every list that orders its rows says so: Preferences offers Sort by and
/// marks the column in effect with its direction. A list that keeps its
/// arrival order offers none.
#[test]
fn every_ordered_list_offers_sort_by_with_the_order_in_effect() {
    use crate::preferences::{bindings, PreferenceRow};
    let mut failures = Vec::new();
    for (service, seed, _) in cases() {
        let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
        app.current_service = service;
        app.service_selected = true;
        app.mode = Mode::Normal;
        seed(&mut app);
        let model = bindings::model_for(&app, service);
        let offered = model
            .rows()
            .iter()
            .any(|row| matches!(row, PreferenceRow::Sort { .. }));
        let marked = model.rows().iter().any(|row| {
            matches!(
                row,
                PreferenceRow::Sort {
                    selected: true,
                    direction: Some(_),
                    ..
                }
            )
        });
        if UNSORTED.contains(&service) {
            if offered {
                failures.push(format!("{}: offers Sort by", service.name()));
            }
        } else if !marked {
            failures.push(format!(
                "{}: no Sort by marks the order in effect",
                service.name()
            ));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn a_new_filter_a_new_sort_or_new_rows_order_again() {
    let (_, seed, _) = cases()
        .into_iter()
        .find(|(service, ..)| *service == Service::ResourceExplorerResources)
        .unwrap();
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.current_service = Service::ResourceExplorerResources;
    app.service_selected = true;
    app.mode = Mode::Normal;
    seed(&mut app);
    let list = || &app.resource_explorer_state.list;
    assert_eq!(orders(|| drop(list().filtered())), 1);
    assert_eq!(orders(|| drop(list().filtered())), 0);
    app.resource_explorer_state.list.rows.filter = "x".into();
    let list = || &app.resource_explorer_state.list;
    assert_eq!(orders(|| drop(list().filtered())), 1, "a new filter");
    app.resource_explorer_state.list.toggle_sort("Identifier");
    let list = || &app.resource_explorer_state.list;
    assert_eq!(orders(|| drop(list().filtered())), 1, "a new sort");
    app.resource_explorer_state.list.rows.items.truncate(3);
    let list = || &app.resource_explorer_state.list;
    assert_eq!(orders(|| drop(list().filtered())), 1, "new rows");
    assert_eq!(list().filtered().len(), 3);
}
