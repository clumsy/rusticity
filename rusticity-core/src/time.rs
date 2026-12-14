//! A time as every list and page writes it: `2024-01-02 03:04:05 (UTC)`,
//! or empty when the API did not return one, which a field or cell then
//! shows as its dim `-`. The one place that words a time.
use aws_smithy_types::DateTime;

/// The format every list and page writes a time in.
const FORMAT: &str = "%Y-%m-%d %H:%M:%S (UTC)";

/// `2024-01-02 03:04:05 (UTC)`; empty when absent.
pub(crate) fn utc(time: Option<&DateTime>) -> String {
    time.and_then(|t| chrono::DateTime::from_timestamp(t.secs(), 0))
        .map(|t| t.format(FORMAT).to_string())
        .unwrap_or_default()
}

/// `2024-10-31 12:30:45 (UTC)` from an API text such as
/// `2024-10-31T12:30:45.000+0000` or RFC 3339; any other text as it is.
pub(crate) fn utc_text(s: &str) -> String {
    if let Ok(t) = chrono::DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.3f%z") {
        t.format(FORMAT).to_string()
    } else if let Ok(t) = chrono::DateTime::parse_from_rfc3339(s) {
        t.format(FORMAT).to_string()
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_reads_in_the_list_format_and_one_not_returned_as_nothing() {
        let time = DateTime::from_secs(1_700_000_000);
        assert_eq!(utc(Some(&time)), "2023-11-14 22:13:20 (UTC)");
        assert_eq!(utc(None), "");
    }

    #[test]
    fn a_text_time_reads_in_the_list_format_and_any_other_text_as_it_is() {
        assert_eq!(
            utc_text("2024-10-31T12:30:45.000+0000"),
            "2024-10-31 12:30:45 (UTC)"
        );
        assert_eq!(
            utc_text("2024-10-31T12:30:45Z"),
            "2024-10-31 12:30:45 (UTC)"
        );
        assert_eq!(utc_text("not a time"), "not a time");
    }
}
