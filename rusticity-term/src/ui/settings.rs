//! The one table of a settings tab: the console section, its field and its
//! value. A table that holds a single section hides the Section column.
use crate::spec_table::{Spec, Table};

/// One line of a settings tab: the console section, its field and value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Setting {
    pub section: &'static str,
    pub field: String,
    pub value: String,
}

/// The columns of a settings tab.
pub(crate) const SETTING_COLUMNS: Spec<Setting> = &[
    ("Section", |s| s.section.to_string()),
    ("Field", |s| s.field.clone()),
    ("Value", |s| s.value.clone()),
];

/// The rows of `section`, in the order given.
pub(crate) fn section(section: &'static str, fields: Vec<(&'static str, String)>) -> Vec<Setting> {
    fields
        .into_iter()
        .map(|(field, value)| Setting {
            section,
            field: field.to_string(),
            value,
        })
        .collect()
}

/// An empty settings table. Rows keep the order they are given in until a
/// column is chosen.
pub(crate) fn table() -> Table<Setting> {
    Table::new(SETTING_COLUMNS).sorting("Section", |_| String::new())
}

/// Fill `table` with `rows`. The Section column shows only when the rows
/// hold more than one section.
pub(crate) fn fill(table: &mut Table<Setting>, rows: Vec<Setting>) {
    let sections = rows
        .iter()
        .map(|r| r.section)
        .collect::<std::collections::BTreeSet<_>>();
    table.visible = SETTING_COLUMNS
        .iter()
        .map(|(id, ..)| *id)
        .filter(|id| *id != "Section" || sections.len() > 1)
        .collect();
    table.rows.items = rows.into();
}

/// The columns of a settings table drawn by a page that keeps its own rows:
/// each row of type `T` reads as the `Setting` `of` makes of it. The Section
/// column shows only when `sections` is true.
pub(crate) fn columns<T: 'static>(
    of: fn(&T) -> Setting,
    sections: bool,
) -> Vec<Box<dyn crate::ui::table::Column<T>>> {
    SETTING_COLUMNS
        .iter()
        .filter(|(id, ..)| *id != "Section" || sections)
        .map(|(id, cell)| {
            let cell = *cell;
            Box::new(crate::ui::table::OwnedColumn::new(
                id,
                id,
                u16::MAX,
                true,
                move |row: &T| {
                    (
                        crate::spec_table::value(&cell(&of(row))),
                        Default::default(),
                    )
                },
            )) as Box<dyn crate::ui::table::Column<T>>
        })
        .collect()
}

/// Whether a table with these column ids is a settings table.
pub(crate) fn is_settings(columns: &[&str]) -> bool {
    columns.len() == SETTING_COLUMNS.len()
        && columns
            .iter()
            .zip(SETTING_COLUMNS)
            .all(|(a, (b, ..))| a == b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_column_shows_only_with_several_sections() {
        let mut t = table();
        fill(
            &mut t,
            section("A", vec![("x", "1".into()), ("y", "2".into())]),
        );
        assert_eq!(t.visible, ["Field", "Value"]);
        let mut rows = section("A", vec![("x", "1".into())]);
        rows.extend(section("B", vec![("y", "2".into())]));
        fill(&mut t, rows);
        assert_eq!(t.visible, ["Section", "Field", "Value"]);
        assert_eq!(t.rows.items.len(), 2);
    }

    #[test]
    fn columns_read_rows_through_the_given_reader() {
        let columns = columns::<(&str, &str)>(
            |r| Setting {
                section: "S",
                field: r.0.into(),
                value: r.1.into(),
            },
            false,
        );
        let names: Vec<_> = columns.iter().map(|c| c.name().to_string()).collect();
        assert_eq!(names, ["Field", "Value"]);
        assert_eq!(columns[1].render(&("a", "")).0, "-");
        assert_eq!(columns[0].render(&("a", "b")).0, "a");
    }

    #[test]
    fn recognises_its_own_columns() {
        assert!(is_settings(&["Section", "Field", "Value"]));
        assert!(!is_settings(&["Key", "Value"]));
    }
}
