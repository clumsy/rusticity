//! Resource tags as every Tags tab shows them: owned `(key, value)` pairs,
//! sorted by key, then value. A key or value the API leaves out reads as
//! empty.

/// A tag key or value as an SDK returns it.
pub trait Text {
    fn text(self) -> String;
}

impl Text for &str {
    fn text(self) -> String {
        self.to_string()
    }
}

impl Text for Option<&str> {
    fn text(self) -> String {
        self.unwrap_or_default().to_string()
    }
}

impl Text for &String {
    fn text(self) -> String {
        self.clone()
    }
}

/// `pairs`, owned and sorted by key, then value.
pub fn sorted<K: Text, V: Text>(pairs: impl IntoIterator<Item = (K, V)>) -> Vec<(String, String)> {
    let mut tags: Vec<(String, String)> = pairs
        .into_iter()
        .map(|(key, value)| (key.text(), value.text()))
        .collect();
    tags.sort();
    tags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_sort_by_key_then_value() {
        let tags = sorted([("team", "web"), ("env", "prod"), ("Team", "ops")]);
        assert_eq!(
            tags,
            [
                ("Team".to_string(), "ops".to_string()),
                ("env".into(), "prod".into()),
                ("team".into(), "web".into()),
            ],
            "verbatim, case-sensitive"
        );
    }

    #[test]
    fn a_missing_key_or_value_reads_as_empty() {
        let tags = sorted([(Some("env"), None), (None, Some("orphan"))]);
        assert_eq!(
            tags,
            [
                (String::new(), "orphan".to_string()),
                ("env".into(), String::new()),
            ]
        );
    }

    #[test]
    fn a_map_of_owned_strings_reads_too() {
        let map = std::collections::HashMap::from([
            ("b".to_string(), "2".to_string()),
            ("a".to_string(), "1".to_string()),
        ]);
        assert_eq!(
            sorted(&map),
            [("a".to_string(), "1".to_string()), ("b".into(), "2".into())]
        );
    }
}
