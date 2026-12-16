//! Resource tags as every Tags tab shows them: owned `(key, value)` pairs,
//! sorted by key, then value. A key or value the API leaves out reads as
//! empty.

/// Pages a tags read stops after; a resource has at most a few hundred tags.
const PAGES: usize = 500;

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

/// Every tag of a ListTags-style read paged by hand, sorted. `page(token)`
/// reads one page and returns its pairs and the next token, None at the
/// last; it names `what` in its own error. A repeated token or a page past
/// the limit fails the read with an error naming `what`.
pub(crate) async fn read<F, Fut>(what: &str, page: F) -> Result<Vec<(String, String)>, String>
where
    F: FnMut(Option<String>) -> Fut,
    Fut: std::future::Future<Output = Result<(Vec<(String, String)>, Option<String>), String>>,
{
    let tags = crate::pagination::every_page(what, PAGES, String::from, page).await?;
    Ok(sorted(tags.iter().map(|(k, v)| (k, v))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_paged_read_joins_the_pages_and_sorts() {
        let tags = read("Test ListTags", |token| async move {
            Ok(match token {
                None => (vec![("b".to_string(), "2".to_string())], Some("t".into())),
                Some(_) => (vec![("a".to_string(), "1".to_string())], None),
            })
        })
        .await;
        assert_eq!(
            tags,
            Ok(vec![("a".into(), "1".into()), ("b".into(), "2".into())])
        );
    }

    #[tokio::test]
    async fn a_failed_page_or_a_repeated_token_fails_the_read() {
        let failed = read("Test ListTags", |_| async { Err("denied".to_string()) }).await;
        assert_eq!(failed, Err("denied".to_string()));
        let looped = read("Test ListTags", |_| async {
            Ok((vec![], Some("t".into())))
        })
        .await;
        assert_eq!(
            looped,
            Err("Test ListTags returned a repeated pagination token; aborting".to_string())
        );
    }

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
