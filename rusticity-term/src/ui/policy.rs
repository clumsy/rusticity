//! The table of a resource-based policy's statements, as every page that
//! lists them shows it: one spec of their parts, each effect in its color.
//! A page picks the columns it shows; the rest stay in Preferences.
use crate::{
    app::App,
    async_read::ReadStatus,
    spec_table::{self, Spec, Table, Texts},
    ui::{palette::Palette, table::Column},
};
use ratatui::prelude::*;
use rusticity_core::policy::Statement;

pub(crate) fn sid(s: &Statement) -> String {
    s.sid.clone()
}

pub(crate) fn effect(s: &Statement) -> String {
    s.effect.clone()
}

pub(crate) fn principal(s: &Statement) -> String {
    s.principal.clone()
}

pub(crate) fn action(s: &Statement) -> String {
    s.action.clone()
}

pub(crate) fn resource(s: &Statement) -> String {
    s.resource.clone()
}

pub(crate) fn condition(s: &Statement) -> String {
    s.condition.clone()
}

/// Every part of a statement, under the console's column names.
pub(crate) const COLUMNS: Spec<Statement> = &[
    ("Statement ID", sid),
    ("Effect", effect),
    ("Principal", principal),
    ("Action", action),
    ("Resource", resource),
    ("Condition", condition),
];

/// Allow green, Deny red.
pub(crate) const EFFECTS: Palette = Palette {
    good: &["Allow"],
    busy: &[],
    bad: &["Deny"],
};

/// [`EFFECTS`] as the function the tables take.
pub(crate) fn style(text: &str) -> Style {
    EFFECTS.style(text)
}

/// The statements table showing only `shown` of [`COLUMNS`].
pub(crate) fn table(shown: &[&'static str]) -> Table<Statement> {
    Table::new(COLUMNS).showing(shown)
}

/// The columns of `spec` named in `shown`, in spec order, for a table
/// with no filter or Preferences of its own: each fits its header and
/// rows, its effects in their colors.
pub(crate) fn columns(spec: Spec<Statement>, shown: &[&str]) -> Vec<Box<dyn Column<Statement>>> {
    spec.iter()
        .filter(|(id, _)| shown.contains(id))
        .map(|(id, cell)| {
            let cell = *cell;
            Box::new(crate::ui::table::OwnedColumn::new(
                id,
                id,
                u16::MAX,
                true,
                move |s: &Statement| {
                    let text = spec_table::value(&cell(s));
                    let color = style(&text);
                    (crate::ui::palette::dotted(text, color), color)
                },
            )) as Box<dyn Column<Statement>>
        })
        .collect()
}

/// A tab of statements: the filter bar, then the table, its effects in
/// their colors. A failed section shows its error once the page is read.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render(
    frame: &mut Frame,
    app: &App,
    table: &Table<Statement>,
    texts: Texts<'_>,
    status: ReadStatus,
    read_error: Option<&str>,
    section_error: Option<&str>,
    area: Rect,
) {
    let (status, error) = match section_error {
        Some(error) if status.is_ready() => (ReadStatus::Failed, Some(error)),
        _ => (status, read_error),
    };
    spec_table::render(frame, app, table, texts, status, error, style, area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;

    #[test]
    fn effects_are_colored_and_the_spec_reads_each_part() {
        assert_eq!(style("Allow").fg, Some(Color::Green));
        assert_eq!(style("Deny").fg, Some(Color::Red));
        assert_eq!(style("s3:GetObject"), Style::default());
        let s = Statement {
            sid: "a".into(),
            effect: "Allow".into(),
            principal: "*".into(),
            action: "x:Y".into(),
            resource: "r".into(),
            condition: "{}".into(),
        };
        let cells: Vec<String> = COLUMNS.iter().map(|(_, cell)| cell(&s)).collect();
        assert_eq!(cells, ["a", "Allow", "*", "x:Y", "r", "{}"]);
        let shown = table(&["Effect", "Statement ID"]).visible;
        assert_eq!(shown, ["Statement ID", "Effect"], "in spec order");
        let columns = columns(COLUMNS, &["Effect", "Condition"]);
        let names: Vec<String> = columns.iter().map(|c| c.name().into_owned()).collect();
        assert_eq!(names, ["Effect", "Condition"]);
        assert_eq!(
            columns[0].render(&s),
            ("● Allow".to_string(), Style::default().fg(Color::Green))
        );
        let empty = Statement::default();
        assert_eq!(columns[1].render(&empty).0, "-");
    }
}
