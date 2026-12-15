//! The "Label: value" field every Details pane, summary and expanded row
//! shows: the one place that styles a label, so all of them look the same.
use super::{styles, Summary};
use ratatui::prelude::*;

/// What a field or cell shows for an empty value.
pub const EMPTY: &str = "-";

/// What a field shows while its read is still out.
pub const PENDING: &str = "…";

/// The style `text` shows in: `style`, dimmed when it is the [`EMPTY`]
/// dash or the [`PENDING`] ellipsis, which stand for no value yet.
pub fn value_style(text: &str, style: Style) -> Style {
    if text == EMPTY || text == PENDING {
        style.patch(styles::empty())
    } else {
        style
    }
}

/// What every time ends with.
const UTC: &str = " (UTC)";

/// A value and the ` (UTC)` it ends with, which a field or cell shows dim
/// as the column separators; the value alone when it is no time.
pub fn time_zone(text: &str) -> (&str, &str) {
    match text.strip_suffix(UTC) {
        Some(body) if !body.is_empty() => (body, UTC),
        _ => (text, ""),
    }
}

/// How long before `now` the time `text` (`2026-12-01 10:00:00 (UTC)`) was,
/// as "3 days ago", "in 2 days" or "just now"; `None` when it is no time.
pub fn age(text: &str, now: chrono::DateTime<chrono::Utc>) -> Option<String> {
    let body = time_zone(text).0;
    let time = chrono::NaiveDateTime::parse_from_str(body, "%Y-%m-%d %H:%M:%S").ok()?;
    let secs = (now.naive_utc() - time).num_seconds();
    let n = secs.abs();
    if n < 60 {
        return Some("just now".into());
    }
    let (count, unit) = match n {
        n if n < 3_600 => (n / 60, "minute"),
        n if n < 86_400 => (n / 3_600, "hour"),
        n if n < 30 * 86_400 => (n / 86_400, "day"),
        n if n < 365 * 86_400 => (n / (30 * 86_400), "month"),
        n => (n / (365 * 86_400), "year"),
    };
    let span = format!("{count} {unit}{}", if count == 1 { "" } else { "s" });
    Some(if secs < 0 {
        format!("in {span}")
    } else {
        format!("{span} ago")
    })
}

/// `name` and its ": ", styled as every field label.
pub fn label(name: &str) -> Span<'static> {
    Span::styled(format!("{name}: "), styles::label())
}

/// "Label: value", the value in `style`, a dim "-" when it is empty. A
/// label that already ends in ":" or ": " gets no second colon.
pub fn line(label: &str, value: impl Into<String>, style: Style) -> Line<'static> {
    build(label, value.into(), style, None)
}

/// [`line`] for a Details pane: a time also shows its dim age.
pub fn detail(label: &str, value: impl Into<String>, style: Style) -> Line<'static> {
    line_at(label, value, style, chrono::Utc::now())
}

/// [`detail`] with the clock `now` given.
pub fn line_at(
    label: &str,
    value: impl Into<String>,
    style: Style,
    now: chrono::DateTime<chrono::Utc>,
) -> Line<'static> {
    build(label, value.into(), style, Some(now))
}

fn build(
    label: &str,
    value: String,
    style: Style,
    now: Option<chrono::DateTime<chrono::Utc>>,
) -> Line<'static> {
    let value = if value.is_empty() {
        EMPTY.into()
    } else {
        value
    };
    let name = label.trim_end_matches(": ").trim_end_matches(':');
    let style = value_style(&value, style);
    let (body, zone) = time_zone(&value);
    let mut spans = vec![self::label(name), Span::styled(body.to_string(), style)];
    if !zone.is_empty() {
        let ago = now
            .and_then(|now| age(&value, now))
            .map(|a| format!(", {a}"))
            .unwrap_or_default();
        spans.push(Span::styled(format!("{zone}{ago}"), styles::separator()));
    }
    Line::from(spans)
}

/// "Label: value", the value in the color `color(label, text)` names, or
/// plain when it names none. A rule may go by the text alone (a state color
/// wherever it shows) or by the label too (only the Status field).
pub fn colored(
    label: &str,
    text: String,
    color: impl Fn(&str, &str) -> Option<Color>,
) -> Line<'static> {
    let style = color(label, &text).map_or_else(Style::default, |c| Style::default().fg(c));
    detail(label, text, style)
}

/// A Details pane of `fields`, each one [`colored`] by `color`.
pub fn summary<'a, L: AsRef<str>>(
    title: &'a str,
    fields: Vec<(L, String)>,
    color: impl Fn(&str, &str) -> Option<Color>,
) -> Summary<'a> {
    let lines = fields
        .into_iter()
        .map(|(name, text)| colored(name.as_ref(), text, &color))
        .collect();
    Summary::new(title, lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn text(line: &Line) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn a_label_and_its_colon_are_dim_and_never_bold() {
        let span = label("Name");
        assert_eq!(span.content, "Name: ");
        assert_eq!(span.style, styles::label());
        assert!(span.style.add_modifier.contains(Modifier::DIM));
        assert!(!span.style.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn the_zone_after_a_time_is_dim_and_the_time_keeps_its_style() {
        let green = Style::default().fg(Color::Green);
        let line = line("Created", "2026-12-01 10:00:00 (UTC)", green);
        let parts: Vec<(&str, Style)> = line
            .spans
            .iter()
            .map(|s| (s.content.as_ref(), s.style))
            .collect();
        assert_eq!(
            parts[1..],
            [
                ("2026-12-01 10:00:00", green),
                (" (UTC)", styles::separator())
            ]
        );
        assert_eq!(text(&line), "Created: 2026-12-01 10:00:00 (UTC)");
        assert_eq!(time_zone("1 (UTC)"), ("1", " (UTC)"));
        assert_eq!(time_zone(" (UTC)"), (" (UTC)", ""), "no time before it");
        assert_eq!(time_zone("Created"), ("Created", ""));
    }

    #[test]
    fn a_time_says_how_long_ago_it_was_and_the_age_is_dim() {
        let now = chrono::Utc.with_ymd_and_hms(2026, 12, 4, 10, 0, 0).unwrap();
        let line = line_at(
            "Created",
            "2026-12-01 10:00:00 (UTC)",
            Style::default(),
            now,
        );
        assert_eq!(
            text(&line),
            "Created: 2026-12-01 10:00:00 (UTC), 3 days ago"
        );
        assert_eq!(line.spans[2].style, styles::separator());
        let t = |v: &str| age(v, now).unwrap();
        assert_eq!(t("2026-12-04 09:59:30 (UTC)"), "just now");
        assert_eq!(t("2026-12-04 09:59:00 (UTC)"), "1 minute ago");
        assert_eq!(t("2026-12-04 07:00:00 (UTC)"), "3 hours ago");
        assert_eq!(t("2026-08-04 10:00:00 (UTC)"), "4 months ago");
        assert_eq!(t("2024-12-04 10:00:00 (UTC)"), "2 years ago");
        assert_eq!(t("2026-12-06 10:00:00 (UTC)"), "in 2 days");
        assert_eq!(age("yesterday", now), None);
        let plain = line_at("Name", "web (UTC)", Style::default(), now);
        assert_eq!(text(&plain), "Name: web (UTC)");
    }

    #[test]
    fn a_line_shows_the_label_then_the_value_in_its_style() {
        let red = Style::default().fg(Color::Red);
        let line = line("State", "failed", red);
        assert_eq!(text(&line), "State: failed");
        assert_eq!(line.spans[0].style, styles::label());
        assert_eq!(line.spans[1].style, red);
    }

    #[test]
    fn an_empty_value_shows_a_dash_and_a_colon_is_never_doubled() {
        for name in ["Name", "Name:", "Name: "] {
            assert_eq!(text(&line(name, "", Style::default())), "Name: -");
        }
    }

    #[test]
    fn an_empty_value_is_a_dim_dash_and_a_value_is_not_dim() {
        for value in ["", "-"] {
            let dash = &line("Name", value, Style::default().fg(Color::Red)).spans[1];
            assert_eq!(dash.content, "-");
            assert!(dash.style.add_modifier.contains(Modifier::DIM), "{value:?}");
            assert!(dash.style.sub_modifier.contains(Modifier::BOLD));
        }
        for value in ["web", "-1", "a-b"] {
            let span = &line("Name", value, Style::default()).spans[1];
            assert!(!span.style.add_modifier.contains(Modifier::DIM), "{value}");
        }
    }

    #[test]
    fn a_value_still_loading_is_a_dim_ellipsis_and_a_failed_one_is_not() {
        let pending = &line("Engine", PENDING, Style::default()).spans[1];
        assert_eq!(pending.content, "…");
        assert!(pending.style.add_modifier.contains(Modifier::DIM));
        for value in ["unavailable", "Loading…", "…web"] {
            let span = &line("Engine", value, Style::default()).spans[1];
            assert!(!span.style.add_modifier.contains(Modifier::DIM), "{value}");
        }
    }

    #[test]
    fn a_summary_colors_only_the_values_its_rule_names() {
        let fields = vec![("State", "Active".to_string()), ("Name", "web".to_string())];
        let color = |_: &str, t: &str| (t == "Active").then_some(Color::Green);
        let backend = ratatui::backend::TestBackend::new(40, 4);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|f| {
                summary("General", fields, color).render(f, f.area());
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let at = |x: u16| &buffer[(x, 1)];
        // "│State: Active": the value starts after the border and the label.
        assert_eq!(at(8).symbol(), "A");
        assert_eq!(at(8).fg, Color::Green);
        // The label and its colon dim, the value not.
        assert!(at(1).modifier.contains(Modifier::DIM));
        assert!(at(6).modifier.contains(Modifier::DIM));
        assert!(!at(8).modifier.contains(Modifier::DIM));
    }

    #[test]
    fn a_rule_by_label_colors_that_field_only() {
        let color =
            |label: &str, t: &str| (label == "Status" && t == "Enabled").then_some(Color::Green);
        let status = colored("Status", "Enabled".into(), color);
        let note = colored("Description", "Enabled".into(), color);
        assert_eq!(status.spans[1].style.fg, Some(Color::Green));
        assert_eq!(note.spans[1].style.fg, None, "same text, other label");
    }
}
