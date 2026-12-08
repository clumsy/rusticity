//! `column:value` terms in table filters. A term keeps the rows whose
//! `column` cell holds `value` in any case, as the console property filter
//! `Column : value` reads. The column is named as its header shows it, in
//! any case; its value runs to the next term or the end, so it may hold
//! spaces. Text before the first term is the free text each table matches as
//! before, and a filter that names no column is free text, unchanged. Terms
//! and the free text hold together.
//!
//! Every table filter reads its text through [`ColumnFilter`]: the free text
//! goes to the match of the table, each term to the cells of its column, and
//! the cells mark each term in its own column only. The marks read the text
//! over the same columns as the filter, hidden ones included ([`marks`],
//! `crate::ui::table::Matches::headed`), so a term on a hidden column keeps
//! apart from the free text there too. Filters that AWS runs (CloudTrail
//! event names, Resource Explorer queries, Logs Insights) send their text as
//! typed.
use std::borrow::Cow;

/// A filter read against the columns of its table: `C` names a column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ColumnFilter<'a, C> {
    /// The text outside the terms; all of the text when it names no column.
    free: Cow<'a, str>,
    /// Each term: its column and its value in lowercase.
    terms: Vec<(C, String)>,
}

/// One char per char, so positions in the folded text are positions in the
/// text typed.
fn fold(text: &str) -> Vec<char> {
    text.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}

impl<'a, C: Clone> ColumnFilter<'a, C> {
    /// `text` as typed, read against `columns` and the header each shows.
    /// At each word start, the longest header followed by `:` starts a term.
    pub(crate) fn parse<N: AsRef<str>>(
        text: &'a str,
        columns: impl IntoIterator<Item = (C, N)>,
    ) -> Self {
        if !text.contains(':') {
            return Self::plain(text);
        }
        let names: Vec<(C, Vec<char>)> = columns
            .into_iter()
            .map(|(column, name)| (column, fold(name.as_ref())))
            .filter(|(_, name)| !name.is_empty() && !name.contains(&':'))
            .collect();
        let typed: Vec<char> = text.chars().collect();
        let folded = fold(text);
        // (where the term starts, where its value starts, its column)
        let mut starts: Vec<(usize, usize, C)> = Vec::new();
        let mut at = 0;
        while at < folded.len() {
            let word_start = at == 0 || folded[at - 1].is_whitespace();
            let named = word_start
                .then(|| {
                    names
                        .iter()
                        .filter(|(_, name)| {
                            folded[at..].starts_with(name)
                                && folded.get(at + name.len()) == Some(&':')
                        })
                        // The first of the longest, so a longer header wins
                        // and a repeated one keeps its first column.
                        .fold(None::<&(C, Vec<char>)>, |best, next| match best {
                            Some(best) if best.1.len() >= next.1.len() => Some(best),
                            _ => Some(next),
                        })
                })
                .flatten();
            match named {
                Some((column, name)) => {
                    let value = at + name.len() + 1;
                    starts.push((at, value, column.clone()));
                    at = value;
                }
                None => at += 1,
            }
        }
        if starts.is_empty() {
            return Self::plain(text);
        }
        let slice = |from: usize, to: usize| typed[from..to].iter().collect::<String>();
        let free = slice(0, starts[0].0).trim().to_string();
        let terms = starts
            .iter()
            .enumerate()
            .map(|(i, (_, value, column))| {
                let end = starts.get(i + 1).map_or(typed.len(), |next| next.0);
                (column.clone(), slice(*value, end).trim().to_lowercase())
            })
            .collect();
        Self {
            free: Cow::Owned(free),
            terms,
        }
    }

    fn plain(text: &'a str) -> Self {
        Self {
            free: Cow::Borrowed(text),
            terms: Vec::new(),
        }
    }

    /// The text for the free-text match of the table.
    pub(crate) fn free(&self) -> &str {
        &self.free
    }

    pub(crate) fn terms(&self) -> &[(C, String)] {
        &self.terms
    }

    /// Whether every term holds in the cell `cell` reads for its column. A
    /// term with no value yet holds for every row.
    pub(crate) fn holds(&self, cell: impl Fn(&C) -> String) -> bool {
        self.terms
            .iter()
            .all(|(column, value)| value.is_empty() || cell(column).to_lowercase().contains(value))
    }

    /// Keep the rows every term holds for, in their order.
    pub(crate) fn retain<T: ?Sized>(&self, rows: &mut Vec<&T>, cell: impl Fn(&T, &C) -> String) {
        if self.terms.is_empty() {
            return;
        }
        rows.retain(|row| self.holds(|column| cell(row, column)));
    }
}

/// A filter of a table whose columns render with the shared
/// [`crate::ui::table::Column`]: the column is named by its header.
pub(crate) fn of<'a, T, C>(
    text: &'a str,
    columns: impl IntoIterator<Item = C>,
) -> ColumnFilter<'a, C>
where
    C: crate::ui::table::Column<T> + Clone,
{
    ColumnFilter::parse(
        text,
        columns.into_iter().map(|column| {
            let name = column.name().into_owned();
            (column, name)
        }),
    )
}

/// The marks of `text` in a table whose filter [`of`] reads over the same
/// `columns`, every one of them, shown or hidden.
pub(crate) fn marks<T, C>(
    text: &str,
    columns: impl IntoIterator<Item = C>,
) -> crate::ui::table::Matches
where
    C: crate::ui::table::Column<T>,
{
    crate::ui::table::Matches::text(text)
        .headed(columns.into_iter().map(|column| column.name().into_owned()))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod table_tests;
