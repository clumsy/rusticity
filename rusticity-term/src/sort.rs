//! Shared sort chooser: one column and one direction per table, picked in the
//! Preferences panel ("Sort by", "Sort direction"). The order is applied in
//! the table's filtered-rows function, so rendering, selection, paging,
//! expansion, copy and print all see the same order.
use crate::common::{ColumnId, SortDirection};
use crate::preferences::Preferences;
use std::cmp::Ordering;

pub(crate) mod tables;

#[derive(Clone, Copy, Debug, PartialEq, Hash)]
pub struct SortOrder {
    pub column: ColumnId,
    pub direction: SortDirection,
}

impl SortOrder {
    pub const fn new(column: ColumnId, direction: SortDirection) -> Self {
        Self { column, direction }
    }

    /// The order actually applied: the chosen column while it is visible,
    /// else the table default, so a hidden column never orders the rows.
    pub fn effective(self, default: SortOrder, visible: &[&str]) -> SortOrder {
        if visible.contains(&self.column) {
            self
        } else {
            default
        }
    }

    /// Space on a "Sort by" row: the column in effect flips direction, any
    /// other column becomes the order, ascending. `visible` decides which
    /// column is in effect, so a hidden choice starts over from the default.
    pub fn toggle(&mut self, value: &'static str, default: SortOrder, visible: &[&str]) {
        let current = self.effective(default, visible);
        *self = if current.column == value {
            SortOrder::new(value, flip(current.direction))
        } else {
            SortOrder::new(value, SortDirection::Asc)
        };
    }
}

fn flip(direction: SortDirection) -> SortDirection {
    match direction {
        SortDirection::Asc => SortDirection::Desc,
        SortDirection::Desc => SortDirection::Asc,
    }
}

/// The column chosen in Preferences for a table, if any. Every table also
/// has a fixed default order, which applies until a column is chosen and
/// whenever the chosen column is hidden; rows are always ordered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Hash)]
pub struct Choice {
    pub column: Option<ColumnId>,
    pub direction: SortDirection,
}

impl Choice {
    /// The order applied: the chosen column while it is visible, else `default`.
    pub fn order(self, default: SortOrder, visible: &[&str]) -> SortOrder {
        match self.column {
            Some(column) if visible.contains(&column) => SortOrder::new(column, self.direction),
            _ => default,
        }
    }

    /// Space on a "Sort by" row: the column in effect flips direction, any
    /// other column becomes the order, ascending.
    pub fn toggle(&mut self, value: &'static str, default: SortOrder, visible: &[&str]) {
        let mut order = self.order(default, visible);
        order.toggle(value, default, visible);
        *self = Choice {
            column: Some(order.column),
            direction: order.direction,
        };
    }

    /// Sort `rows` by the order in effect.
    pub fn apply<T>(
        self,
        rows: &mut Vec<&T>,
        default: SortOrder,
        visible: &[&str],
        cell: impl Fn(&T, ColumnId) -> String,
    ) {
        apply(rows, self.order(default, visible), cell);
    }

    /// Header name and direction of the order in effect.
    pub fn header(
        self,
        default: SortOrder,
        visible: &[&str],
        name: impl Fn(ColumnId) -> Option<String>,
    ) -> (String, SortDirection) {
        let order = self.order(default, visible);
        (name(order.column).unwrap_or_default(), order.direction)
    }
}

/// The text a table column shows for `row`; empty for an unknown column.
pub fn cell<T, C: crate::ui::table::Column<T>>(column: Option<C>, row: &T) -> String {
    column.map(|c| c.render(row).0).unwrap_or_default()
}

/// The header name of a table column; `None` for an unknown column.
pub fn name<T, C: crate::ui::table::Column<T>>(column: Option<C>) -> Option<String> {
    column.map(|c| c.name().to_string())
}

/// "Sort by" (the visible columns), marking the order in effect.
pub(crate) fn with_sort(
    prefs: Preferences,
    choices: &[(ColumnId, &'static str)],
    order: SortOrder,
) -> Preferences {
    prefs.sort_group(choices, (order.column, Some(order.direction)))
}

fn blank(text: &str) -> bool {
    let text = text.trim();
    text.is_empty() || text == "-"
}

/// Case-insensitive compare that orders digit runs by value, so `db-2`
/// sorts before `db-10` and `20 GiB` before `100 GiB`.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    // Slices, not copies: a sort compares each row many times.
    let (mut a, mut b) = (a, b);
    let digits = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    loop {
        match (a.chars().next(), b.chars().next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let ((x, rest_a), (y, rest_b)) = (a.split_at(digits(a)), b.split_at(digits(b)));
                let (xt, yt) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                let order = xt.len().cmp(&yt.len()).then_with(|| xt.cmp(yt));
                if order != Ordering::Equal {
                    return order;
                }
                (a, b) = (rest_a, rest_b);
            }
            (Some(x), Some(y)) => {
                let order = if x.is_ascii() && y.is_ascii() {
                    x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase())
                } else {
                    x.to_lowercase().cmp(y.to_lowercase())
                };
                if order != Ordering::Equal {
                    return order;
                }
                (a, b) = (&a[x.len_utf8()..], &b[y.len_utf8()..]);
            }
        }
    }
}

/// Stable sort by the text the column shows. Rows with no value ("-" or
/// empty) stay last in both directions.
pub fn apply<T>(rows: &mut Vec<&T>, order: SortOrder, cell: impl Fn(&T, ColumnId) -> String) {
    let mut keyed: Vec<(String, &T)> = rows
        .drain(..)
        .map(|row| (cell(row, order.column), row))
        .collect();
    keyed.sort_by(|(a, _), (b, _)| match (blank(a), blank(b)) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => {
            let order_ab = natural_cmp(a, b);
            match order.direction {
                SortDirection::Asc => order_ab,
                SortDirection::Desc => order_ab.reverse(),
            }
        }
    });
    rows.extend(keyed.into_iter().map(|(_, row)| row));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order_compares_numbers_by_value_and_ignores_case() {
        let mut names = vec!["db-10", "DB-2", "db-1", "alpha", "20 GiB", "100 GiB"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            ["20 GiB", "100 GiB", "alpha", "db-1", "DB-2", "db-10"]
        );
        assert_eq!(natural_cmp("a007", "a7"), Ordering::Equal);
    }

    #[test]
    fn natural_order_holds_for_digit_runs_case_and_wide_characters() {
        for (a, b, order) in [
            ("i-000123", "i-00099", Ordering::Greater),
            ("v2.10", "v2.9", Ordering::Greater),
            ("10a", "10b", Ordering::Less),
            ("10", "10a", Ordering::Less),
            ("Ä-1", "ä-2", Ordering::Less),
            ("über", "Zeta", Ordering::Greater),
            ("", "", Ordering::Equal),
            ("", "0", Ordering::Less),
            ("x", "", Ordering::Greater),
            ("ABC", "abc", Ordering::Equal),
        ] {
            assert_eq!(natural_cmp(a, b), order, "{a} vs {b}");
            assert_eq!(natural_cmp(b, a), order.reverse(), "{b} vs {a}");
        }
    }

    #[test]
    fn blanks_stay_last_in_both_directions_and_ties_keep_input_order() {
        let rows = ["b", "-", "a", "", "a"];
        for (direction, expected) in [
            (SortDirection::Asc, ["a", "a", "b", "-", ""]),
            (SortDirection::Desc, ["b", "a", "a", "-", ""]),
        ] {
            let mut sorted: Vec<&&str> = rows.iter().collect();
            apply(&mut sorted, SortOrder::new("x", direction), |r, _| {
                r.to_string()
            });
            let got: Vec<&str> = sorted.into_iter().copied().collect();
            assert_eq!(got, expected, "{direction:?}");
        }
    }

    #[test]
    fn a_hidden_column_falls_back_to_the_default_order() {
        let default = SortOrder::new("name", SortDirection::Asc);
        let chosen = SortOrder::new("size", SortDirection::Desc);
        assert_eq!(chosen.effective(default, &["name", "size"]), chosen);
        assert_eq!(chosen.effective(default, &["name"]), default);
    }

    #[test]
    fn space_picks_a_column_ascending_then_flips_it() {
        let default = SortOrder::new("name", SortDirection::Desc);
        let visible = ["name", "size"];
        let mut order = default;
        order.toggle("size", default, &visible);
        assert_eq!(order, SortOrder::new("size", SortDirection::Asc));
        order.toggle("size", default, &visible);
        assert_eq!(order, SortOrder::new("size", SortDirection::Desc));
        // The default column in effect flips too.
        let mut order = default;
        order.toggle("name", default, &visible);
        assert_eq!(order, SortOrder::new("name", SortDirection::Asc));
        // A hidden choice starts over from the default.
        let mut order = SortOrder::new("gone", SortDirection::Desc);
        order.toggle("size", default, &visible);
        assert_eq!(order, SortOrder::new("size", SortDirection::Asc));
    }

    #[test]
    fn a_choice_starts_at_the_default_and_never_clears() {
        let default = SortOrder::new("name", SortDirection::Desc);
        let visible = ["name", "size"];
        let mut choice = Choice::default();
        assert_eq!(choice.order(default, &visible), default);
        // The default column in effect flips first.
        choice.toggle("name", default, &visible);
        assert_eq!(
            choice.order(default, &visible),
            SortOrder::new("name", SortDirection::Asc)
        );
        choice.toggle("size", default, &visible);
        assert_eq!(
            choice.order(default, &visible),
            SortOrder::new("size", SortDirection::Asc)
        );
        // A hidden choice gives way to the default.
        assert_eq!(choice.order(default, &["name"]), default);
        let header = choice.header(default, &visible, |id| Some(id.to_uppercase()));
        assert_eq!(header, ("SIZE".to_string(), SortDirection::Asc));
    }
}
