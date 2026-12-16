//! One title for every table: `Functions (120)`, `Functions (3/120)` while a
//! filter hides rows, `Functions (25+)` while more remain or the read stopped
//! early, and `Functions (_)` while the rows are not read.
use crate::async_read::ReadStatus;

/// A table title: the name, then the rows shown of the rows read. `more` marks
/// a read that has more rows than it holds (`+`); a table whose read is not
/// ready shows `_` for its count.
pub(crate) fn table(
    name: &str,
    shown: usize,
    read: usize,
    more: bool,
    status: ReadStatus,
) -> String {
    let title = count(name, shown, read, more);
    if status.is_ready() {
        title
    } else {
        unread(&title)
    }
}

pub(crate) fn count(name: &str, shown: usize, read: usize, more: bool) -> String {
    let more = if more { "+" } else { "" };
    if shown < read {
        format!("{name} ({shown}/{read}{more})")
    } else {
        format!("{name} ({read}{more})")
    }
}

/// The title of a table with no fresh rows: its count, such as `(14)`,
/// `(50+)` or `(3/50)`, becomes `(_)` and the rest stays as it is, so the
/// title keeps its shape while the table reads again. A title with no count is kept.
pub(crate) fn unread(title: &str) -> String {
    let Some(open) = title.rfind('(') else {
        return title.to_string();
    };
    let Some(len) = title[open..].find(')') else {
        return title.to_string();
    };
    let count = &title[open + 1..open + len];
    // `(14)`, `(50+)`, or `(3/50+)` while a filter hides rows.
    let digits = count.trim_end_matches('+');
    let digits = match digits.split_once('/') {
        Some((shown, read)) if !shown.is_empty() && shown.chars().all(|c| c.is_ascii_digit()) => {
            read
        }
        _ => digits,
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return title.to_string();
    }
    format!("{}(_){}", &title[..open], &title[open + len + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_title(name: &str, shown: usize, read: usize, more: bool) -> String {
        table(name, shown, read, more, ReadStatus::UNTIMED)
    }

    #[test]
    fn a_filtered_title_shows_the_rows_kept_of_the_rows_read() {
        assert_eq!(count_title("Functions", 3, 120, false), "Functions (3/120)");
        assert_eq!(count_title("Functions", 3, 25, true), "Functions (3/25+)");
        assert_eq!(count_title("Functions", 0, 7, false), "Functions (0/7)");
    }

    #[test]
    fn an_unfiltered_title_shows_the_rows_read() {
        assert_eq!(count_title("Functions", 120, 120, false), "Functions (120)");
        assert_eq!(count_title("Functions", 25, 25, true), "Functions (25+)");
        assert_eq!(count_title("Functions", 0, 0, false), "Functions (0)");
    }

    #[test]
    fn a_table_not_read_shows_an_underscore() {
        assert_eq!(
            table("Functions", 3, 120, true, ReadStatus::Failed),
            "Functions (_)"
        );
        assert_eq!(
            table("Functions", 3, 120, false, ReadStatus::UNTIMED),
            "Functions (3/120)"
        );
    }

    #[test]
    fn an_unread_title_holds_the_place_of_its_count() {
        for (title, held) in [
            ("─ Clusters (0) ─", "─ Clusters (_) ─"),
            ("Resources (2+)", "Resources (_)"),
            ("Resources (2/9+)", "Resources (_)"),
            ("─ Clusters (0/3) ─", "─ Clusters (_) ─"),
            // Titles that differ from the loading label keep their words.
            (
                "─ Private repositories (14) ─",
                "─ Private repositories (_) ─",
            ),
            ("─ File Systems (0) ─", "─ File Systems (_) ─"),
            (" Resources (7) ", " Resources (_) "),
            // No count, no place: kept as it is.
            ("─ CloudTrail Events ─", "─ CloudTrail Events ─"),
            (
                "General purpose buckets (All AWS Regions)",
                "General purpose buckets (All AWS Regions)",
            ),
            ("Empty ()", "Empty ()"),
            ("Open (", "Open ("),
            ("Split (a/3)", "Split (a/3)"),
        ] {
            assert_eq!(unread(title), held, "{title}");
        }
    }
}
