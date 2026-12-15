//! A request state replaces data in the affected pane. It never overlays stale
//! rows or claims an empty result before a successful read.
mod messages;
#[cfg(test)]
mod steady_tests;
pub(crate) use messages::{failure_text, EmptyState};

use crate::async_read::ReadStatus;
use ratatui::{
    prelude::*,
    widgets::{Paragraph, Wrap},
};

pub(crate) fn marker(status: ReadStatus) -> Option<Span<'static>> {
    match status {
        ReadStatus::Idle => None,
        ReadStatus::Loading { started } => {
            let frames = super::status::SPINNER_FRAMES;
            let index = (started.elapsed().as_millis() / 100) as usize % frames.len();
            Some(Span::raw(frames[index]))
        }
        ReadStatus::Ready { .. } => Some(Span::raw("✓")),
        ReadStatus::Failed => Some(Span::raw("!")),
    }
}

/// Returns true if this state consumed the pane; false permits rendering fresh
/// data (including a successfully empty collection). Resource identity and
/// navigation controls may be rendered outside this area.
pub(crate) fn render(
    frame: &mut Frame,
    area: Rect,
    status: ReadStatus,
    _label: &str,
    error: Option<&str>,
) -> bool {
    let (text, style) = match status {
        ReadStatus::Ready { .. } => return false,
        ReadStatus::Idle => (error.unwrap_or("Not loaded").into(), Style::default()),
        // The tab owns the spinner; the status bar owns elapsed time and hints.
        ReadStatus::Loading { .. } => ("Loading…".into(), Style::default()),
        ReadStatus::Failed => (failure_text(error), Style::default().fg(Color::Red)),
    };
    frame.render_widget(
        Paragraph::new(text).style(style).wrap(Wrap { trim: false }),
        area,
    );
    true
}

/// The title of a table with no fresh rows: its count, such as `(14)`,
/// `(50+)` or `(3/50)`, becomes `(_)` and the rest stays as it is, so the
/// title keeps its shape while the table reads again. A title with no count is kept.
pub(crate) fn unread_title(title: &str) -> String {
    let Some(open) = title.rfind('(') else {
        return title.to_string();
    };
    let Some(len) = title[open..].find(')') else {
        return title.to_string();
    };
    let count = &title[open + 1..open + len];
    // `(14)`, `(50+)`, or `(3/50+)` while a filter hides rows.
    let digits = count.trim_end_matches('+');
    let digits = match digits.split_once('/') {
        Some((shown, read)) if !shown.is_empty() && shown.chars().all(|c| c.is_ascii_digit()) => {
            read
        }
        _ => digits,
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return title.to_string();
    }
    format!("{}(_){}", &title[..open], &title[open + len + 1..])
}

/// Keep the normal table border and column headers while replacing only its
/// rows. Returns true unless fresh rows (or a successful empty result) may show.
pub(crate) fn render_table<T>(
    frame: &mut Frame,
    mut config: super::table::TableConfig<T>,
    status: ReadStatus,
    label: &str,
    error: Option<&str>,
    empty_state: EmptyState<'_>,
) -> bool {
    let area = config.area;
    let is_empty = config.items.is_empty();
    let scroll = config.column_scroll;
    if !status.is_ready() {
        config.items.clear();
        config.expanded_index = None;
        config.title = super::format_title(&unread_title(&config.title));
    }
    // Between reads the columns keep the widths of the rows shown last.
    if let Some(scroll) = scroll {
        scroll.between_reads(!status.is_ready());
    }
    super::table::render_table(frame, config);
    if let Some(scroll) = scroll {
        scroll.between_reads(false);
    }
    if area.width > 2 && area.height > 3 {
        let body = Rect {
            x: area.x + 1,
            y: area.y + 2,
            width: area.width - 2,
            height: area.height - 3,
        };
        if status.is_ready() && is_empty {
            frame.render_widget(
                Paragraph::new(empty_state.text()).wrap(Wrap { trim: false }),
                body,
            );
        } else {
            render(frame, body, status, label, error);
        }
    }
    !status.is_ready()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};
    use std::time::{Duration, Instant};

    #[test]
    fn an_unread_title_holds_the_place_of_its_count() {
        for (title, unread) in [
            ("─ Clusters (0) ─", "─ Clusters (_) ─"),
            ("Resources (2+)", "Resources (_)"),
            ("Resources (2/9+)", "Resources (_)"),
            ("─ Clusters (0/3) ─", "─ Clusters (_) ─"),
            // Titles that differ from the loading label keep their words.
            (
                "─ Private repositories (14) ─",
                "─ Private repositories (_) ─",
            ),
            ("─ File Systems (0) ─", "─ File Systems (_) ─"),
            (" Resources (7) ", " Resources (_) "),
            // No count, no place: kept as it is.
            ("─ CloudTrail Events ─", "─ CloudTrail Events ─"),
            (
                "General purpose buckets (All AWS Regions)",
                "General purpose buckets (All AWS Regions)",
            ),
            ("Empty ()", "Empty ()"),
            ("Open (", "Open ("),
            ("Split (a/3)", "Split (a/3)"),
        ] {
            assert_eq!(unread_title(title), unread, "{title}");
        }
    }

    #[test]
    fn indicators_distinguish_idle_loading_success_and_failure() {
        assert!(marker(ReadStatus::Idle).is_none());
        assert_eq!(marker(ReadStatus::UNTIMED).unwrap().content, "✓");
        assert_eq!(marker(ReadStatus::Failed).unwrap().content, "!");
        let now = Instant::now();
        let first = marker(ReadStatus::Loading { started: now }).unwrap();
        let next = marker(ReadStatus::Loading {
            started: now - Duration::from_millis(110),
        })
        .unwrap();
        assert_ne!(first.content, next.content);
    }

    #[test]
    fn kms_keeps_filter_and_table_with_a_readable_tab_indicator() {
        use crate::{
            app::{App, Service, Tab},
            keymap::Mode,
            tab_runtime::TabId,
        };

        let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
        app.current_service = Service::KmsKeys;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.tabs.push(Tab {
            id: TabId::new(),
            service: Service::KmsKeys,
            title: "KMS › Managed Keys".into(),
            breadcrumb: "KMS › Managed Keys".into(),
        });
        crate::tab_runtime::sync_active(&mut app);
        crate::kms::inventory::request(&mut app);

        let mut terminal = Terminal::new(TestBackend::new(120, 12)).unwrap();
        terminal.draw(|f| crate::ui::render(f, &app)).unwrap();
        let buffer = terminal.backend().buffer();
        let tab_line: String = buffer.content()[120..240]
            .iter()
            .map(|c| c.symbol())
            .collect();
        let prefix = "KMS › Managed Keys ";
        let glyph = tab_line.strip_prefix(prefix).unwrap().trim_end();
        assert!(super::super::SPINNER_FRAMES.contains(&glyph));
        let indicator = &buffer[(prefix.chars().count() as u16, 1)];
        assert_eq!(indicator.fg, buffer[(0, 1)].fg);
        assert_eq!(indicator.bg, buffer[(0, 1)].bg);
        assert_ne!(indicator.fg, indicator.bg);
        let text: String = buffer.content().iter().map(|c| c.symbol()).collect();
        assert_eq!(
            buffer
                .content()
                .iter()
                .filter(|c| super::super::SPINNER_FRAMES.contains(&c.symbol()))
                .count(),
            1,
            "The spinner must not be duplicated in the content or footer"
        );
        assert!(text.contains("AWS managed keys") && text.contains("Customer managed keys"));
        let footer: String = buffer.content()[1320..1440]
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(footer.contains("Loading KMS keys…") && footer.contains("s ⋮ Esc: cancel / back"));
        let content: String = buffer.content()[360..1320]
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(content.contains("Search by alias, key ID, or description"));
        assert!(content.contains("Alias") && content.contains("Key ID"));
        assert!(content.contains("Loading…"));
        assert!(!content.contains("Esc:"), "Hints stay in the status bar");
        assert!(!content.contains("AWS managed keys (0)"));
        assert_eq!(
            content.matches('╭').count(),
            2,
            "Only the filter and table borders"
        );

        // Completion uses the same cell and readable tab text color.
        for (success, glyph) in [(true, "✓"), (false, "!")] {
            app.kms_state.inventory = crate::async_read::AsyncRead::resolved(
                crate::async_read::ReadScope::from_app(&app, "kms-inventory"),
                success,
            );
            terminal.draw(|f| crate::ui::render(f, &app)).unwrap();
            let cell = &terminal.backend().buffer()[(prefix.chars().count() as u16, 1)];
            assert_eq!(cell.symbol(), glyph);
            assert_eq!(cell.fg, terminal.backend().buffer()[(0, 1)].fg);
            assert_eq!(cell.bg, terminal.backend().buffer()[(0, 1)].bg);
            assert_ne!(cell.fg, cell.bg);
        }
    }

    #[test]
    fn table_status_keeps_headers_and_never_renders_old_rows() {
        let topic =
            rusticity_core::SnsTopic::from_arn("arn:aws:sns:us-east-1:123456789012:old-row")
                .unwrap();
        let columns = vec![crate::sns::columns::Column::Name.into_table_column()];
        for (width, height) in [(120, 8), (2, 2), (1, 1)] {
            for status in [
                ReadStatus::Loading {
                    started: Instant::now(),
                },
                ReadStatus::Failed,
                ReadStatus::Idle,
            ] {
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                terminal
                    .draw(|f| {
                        assert!(render_table(
                            f,
                            super::super::table::TableConfig {
                                items: vec![&topic],
                                selected_index: 0,
                                expanded_index: Some(0),
                                columns: &columns,
                                sort_column: "Name",
                                sort_direction: crate::common::SortDirection::Asc,
                                title: "Topics (1)".into(),
                                area: f.area(),
                                get_expanded_content: None,
                                column_scroll: None,
                                matches: crate::ui::table::Matches::none(),
                                row_scroll: &Default::default(),
                                is_active: true,
                            },
                            status,
                            "Topics",
                            Some("AccessDenied"),
                            EmptyState {
                                no_items: "No topics found.",
                                has_unfiltered_items: true,
                            },
                        ));
                    })
                    .unwrap();
                let text: String = terminal
                    .backend()
                    .buffer()
                    .content()
                    .iter()
                    .map(|c| c.symbol())
                    .collect();
                assert!(!text.contains("old-row") && !text.contains("Topics (1)"));
                if width == 120 {
                    assert!(text.contains("Topics") && text.contains("Name"));
                    assert_eq!(text.matches('╭').count(), 1);
                    assert!(
                        text.contains(if matches!(status, ReadStatus::Loading { .. }) {
                            "Loading…"
                        } else {
                            "AccessDenied"
                        })
                    );
                }
            }
        }
    }

    #[test]
    fn loading_and_error_consume_the_pane_but_ready_allows_fresh_rows() {
        for width in [1, 30, 100] {
            let mut terminal = Terminal::new(TestBackend::new(width, 8)).unwrap();
            terminal
                .draw(|f| {
                    assert!(render(
                        f,
                        f.area(),
                        ReadStatus::Loading {
                            started: Instant::now() - Duration::from_secs(3)
                        },
                        "executions",
                        None
                    ));
                })
                .unwrap();
            if width == 100 {
                let text: String = terminal
                    .backend()
                    .buffer()
                    .content()
                    .iter()
                    .map(|c| c.symbol())
                    .collect();
                assert_eq!(text.trim(), "Loading…");
                assert!(!text.contains("No executions"));
                assert!(!super::super::SPINNER_FRAMES
                    .iter()
                    .any(|glyph| text.contains(glyph)));
                assert!(!text.chars().any(|c| ('\u{2500}'..='\u{257f}').contains(&c)));
            }
            terminal
                .draw(|f| {
                    assert!(render(
                        f,
                        f.area(),
                        ReadStatus::Failed,
                        "executions",
                        Some("AccessDenied\x1b")
                    ));
                })
                .unwrap();
            if width == 100 {
                let text: String = terminal
                    .backend()
                    .buffer()
                    .content()
                    .iter()
                    .map(|c| c.symbol())
                    .collect();
                assert!(text.contains("AccessDenied") && text.contains("Ctrl+R"));
                assert!(!text.contains('\x1b'));
            }
            terminal
                .draw(|f| {
                    assert!(!render(
                        f,
                        f.area(),
                        ReadStatus::UNTIMED,
                        "executions",
                        None
                    ))
                })
                .unwrap();
        }
    }
}
