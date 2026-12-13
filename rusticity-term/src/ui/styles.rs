use ratatui::style::{Color, Modifier, Style};

use super::red_text;

// Foreground colors
pub fn red() -> Style {
    red_text()
}

pub fn green() -> Style {
    Style::default().fg(Color::Green)
}

pub fn yellow() -> Style {
    Style::default().fg(Color::Yellow)
}

pub fn dark_gray() -> Style {
    Style::default().fg(Color::DarkGray)
}

pub fn gray() -> Style {
    Style::default().fg(Color::Gray)
}

pub fn white() -> Style {
    Style::default().fg(Color::White)
}

pub fn cyan() -> Style {
    Style::default().fg(Color::Cyan)
}

pub fn blue() -> Style {
    Style::default().fg(Color::Blue)
}

pub fn magenta() -> Style {
    Style::default().fg(Color::Magenta)
}

// Background colors
pub fn bg_dark_gray() -> Style {
    Style::default().bg(Color::DarkGray)
}

pub fn bg_black() -> Style {
    Style::default().bg(Color::Black)
}

pub fn bg_white() -> Style {
    Style::default().bg(Color::White)
}

// Modifiers
pub fn bold() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
}

pub fn italic() -> Style {
    Style::default().add_modifier(Modifier::ITALIC)
}

// Common combinations
pub fn cursor() -> Style {
    yellow()
}

pub fn placeholder() -> Style {
    dark_gray()
}

pub fn error() -> Style {
    red()
}

pub fn success() -> Style {
    green()
}

pub fn active_border() -> Style {
    green()
}

pub fn highlight() -> Style {
    bg_dark_gray()
}

/// Text a filter matched in a cell: black on yellow, as the current match
/// in the text viewer. Reversed yellow on black, so the selected row, whose
/// highlight sets only the background, still shows it (dark gray on yellow).
pub fn filter_match() -> Style {
    Style::default()
        .fg(Color::Yellow)
        .bg(Color::Black)
        .add_modifier(Modifier::REVERSED)
}

/// The `⋮` between table columns: dim and never bold, so the values stand
/// out, as field labels do.
pub fn separator() -> Style {
    Style::default()
        .add_modifier(Modifier::DIM)
        .remove_modifier(Modifier::BOLD)
}

/// A field label and its colon: dim, so the value stands out without color.
pub fn label() -> Style {
    Style::default().add_modifier(Modifier::DIM)
}

/// The `-` of a value the API did not return: dim and never bold, so it
/// reads as absent beside the values that are there.
pub fn empty() -> Style {
    Style::default()
        .add_modifier(Modifier::DIM)
        .remove_modifier(Modifier::BOLD)
}
