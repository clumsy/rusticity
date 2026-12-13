//! A number the API may leave out, as a field or cell shows it: its digits,
//! with its unit when it has one, and empty when not returned, which a
//! field or cell then shows as its dim `-`. The one place that words a
//! count or a size.
use std::fmt::Display;

/// `3`, or empty when not returned.
pub fn count(n: Option<impl Display>) -> String {
    n.map(|n| n.to_string()).unwrap_or_default()
}

/// `100 GiB` for `unit` `GiB`, or empty when not returned.
pub fn unit(n: Option<impl Display>, unit: &str) -> String {
    n.map(|n| format!("{n} {unit}")).unwrap_or_default()
}

/// A sort key that orders counts as numbers, 9 before 10. One not returned
/// is blank, so it sorts last, as an empty cell does.
pub fn sort_key(n: Option<impl Into<i64>>) -> String {
    match n.map(Into::into) {
        Some(n) => format!("{:020}", n.max(0)),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_reads_as_digits_and_one_not_returned_as_nothing() {
        assert_eq!(count(Some(3)), "3");
        assert_eq!(count(Some(7usize)), "7");
        assert_eq!(count(None::<i32>), "");
        assert_eq!(unit(Some(100), "GiB"), "100 GiB");
        assert_eq!(unit(Some(125), "MiB/s"), "125 MiB/s");
        assert_eq!(unit(None::<i32>, "GiB"), "");
    }

    #[test]
    fn sort_keys_order_as_numbers_and_a_missing_one_is_blank() {
        assert!(sort_key(Some(9)) < sort_key(Some(10)));
        assert!(sort_key(Some(0i64)) < sort_key(Some(i64::from(i32::MAX))));
        assert_eq!(sort_key(None::<i32>), "");
    }
}
