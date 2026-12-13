//! A text field the API may leave out, as a read keeps it: the text, or
//! empty when not returned, which a field or cell then shows as its dim `-`.
//! The one place that reads an optional string.

/// `value`, or empty when not returned.
pub(crate) fn text(value: Option<&str>) -> String {
    value.unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_reads_as_itself_and_one_not_returned_as_nothing() {
        assert_eq!(text(Some("web")), "web");
        assert_eq!(text(Some("")), "");
        assert_eq!(text(None), "");
    }
}
