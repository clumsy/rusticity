//! The color a state shows in, as every list and Details pane colors it:
//! green for a good state, yellow for one on its way, red for a bad one,
//! and the default color for any other text. A page names its states once.
use ratatui::style::{Color, Style};

/// What a table shows before a state, in the state's color, as the console
/// marks states: `● Active`.
pub const DOT: &str = "●";

/// `text` with the [`DOT`] before it when `style` colors it as a state;
/// as it is otherwise.
pub fn dotted(text: String, style: Style) -> String {
    if style.fg.is_some() && !text.is_empty() && text != super::field::EMPTY {
        format!("{DOT} {text}")
    } else {
        text
    }
}

/// The states of one service, as it writes them, by color.
pub struct Palette {
    pub good: &'static [&'static str],
    pub busy: &'static [&'static str],
    pub bad: &'static [&'static str],
}

impl Palette {
    /// The color of `text`, when it is one of these states.
    pub fn color(&self, text: &str) -> Option<Color> {
        if self.good.contains(&text) {
            Some(Color::Green)
        } else if self.busy.contains(&text) {
            Some(Color::Yellow)
        } else if self.bad.contains(&text) {
            Some(Color::Red)
        } else {
            None
        }
    }

    /// `text` in its color, else the default style.
    pub fn style(&self, text: &str) -> Style {
        self.color(text)
            .map_or_else(Style::default, |c| Style::default().fg(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATES: Palette = Palette {
        good: &["Active"],
        busy: &["Creating", "Updating"],
        bad: &["Failed"],
    };

    #[test]
    fn a_state_shows_in_its_color_and_other_text_in_the_default() {
        assert_eq!(STATES.style("Active").fg, Some(Color::Green));
        assert_eq!(STATES.style("Updating").fg, Some(Color::Yellow));
        assert_eq!(STATES.style("Failed").fg, Some(Color::Red));
        assert_eq!(STATES.style("active"), Style::default(), "as written");
        assert_eq!(STATES.style("web"), Style::default());
        assert_eq!(STATES.color("Creating"), Some(Color::Yellow));
    }

    #[test]
    fn a_colored_state_gets_its_dot_and_other_text_does_not() {
        assert_eq!(dotted("Active".into(), STATES.style("Active")), "● Active");
        assert_eq!(dotted("web".into(), STATES.style("web")), "web");
        assert_eq!(dotted("-".into(), Style::default().fg(Color::Red)), "-");
    }
}
