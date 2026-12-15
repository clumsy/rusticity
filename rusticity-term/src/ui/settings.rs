//! The one table of a settings tab: the console section, its field and its
//! value. A table that holds a single section hides the Section column.
use crate::spec_table::{Spec, Table};

/// One line of a settings tab: the console section, its field and value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Setting {
    pub section: &'static str,
    pub field: &'static str,
    pub value: String,
}

/// The columns of a settings tab.
pub(crate) const SETTING_COLUMNS: Spec<Setting> = &[
    ("Section", |s| s.section.to_string()),
    ("Field", |s| s.field.to_string()),
    ("Value", |s| s.value.clone()),
];

/// The rows of `section`, in the order given.
pub(crate) fn section(section: &'static str, fields: Vec<(&'static str, String)>) -> Vec<Setting> {
    fields
        .into_iter()
        .map(|(field, value)| Setting {
            section,
            field,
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
    fn recognises_its_own_columns() {
        assert!(is_settings(&["Section", "Field", "Value"]));
        assert!(!is_settings(&["Key", "Value"]));
    }
}
