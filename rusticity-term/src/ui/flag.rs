//! A yes/no value as the console writes it: `Yes` or `No`, `Enabled` or
//! `Disabled`, and empty when the API did not return it, which a field or
//! cell then shows as its dim `-`. The one place that words a flag.
use ratatui::style::Color;

/// `Yes`, `No`, or empty when not returned.
pub fn yes_no(flag: Option<bool>) -> String {
    word(flag, "Yes", "No")
}

/// `Enabled`, `Disabled`, or empty when not returned.
pub fn enabled(flag: Option<bool>) -> String {
    word(flag, "Enabled", "Disabled")
}

fn word(flag: Option<bool>, on: &str, off: &str) -> String {
    match flag {
        Some(true) => on.into(),
        Some(false) => off.into(),
        None => String::new(),
    }
}

/// Green for `Enabled`, yellow for `Disabled` in any case; white else.
pub fn color(text: &str) -> Color {
    if text.eq_ignore_ascii_case("enabled") {
        Color::Green
    } else if text.eq_ignore_ascii_case("disabled") {
        Color::Yellow
    } else {
        Color::White
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flag_reads_as_words_and_an_unread_one_as_nothing() {
        assert_eq!(yes_no(Some(true)), "Yes");
        assert_eq!(yes_no(Some(false)), "No");
        assert_eq!(yes_no(None), "");
        assert_eq!(enabled(Some(true)), "Enabled");
        assert_eq!(enabled(Some(false)), "Disabled");
        assert_eq!(enabled(None), "");
    }

    #[test]
    fn enabled_is_green_and_disabled_yellow_in_any_case() {
        for text in ["Enabled", "ENABLED", "enabled"] {
            assert_eq!(color(text), Color::Green, "{text}");
        }
        for text in ["Disabled", "DISABLED", "disabled"] {
            assert_eq!(color(text), Color::Yellow, "{text}");
        }
        assert_eq!(color(""), Color::White);
        assert_eq!(color("Enabling"), Color::White);
    }
}
