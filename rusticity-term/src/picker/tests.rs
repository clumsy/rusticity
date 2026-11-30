//! The service, Region and tab pickers show a scrollbar when their rows do
//! not fit, and none when they do, as the session and profile pickers do.
use crate::app::{App, Service, Tab};
use crate::keymap::{Action, Mode};
use crate::tab_runtime::TabId;
use ratatui::{backend::TestBackend, Terminal};

/// The screen, and the right border cells of the box titled `title`, from
/// its top corner to its bottom corner.
fn screen(app: &App, height: u16, title: &str) -> (String, Vec<String>) {
    let mut terminal = Terminal::new(TestBackend::new(120, height)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buffer = terminal.backend().buffer();
    let text: String = buffer.content().iter().map(|c| c.symbol()).collect();
    let row = |y: u16| -> Vec<&str> { (0..120).map(|x| buffer[(x, y)].symbol()).collect() };
    let top = (0..height)
        .find(|&y| row(y).concat().contains(title))
        .unwrap_or_else(|| panic!("no {title} box: {text}"));
    let cells = row(top);
    let at = cells.concat().find(title).unwrap();
    // The first top-right corner after the title, by cell.
    let mut width = 0;
    let start = cells
        .iter()
        .position(|c| {
            width += c.len();
            width > at
        })
        .unwrap();
    let x = (start..120).find(|&x| cells[x] == "╮").unwrap() as u16;
    let border = (top..height)
        .map(|y| buffer[(x, y)].symbol().to_string())
        .take_while(|c| c != "╯")
        .collect();
    (text, border)
}

/// A scrollbar draws its arrows and its thumb on the right border.
fn has_scrollbar(border: &[String]) -> bool {
    border.iter().any(|c| c == "↑")
        && border.iter().any(|c| c == "↓")
        && border.iter().any(|c| c == "█")
}

fn app() -> App {
    let mut app = App::new_without_client("beta".into(), Some("us-east-2".into()));
    app.mode = Mode::Normal;
    app
}

#[test]
fn the_service_picker_scrolls_only_when_its_rows_overflow() {
    let mut app = app();
    app.handle_action(Action::OpenSpaceMenu);
    app.handle_action(Action::OpenServicePicker);
    assert_eq!(app.mode, Mode::ServicePicker);
    let total = app.filtered_services().len();
    assert!(total > 30, "{total} services");

    let (_, border) = screen(&app, 40, "AWS Services");
    assert!(has_scrollbar(&border), "{border:?}");

    // The last row on screen still shows the selection after moving down.
    for _ in 0..total - 1 {
        app.handle_action(Action::NextItem);
    }
    let last = app.filtered_services()[total - 1];
    let (text, border) = screen(&app, 40, "AWS Services");
    assert!(text.contains(&format!("► {last}")), "{last}");
    assert!(has_scrollbar(&border));
    let thumb = border.iter().rposition(|c| c == "█").unwrap();
    assert!(
        thumb >= border.len() - 3,
        "the thumb is at the bottom: {border:?}"
    );

    // A filter that fits draws no scrollbar.
    for c in "vpc".chars() {
        app.handle_action(Action::FilterInput(c));
    }
    let (_, border) = screen(&app, 40, "AWS Services");
    assert!(!has_scrollbar(&border), "{border:?}");
}

#[test]
fn the_region_picker_scrolls_when_its_rows_overflow() {
    let mut app = app();
    app.mode = Mode::RegionPicker;
    let total = app.get_filtered_regions().len();
    let (_, border) = screen(&app, 30, "Regions");
    assert!(total > border.len(), "{total} Regions");
    assert!(has_scrollbar(&border), "{border:?}");
    let (_, border) = screen(&app, 200, "Regions");
    assert!(!has_scrollbar(&border), "all {total} Regions fit");
}

#[test]
fn the_tab_picker_scrolls_when_its_rows_overflow() {
    let mut app = app();
    for i in 0..40 {
        let title = format!("Tab {i:02}");
        app.tabs.push(Tab {
            id: TabId::new(),
            service: Service::VpcSubnets,
            title: title.clone(),
            breadcrumb: title,
        });
    }
    app.mode = Mode::TabPicker;
    let (_, border) = screen(&app, 40, "Tabs (40/40)");
    assert!(has_scrollbar(&border), "{border:?}");
    app.tabs.truncate(3);
    let (_, border) = screen(&app, 40, "Tabs (3/3)");
    assert!(!has_scrollbar(&border), "{border:?}");
}

fn ctrl(app: &mut App, c: char) {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    if let Some(action) = crate::keymap::handle_key(key, app.mode) {
        app.handle_action(action);
    }
}

#[test]
fn a_control_or_alt_chord_never_types_into_a_picker_filter() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    for mode in [
        Mode::ServicePicker,
        Mode::RegionPicker,
        Mode::TabPicker,
        Mode::SessionPicker,
        Mode::ProfilePicker,
        Mode::BookmarkPicker,
        Mode::ResourceFinder,
    ] {
        for modifiers in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
            for c in ['a', 'd', 'u', 'x', 'k'] {
                let action =
                    crate::keymap::handle_key(KeyEvent::new(KeyCode::Char(c), modifiers), mode);
                assert_ne!(
                    action,
                    Some(Action::FilterInput(c)),
                    "{mode:?} {modifiers:?}+{c}"
                );
            }
        }
        let typed =
            crate::keymap::handle_key(KeyEvent::new(KeyCode::Char('D'), KeyModifiers::SHIFT), mode);
        assert_eq!(
            typed,
            Some(Action::FilterInput('D')),
            "{mode:?} Shift types"
        );
        let alt_gr = crate::keymap::handle_key(
            KeyEvent::new(
                KeyCode::Char('@'),
                KeyModifiers::CONTROL | KeyModifiers::ALT,
            ),
            mode,
        );
        assert_eq!(
            alt_gr,
            Some(Action::FilterInput('@')),
            "{mode:?} AltGr types"
        );
    }
}

#[test]
fn ctrl_d_and_ctrl_u_page_the_service_list_without_touching_the_filter() {
    let mut app = app();
    app.handle_action(Action::OpenSpaceMenu);
    app.handle_action(Action::OpenServicePicker);
    let total = app.filtered_services().len();
    ctrl(&mut app, 'd');
    assert_eq!(app.service_picker.selected, super::PAGE);
    assert!(app.service_picker.filter.is_empty());
    assert!(!app.service_picker.filter_active, "the list keeps focus");
    for _ in 0..total {
        ctrl(&mut app, 'd');
    }
    assert_eq!(
        app.service_picker.selected,
        total - 1,
        "stops on the last row"
    );
    ctrl(&mut app, 'u');
    assert_eq!(app.service_picker.selected, total - 1 - super::PAGE);

    // With the filter focused the chord neither types nor moves the list.
    app.handle_action(Action::FilterInput('e'));
    assert!(app.service_picker.filter_active);
    let selected = app.service_picker.selected;
    ctrl(&mut app, 'd');
    assert_eq!(app.service_picker.filter, "e");
    assert_eq!(app.service_picker.selected, selected);
}

#[test]
fn ctrl_d_pages_the_region_and_tab_pickers_too() {
    let mut app = app();
    app.mode = Mode::RegionPicker;
    ctrl(&mut app, 'd');
    assert_eq!(app.region_picker_selected, super::PAGE);
    assert!(app.region_filter.is_empty() && !app.region_filter_active);

    for i in 0..15 {
        app.tabs.push(Tab {
            id: TabId::new(),
            service: Service::VpcSubnets,
            title: format!("Tab {i}"),
            breadcrumb: format!("Tab {i}"),
        });
    }
    app.mode = Mode::TabPicker;
    ctrl(&mut app, 'd');
    ctrl(&mut app, 'd');
    assert_eq!(app.tab_picker_selected, 14);
    ctrl(&mut app, 'u');
    assert_eq!(app.tab_picker_selected, 4);
    assert!(app.tab_filter.is_empty() && !app.tab_filter_active);
}
