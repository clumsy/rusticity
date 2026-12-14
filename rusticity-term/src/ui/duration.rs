//! A duration the API may leave out, as every column and field writes it:
//! `1m 26s`, `500ms` under a second, and empty when not returned, which a
//! field or cell then shows as its dim `-`. With its sort key, so a column
//! sorts by time: `50s` before `4m 50s`. The one place that words a
//! duration a page reads.
use crate::common::{format_duration_millis, format_duration_seconds};

/// `1m 26s` of 86 seconds, or empty when not returned.
pub fn seconds(n: Option<i64>) -> String {
    n.map(|s| format_duration_seconds(s.clamp(0, i64::from(i32::MAX)) as i32))
        .unwrap_or_default()
}

/// `1m 26s` of 86 000 ms, `500ms` under a second, or empty when not
/// returned.
pub fn millis(n: Option<i64>) -> String {
    n.map(format_duration_millis).unwrap_or_default()
}

/// The key a duration column sorts by: the length of time, in whatever unit
/// the API gives it, so 9 sorts before 10. One not returned sorts last.
pub fn sort_key(n: Option<i64>) -> String {
    super::number::sort_key(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duration_reads_short_and_one_not_returned_as_nothing() {
        assert_eq!(seconds(Some(86)), "1m 26s");
        assert_eq!(seconds(Some(0)), "0s");
        assert_eq!(seconds(Some(-5)), "0s");
        assert_eq!(seconds(None), "");
        assert_eq!(millis(Some(500)), "500ms");
        assert_eq!(millis(Some(86_000)), "1m 26s");
        assert_eq!(millis(None), "");
    }

    #[test]
    fn durations_sort_by_time_not_by_text() {
        let mut texts = [290, 50, 3600].map(|s| (seconds(Some(s)), sort_key(Some(s))));
        texts.sort_by(|a, b| a.1.cmp(&b.1));
        let order: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(order, ["50s", "4m 50s", "1h"]);
        assert!(sort_key(None).is_empty(), "one not returned sorts last");
    }
}
