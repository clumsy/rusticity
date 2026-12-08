//! Every list in the service picker reads `column:value` terms in its
//! filter. A term naming one of its columns with no value yet keeps every
//! row; read as free text, the same text would keep none of these rows,
//! whose cells are empty. The column named is the first whose header holds
//! a space, so the space typed must reach the filter too. The rows that stay
//! page with Left and Right exactly as with no filter (see
//! `pagination_tests`). CloudTrail and Resource Explorer send their text to
//! AWS, so their rows stay either way. A term on any column, hidden or
//! shown, leaves the free text before it marked: the marks read the filter
//! over every column, as the filter does, under the names Preferences shows.
use super::pagination_tests::{cases, opened, pages_with_arrows};
use crate::app::{App, Service};
use crate::keymap::{handle_key, Action, Mode};
use crate::preferences::{bindings, PreferenceRow};
use crate::ui::table::{Matches, FREE_MARKED};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// The header of the first column of the list on screen whose header holds
/// a space, else of its first column, as Preferences names them.
fn first_header(app: &App, service: Service) -> Option<String> {
    let model = crate::preferences::bindings::model_for(app, service);
    let labels: Vec<String> = model.columns().map(|c| c.label.clone()).collect();
    labels
        .iter()
        .find(|label| label.contains(' '))
        .or(labels.first())
        .cloned()
}

#[test]
fn a_term_with_no_value_yet_keeps_every_row_of_every_list() {
    let failures: Vec<String> = cases()
        .into_iter()
        .filter_map(|(service, seed, selected)| {
            let Some(header) = first_header(&opened(service, seed), service) else {
                return Some(format!("{}: no columns", service.name()));
            };
            let filter = format!("{header}:");
            pages_with_arrows(service, seed, selected, &filter)
                .err()
                .map(|why| format!("{} with `{filter}`: {why}", service.name()))
        })
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// Column `id` hidden through Preferences, as Space on its row hides it;
/// false where it cannot be (a locked column, or the last one shown).
fn hide(app: &mut App, service: Service, id: &str) -> bool {
    let model = bindings::model_for(app, service);
    let Some(row) = model
        .rows()
        .iter()
        .position(|row| matches!(row, PreferenceRow::Column(c) if c.id == id && c.visible))
    else {
        return false;
    };
    if model.action(row).is_none() {
        return false;
    }
    app.column_selector_index = row;
    bindings::activate_for(app, service);
    bindings::model_for(app, service)
        .columns()
        .any(|c| c.id == id && !c.visible)
}

/// The free text the list on screen marks with `filter` typed through the
/// keys, apart from its terms: one per table drawn.
fn free_marks(app: &mut App, filter: &str) -> Vec<Matches> {
    app.handle_action(Action::StartFilter);
    for c in filter.chars() {
        let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        if let Some(action) = handle_key(key, app.mode) {
            app.handle_action(action);
        }
    }
    assert_eq!(app.mode, Mode::FilterInput);
    FREE_MARKED.with(|free| free.borrow_mut().clear());
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(160, 30)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    FREE_MARKED.with(|free| free.borrow().clone())
}

#[test]
fn a_term_on_a_hidden_column_leaves_the_free_text_marked_in_every_list() {
    // Every column of every list, hidden where Preferences can hide it: the
    // filter and the marks read the term on it alike, so "zz" alone is the
    // free text marked. Read as free text, all of it would mark instead.
    let mut failures = Vec::new();
    let mut hidden = 0;
    for (service, seed, _) in cases() {
        // Its query goes to AWS as typed: it marks nothing.
        if service == Service::ResourceExplorerResources {
            continue;
        }
        let app = opened(service, seed);
        let columns: Vec<(String, String)> = bindings::model_for(&app, service)
            .columns()
            .map(|c| (c.id.to_string(), c.label.clone()))
            .collect();
        for (id, label) in columns {
            let mut app = opened(service, seed);
            hidden += usize::from(hide(&mut app, service, &id));
            let shown = bindings::model_for(&app, service)
                .columns()
                .any(|c| c.id == id && c.visible);
            let filter = format!("zz {label}:");
            let drawn = free_marks(&mut app, &filter);
            if !drawn.contains(&Matches::text("zz")) {
                let state = if shown { "shown" } else { "hidden" };
                failures.push(format!(
                    "{} with `{filter}` ({state}): marked {drawn:?}",
                    service.name()
                ));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    // The check above is not passing for want of hidden columns.
    assert!(hidden > 100, "hid {hidden} columns");
}

#[test]
fn the_typed_text_reaches_the_filter_it_is_read_by() {
    // Free text no row holds leaves nothing to page: the check above is
    // not passing for want of a filter.
    for (service, seed, selected) in cases() {
        if service != Service::IamRoles && service != Service::EcsClusters {
            continue;
        }
        assert!(
            pages_with_arrows(service, seed, selected, "zz").is_err(),
            "{}",
            service.name()
        );
    }
}
