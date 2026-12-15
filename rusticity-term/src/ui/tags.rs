//! The Tags table of every resource page: Key and Value, in the order the
//! core read gives them (`rusticity_core::tags::sorted`: by key), with the
//! shared filter and Preferences of a spec table.
use crate::spec_table::Spec;

/// One tag as a Tags table shows it.
#[derive(Clone, Debug)]
pub struct TagRow {
    pub key: String,
    pub value: String,
}

/// A row that reads as a tag, so a table with columns of its own after Key
/// and Value (Auto Scaling's "Tag new instances") shares these two.
pub(crate) trait Tag {
    fn key(&self) -> &str;
    fn value(&self) -> &str;
}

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
