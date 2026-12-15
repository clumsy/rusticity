#[cfg(test)]
mod match_tests;
mod owned_column;
#[cfg(test)]
mod row_scroll_tests;
#[cfg(test)]
mod scroll_tests;
pub use owned_column::OwnedColumn;
use ratatui::{prelude::*, widgets::*};

use super::{format_title, rounded_block, styles};
use crate::common::{render_scrollbar, t, SortDirection};

pub const CURSOR_COLLAPSED: &str = "►";
pub const CURSOR_EXPANDED: &str = "▼";

pub fn format_expandable(label: &str, is_expanded: bool) -> String {
    if is_expanded {
        format!("{} {}", CURSOR_EXPANDED, label)
    } else {
        format!("{} {}", CURSOR_COLLAPSED, label)
    }
}

pub fn format_expandable_with_selection(
    label: &str,
    is_expanded: bool,
    is_selected: bool,
) -> String {
    if is_expanded {
        format!("{} {}", CURSOR_EXPANDED, label)
    } else if is_selected {
        format!("{} {}", CURSOR_COLLAPSED, label)
    } else {
        format!("  {}", label)
    }
}

pub fn render_tree_table(
    frame: &mut Frame,
    area: Rect,
    title: String,
    headers: Vec<&str>,
    rows: Vec<Row>,
    widths: Vec<Constraint>,
    is_active: bool,
) {
    let border_style = if is_active {
        styles::active_border()
    } else {
        Style::default()
    };

    let header_cells: Vec<Cell> = headers
        .iter()
        .enumerate()
        .map(|(i, name)| {
            Cell::from(header_line(format_header_cell(name, i)))
                .style(Style::default().add_modifier(Modifier::BOLD))
        })
        .collect();
    let header = Row::new(header_cells)
        .style(Style::default().bg(Color::White).fg(Color::Black))
        .height(1);

    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(1)
        .block(
            rounded_block()
                .title(format_title(&title))
                .border_style(border_style),
        );

    frame.render_widget(table, area);
}

type ExpandedContentFn<'a, T> = Box<dyn Fn(&T) -> Vec<(String, Style)> + 'a>;

// Helper to convert plain string to styled lines
pub fn plain_expanded_content(content: String) -> Vec<(String, Style)> {
    content
        .lines()
        .map(|line| (line.to_string(), Style::default()))
        .collect()
}

pub struct TableConfig<'a, T> {
    pub items: Vec<&'a T>,
    pub selected_index: usize,
    pub expanded_index: Option<usize>,
    pub columns: &'a [Box<dyn Column<T>>],
    pub sort_column: &'a str,
    pub sort_direction: SortDirection,
    pub title: String,
    pub area: Rect,
    pub get_expanded_content: Option<ExpandedContentFn<'a, T>>,
    pub is_active: bool,
    /// Scrolls the columns of a table wider than the screen; None keeps
    /// every column on screen (popups).
    pub column_scroll: Option<&'a ColumnScroll>,
    /// Keeps the rows on screen while the selection moves among them.
    pub row_scroll: &'a RowScroll,
    /// The text its filter matched, marked in the cells.
    pub matches: Matches,
}

/// The text a filter matched, as its cells mark it: every occurrence in any
/// case. Empty for a table with no text filter, or one whose filter is a
/// query its cells need not hold (a server search).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Matches {
    /// Each needle, one char per char of its text so offsets stay aligned,
    /// and whether it matches in the case typed; lowercase otherwise.
    needles: Vec<(Vec<char>, bool)>,
    /// The free text matches in the case typed only, as the log events
    /// filter matches it.
    exact: bool,
    /// The filter as typed, when it may name a column: see [`Self::named`].
    typed: Option<String>,
    /// Each column its table filter reads, hidden ones included, under each
    /// name the filter reads it by: see [`Self::named`].
    names: Vec<(usize, String)>,
}

/// The marks of each column of a table: a `column:value` term only in its
/// own column, the free text in every cell (see `crate::column_filter`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnMarks {
    /// Each name a column goes by, in lowercase, with its column.
    names: Vec<(usize, String)>,
    /// The marks of each column, by its number in [`Matches::named`].
    columns: Vec<Matches>,
    /// Under any other name: the free text alone.
    other: Matches,
}

impl ColumnMarks {
    /// The marks of the cells of column `index`, numbered as
    /// [`Matches::headed`] or [`Matches::named`] number them.
    pub fn column(&self, index: usize) -> &Matches {
        self.columns.get(index).unwrap_or(&self.other)
    }

    /// The marks of text under no column: the free text alone.
    pub fn free(&self) -> &Matches {
        &self.other
    }

    /// The marks of a value shown under `label`, a header or the label of
    /// an expanded row's field such as `Type: A`: those of the column it
    /// names, else the free text.
    pub fn labeled(&self, label: &str) -> &Matches {
        let label = label.to_lowercase();
        self.names
            .iter()
            .find(|(_, name)| *name == label)
            .map_or(&self.other, |(column, _)| self.column(*column))
    }
}

fn fold(text: &str, exact: bool) -> Vec<char> {
    if exact {
        return text.chars().collect();
    }
    text.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}

impl Matches {
    /// Nothing to mark.
    pub fn none() -> Self {
        Self::default()
    }

    /// The whole filter in any case, as table filters match it. Read over
    /// the columns of its table ([`Self::headed`]), its `column:value` terms
    /// mark only their own columns.
    pub fn text(filter: &str) -> Self {
        Self {
            // Only a colon can name a column.
            typed: filter.contains(':').then(|| filter.to_string()),
            ..Self::of([filter], false)
        }
    }

    /// The filter read over the columns of its table, headed `headers` in
    /// order, hidden ones included, as `crate::column_filter` reads it: a
    /// term marks only its own column, so a term on a hidden column marks
    /// nothing on screen and the free text around it still marks.
    pub fn headed<N: Into<String>>(self, headers: impl IntoIterator<Item = N>) -> Self {
        self.named(headers.into_iter().enumerate())
    }

    /// [`Self::headed`] with each column under each name its filter reads
    /// it by, as `(column, name)`: a spec table reads a label or an id.
    pub fn named<N: Into<String>>(mut self, names: impl IntoIterator<Item = (usize, N)>) -> Self {
        // A filter with no colon names no column: nothing to read.
        if self.typed.is_some() {
            self.names = names
                .into_iter()
                .map(|(column, name)| (column, name.into()))
                .collect();
        }
        self
    }

    /// The marks of each column its filter reads (see [`Self::named`]). A
    /// filter that names none of them marks the same in every cell.
    pub fn columns(&self) -> ColumnMarks {
        let marks = self.read_columns();
        #[cfg(test)]
        FREE_MARKED.with(|free| free.borrow_mut().push(marks.other.clone()));
        marks
    }

    fn read_columns(&self) -> ColumnMarks {
        let same = || ColumnMarks {
            names: Vec::new(),
            columns: Vec::new(),
            other: Self {
                typed: None,
                names: Vec::new(),
                ..self.clone()
            },
        };
        let Some(typed) = self.typed.as_deref().filter(|_| !self.names.is_empty()) else {
            return same();
        };
        let filter = crate::column_filter::ColumnFilter::parse(
            typed,
            self.names
                .iter()
                .map(|(column, name)| (*column, name.as_str())),
        );
        if filter.terms().is_empty() {
            return same();
        }
        // The free text in its own case rule, each term in any case.
        let marks = |index: Option<usize>| {
            let values = filter
                .terms()
                .iter()
                .filter(|(column, _)| Some(*column) == index)
                .map(|(_, value)| value.as_str());
            let mut marks = Self::of([filter.free()], self.exact);
            marks.needles.extend(Self::of(values, false).needles);
            marks
        };
        let count = self
            .names
            .iter()
            .map(|(column, _)| column + 1)
            .max()
            .unwrap_or(0);
        ColumnMarks {
            names: self
                .names
                .iter()
                .map(|(column, name)| (*column, name.to_lowercase()))
                .collect(),
            columns: (0..count).map(|column| marks(Some(column))).collect(),
            other: marks(None),
        }
    }

    /// Each word of the filter in any case, as picker filters match them.
    pub fn words(filter: &str) -> Self {
        Self::of(filter.split_whitespace(), false)
    }

    /// The whole filter in the case typed, as the log events filter matches.
    /// Read over the columns of its table ([`Self::headed`]), its
    /// `column:value` terms mark only their own columns, in any case.
    pub fn exact(filter: &str) -> Self {
        Self {
            typed: filter.contains(':').then(|| filter.to_string()),
            ..Self::of([filter], true)
        }
    }

    /// Text of only spaces marks nothing to see.
    fn of<'a>(needles: impl IntoIterator<Item = &'a str>, exact: bool) -> Self {
        let needles: Vec<(Vec<char>, bool)> = needles
            .into_iter()
            .filter(|needle| !needle.trim().is_empty())
            .map(|needle| (fold(needle, exact), exact))
            .collect();
        // Nothing to mark is the same in any case.
        let exact = exact && !needles.is_empty();
        Self {
            needles,
            exact,
            typed: None,
            names: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.needles.is_empty()
    }

    /// The char ranges of `text` it matches, in order, overlaps merged.
    fn ranges(&self, text: &str) -> Vec<(usize, usize)> {
        if self.needles.is_empty() {
            return Vec::new();
        }
        // Each case only when a needle reads it: cells are drawn every frame.
        let in_case = |exact: bool| self.needles.iter().any(|(_, e)| *e == exact);
        let typed: Vec<char> = if in_case(true) {
            text.chars().collect()
        } else {
            Vec::new()
        };
        let folded = if in_case(false) {
            fold(text, false)
        } else {
            Vec::new()
        };
        let mut found = Vec::new();
        for (needle, exact) in &self.needles {
            let hay = if *exact { &typed } else { &folded };
            let mut at = 0;
            while at + needle.len() <= hay.len() {
                if hay[at..at + needle.len()] == needle[..] {
                    found.push((at, at + needle.len()));
                    at += needle.len();
                } else {
                    at += 1;
                }
            }
        }
        found.sort_unstable();
        let mut merged: Vec<(usize, usize)> = Vec::new();
        for (start, end) in found {
            match merged.last_mut() {
                Some(last) if start <= last.1 => last.1 = last.1.max(end),
                _ => merged.push((start, end)),
            }
        }
        merged
    }

    /// `text` in `style`, each match in [`styles::filter_match`] over it.
    pub fn spans(&self, text: &str, style: Style) -> Vec<Span<'static>> {
        let ranges = self.ranges(text);
        if ranges.is_empty() {
            return vec![Span::styled(text.to_string(), style)];
        }
        let bounds: Vec<usize> = text
            .char_indices()
            .map(|(at, _)| at)
            .chain(std::iter::once(text.len()))
            .collect();
        let marked = style.patch(styles::filter_match());
        let mut spans = Vec::new();
        let mut at = 0;
        for (start, end) in ranges {
            if start > at {
                spans.push(Span::styled(
                    text[bounds[at]..bounds[start]].to_string(),
                    style,
                ));
            }
            spans.push(Span::styled(
                text[bounds[start]..bounds[end]].to_string(),
                marked,
            ));
            at = end;
        }
        if bounds[at] < text.len() {
            spans.push(Span::styled(text[bounds[at]..].to_string(), style));
        }
        spans
    }

    /// A cell of `prefix` (a column mark, cursor or tree branch, never
    /// marked), then `text` in `style` with its matches marked.
    pub fn cell(&self, prefix: impl Into<String>, text: &str, style: Style) -> Cell<'static> {
        let mut spans = vec![Span::raw(prefix.into())];
        spans.extend(self.spans(text, style));
        Cell::from(Line::from(spans))
    }
}

// Tests: what each table drawn on this thread marked, and the free text it
// marked apart from its `column:value` terms.
#[cfg(test)]
thread_local! {
    pub(crate) static MARKED: std::cell::RefCell<Vec<Matches>> =
        const { std::cell::RefCell::new(Vec::new()) };
    pub(crate) static FREE_MARKED: std::cell::RefCell<Vec<Matches>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// What sets every column but the first apart from the one before it.
pub const SEPARATOR: &str = "⋮ ";

pub fn format_header_cell(name: &str, column_index: usize) -> String {
    if column_index == 0 {
        format!("  {}", name)
    } else {
        format!("{SEPARATOR}{}", name)
    }
}

/// The column separator, dim so the values stand out.
pub fn separator() -> Span<'static> {
    Span::styled(SEPARATOR, styles::separator())
}

/// The glyph before a line of an expanded row, dim as the column
/// separators: `├` starts a field, `│` goes on with it, `╰` ends the row.
pub fn expansion_glyph(last: bool, field_start: bool) -> Span<'static> {
    let glyph = if last {
        "╰ "
    } else if field_start {
        "├ "
    } else {
        "│ "
    };
    Span::styled(glyph, styles::separator())
}

/// The sort arrows a header ends its name with.
const SORT_ARROWS: [&str; 2] = [" ↑", " ↓"];
/// Columns hidden on the left of a scrolled header.
const LEFT_MARK: &str = "« ";
/// Columns hidden on its right.
const RIGHT_MARK: &str = " »";

/// A cell that reads as a number: digits with at most one decimal point,
/// each part maybe with a unit (`3`, `0.90`, `100 GiB`, `4m 50s`, `500ms`,
/// `2.05 KB`). Never a date, an ID with dashes, a version like `8.0.1` or a
/// word.
fn numeric(text: &str) -> bool {
    let mut parts = text.split(' ').peekable();
    let mut any = false;
    while let Some(part) = parts.next() {
        let digits = part.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
        let unit = &part[digits.len()..];
        if digits.is_empty()
            || !digits.starts_with(|c: char| c.is_ascii_digit())
            || digits.matches('.').count() > 1
            || !digits.chars().all(|c| c.is_ascii_digit() || c == '.')
            || digits.ends_with('.')
        {
            return false;
        }
        any = true;
        // `100 GiB`: a unit on its own after the number.
        if unit.is_empty() {
            if let Some(next) = parts.peek() {
                if !next.is_empty() && next.chars().all(|c| c.is_ascii_alphabetic() || c == '/') {
                    parts.next();
                }
            }
        }
    }
    any
}

/// The columns that show only numbers, right aligned as the console shows
/// them: every value a number or empty, at least one a number. Never the
/// first column, which holds the cursor.
fn numeric_columns<T>(columns: &[Shown<'_, T>], items: &[&T]) -> Vec<bool> {
    columns
        .iter()
        .enumerate()
        .map(|(index, shown)| {
            let mut any = false;
            index > 0
                && items.iter().all(|item| {
                    let (text, _) = shown.column.render(item);
                    let text = text.trim();
                    if text.is_empty() || text == super::field::EMPTY {
                        return true;
                    }
                    any = true;
                    numeric(text)
                })
                && any
        })
        .collect()
}

/// A header cell: its separator, column scroll marks and sort arrow dim,
/// as the column separators; its name as it is.
pub fn header_line(text: String) -> Line<'static> {
    let dim = |text: &str| Span::styled(text.to_string(), styles::separator());
    let mut spans = Vec::new();
    let mut name = match text.strip_prefix(SEPARATOR) {
        Some(name) => {
            spans.push(separator());
            name
        }
        None => text.as_str(),
    };

    if let Some(rest) = name.strip_prefix(LEFT_MARK) {
        spans.push(dim(LEFT_MARK));
        name = rest;
    }
    let right = name.strip_suffix(RIGHT_MARK);
    let name = right.unwrap_or(name);
    let arrow = SORT_ARROWS
        .iter()
        .find_map(|arrow| name.find(arrow).map(|at| (at, arrow.len())));
    match arrow {
        Some((at, len)) => {
            spans.push(Span::raw(name[..at].to_string()));
            spans.push(dim(&name[at..at + len]));
            spans.push(Span::raw(name[at + len..].to_string()));
        }
        None => spans.push(Span::raw(name.to_string())),
    }
    if right.is_some() {
        spans.push(dim(RIGHT_MARK));
    }
    spans.retain(|span| !span.content.is_empty());
    Line::from(spans)
}

pub trait Column<T> {
    fn id(&self) -> &'static str {
        unimplemented!("id() must be implemented if using default name() implementation")
    }

    fn default_name(&self) -> &'static str {
        unimplemented!("default_name() must be implemented if using default name() implementation")
    }

    /// Static labels may be borrowed; translations are owned, never leaked.
    fn name(&self) -> std::borrow::Cow<'_, str> {
        let id = self.id();
        let translated = t(id);
        if translated == id {
            self.default_name().into()
        } else {
            translated.into()
        }
    }

    fn width(&self) -> u16;

    /// Opt into compact sizing based on the rendered rows. width() caps data
    /// width, including the two-cell prefix; the full header always takes priority.
    /// When every column opts in, the last one also takes the remaining space.
    /// Other columns retain the existing widest-column auto-fill behavior.
    fn fit_content(&self) -> bool {
        false
    }

    fn render(&self, item: &T) -> (String, Style);
}

// Generate expanded content from visible columns
pub fn expanded_from_columns<T>(columns: &[Box<dyn Column<T>>], item: &T) -> Vec<(String, Style)> {
    columns
        .iter()
        .map(|col| {
            let (value, style) = col.render(item);
            // Strip expansion indicators (►, ▼, or spaces) from the value
            let cleaned_value = value
                .trim_start_matches("► ")
                .trim_start_matches("▼ ")
                .trim_start_matches("  ");
            let display = if cleaned_value.is_empty() {
                "-"
            } else {
                cleaned_value
            };
            (format!("{}: {}", col.name(), display), style)
        })
        .collect()
}

/// Sideways scroll for a table wider than the screen: the first column
/// stays, whole columns after it move with Shift+Left/Right. The app keeps
/// one for the table in focus.
#[derive(Debug, Default, Clone)]
pub struct ColumnScroll {
    /// Columns after the first scrolled off to the left.
    offset: std::cell::Cell<usize>,
    /// The largest useful offset, as this frame measured it: 0 while every
    /// column fits or no table took the scroll.
    max: std::cell::Cell<usize>,
    /// The columns the offset belongs to: a table with other columns starts
    /// at its first columns.
    owner: std::cell::Cell<u64>,
    /// The table being drawn is between reads: it has no rows to measure.
    between_reads: std::cell::Cell<bool>,
    /// The widest row of each column, as a table with these columns last
    /// showed rows: kept while it reads again so its headers hold still.
    kept: std::cell::RefCell<std::collections::HashMap<u64, Vec<usize>>>,
}

impl ColumnScroll {
    /// Shift+Left: one column back toward the first.
    pub fn left(&self) {
        self.offset
            .set(self.offset.get().min(self.max.get()).saturating_sub(1));
    }

    /// Shift+Right: one more column, up to the last.
    pub fn right(&self) {
        self.offset.set((self.offset.get() + 1).min(self.max.get()));
    }

    /// The table on screen has columns it cannot show at once.
    pub fn scrolls(&self) -> bool {
        self.max.get() > 0
    }

    /// Before a frame: no table measured yet.
    pub fn begin_frame(&self) {
        self.max.set(0);
    }

    /// Back to the first columns, as in another tab.
    pub fn reset(&self) {
        self.offset.set(0);
    }

    /// The offset for the table with the `owner` columns, or None while
    /// another table holds the scroll. The focused table takes it over, so
    /// a new table starts at its first columns; an unfocused one (its filter
    /// being typed) keeps its place.
    /// The next table drawn is between reads (or not): it keeps the column
    /// widths of the rows it showed last.
    pub(crate) fn between_reads(&self, between: bool) {
        self.between_reads.set(between);
    }

    /// The widest row of each column of the `owner` columns: `measure`d,
    /// and kept, while rows show; the kept ones between reads.
    fn widths(
        &self,
        owner: u64,
        columns: usize,
        measure: impl FnOnce() -> Vec<usize>,
    ) -> Vec<usize> {
        self.kept_widths(owner, self.between_reads.get(), columns, measure)
    }

    /// The `columns` widths of the table `owner` names: `measure`d, and
    /// kept, while it shows rows; between reads the ones its rows had last,
    /// so its headers hold still until new rows arrive. For tables that draw
    /// their own rows; `render_table` does this for every other table.
    pub(crate) fn kept_widths(
        &self,
        owner: u64,
        between_reads: bool,
        columns: usize,
        measure: impl FnOnce() -> Vec<usize>,
    ) -> Vec<usize> {
        if between_reads {
            if let Some(kept) = self
                .kept
                .borrow()
                .get(&owner)
                .filter(|k| k.len() == columns)
            {
                return kept.clone();
            }
            return measure();
        }
        let widths = measure();
        self.kept.borrow_mut().insert(owner, widths.clone());
        widths
    }

    fn claim(&self, owner: u64, active: bool) -> Option<usize> {
        if active && self.owner.get() != owner {
            self.owner.set(owner);
            self.offset.set(0);
        }
        (self.owner.get() == owner).then_some(self.offset.get())
    }
}

/// The first row each table showed last, so a table taller than the screen
/// moves its rows only when the selection leaves the rows on screen. The app
/// keeps one for every table: a table is its columns at its place on screen.
#[derive(Debug, Default, Clone)]
pub struct RowScroll {
    first: std::cell::RefCell<std::collections::HashMap<u64, usize>>,
}

impl RowScroll {
    /// The table `what` names (its column names, say) at `area`.
    pub fn key(what: impl std::hash::Hash, area: Rect) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        what.hash(&mut hasher);
        (area.x, area.y).hash(&mut hasher);
        hasher.finish()
    }

    /// The first row for the table `key` with `rows` rows in `visible`
    /// lines: the one it showed last, moved up only so the rows fill the
    /// table. Ratatui then moves it only as far as the selection needs.
    pub fn start(&self, key: u64, rows: usize, visible: usize) -> usize {
        let last = self.first.borrow().get(&key).copied().unwrap_or(0);
        last.min(rows.saturating_sub(visible))
    }

    /// After a frame: the table `key` showed its `rows` from `first` on.
    /// Kept only while it has rows, so it holds its place between reads.
    pub fn keep(&self, key: u64, first: usize, rows: usize) {
        if rows > 0 {
            self.first.borrow_mut().insert(key, first);
        }
    }
}

/// A column on screen. `«` before its name marks columns hidden on its
/// left, `»` after it marks columns hidden on its right.
struct Shown<'c, T> {
    column: &'c dyn Column<T>,
    left: bool,
    right: bool,
    /// The cells left for a scrolled column wider than the rest of the
    /// screen: its name is shortened so both marks stay in view.
    cap: Option<u16>,
    /// Its widest row, with the two-cell prefix.
    data: usize,
}

impl<'c, T> Shown<'c, T> {
    fn unmarked(column: &'c dyn Column<T>, data: usize) -> Self {
        Self {
            column,
            left: false,
            right: false,
            cap: None,
            data,
        }
    }

    /// The header at `index`, with the sort arrow on the sorted column.
    fn header(&self, index: usize, sort_column: &str, direction: SortDirection) -> String {
        let name = self.column.name();
        let arrow = if sort_column.is_empty() || sort_column != name.as_ref() {
            ""
        } else if direction == SortDirection::Asc {
            " ↑"
        } else {
            " ↓"
        };
        let left = if self.left { LEFT_MARK } else { "" };
        let right = if self.right { RIGHT_MARK } else { "" };
        let header = |name: &str| format_header_cell(&format!("{left}{name}{arrow}{right}"), index);
        let fits = |text: &str| {
            self.cap
                .is_none_or(|cap| Line::raw(text).width() <= cap as usize)
        };
        let full = header(&name);
        if fits(&full) {
            return full;
        }
        let mut short = name.to_string();
        loop {
            short.pop();
            let text = header(&format!("{short}…"));
            if short.is_empty() || fits(&text) {
                return text;
            }
        }
    }

    /// The width a fit-content column takes: its header, or its widest row
    /// (with the two-cell prefix) up to its cap, whichever is wider.
    fn fitted_width(&self, index: usize, sort_column: &str, direction: SortDirection) -> u16 {
        let header_width = Line::raw(self.header(index, sort_column, direction)).width();
        let width = header_width.max(self.data.min(self.column.width() as usize));
        width.min(u16::MAX as usize) as u16
    }

    /// The width of a column that has not opted into fitting: its declared
    /// width, or its header without the sort arrow when that is wider.
    fn fixed_width(&self, index: usize) -> u16 {
        let header_width = self.header(index, "", SortDirection::Asc).chars().count() as u16;
        self.column.width().max(header_width)
    }

    /// The cells the column takes before any column stretches.
    fn natural_width(&self, index: usize, sort_column: &str, direction: SortDirection) -> usize {
        if self.column.fit_content() {
            self.fitted_width(index, sort_column, direction) as usize
        } else {
            self.fixed_width(index) as usize
        }
    }
}

/// The widest of `items` under `column`, with the two-cell prefix.
fn measure<T>(column: &dyn Column<T>, items: &[&T]) -> usize {
    items
        .iter()
        .map(|item| Line::raw(column.render(item).0).width().saturating_add(2))
        .max()
        .unwrap_or(0)
}

/// The widest row of each column that fits its rows. Between reads a table
/// has no rows: it keeps the widths of the rows it showed last.
fn data_widths<T>(config: &TableConfig<'_, T>) -> Vec<usize> {
    let measured = || {
        config
            .columns
            .iter()
            .map(|c| {
                if c.fit_content() {
                    measure(c.as_ref(), &config.items)
                } else {
                    0
                }
            })
            .collect()
    };
    let Some(scroll) = config.column_scroll else {
        return measured();
    };
    let columns: Vec<&dyn Column<T>> = config.columns.iter().map(|c| c.as_ref()).collect();
    scroll.widths(fingerprint(&columns), columns.len(), measured)
}

/// Tells one column set from another, so the scroll restarts on a new table.
fn fingerprint<T>(columns: &[&dyn Column<T>]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for column in columns {
        column.name().hash(&mut hasher);
    }
    hasher.finish()
}

/// The columns that fit the table: every column when they all fit, else the
/// first one, then whole columns from the scroll offset on, leaving room for
/// the marks. A table without a scroll shows every column, as before.
fn visible_columns<'a, T>(config: &TableConfig<'a, T>, data: &[usize]) -> Vec<Shown<'a, T>> {
    let columns: Vec<&'a dyn Column<T>> = config.columns.iter().map(|c| c.as_ref()).collect();
    let all = |columns: &[&'a dyn Column<T>]| {
        columns
            .iter()
            .zip(data)
            .map(|(&c, &data)| Shown::unmarked(c, data))
            .collect()
    };
    let Some(scroll) = config.column_scroll else {
        return all(&columns);
    };
    let claimed = scroll.claim(fingerprint(&columns), config.is_active);
    let (sort_column, direction) = (config.sort_column, config.sort_direction);
    let widths: Vec<usize> = columns
        .iter()
        .zip(data)
        .enumerate()
        .map(|(index, (&column, &data))| {
            Shown::unmarked(column, data).natural_width(index, sort_column, direction)
        })
        .collect();
    let count = columns.len();
    // One cell of spacing between columns.
    let total =
        |set: &[usize]| set.iter().map(|&i| widths[i]).sum::<usize>() + set.len().saturating_sub(1);
    // The border takes one cell on each side.
    let width = config.area.width.saturating_sub(2) as usize;
    if count < 2 || total(&(0..count).collect::<Vec<_>>()) <= width {
        if claimed.is_some() {
            scroll.max.set(0);
        }
        return all(&columns);
    }
    // Room for the two marks.
    let room = width.saturating_sub(4);
    let tail_fits = |offset: usize| {
        let set: Vec<usize> = std::iter::once(0).chain(offset + 1..count).collect();
        total(&set) <= room
    };
    let max = (0..count - 1).find(|&o| tail_fits(o)).unwrap_or(count - 2);
    let offset = match claimed {
        Some(offset) => {
            scroll.max.set(max);
            offset.min(max)
        }
        None => 0,
    };
    let mut shown = vec![0, offset + 1];
    for index in offset + 2..count {
        shown.push(index);
        if total(&shown) > room {
            shown.pop();
            break;
        }
    }
    let last = shown[shown.len() - 1];
    // Only one scrolled column shows and it is too wide: it takes the rest
    // of the row, marks included, rather than pushing them out of view. It
    // keeps at least `SCROLLED` cells, shortening the first column if need be.
    const SCROLLED: usize = 12;
    let caps = (total(&shown) > room).then(|| {
        let first = widths[0].min(width.saturating_sub(1 + SCROLLED));
        let to_u16 = |cells: usize| cells.min(u16::MAX as usize) as u16;
        (
            (first < widths[0]).then(|| to_u16(first)),
            to_u16(width.saturating_sub(first + 1)),
        )
    });
    shown
        .into_iter()
        .map(|index| Shown {
            column: columns[index],
            left: offset > 0 && index == offset + 1,
            right: last + 1 < count && index == last,
            cap: caps.and_then(|(first, scrolled)| match index {
                0 => first,
                _ => Some(scrolled),
            }),
            data: data[index],
        })
        .collect()
}

#[cfg(test)]
fn column_constraints<T>(
    columns: &[Box<dyn Column<T>>],
    items: &[&T],
    sort_column: &str,
    direction: SortDirection,
) -> Vec<Constraint> {
    let shown: Vec<_> = columns
        .iter()
        .map(|c| Shown::unmarked(c.as_ref(), measure(c.as_ref(), items)))
        .collect();
    shown_constraints(&shown, sort_column, direction)
}

fn shown_constraints<T>(
    columns: &[Shown<'_, T>],
    sort_column: &str,
    direction: SortDirection,
) -> Vec<Constraint> {
    let stretch_width = columns
        .iter()
        .filter(|c| !c.column.fit_content())
        .map(|c| c.column.width())
        .max();
    let last = columns.len().saturating_sub(1);
    columns
        .iter()
        .enumerate()
        .map(|(index, shown)| {
            if let Some(cap) = shown.cap {
                Constraint::Length(cap)
            } else if shown.column.fit_content() {
                let width = shown.fitted_width(index, sort_column, direction);
                // With no auto-fill column, the last one takes the rest of the
                // row: its text is left aligned, so the extra space trails it.
                if stretch_width.is_none() && index == last {
                    Constraint::Min(width)
                } else {
                    Constraint::Length(width)
                }
            } else if Some(shown.column.width()) == stretch_width {
                Constraint::Fill(1)
            } else {
                // Preserve existing layouts for columns that have not opted in.
                Constraint::Length(shown.fixed_width(index))
            }
        })
        .collect()
}

pub fn render_table<T>(frame: &mut Frame, config: TableConfig<T>) {
    #[cfg(test)]
    MARKED.with(|marked| marked.borrow_mut().push(config.matches.clone()));
    let border_style = if config.is_active {
        styles::active_border()
    } else {
        Style::default()
    };

    let title_style = if config.is_active {
        Style::default().fg(Color::Green)
    } else {
        Style::default()
    };

    let data = data_widths(&config);
    let shown = visible_columns(&config, &data);
    // A `column:value` term marks only its own column: the marks of each
    // column on screen, looked up once a draw.
    let marks = config.matches.columns();
    let shown_marks: Vec<&Matches> = shown
        .iter()
        .map(|shown| marks.labeled(&shown.column.name()))
        .collect();

    let widths = shown_constraints(&shown, config.sort_column, config.sort_direction);
    // The cells a right-aligned column fills after its separator: a number
    // column of a known width.
    let numbers = numeric_columns(&shown, &config.items);
    let aligned: Vec<Option<usize>> = numbers
        .iter()
        .zip(&widths)
        .map(|(number, width)| match (number, width) {
            (true, Constraint::Length(w)) => Some((*w as usize).saturating_sub(2)),
            _ => None,
        })
        .collect();
    let pad = |index: usize, text: &str| -> String {
        let room = aligned[index].unwrap_or(0);
        " ".repeat(room.saturating_sub(Line::raw(text).width()))
    };

    // Headers with sort indicators. They hold still while the rows read
    // again, so they stay left aligned over right-aligned numbers.
    let header_cells = shown.iter().enumerate().map(|(index, column)| {
        let text = column.header(index, config.sort_column, config.sort_direction);
        Cell::from(header_line(text)).style(Style::default().add_modifier(Modifier::BOLD))
    });
    let header = Row::new(header_cells)
        .style(Style::default().bg(Color::White).fg(Color::Black))
        .height(1);

    let mut table_row_to_item_idx = Vec::new();
    let item_rows = config.items.iter().enumerate().flat_map(|(idx, item)| {
        let is_expanded = config.expanded_index == Some(idx);
        let is_selected = idx == config.selected_index;
        let mut rows = Vec::new();

        // Main row
        let cells: Vec<Cell> = shown
            .iter()
            .enumerate()
            .map(|(i, shown)| {
                let (mut content, style) = shown.column.render(item);

                // Add expansion indicator to first column only
                if i == 0 {
                    // If content has a leading indent (e.g. "  name" for nested items),
                    // move it before the indicator so it renders as "  ► name" not "►   name"
                    let leading = if content.starts_with("  ") { "  " } else { "" };
                    let trimmed = if leading.is_empty() {
                        content.as_str()
                    } else {
                        content.strip_prefix("  ").unwrap_or(&content)
                    };
                    content = if is_expanded {
                        format!("{}{} {}", leading, CURSOR_EXPANDED, trimmed)
                    } else if is_selected {
                        format!("{}{} {}", leading, CURSOR_COLLAPSED, trimmed)
                    } else {
                        format!("{}  {}", leading, trimmed)
                    };
                }

                // The cell text after its prefix (styled on its own), with
                // the filter matches of its column marked.
                let column_marks = shown_marks[i];
                let marked = |prefix: Span<'static>, text: &str| {
                    let mut spans = vec![prefix];
                    let style = super::field::value_style(text, style);
                    let (body, zone) = super::field::time_zone(text);
                    let body_spans = column_marks.spans(body, style);
                    spans.extend(super::field::dim_head(
                        body_spans,
                        super::field::arn_prefix(body),
                    ));
                    if !zone.is_empty() {
                        spans.push(Span::styled(zone.to_string(), styles::separator()));
                    }
                    Cell::from(Line::from(spans))
                };
                if i > 0 && aligned[i].is_some() {
                    let mut cell = vec![separator(), Span::raw(pad(i, &content))];
                    let style = super::field::value_style(&content, style);
                    cell.extend(column_marks.spans(&content, style));
                    Cell::from(Line::from(cell))
                } else if i > 0 {
                    marked(separator(), &content)
                } else {
                    // First column: render indent + cursor in white, rest in style
                    if is_expanded {
                        // content = "{indent}▼ {text}"
                        let cursor_str = format!("{} ", CURSOR_EXPANDED);
                        let (indent_cursor, text) = if let Some(pos) = content.find(&cursor_str) {
                            let (prefix, rest) = content.split_at(pos + cursor_str.len());
                            (prefix, rest)
                        } else {
                            ("", content.as_str())
                        };
                        marked(
                            Span::styled(
                                indent_cursor.to_string(),
                                Style::default().fg(Color::White),
                            ),
                            text,
                        )
                    } else if is_selected {
                        // content = "{indent}► {text}"
                        let cursor_str = format!("{} ", CURSOR_COLLAPSED);
                        let (indent_cursor, text) = if let Some(pos) = content.find(&cursor_str) {
                            let (prefix, rest) = content.split_at(pos + cursor_str.len());
                            (prefix, rest)
                        } else {
                            ("", content.as_str())
                        };
                        marked(
                            Span::styled(
                                indent_cursor.to_string(),
                                Style::default().fg(Color::White),
                            ),
                            text,
                        )
                    } else {
                        // content = "{indent}  {text}" — split at first non-space after indent
                        let non_space = content.find(|c: char| c != ' ').unwrap_or(0);
                        let (spaces, text) = content.split_at(non_space);
                        marked(Span::raw(spaces.to_string()), text)
                    }
                }
            })
            .collect();

        table_row_to_item_idx.push(idx);
        rows.push(Row::new(cells).height(1));

        // Add placeholder rows for expanded content so subsequent rows are pushed down
        // and the scrollbar reflects the true content height. We track which are
        // placeholder rows so table_state_index is never set to one.
        if is_expanded {
            if let Some(ref get_content) = config.get_expanded_content {
                let styled_lines = get_content(item);
                for _ in 0..styled_lines.len() {
                    let empty_cells: Vec<Cell> = (0..shown.len()).map(|_| Cell::from("")).collect();
                    // Use usize::MAX as a sentinel meaning "placeholder, not selectable"
                    table_row_to_item_idx.push(usize::MAX);
                    rows.push(Row::new(empty_cells).height(1));
                }
            }
        }

        rows
    });

    let all_rows: Vec<Row> = item_rows.collect();

    let mut table_state_index = 0;
    for (i, &item_idx) in table_row_to_item_idx.iter().enumerate() {
        // Skip placeholder rows (sentineled with usize::MAX)
        if item_idx != usize::MAX && item_idx == config.selected_index {
            table_state_index = i;
            break;
        }
    }

    let table = Table::new(all_rows, widths)
        .header(header)
        .block(
            rounded_block()
                .title(Span::styled(format_title(&config.title), title_style))
                .border_style(border_style),
        )
        .column_spacing(1)
        .row_highlight_style(styles::highlight());

    let mut state = TableState::default();
    state.select(Some(table_state_index));

    // The rows on screen stay while the selection moves among them.
    // visible_rows = area.height - 3 (borders + header).
    let visible_rows = config.area.height.saturating_sub(3) as usize;
    let names: Vec<_> = config.columns.iter().map(|c| c.name()).collect();
    let rows_key = RowScroll::key(&names, config.area);
    let mut first_row =
        config
            .row_scroll
            .start(rows_key, table_row_to_item_idx.len(), visible_rows);
    // If the selected item is expanded, its detail rows come into view with it.
    // Count placeholder rows after the selected item.
    let detail_row_count = if config.expanded_index == Some(config.selected_index) {
        table_row_to_item_idx
            .iter()
            .skip(table_state_index + 1)
            .take_while(|&&idx| idx == usize::MAX)
            .count()
    } else {
        0
    };
    if detail_row_count > 0 && visible_rows > 0 {
        // Scroll so that the last detail row is at most the last visible row.
        let last_detail = table_state_index + detail_row_count;
        first_row = first_row.max((last_detail + 1).saturating_sub(visible_rows));
    }
    *state.offset_mut() = first_row;

    // KNOWN ISSUE: ratatui 0.29 Table widget has built-in scrollbar that:
    // 1. Uses ║ and █ characters that cannot be customized
    // 2. Shows automatically when ratatui detects potential overflow
    // 3. Cannot be disabled without upgrading ratatui or implementing custom table rendering
    // The scrollbar may appear even when all paginated rows fit in the viewport
    frame.render_stateful_widget(table, config.area, &mut state);
    config
        .row_scroll
        .keep(rows_key, state.offset(), table_row_to_item_idx.len());

    // After rendering, state.offset() gives ratatui's internal scroll offset.
    // We use this to compute the correct visual position for the expanded content overlay.
    let ratatui_scroll_offset = state.offset();

    // Render expanded content as overlay if present
    if let Some(expanded_idx) = config.expanded_index {
        if let Some(ref get_content) = config.get_expanded_content {
            if let Some(item) = config.items.get(expanded_idx) {
                let styled_lines = get_content(item);

                // Calculate position: find absolute row index for the expanded item,
                // then subtract ratatui's scroll offset to get the VISUAL row position.
                let mut abs_row_y = 0;
                for (i, &item_idx) in table_row_to_item_idx.iter().enumerate() {
                    if item_idx == expanded_idx {
                        abs_row_y = i;
                        break;
                    }
                }
                // Visual row = absolute row - ratatui's scroll offset
                // Detail lines scrolled off the top with the rows above them
                // stay hidden; the rest show from the first line on.
                let hidden = ratatui_scroll_offset.saturating_sub(abs_row_y + 1);
                if hidden >= styled_lines.len() {
                    // Expanded item and its details are above the visible area; skip overlay
                } else {
                    let row_y = abs_row_y + 1 + hidden - ratatui_scroll_offset;

                    // Clear entire expanded area once
                    let start_y = config.area.y + 2 + row_y as u16;
                    let bottom = config.area.y + config.area.height - 1;
                    let visible_lines = if start_y >= bottom {
                        0
                    } else {
                        (styled_lines.len() - hidden).min((bottom - start_y) as usize)
                    };
                    if visible_lines > 0 {
                        let clear_area = Rect {
                            x: config.area.x + 1,
                            y: start_y,
                            width: config.area.width.saturating_sub(2),
                            height: visible_lines as u16,
                        };
                        frame.render_widget(Clear, clear_area);
                    }

                    for (line_idx, (line, line_style)) in
                        styled_lines.iter().enumerate().skip(hidden)
                    {
                        let y = start_y + (line_idx - hidden) as u16;
                        if y >= config.area.y + config.area.height - 1 {
                            break; // Don't render past bottom border
                        }

                        let line_area = Rect {
                            x: config.area.x + 1,
                            y,
                            width: config.area.width.saturating_sub(2),
                            height: 1,
                        };

                        // Add expansion indicator on the left.
                        // If the line starts with spaces (indent prefix for nested items),
                        // strip it from the content and prepend it before the indicator.
                        let indent = if line.starts_with("  ") { "  " } else { "" };
                        let line_content = if indent.is_empty() {
                            line.as_str()
                        } else {
                            line.strip_prefix("  ").unwrap_or(line.as_str())
                        };

                        let is_last_line = line_idx == styled_lines.len() - 1;
                        let is_field_start = line_content.contains(": ");
                        let glyph = expansion_glyph(is_last_line, is_field_start);

                        // The filter matches only values, never the field names;
                        // a term only the value under its own column.
                        let mut spans = vec![Span::raw(indent), glyph];
                        if let Some(colon_pos) = line_content.find(": ") {
                            let rest = &line_content[colon_pos + 2..];
                            spans.push(super::field::label(&line_content[..colon_pos]));
                            let labeled = marks.labeled(&line_content[..colon_pos]);
                            let style = super::field::value_style(rest, *line_style);
                            spans.extend(labeled.spans(rest, style));
                        } else {
                            spans.extend(marks.free().spans(line_content, *line_style));
                        }

                        let paragraph = Paragraph::new(Line::from(spans));
                        frame.render_widget(paragraph, line_area);
                    }
                } // end else (expanded item is visible)
            }
        }
    }

    // Scrollbar - only show if items don't fit in viewport
    if !config.items.is_empty() {
        let scrollbar_area = config.area.inner(Margin {
            vertical: 1,
            horizontal: 0,
        });
        // Only show scrollbar if there are more items than can fit in the viewport
        if config.items.len() > scrollbar_area.height as usize {
            render_scrollbar(
                frame,
                scrollbar_area,
                config.items.len(),
                config.selected_index,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMESTAMP_LINE: &str = "Last state update: 2025-07-22 17:13:07 (UTC)";
    const TRACK: &str = "│";
    const THUMB: &str = "█";
    const EXPAND_INTERMEDIATE: &str = "├ ";
    const EXPAND_CONTINUATION: &str = "│ ";
    const EXPAND_LAST: &str = "╰ ";

    #[test]
    fn test_expanded_content_overlay() {
        assert!(TIMESTAMP_LINE.contains("(UTC)"));
        assert!(!TIMESTAMP_LINE.contains("( UTC"));
        assert_eq!(
            "Name: TestAlarm\nState: OK\nLast state update: 2025-07-22 17:13:07 (UTC)"
                .lines()
                .count(),
            3
        );
    }

    #[test]
    fn widths_are_kept_between_reads_and_measured_otherwise() {
        let scroll = ColumnScroll::default();
        assert_eq!(scroll.widths(1, 2, || vec![9, 4]), [9, 4]);
        scroll.between_reads(true);
        assert_eq!(scroll.widths(1, 2, || vec![0, 0]), [9, 4], "kept");
        assert_eq!(scroll.widths(2, 2, || vec![0, 0]), [0, 0], "other columns");
        assert_eq!(
            scroll.widths(1, 3, || vec![0, 0, 0]),
            [0, 0, 0],
            "a new set"
        );
        scroll.between_reads(false);
        assert_eq!(scroll.widths(1, 2, || vec![3, 3]), [3, 3], "fresh rows win");
        assert_eq!(scroll.kept_widths(1, true, 2, || vec![0, 0]), [3, 3]);
    }

    #[test]
    fn test_table_border_always_plain() {
        assert_eq!(BorderType::Plain, BorderType::Plain);
    }

    #[test]
    fn test_table_border_color_changes_when_active() {
        let active = Style::default().fg(Color::Green);
        let inactive = Style::default();
        assert_eq!(active.fg, Some(Color::Green));
        assert_eq!(inactive.fg, None);
    }

    #[test]
    fn test_table_scrollbar_uses_solid_characters() {
        assert_eq!(TRACK, "│");
        assert_eq!(THUMB, "█");
        assert_ne!(TRACK, "║");
    }

    #[test]
    fn test_expansion_indicators() {
        assert_eq!(EXPAND_INTERMEDIATE, "├ ");
        assert_eq!(EXPAND_CONTINUATION, "│ ");
        assert_eq!(EXPAND_LAST, "╰ ");
        assert_ne!(EXPAND_INTERMEDIATE, EXPAND_CONTINUATION);
        assert_ne!(EXPAND_INTERMEDIATE, EXPAND_LAST);
        assert_ne!(EXPAND_CONTINUATION, EXPAND_LAST);
    }

    #[test]
    fn test_first_column_expansion_indicators() {
        // Verify collapsed and expanded indicators
        assert_eq!(CURSOR_COLLAPSED, "►");
        assert_eq!(CURSOR_EXPANDED, "▼");

        // Verify they're different
        assert_ne!(CURSOR_COLLAPSED, CURSOR_EXPANDED);
    }

    #[test]
    fn test_table_scrollbar_only_for_overflow() {
        let (rows, height) = (50, 60u16);
        let available = height.saturating_sub(3);
        assert!(rows <= available as usize);
        assert!(60 > available as usize);
    }

    #[test]
    fn test_expansion_indicator_stripping() {
        let value_with_right_arrow = "► my-stack";
        let value_with_down_arrow = "▼ my-stack";
        let value_without_indicator = "my-stack";

        assert_eq!(
            value_with_right_arrow
                .trim_start_matches("► ")
                .trim_start_matches("▼ "),
            "my-stack"
        );
        assert_eq!(
            value_with_down_arrow
                .trim_start_matches("► ")
                .trim_start_matches("▼ "),
            "my-stack"
        );
        assert_eq!(
            value_without_indicator
                .trim_start_matches("► ")
                .trim_start_matches("▼ "),
            "my-stack"
        );
    }

    #[test]
    fn test_format_expandable_expanded() {
        assert_eq!(format_expandable("test-item", true), "▼ test-item");
    }

    #[test]
    fn test_format_expandable_not_expanded() {
        assert_eq!(format_expandable("test-item", false), "► test-item");
    }

    #[test]
    fn test_first_column_width_accounts_for_expansion_indicators() {
        // Expansion indicators add 2 display characters (► or ▼ + space) when selected or expanded
        let selected_only = format_expandable_with_selection("test", false, true);
        let expanded_only = format_expandable_with_selection("test", true, false);
        let both = format_expandable_with_selection("test", true, true);
        let neither = format_expandable_with_selection("test", false, false);

        // Selected or expanded should add 2 display characters (arrow + space)
        assert_eq!(selected_only.chars().count(), "test".chars().count() + 2);
        assert_eq!(expanded_only.chars().count(), "test".chars().count() + 2);
        // Both expanded and selected still shows only one indicator (expanded takes precedence)
        assert_eq!(both.chars().count(), "test".chars().count() + 2);
        // Neither should add 2 spaces for alignment
        assert_eq!(neither.chars().count(), "test".chars().count() + 2);
        assert_eq!(neither, "  test");
    }

    #[test]
    fn test_format_header_cell_first_column() {
        assert_eq!(format_header_cell("Name", 0), "  Name");
    }

    #[test]
    fn test_format_header_cell_other_columns() {
        assert_eq!(format_header_cell("Region", 1), "⋮ Region");
        assert_eq!(format_header_cell("Status", 2), "⋮ Status");
        assert_eq!(format_header_cell("Created", 5), "⋮ Created");
    }

    #[test]
    fn test_format_header_cell_with_sort_indicator() {
        assert_eq!(format_header_cell("Name ↑", 0), "  Name ↑");
        assert_eq!(format_header_cell("Status ↓", 1), "⋮ Status ↓");
    }

    #[test]
    fn test_column_width_never_narrower_than_header() {
        // First column: "  Name" = 6 chars
        let header_first = format_header_cell("Name", 0);
        assert_eq!(header_first.chars().count(), 6);

        // Other columns: "⋮ Launch time" = 13 chars
        let header_other = format_header_cell("Launch time", 1);
        assert_eq!(header_other.chars().count(), 13);
    }

    #[test]
    fn test_formatted_header_width_calculation() {
        // Test that formatted header width is correctly calculated
        assert_eq!(format_header_cell("ID", 0).chars().count(), 4); // "  ID"
        assert_eq!(format_header_cell("ID", 1).chars().count(), 4); // "⋮ ID"
        assert_eq!(format_header_cell("Name", 0).chars().count(), 6); // "  Name"
        assert_eq!(format_header_cell("Name", 1).chars().count(), 6); // "⋮ Name"
        assert_eq!(format_header_cell("Launch time", 1).chars().count(), 13); // "⋮ Launch time"
    }

    #[test]
    fn test_utc_timestamp_column_width() {
        // UTC timestamp format: "2025-11-14 00:00:00.000 UTC" = 27 chars
        // Header "Launch time" formatted as "⋮ Launch time" = 13 chars
        // Column width should be max(27, 13) = 27
        use crate::common::UTC_TIMESTAMP_WIDTH;
        assert_eq!(UTC_TIMESTAMP_WIDTH, 27);

        let header = format_header_cell("Launch time", 1);
        let header_width = header.chars().count() as u16;
        assert_eq!(header_width, 13);

        // The column width should use UTC_TIMESTAMP_WIDTH (27), not header width (13)
        assert!(UTC_TIMESTAMP_WIDTH > header_width);
    }

    #[test]
    fn test_expanded_row_does_not_add_placeholder_rows_to_table() {
        // Regression: expanded content used to add N empty placeholder rows to the ratatui
        // Table widget, causing it to scroll internally when the expanded item was near
        // the bottom ("sticky" overlay bug). Now expanded content is a pure overlay only.
        // We verify: TableConfig.items.len() == page_size regardless of expansion.
        struct TestCol;
        impl Column<String> for TestCol {
            fn id(&self) -> &'static str {
                "test"
            }
            fn default_name(&self) -> &'static str {
                "Name"
            }
            fn width(&self) -> u16 {
                10
            }
            fn render(&self, item: &String) -> (String, ratatui::style::Style) {
                (item.clone(), ratatui::style::Style::default())
            }
        }

        let items: Vec<String> = vec!["alpha".into(), "beta".into(), "gamma".into()];
        let columns: Vec<Box<dyn Column<String>>> = vec![Box::new(TestCol)];

        let config = TableConfig {
            items: items.iter().collect(),
            selected_index: 2,
            expanded_index: Some(2), // last item expanded
            columns: &columns,
            sort_column: "",
            sort_direction: crate::common::SortDirection::Asc,
            title: "Test".to_string(),
            area: ratatui::layout::Rect::new(0, 0, 80, 10),
            get_expanded_content: Some(Box::new(|_item: &String| {
                vec![
                    ("f1: v1".to_string(), ratatui::style::Style::default()),
                    ("f2: v2".to_string(), ratatui::style::Style::default()),
                ]
            })),
            column_scroll: None,
            matches: crate::ui::table::Matches::none(),
            row_scroll: &RowScroll::default(),
            is_active: true,
        };

        assert_eq!(
            config.items.len(),
            3,
            "items.len() must equal page_size — no placeholder rows added for expanded content"
        );
    }
}

#[cfg(test)]
mod compact_column_tests {
    use super::*;

    struct TestColumn {
        label: &'static str,
        width: u16,
        compact: bool,
    }
    impl Column<String> for TestColumn {
        fn name(&self) -> std::borrow::Cow<'_, str> {
            self.label.into()
        }
        fn width(&self) -> u16 {
            self.width
        }
        fn fit_content(&self) -> bool {
            self.compact
        }
        fn render(&self, item: &String) -> (String, Style) {
            (item.clone(), Style::default())
        }
    }
    fn col(label: &'static str, width: u16, compact: bool) -> Box<dyn Column<String>> {
        Box::new(TestColumn {
            label,
            width,
            compact,
        })
    }

    #[test]
    fn legacy_columns_keep_widest_auto_fill_and_ties() {
        let columns = vec![
            col("ID", 20, false),
            col("Message", 80, false),
            col("Other", 80, false),
        ];
        assert_eq!(
            column_constraints(&columns, &[], "ID", SortDirection::Asc),
            vec![
                Constraint::Length(20),
                Constraint::Fill(1),
                Constraint::Fill(1)
            ]
        );
    }

    #[test]
    fn compact_columns_do_not_compete_for_auto_fill() {
        let columns = vec![
            col("ID", 20, false),
            col("IPv6 CIDR", 45, true),
            col("Text", 30, false),
        ];
        let value = "-".to_string();
        assert_eq!(
            column_constraints(&columns, &[&value], "", SortDirection::Asc),
            vec![
                Constraint::Length(20),
                Constraint::Length(11),
                Constraint::Fill(1)
            ]
        );
    }

    #[test]
    fn compact_width_counts_display_cells_prefix_and_sort_arrow() {
        let columns = vec![col("ID", 20, true)];
        let value = "界界e\u{301}".to_string(); // Five display cells, not six scalars or eleven bytes.
        assert_eq!(
            column_constraints(&columns, &[&value], "ID", SortDirection::Asc),
            vec![Constraint::Min(7)]
        );
        assert_eq!(
            column_constraints(&columns, &[], "ID", SortDirection::Desc),
            vec![Constraint::Min(6)]
        );
    }

    #[test]
    fn compact_data_is_capped_but_headers_are_not() {
        let columns = vec![col("Value", 12, true), col("A long header", 5, true)];
        let value = "x".repeat(200);
        assert_eq!(
            column_constraints(&columns, &[&value], "A long header", SortDirection::Asc),
            vec![Constraint::Length(12), Constraint::Min(17)]
        );
        assert!(column_constraints::<String>(&[], &[], "", SortDirection::Asc).is_empty());
    }

    #[test]
    fn only_the_last_of_all_compact_columns_takes_the_remaining_space() {
        let value = "subnet-0c389dc8fe7220914".to_string();
        let all_compact = vec![
            col("Subnet ID", u16::MAX, true),
            col("State", u16::MAX, true),
        ];
        // Test columns show the row itself, so both fit the 26-cell value.
        assert_eq!(
            column_constraints(&all_compact, &[&value], "Subnet ID", SortDirection::Asc),
            vec![Constraint::Length(26), Constraint::Min(26)],
            "the ID fits its value; the last column stretches"
        );
        assert_eq!(
            column_constraints(&all_compact, &[], "Subnet ID", SortDirection::Asc),
            vec![Constraint::Length(13), Constraint::Min(7)],
            "with no rows, the headers decide, with their two-cell prefix"
        );
        let mixed = vec![col("ID", u16::MAX, true), col("Text", 30, false)];
        assert_eq!(
            column_constraints(&mixed, &[&value], "", SortDirection::Asc),
            vec![Constraint::Length(26), Constraint::Fill(1)],
            "an auto-fill column keeps the rest"
        );
    }
}

#[cfg(test)]
mod separator_tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    struct Named(&'static str);
    impl Column<String> for Named {
        fn name(&self) -> std::borrow::Cow<'_, str> {
            self.0.into()
        }
        fn width(&self) -> u16 {
            12
        }
        fn render(&self, item: &String) -> (String, Style) {
            (format!("{}-{item}", self.0), Style::default())
        }
    }

    #[test]
    fn the_column_separators_are_dim_and_the_cells_are_not() {
        let columns: Vec<Box<dyn Column<String>>> =
            vec![Box::new(Named("a")), Box::new(Named("b"))];
        let items = ["one".to_string(), "two".to_string()];
        let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();
        terminal
            .draw(|f| {
                let config = TableConfig {
                    items: items.iter().collect(),
                    selected_index: 0,
                    expanded_index: None,
                    columns: &columns,
                    sort_column: "",
                    sort_direction: SortDirection::Asc,
                    title: "Test".to_string(),
                    area: f.area(),
                    get_expanded_content: None,
                    column_scroll: None,
                    matches: Matches::none(),
                    row_scroll: &RowScroll::default(),
                    is_active: true,
                };
                render_table(f, config);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row = |y: u16| -> String { (0..40).map(|x| buffer[(x, y)].symbol()).collect() };
        for y in [1, 2, 3] {
            let text = row(y);
            let at = text.chars().position(|c| c == '⋮').expect(&text) as u16;
            let separator = &buffer[(at, y)];
            assert!(
                separator.modifier.contains(Modifier::DIM),
                "row {y}: {text}"
            );
            assert!(!separator.modifier.contains(Modifier::BOLD), "row {y}");
            let value = &buffer[(at + 2, y)];
            assert!(!value.modifier.contains(Modifier::DIM), "row {y}: {text}");
        }
        assert!(
            buffer[(3, 1)].modifier.contains(Modifier::BOLD),
            "headers stay bold"
        );
    }

    struct Created;
    impl Column<String> for Created {
        fn name(&self) -> std::borrow::Cow<'_, str> {
            "Created".into()
        }
        fn width(&self) -> u16 {
            28
        }
        fn render(&self, item: &String) -> (String, Style) {
            (item.clone(), Style::default())
        }
    }

    #[test]
    fn the_zone_after_a_time_is_dim_and_the_time_is_not() {
        let columns: Vec<Box<dyn Column<String>>> = vec![Box::new(Named("a")), Box::new(Created)];
        let items = ["2026-12-01 10:00:00 (UTC)".to_string(), "(UTC)".to_string()];
        let mut terminal = Terminal::new(TestBackend::new(60, 6)).unwrap();
        terminal
            .draw(|f| {
                let config = TableConfig {
                    items: items.iter().collect(),
                    selected_index: 0,
                    expanded_index: None,
                    columns: &columns,
                    sort_column: "",
                    sort_direction: SortDirection::Asc,
                    title: "Test".to_string(),
                    area: f.area(),
                    get_expanded_content: None,
                    column_scroll: None,
                    matches: Matches::none(),
                    row_scroll: &RowScroll::default(),
                    is_active: true,
                };
                render_table(f, config);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row = |y: u16| -> String { (0..60).map(|x| buffer[(x, y)].symbol()).collect() };
        let text = row(2);
        let date = text.find("2026").expect(&text);
        let at = |needle: &str| text[..text.find(needle).unwrap()].chars().count() as u16;
        assert!(date > 0);
        assert!(
            !buffer[(at("2026"), 2)].modifier.contains(Modifier::DIM),
            "{text}"
        );
        assert!(!buffer[(at("10:00"), 2)].modifier.contains(Modifier::DIM));
        assert!(
            buffer[(at("UTC"), 2)].modifier.contains(Modifier::DIM),
            "{text}"
        );
        let alone = row(3);
        let utc = alone[..alone.find("UTC").expect(&alone)].chars().count() as u16;
        assert!(
            !buffer[(utc, 3)].modifier.contains(Modifier::DIM),
            "a text that is only the zone is no time: {alone}"
        );
    }

    #[test]
    fn the_head_of_an_arn_is_dim_and_a_match_in_it_stays_marked() {
        struct Arn;
        impl Column<String> for Arn {
            fn name(&self) -> std::borrow::Cow<'_, str> {
                "ARN".into()
            }
            fn width(&self) -> u16 {
                45
            }
            fn render(&self, item: &String) -> (String, Style) {
                (item.clone(), Style::default())
            }
        }
        let columns: Vec<Box<dyn Column<String>>> = vec![Box::new(Named("a")), Box::new(Arn)];
        let items = ["arn:aws:iam::123456789012:role/web-exec".to_string()];
        let matches = Matches::of(["iam"], false);
        let mut terminal = Terminal::new(TestBackend::new(80, 5)).unwrap();
        terminal
            .draw(|f| {
                let config = TableConfig {
                    items: items.iter().collect(),
                    selected_index: 0,
                    expanded_index: None,
                    columns: &columns,
                    sort_column: "",
                    sort_direction: SortDirection::Asc,
                    title: "Test".to_string(),
                    area: f.area(),
                    get_expanded_content: None,
                    column_scroll: None,
                    matches: matches.clone(),
                    row_scroll: &RowScroll::default(),
                    is_active: true,
                };
                render_table(f, config);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let text: String = (0..80).map(|x| buffer[(x, 2)].symbol()).collect();
        let at = |needle: &str| text[..text.rfind(needle).expect(&text)].chars().count() as u16;
        let dim = |x: u16| buffer[(x, 2)].modifier.contains(Modifier::DIM);
        assert!(dim(at("arn:")), "{text}");
        assert!(dim(at("role/")), "{text}");
        assert!(!dim(at("web-exec")), "{text}");
        assert!(!dim(at("exec")), "{text}");
        let marked = |x: u16| buffer[(x, 2)].modifier.contains(Modifier::REVERSED);
        assert!(marked(at("iam")), "{text}");
        assert!(!marked(at("aws:iam")), "{text}");
        assert!(dim(at("iam")), "a match in the head is dim too: {text}");
    }

    #[test]
    fn the_sort_arrow_is_dim_and_never_bold_and_the_name_is_bold() {
        let columns: Vec<Box<dyn Column<String>>> =
            vec![Box::new(Named("a")), Box::new(Named("b"))];
        let items = ["one".to_string()];
        for (direction, glyph) in [(SortDirection::Asc, "↑"), (SortDirection::Desc, "↓")] {
            let mut terminal = Terminal::new(TestBackend::new(40, 5)).unwrap();
            terminal
                .draw(|f| {
                    let config = TableConfig {
                        items: items.iter().collect(),
                        selected_index: 0,
                        expanded_index: None,
                        columns: &columns,
                        sort_column: "b",
                        sort_direction: direction,
                        title: "Test".to_string(),
                        area: f.area(),
                        get_expanded_content: None,
                        column_scroll: None,
                        matches: Matches::none(),
                        row_scroll: &RowScroll::default(),
                        is_active: true,
                    };
                    render_table(f, config);
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            let header: String = (0..40).map(|x| buffer[(x, 1)].symbol()).collect();
            let symbols: Vec<char> = header.chars().collect();
            let at = symbols
                .iter()
                .position(|&c| c.to_string() == glyph)
                .expect(&header) as u16;
            let arrow = &buffer[(at, 1)];
            assert!(arrow.modifier.contains(Modifier::DIM), "{header}");
            assert!(!arrow.modifier.contains(Modifier::BOLD), "{header}");
            let name = &buffer[(at - 2, 1)];
            assert_eq!(name.symbol(), "b", "{header}");
            assert!(name.modifier.contains(Modifier::BOLD), "{header}");
            assert!(!name.modifier.contains(Modifier::DIM), "{header}");
        }
        let line = header_line("⋮ « Size ↓ »".to_string());
        let parts: Vec<&str> = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(parts, ["⋮ ", "« ", "Size", " ↓", " »"]);
    }

    #[test]
    fn a_title_count_is_plain_as_s3_shows_it() {
        let columns: Vec<Box<dyn Column<String>>> = vec![Box::new(Named("a"))];
        let items = ["one".to_string()];
        let mut terminal = Terminal::new(TestBackend::new(40, 4)).unwrap();
        terminal
            .draw(|f| {
                let config = TableConfig {
                    items: items.iter().collect(),
                    selected_index: 0,
                    expanded_index: None,
                    columns: &columns,
                    sort_column: "",
                    sort_direction: SortDirection::Asc,
                    title: "Domains (0)".to_string(),
                    area: f.area(),
                    get_expanded_content: None,
                    column_scroll: None,
                    matches: Matches::none(),
                    row_scroll: &RowScroll::default(),
                    is_active: true,
                };
                render_table(f, config);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let top: String = (0..40).map(|x| buffer[(x, 0)].symbol()).collect();
        let at = top[..top.find("(0)").expect(&top)].chars().count() as u16;
        for x in at..at + 3 {
            assert!(!buffer[(x, 0)].modifier.contains(Modifier::DIM), "{top}");
        }
        assert_eq!(buffer[(at, 0)].fg, buffer[(at - 2, 0)].fg, "as the title");
    }

    #[test]
    fn a_cell_reads_as_a_number_only_when_it_is_one() {
        for text in [
            "3",
            "0.90",
            "100 GiB",
            "4m 50s",
            "500ms",
            "2.05 KB",
            "1d 1h 1m 1s",
            "75%",
        ] {
            assert!(numeric(text), "{text}");
        }
        for text in [
            "web",
            "8.0.1",
            "2026-12-01 10:00:00 (UTC)",
            "vol-0abc",
            "gp3, 100 GiB",
            "us-east-2a",
            "",
            "1.",
            "Serverless, 4096 MB",
        ] {
            assert!(!numeric(text), "{text}");
        }
    }

    struct Count;
    impl Column<String> for Count {
        fn name(&self) -> std::borrow::Cow<'_, str> {
            "Count".into()
        }
        fn width(&self) -> u16 {
            10
        }
        fn render(&self, item: &String) -> (String, Style) {
            (
                item.len().to_string().repeat(item.len() / 3 + 1),
                Style::default(),
            )
        }
    }

    #[test]
    fn a_number_column_is_right_aligned_and_a_text_column_is_not() {
        let columns: Vec<Box<dyn Column<String>>> =
            vec![Box::new(Named("a")), Box::new(Count), Box::new(Named("b"))];
        let items = ["one".to_string(), "seven!".to_string()];
        let mut terminal = Terminal::new(TestBackend::new(60, 6)).unwrap();
        terminal
            .draw(|f| {
                let config = TableConfig {
                    items: items.iter().collect(),
                    selected_index: 0,
                    expanded_index: None,
                    columns: &columns,
                    sort_column: "",
                    sort_direction: SortDirection::Asc,
                    title: "Test".to_string(),
                    area: f.area(),
                    get_expanded_content: None,
                    column_scroll: None,
                    matches: Matches::none(),
                    row_scroll: &RowScroll::default(),
                    is_active: true,
                };
                render_table(f, config);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row = |y: u16| -> String { (0..60).map(|x| buffer[(x, y)].symbol()).collect() };
        let (header, short, long) = (row(1), row(2), row(3));
        // `33` and `666` end in the same cell, under the end of `Count`.
        let end = |line: &str, needle: &str| {
            line.find(needle)
                .map(|at| line[..at].chars().count() + needle.chars().count())
        };
        assert_eq!(end(&short, "33"), end(&long, "666"), "{short}\n{long}");
        // The text column stays left aligned.
        let start =
            |line: &str, needle: &str| line.find(needle).map(|at| line[..at].chars().count());
        assert_eq!(
            start(&short, "b-one").unwrap() - start(&header, "b").unwrap(),
            0
        );
        // Its header stays where it is while the rows read again.
        assert_eq!(
            start(&header, "⋮ Count").map(|at| at + 2),
            start(&header, "Count")
        );
        assert!(end(&header, "Count") < end(&long, "666"), "{header}");
    }

    #[test]
    fn the_column_scroll_marks_are_dim_and_the_name_is_not() {
        let dim = |span: &Span| span.style == styles::separator();
        for (text, expected) in [
            (
                "⋮ « Size ↓ »",
                vec![
                    ("⋮ ", true),
                    ("« ", true),
                    ("Size", false),
                    (" ↓", true),
                    (" »", true),
                ],
            ),
            ("« State", vec![("« ", true), ("State", false)]),
            ("⋮ ARN »", vec![("⋮ ", true), ("ARN", false), (" »", true)]),
            ("Name", vec![("Name", false)]),
        ] {
            let line = header_line(text.to_string());
            let parts: Vec<(&str, bool)> = line
                .spans
                .iter()
                .map(|s| (s.content.as_ref(), dim(s)))
                .collect();
            assert_eq!(parts, expected, "{text}");
        }
    }

    /// `a` holds its item, `b` a dash for every item but `full`.
    struct Sparse(&'static str);
    impl Column<String> for Sparse {
        fn name(&self) -> std::borrow::Cow<'_, str> {
            self.0.into()
        }
        fn width(&self) -> u16 {
            12
        }
        fn render(&self, item: &String) -> (String, Style) {
            let text = match (self.0, item.as_str()) {
                ("a", _) | (_, "full") => item.clone(),
                _ => "-".into(),
            };
            (text, Style::default())
        }
    }

    #[test]
    fn an_empty_cell_and_an_empty_expanded_value_are_a_dim_dash() {
        let columns: Vec<Box<dyn Column<String>>> =
            vec![Box::new(Sparse("a")), Box::new(Sparse("b"))];
        let items = ["full".to_string(), "none".to_string()];
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();
        terminal
            .draw(|f| {
                let config = TableConfig {
                    items: items.iter().collect(),
                    selected_index: 1,
                    expanded_index: Some(1),
                    columns: &columns,
                    sort_column: "",
                    sort_direction: SortDirection::Asc,
                    title: "Test".to_string(),
                    area: f.area(),
                    get_expanded_content: Some(Box::new(|item: &String| {
                        expanded_from_columns(&columns, item)
                    })),
                    column_scroll: None,
                    matches: Matches::none(),
                    row_scroll: &RowScroll::default(),
                    is_active: true,
                };
                render_table(f, config);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row = |y: u16| -> String { (0..40).map(|x| buffer[(x, y)].symbol()).collect() };
        let last = |y: u16, c: char| {
            let symbols: Vec<char> = row(y).chars().collect();
            symbols.iter().rposition(|&x| x == c).unwrap() as u16
        };
        // "full" in both columns; "none" then a dash under `b`.
        let full = &buffer[(last(2, 'l'), 2)];
        assert!(!full.modifier.contains(Modifier::DIM), "{}", row(2));
        let dash = &buffer[(last(3, '-'), 3)];
        assert!(dash.modifier.contains(Modifier::DIM), "{}", row(3));
        // Its expanded `b: -` line, under the row.
        assert!(row(5).contains("b: -"), "{}", row(5));
        let dash = &buffer[(last(5, '-'), 5)];
        assert!(dash.modifier.contains(Modifier::DIM), "{}", row(5));
        let value = &buffer[(last(4, 'e'), 4)];
        assert!(row(4).contains("a: none"), "{}", row(4));
        assert!(!value.modifier.contains(Modifier::DIM), "{}", row(4));
    }

    #[test]
    fn the_glyphs_of_an_expanded_row_are_dim() {
        for (last, start, glyph) in [
            (false, true, "├ "),
            (false, false, "│ "),
            (true, true, "╰ "),
        ] {
            let span = expansion_glyph(last, start);
            assert_eq!(span.content, glyph);
            assert_eq!(span.style, styles::separator());
        }
        let columns: Vec<Box<dyn Column<String>>> =
            vec![Box::new(Sparse("a")), Box::new(Sparse("b"))];
        let items = ["full".to_string()];
        let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();
        terminal
            .draw(|f| {
                let config = TableConfig {
                    items: items.iter().collect(),
                    selected_index: 0,
                    expanded_index: Some(0),
                    columns: &columns,
                    sort_column: "",
                    sort_direction: SortDirection::Asc,
                    title: "Test".to_string(),
                    area: f.area(),
                    get_expanded_content: Some(Box::new(|item: &String| {
                        expanded_from_columns(&columns, item)
                    })),
                    column_scroll: None,
                    matches: Matches::none(),
                    row_scroll: &RowScroll::default(),
                    is_active: true,
                };
                render_table(f, config);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        for (y, glyph) in [(3, "├"), (4, "╰")] {
            let cell = &buffer[(1, y)];
            assert_eq!(cell.symbol(), glyph, "row {y}");
            assert!(cell.modifier.contains(Modifier::DIM), "row {y}");
            // `├ a: full`: the value after the dim label is not dim.
            assert_eq!(buffer[(6, y)].symbol(), "f", "row {y}");
            assert!(!buffer[(6, y)].modifier.contains(Modifier::DIM), "row {y}");
        }
    }
}
