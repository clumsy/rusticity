//! The Tags table of every resource page: Key and Value, in the order the
//! core read gives them (`rusticity_core::tags::sorted`: by key), with the
//! shared filter and Preferences of a spec table.
use crate::{
    app::App,
    spec_table::{AnyTable, Spec},
    tags::Tag,
};

/// One tag as a Tags table shows it.
#[derive(Clone, Debug)]
pub struct TagRow {
    pub key: String,
    pub value: String,
}

/// A row reads as a tag (`crate::tags::Tag`), so a table with columns of
/// its own after Key and Value (Auto Scaling's "Tag new instances") shares
/// these two.
impl Tag for TagRow {
    fn key(&self) -> &str {
        &self.key
    }

    fn value(&self) -> &str {
        &self.value
    }
}

/// The Key cell of a tag.
pub(crate) fn key<T: Tag>(tag: &T) -> String {
    tag.key().to_string()
}

/// The Value cell of a tag.
pub(crate) fn value<T: Tag>(tag: &T) -> String {
    tag.value().to_string()
}

/// The Tags columns, in console order.
pub(crate) const TAG_COLUMNS: Spec<TagRow> = &[("Key", key), ("Value", value)];

/// The rows of `tags`, as the read ordered them.
pub(crate) fn tag_rows(tags: &[(String, String)]) -> Vec<TagRow> {
    tags.iter()
        .map(|(key, value)| TagRow {
            key: key.clone(),
            value: value.clone(),
        })
        .collect()
}

/// The shared tags table on screen, on a page whose other tabs keep tables
/// of their own; Preferences and Sort by use it there.
pub(crate) fn on_screen(app: &App) -> Option<&dyn AnyTable> {
    let table = crate::ecr::page::tags_table(app)
        .or_else(|| crate::secretsmanager::detail::tags_table(app))
        .or_else(|| crate::kms::detail::tags_table(app))
        .or_else(|| crate::rds::detail::tags_table(app))?;
    Some(table)
}

pub(crate) fn on_screen_mut(app: &mut App) -> Option<&mut dyn AnyTable> {
    if crate::ecr::page::tags_table(app).is_some() {
        return Some(crate::ecr::page::tags_table_mut(app)?);
    }
    if crate::secretsmanager::detail::tags_table(app).is_some() {
        return Some(crate::secretsmanager::detail::tags_table_mut(app)?);
    }
    if crate::kms::detail::tags_table(app).is_some() {
        return Some(crate::kms::detail::tags_table_mut(app)?);
    }
    Some(crate::rds::detail::tags_table_mut(app)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_reads_as_key_then_value() {
        let rows = tag_rows(&[
            ("env".into(), "prod".into()),
            ("team".into(), String::new()),
        ]);
        let cells: Vec<Vec<String>> = rows
            .iter()
            .map(|row| TAG_COLUMNS.iter().map(|(_, cell)| cell(row)).collect())
            .collect();
        let headers: Vec<&str> = TAG_COLUMNS.iter().map(|(name, _)| *name).collect();
        assert_eq!(headers, ["Key", "Value"]);
        assert_eq!(cells, [["env", "prod"], ["team", ""]], "kept in read order");
    }
}
