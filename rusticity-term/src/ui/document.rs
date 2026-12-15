//! One document view: a document a service returns (a policy, an event
//! pattern, a state machine definition) as lines, indented when it is JSON
//! and as returned otherwise, and the scrolled pane that shows them.
use ratatui::{
    prelude::*,
    widgets::{Paragraph, Wrap},
};

/// The document as shown: indented when it parses as JSON, as returned
/// otherwise. Control characters other than line breaks are blanked.
pub(crate) fn text(raw: &str) -> String {
    let text = serde_json::from_str::<serde_json::Value>(raw)
        .and_then(|value| serde_json::to_string_pretty(&value))
        .unwrap_or_else(|_| raw.to_string());
    text.chars()
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .collect()
}

/// The document as shown, one line each.
pub(crate) fn lines(raw: &str) -> Vec<Line<'static>> {
    text(raw)
        .lines()
        .map(|line| Line::from(line.to_string()))
        .collect()
}

/// The lines in a titled pane, from line `scroll` on, wrapped to its width.
pub(crate) fn render(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    lines: &[Line<'static>],
    scroll: usize,
) {
    let visible: Vec<Line> = lines.iter().skip(scroll).cloned().collect();
    frame.render_widget(
        Paragraph::new(visible)
            .block(super::titled_block(title))
            .wrap(Wrap { trim: false }),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn json_is_indented() {
        assert_eq!(
            plain(&lines(r#"{"Version":"2012-10-17","Statement":[]}"#)),
            [
                "{",
                r#"  "Statement": [],"#,
                r#"  "Version": "2012-10-17""#,
                "}"
            ]
        );
    }

    #[test]
    fn other_text_is_kept_with_controls_blanked() {
        assert_eq!(
            plain(&lines("not json\nline\u{7}two")),
            ["not json", "line two"]
        );
        assert_eq!(text(""), "");
    }

    #[test]
    fn render_scrolls_past_the_first_lines() {
        let backend = ratatui::backend::TestBackend::new(20, 4);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        let lines = lines(r#"{"a":1,"b":2}"#);
        terminal
            .draw(|frame| render(frame, frame.area(), "Policy", &lines, 1))
            .unwrap();
        let screen: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(screen.contains(r#""a": 1"#));
        assert!(!screen.contains('{'));
    }
}
