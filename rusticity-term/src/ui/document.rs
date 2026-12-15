//! One document view: a document a service returns (a policy, an event
//! pattern, a state machine definition) as lines, indented when it is JSON
//! and as returned otherwise, and the scrolled pane that shows them. JSON
//! is colored by the kind of each token the lexer reads: keys cyan,
//! strings green, numbers yellow, `true`, `false` and `null` magenta.
use ratatui::{
    prelude::*,
    widgets::{Paragraph, Wrap},
};

/// The document as shown: indented when it parses as JSON, the members of
/// each object in the order written, as returned otherwise. Control
/// characters other than line breaks are blanked.
pub(crate) fn text(raw: &str) -> String {
    rusticity_core::json::pretty(raw)
        .chars()
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .collect()
}

/// The document as shown, one line each, colored when it is JSON.
pub(crate) fn lines(raw: &str) -> Vec<Line<'static>> {
    let text = text(raw);
    match colored(&text) {
        Some(lines) => lines.into_iter().map(Line::from).collect(),
        None => text
            .lines()
            .map(|line| Line::from(line.to_string()))
            .collect(),
    }
}

/// What a token of a JSON text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    /// A string before a `:`, an object member's name.
    Key,
    String,
    Number,
    /// `true`, `false` or `null`.
    Literal,
    /// Brackets, braces, commas, colons and blanks.
    Other,
}

impl Token {
    fn style(self) -> Style {
        let color = match self {
            Token::Key => Color::Cyan,
            Token::String => Color::Green,
            Token::Number => Color::Yellow,
            Token::Literal => Color::Magenta,
            Token::Other => return Style::default(),
        };
        Style::default().fg(color)
    }
}

/// `text` cut into its lines, each a run of tokens styled by their kind,
/// so each line's characters are the line's own (`str::lines` drops a
/// `\r` before a break, and so does this). `None` when `text` is not JSON.
pub(crate) fn colored(text: &str) -> Option<Vec<Vec<Span<'static>>>> {
    serde_json::from_str::<serde::de::IgnoredAny>(text).ok()?;
    let chars: Vec<char> = text.chars().collect();
    let mut lines = vec![Vec::new()];
    let mut at = 0;
    while at < chars.len() {
        let start = at;
        let token = match chars[at] {
            '\n' => {
                lines.push(Vec::new());
                at += 1;
                continue;
            }
            '\r' => {
                at += 1;
                continue;
            }
            '"' => {
                at += 1;
                while at < chars.len() && chars[at] != '"' {
                    at += if chars[at] == '\\' { 2 } else { 1 };
                }
                at = (at + 1).min(chars.len());
                let next = chars[at..].iter().find(|c| !c.is_whitespace());
                if next == Some(&':') {
                    Token::Key
                } else {
                    Token::String
                }
            }
            '-' | '0'..='9' => {
                at += 1;
                while at < chars.len()
                    && matches!(chars[at], '0'..='9' | '.' | 'e' | 'E' | '+' | '-')
                {
                    at += 1;
                }
                Token::Number
            }
            c if c.is_ascii_alphabetic() => {
                while at < chars.len() && chars[at].is_ascii_alphabetic() {
                    at += 1;
                }
                Token::Literal
            }
            _ => {
                at += 1;
                while at < chars.len()
                    && !matches!(chars[at], '\n' | '\r' | '"' | '-' | '0'..='9')
                    && !chars[at].is_ascii_alphabetic()
                {
                    at += 1;
                }
                Token::Other
            }
        };
        let piece: String = chars[start..at].iter().collect();
        let line = lines.last_mut().expect("one line at least");
        line.push(Span::styled(piece, token.style()));
    }
    Some(lines)
}

/// The colored lines of one document.
type Colored = std::rc::Rc<Option<Vec<Vec<Span<'static>>>>>;

thread_local! {
    /// The last document [`colored_cached`] colored: its hash, its length
    /// and its lines.
    static LAST: std::cell::RefCell<Option<(u64, usize, Colored)>> =
        const { std::cell::RefCell::new(None) };
}

/// [`colored`], read again only when the text changes: a viewer draws the
/// same document on every frame, and a large one must not be lexed each
/// time.
pub(crate) fn colored_cached(text: &str) -> Colored {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    let key = (hasher.finish(), text.len());
    LAST.with(|last| {
        let mut last = last.borrow_mut();
        if let Some((hash, len, lines)) = last.as_ref() {
            if (*hash, *len) == key {
                return lines.clone();
            }
        }
        let lines: Colored = std::rc::Rc::new(colored(text));
        *last = Some((key.0, key.1, lines.clone()));
        lines
    })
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
    fn json_is_indented_in_the_order_written() {
        assert_eq!(
            plain(&lines(r#"{"Version":"2012-10-17","Statement":[]}"#)),
            [
                "{",
                r#"  "Version": "2012-10-17","#,
                r#"  "Statement": []"#,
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
    fn json_tokens_are_colored_by_kind_and_nothing_is_dimmed() {
        let lines = lines(r#"{"name":"a:b","size":-1.5,"on":true,"off":null,"list":["x",2]}"#);
        let colors = |want: &str| -> Option<Color> {
            lines
                .iter()
                .flat_map(|line| &line.spans)
                .find(|span| span.content == want)
                .map(|span| span.style.fg)
                .expect(want)
        };
        assert_eq!(colors(r#""name""#), Some(Color::Cyan));
        assert_eq!(colors(r#""a:b""#), Some(Color::Green));
        assert_eq!(colors("-1.5"), Some(Color::Yellow));
        assert_eq!(colors("2"), Some(Color::Yellow));
        assert_eq!(colors("true"), Some(Color::Magenta));
        assert_eq!(colors("null"), Some(Color::Magenta));
        assert_eq!(colors(r#""x""#), Some(Color::Green));
        assert!(lines
            .iter()
            .flat_map(|line| &line.spans)
            .all(|span| span.style.add_modifier.is_empty()));
    }

    #[test]
    fn the_cache_colors_a_document_again_only_when_it_changes() {
        let one = colored_cached(r#"{"a": 1}"#);
        let again = colored_cached(r#"{"a": 1}"#);
        assert!(
            std::rc::Rc::ptr_eq(&one, &again),
            "the same text is not lexed again"
        );
        let other = colored_cached(r#"{"a": 2}"#);
        assert!(!std::rc::Rc::ptr_eq(&one, &other));
        let text = |c: &Colored| -> String {
            c.as_ref().as_ref().unwrap()[0]
                .iter()
                .map(|s| s.content.as_ref())
                .collect()
        };
        assert_eq!(text(&other), r#"{"a": 2}"#);
        assert!(colored_cached("not json").is_none());
    }

    #[test]
    fn colored_lines_keep_the_text_of_each_line() {
        let text = "{\r\n  \"k\\\"\": [ 1 ,\"v\" ],\n  \"t\": false\n}\n";
        let lines = colored(text).unwrap();
        for (index, line) in text.lines().enumerate() {
            let joined: String = lines[index].iter().map(|s| s.content.as_ref()).collect();
            assert_eq!(joined, line);
        }
        assert_eq!(lines[1][1].style.fg, Some(Color::Cyan), "{:?}", lines[1]);
        assert!(colored("true story").is_none());
        assert!(colored("").is_none());
    }

    #[test]
    fn other_text_is_not_colored() {
        assert!(lines("not: json, 42")
            .iter()
            .flat_map(|line| &line.spans)
            .all(|span| span.style == Style::default()));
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
