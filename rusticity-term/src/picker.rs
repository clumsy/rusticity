//! The one popup-picker contract: list focus first, `i` (or any typed
//! character) moves focus to the filter, arrows and Enter belong to the list
//! until then, Esc leaves the filter before it closes the picker, and the
//! filter keeps rows whose text holds every typed word in any case. Service,
//! tab, Region, profile and session pickers all route through these helpers so
//! their key handling and filtering cannot drift apart again.
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::Span;
use ratatui::widgets::{List, ListState};
use ratatui::Frame;

/// A character typed while the picker is open.
pub(crate) fn typed(filter: &mut String, active: &mut bool, selected: &mut usize, c: char) {
    if *active || c != 'i' {
        filter.push(c);
        *selected = 0;
    }
    *active = true;
}

pub(crate) fn backspace(filter: &mut String, active: &mut bool, selected: &mut usize) {
    if *active {
        filter.pop();
        *selected = 0;
    }
}

/// `i` on the list: move focus to the filter without typing.
pub(crate) fn focus(active: &mut bool) {
    *active = true;
}

/// Esc: leave the filter first. Returns true when it did; false means the
/// filter already had focus and the caller may close the picker.
pub(crate) fn exit_filter(active: &mut bool) -> bool {
    if *active {
        *active = false;
        true
    } else {
        false
    }
}

/// Arrows and Enter act on the list only while the filter lacks focus.
pub(crate) fn can_navigate(active: bool) -> bool {
    !active
}

/// Rows `Ctrl+D` and `Ctrl+U` move the selection, as in preferences.
pub(crate) const PAGE: usize = 10;

/// The selection one page down or up a list of `len` rows, kept in range.
pub(crate) fn page(selected: usize, len: usize, down: bool) -> usize {
    if down {
        (selected + PAGE).min(len.saturating_sub(1))
    } else {
        selected.saturating_sub(PAGE)
    }
}

/// Word filter: every whitespace-separated word must appear, in any case.
pub(crate) fn matches(text: &str, filter: &str) -> bool {
    let haystack = text.to_lowercase();
    filter
        .to_lowercase()
        .split_whitespace()
        .all(|word| haystack.contains(word))
}

/// Filter line contents: typed text with a cursor block when focused, else the
/// placeholder (if any) in gray.
pub(crate) fn filter_line<'a>(
    filter: &'a str,
    active: bool,
    placeholder: Option<&'a str>,
) -> Vec<Span<'a>> {
    if active {
        vec![
            Span::raw(filter),
            Span::styled("█", Style::default().fg(Color::Green)),
        ]
    } else if filter.is_empty() {
        match placeholder {
            Some(text) => vec![Span::styled(text, Style::default().fg(Color::DarkGray))],
            None => Vec::new(),
        }
    } else {
        vec![Span::raw(filter)]
    }
}

/// Border of the filter box: green while it holds focus.
pub(crate) fn filter_border(active: bool) -> Style {
    Style::default().fg(if active { Color::Green } else { Color::White })
}

/// Border of the list box: green while the list holds focus.
pub(crate) fn list_border(filter_active: bool) -> Style {
    Style::default().fg(if filter_active {
        Color::White
    } else {
        Color::Green
    })
}

/// Draw the bordered list `name` of `total` one-line rows with `selected`
/// highlighted. The rows on screen stay while the selection moves among
/// them, as in tables. When the rows do not fit, a scrollbar on the right
/// border shows the selection, as in the table pickers (sessions, profiles).
pub(crate) fn render_list(
    frame: &mut Frame,
    area: Rect,
    list: List<'_>,
    total: usize,
    selected: usize,
    scroll: &crate::ui::table::RowScroll,
    name: &str,
) {
    // Borders take two lines.
    let key = crate::ui::table::RowScroll::key(name, area);
    let first = scroll.start(key, total, usize::from(area.height.saturating_sub(2)));
    let mut state = ListState::default()
        .with_selected(Some(selected))
        .with_offset(first);
    frame.render_stateful_widget(list, area, &mut state);
    scroll.keep(key, state.offset(), total);
    let track = area.inner(Margin {
        vertical: 1,
        horizontal: 0,
    });
    if total > track.height as usize {
        crate::common::render_scrollbar(frame, track, total, selected);
    }
}

#[cfg(test)]
mod tests;
