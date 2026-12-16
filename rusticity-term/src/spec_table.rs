//! A table whose columns are a static spec of (header, width, cell): its rows,
//! filter, visible columns and sort order, plus the shared filter and paging
//! input and the shared rendering (filter bar above a bordered table). Used by
//! EventBridge, Elastic Load Balancing and the VPC subnet and security group
//! lists.
use crate::{
    app::App,
    async_read::ReadStatus,
    column_filter::ColumnFilter,
    common::{render_pagination_text, InputFocus, SortDirection},
    inventory::{self, InventoryInput},
    keymap::{Action, Mode},
    sort::SortOrder,
    table::{TableState, TableWindow},
    ui::{
        self,
        filter::{render_filter_bar, FilterConfig, FilterControl},
        loading::render_table,
        table::{Column, TableConfig},
    },
};
use ratatui::prelude::*;
use rusticity_core::pagination::Capped;

/// A column: (id and header, cell). Its width fits the header and the rows
/// on screen; the last visible column takes the remaining space.
pub(crate) type Spec<T> = &'static [Cell<T>];

/// A column id and how a row reads under it.
pub(crate) type Cell<T> = (&'static str, fn(&T) -> String);

/// One table with its filter focus and visible columns.
pub(crate) struct Table<T: 'static> {
    pub(crate) rows: TableState<T>,
    pub(crate) visible: Vec<crate::common::ColumnId>,
    pub(crate) focus: InputFocus,
    pub(crate) sort: crate::sort::Choice,
    /// The order until a column is chosen: the first column ascending,
    /// unless the view sets its own with `sorted_by`.
    default_sort: SortOrder,
    /// Text the filter also matches that is not a column, such as a Name tag.
    search: Option<fn(&T) -> String>,
    /// Lines an expanded row shows after its columns.
    details: Option<fn(&T) -> Vec<String>>,
    /// The filter text is a query the service runs, not a local filter.
    query: bool,
    /// Menus in the filter line, between the text and the pages, in order.
    dropdowns: Vec<Dropdown>,
    /// The rows are the first part of a larger result.
    pub(crate) partial: bool,
    /// The cells mark their own states (`✅ Active`, `⏳ Updating`), so no
    /// state dot goes before them.
    marked: bool,
    /// Columns that sort by a key other than the text they show.
    sort_keys: Vec<Cell<T>>,
    /// (column id, config key) of columns whose names can be customized
    /// under `[columns]` in the config file.
    labels: &'static [(&'static str, &'static str)],
    spec: Spec<T>,
}

/// A menu in the filter line. Tab reaches it, arrows or Space move the
/// highlight while the list is open, and the owner acts on Enter with
/// `dropdown_choice`. Its label and options may change after a read.
pub(crate) struct Dropdown {
    /// Also its focus: `InputFocus::Dropdown(id)`.
    id: &'static str,
    label: String,
    options: Vec<String>,
    highlighted: usize,
}

impl<T: 'static> Table<T> {
    pub(crate) fn new(spec: Spec<T>) -> Self {
        Self {
            rows: TableState::new(),
            visible: spec.iter().map(|(id, ..)| *id).collect(),
            focus: InputFocus::Filter,
            sort: Default::default(),
            default_sort: SortOrder::new(spec[0].0, SortDirection::Asc),
            search: None,
            details: None,
            query: false,
            dropdowns: Vec::new(),
            partial: false,
            marked: false,
            sort_keys: Vec::new(),
            labels: &[],
            spec,
        }
    }

    /// Column names can be customized under these config keys, as
    /// (column id, key) such as `("Domain name", "column.acm.certificate.domain")`.
    pub(crate) fn labeled(mut self, labels: &'static [(&'static str, &'static str)]) -> Self {
        self.labels = labels;
        self
    }

    /// The config key of column `id`, if its name can be customized.
    fn key(&self, id: &str) -> Option<&'static str> {
        self.labels
            .iter()
            .find(|(column, _)| *column == id)
            .map(|(_, key)| *key)
    }

    /// The name column `id` shows: its customized name, else the id.
    pub(crate) fn label(&self, id: &str) -> String {
        match self.key(id) {
            Some(key) => crate::common::translate_column(key, id),
            None => id.to_string(),
        }
    }

    /// Sort `column` by `key` instead of the text it shows, such as the
    /// default network ACL rule `*`, which comes after every number.
    pub(crate) fn sorting(mut self, column: &'static str, key: fn(&T) -> String) -> Self {
        self.sort_keys.push((column, key));
        self
    }

    /// The rows of a tab read that may stop at a cap, none when it failed;
    /// the title shows `+` after the count when it stopped early.
    pub(crate) fn show_capped(&mut self, read: &Result<Capped<T>, String>)
    where
        T: Clone,
    {
        let (rows, complete) = match read {
            Ok(found) => (found.rows.clone(), found.complete),
            Err(_) => (Vec::new(), true),
        };
        self.partial = !complete;
        self.rows.items = rows.into();
    }

    /// The cells mark their own states with an icon, so the table puts no
    /// state dot before them.
    pub(crate) fn marked(mut self) -> Self {
        self.marked = true;
        self
    }

    /// The filter text is a query for the service: rows are never matched
    /// against it here.
    pub(crate) fn querying(mut self) -> Self {
        self.query = true;
        self
    }

    /// A `label` menu of `options` in the filter line, after any added
    /// before it; `id` names it and its focus.
    pub(crate) fn with_dropdown(mut self, id: &'static str, label: &str, options: &[&str]) -> Self {
        self.dropdowns.push(Dropdown {
            id,
            label: label.into(),
            options: options.iter().map(|o| o.to_string()).collect(),
            highlighted: 0,
        });
        self
    }

    /// Replace the label and options of dropdown `id`, highlighting
    /// `highlighted` (kept in range).
    pub(crate) fn set_dropdown(
        &mut self,
        id: &str,
        label: String,
        options: Vec<String>,
        highlighted: usize,
    ) {
        if let Some(dropdown) = self.dropdowns.iter_mut().find(|d| d.id == id) {
            dropdown.highlighted = highlighted.min(options.len().saturating_sub(1));
            dropdown.label = label;
            dropdown.options = options;
        }
    }

    /// The dropdown with focus and its highlighted option, if it has any.
    pub(crate) fn dropdown_choice(&self) -> Option<(&'static str, usize)> {
        self.dropdowns
            .iter()
            .find(|d| self.focus == InputFocus::Dropdown(d.id))
            .filter(|d| !d.options.is_empty())
            .map(|d| (d.id, d.highlighted))
    }

    fn focused_dropdown(&mut self) -> Option<&mut Dropdown> {
        let focus = self.focus;
        self.dropdowns
            .iter_mut()
            .find(|d| focus == InputFocus::Dropdown(d.id))
    }

    /// The filter line controls, in Tab order.
    fn controls(&self) -> Vec<InputFocus> {
        let mut controls = vec![InputFocus::Filter];
        controls.extend(self.dropdowns.iter().map(|d| InputFocus::Dropdown(d.id)));
        controls.push(InputFocus::Pagination);
        controls
    }

    /// An expanded row also shows `lines` of each row, after its columns.
    pub(crate) fn detailing(mut self, lines: fn(&T) -> Vec<String>) -> Self {
        self.details = Some(lines);
        self
    }

    /// The filter also matches `text` of each row.
    pub(crate) fn searching(mut self, text: fn(&T) -> String) -> Self {
        self.search = Some(text);
        self
    }

    /// A table that is always ordered: `order` until another column is chosen.
    pub(crate) fn sorted_by(mut self, order: SortOrder) -> Self {
        self.default_sort = order;
        self
    }

    /// Only these columns are shown at first; the rest are in preferences.
    pub(crate) fn showing(mut self, visible: &[crate::common::ColumnId]) -> Self {
        self.visible = self
            .spec
            .iter()
            .map(|(id, ..)| *id)
            .filter(|id| visible.contains(id))
            .collect();
        self
    }

    pub(crate) fn spec(&self) -> Spec<T> {
        self.spec
    }

    /// The order applied: the chosen column while it is visible, else the
    /// fixed default.
    pub(crate) fn order(&self) -> SortOrder {
        self.sort.order(self.default_sort, &self.visible)
    }

    /// Space on a "Sort by" row of this table.
    pub(crate) fn toggle_sort(&mut self, value: &'static str) {
        self.sort.toggle(value, self.default_sort, &self.visible);
    }

    /// Every column id, and the visible ones.
    pub(crate) fn ids(&self) -> (Vec<&'static str>, Vec<&'static str>) {
        (
            self.spec.iter().map(|(id, ..)| *id).collect(),
            self.visible.clone(),
        )
    }

    /// Each column by its number, under its header and its id: the names
    /// its filter reads, for the rows and their marks alike.
    fn names(&self) -> impl Iterator<Item = (usize, String)> + '_ {
        self.spec.iter().enumerate().flat_map(|(i, (id, _))| {
            let label = self.label(id);
            let id = (label != *id).then(|| (i, id.to_string()));
            std::iter::once((i, label)).chain(id)
        })
    }

    /// The filter read against the columns, each named by its header or
    /// its id: see `crate::column_filter`.
    fn column_filter(&self) -> ColumnFilter<'_, usize> {
        ColumnFilter::parse(&self.rows.filter, self.names())
    }

    /// `row` holds the lowercase free text `free` in a column or its search
    /// text, and every term of `filter` in its column.
    fn matches(&self, row: &T, free: &str, filter: &ColumnFilter<'_, usize>) -> bool {
        self.query
            || ((free.is_empty()
                || self
                    .spec
                    .iter()
                    .any(|(_, cell)| cell(row).to_lowercase().contains(free))
                || self
                    .search
                    .is_some_and(|text| text(row).to_lowercase().contains(free)))
                && filter.holds(|i| (self.spec[*i].1)(row)))
    }

    /// How many rows the filter keeps. It never sorts, and reads no cell with
    /// no filter or once the rows were ordered for the filter on screen: a
    /// key that moves through a long list costs the same as in a short one.
    pub(crate) fn filtered_len(&self) -> usize {
        if self.query || self.rows.filter.is_empty() {
            return self.rows.items.len();
        }
        if let Some(len) = self.rows.ordered_len(self.order_key()) {
            return len;
        }
        let filter = self.column_filter();
        let free = filter.free().to_lowercase();
        let rows = &self.rows.items;
        rows.iter()
            .filter(|row| self.matches(row, &free, &filter))
            .count()
    }

    /// What the order of the rows depends on besides the rows.
    fn order_key(&self) -> u64 {
        crate::table::order_key((&self.rows.filter, self.order(), self.query))
    }

    /// The rows the filter keeps, in the order in effect. Ordered again only
    /// when the rows, the filter or the order change.
    pub(crate) fn filtered(&self) -> Vec<&T> {
        let order = self.order();
        self.rows.ordered(self.order_key(), |items| {
            let filter = self.column_filter();
            let free = filter.free().to_lowercase();
            let mut rows: Vec<&T> = items
                .iter()
                .filter(|row| self.matches(row, &free, &filter))
                .collect();
            let (spec, keys) = (self.spec, &self.sort_keys);
            crate::sort::apply(&mut rows, order, |row, id| {
                keys.iter()
                    .find(|(name, _)| *name == id)
                    .map(|(_, key)| key(row))
                    .or_else(|| {
                        spec.iter()
                            .find(|(name, ..)| *name == id)
                            .map(|(_, cell)| cell(row))
                    })
                    .unwrap_or_default()
            });
            rows
        })
    }

    pub(crate) fn clear(&mut self) {
        self.rows.items.clear();
        self.rows.reset();
        self.rows.next_token = None;
        self.partial = false;
    }
}

/// A table of any row type, for preferences and the sort chooser.
pub(crate) trait AnyTable {
    /// Every column id, and the visible ones.
    fn columns(&self) -> (Vec<&'static str>, Vec<&'static str>);
    fn visible_mut(&mut self) -> &mut Vec<crate::common::ColumnId>;
    fn page_size(&self) -> crate::common::PageSize;
    fn set_page_size(&mut self, size: crate::common::PageSize);
    fn sort(&self) -> crate::sort::Choice;
    /// The order until a column is chosen.
    fn default_sort(&self) -> SortOrder;
    /// Space on a "Sort by" row.
    fn toggle_sort(&mut self, value: &'static str);
    /// Back to the first row, as after a new order.
    fn reset(&mut self);
    /// The name column `id` shows.
    fn label(&self, id: &str) -> String;
    /// How many rows were read, before any filter.
    fn len(&self) -> usize;
    /// More pages remain to be read (the title shows `(25+)`).
    fn more(&self) -> bool;
}

impl<T: 'static> AnyTable for Table<T> {
    fn len(&self) -> usize {
        self.rows.items.len()
    }

    fn more(&self) -> bool {
        self.rows.next_token.is_some()
    }
    fn columns(&self) -> (Vec<&'static str>, Vec<&'static str>) {
        self.ids()
    }
    fn visible_mut(&mut self) -> &mut Vec<crate::common::ColumnId> {
        &mut self.visible
    }
    fn page_size(&self) -> crate::common::PageSize {
        self.rows.page_size
    }
    fn set_page_size(&mut self, size: crate::common::PageSize) {
        self.rows.set_page_size(size)
    }
    fn sort(&self) -> crate::sort::Choice {
        self.sort
    }
    fn default_sort(&self) -> SortOrder {
        self.default_sort
    }
    fn toggle_sort(&mut self, value: &'static str) {
        Table::toggle_sort(self, value)
    }
    fn reset(&mut self) {
        self.rows.reset()
    }
    fn label(&self, id: &str) -> String {
        Table::label(self, id)
    }
}

/// The app state the shared table input needs besides the table.
pub(crate) struct Keys<'a> {
    pub(crate) mode: &'a mut Mode,
    pub(crate) page_input: &'a mut String,
    pub(crate) error_message: &'a mut Option<String>,
    pub(crate) error_scroll: &'a mut usize,
    pub(crate) clipboard: &'a crate::clipboard::ClipboardState,
    /// What `y` copies.
    pub(crate) selected_arn: Option<String>,
}

/// What `y` copies, worked out only for `y`: finding the highlighted row
/// orders every row.
pub(crate) fn on_yank(action: &Action, arn: impl FnOnce() -> Option<String>) -> Option<String> {
    (*action == Action::Yank).then(arn).flatten()
}

/// A table read a page at a time (its rows keep the token of the next page):
/// Down on the last row, a page down from the last page or Right on the
/// pagination control of the last page puts the cursor past the rows read,
/// where the owner reads the next page (see
/// `crate::inventory_read::PagedInventory::more`). Returns true when it did.
pub(crate) fn step_past_end<T: 'static>(table: &mut Table<T>, mode: Mode, action: &Action) -> bool {
    if table.rows.next_token.is_none() || table.query {
        return false;
    }
    let shown = table.filtered_len();
    let rows = &table.rows;
    if rows.selected >= shown {
        return false;
    }
    let page = rows.page_size.value();
    let last_page = |selected: usize| selected / page + 1 >= shown.div_ceil(page);
    let past = match (mode, action) {
        (Mode::Normal, Action::NextItem) => rows.selected + 1 >= shown,
        (Mode::Normal, Action::PageDown | Action::ScrollDown) => rows.selected + 10 >= shown,
        (Mode::FilterInput, Action::PageDown) => {
            table.focus == InputFocus::Pagination && last_page(rows.selected)
        }
        _ => false,
    };
    if past {
        let rows = &mut table.rows;
        rows.selected = shown;
        rows.snap_to_page();
        rows.collapse();
    }
    past
}

/// Filter focus, filter text, paging and row keys, as in every other table.
pub(crate) fn input<T: 'static>(table: &mut Table<T>, keys: Keys<'_>, action: &Action) -> bool {
    let Keys {
        mode,
        page_input,
        error_message,
        error_scroll,
        clipboard,
        selected_arn,
    } = keys;
    if *mode == Mode::FilterInput
        && matches!(action, Action::NextFilterFocus | Action::PrevFilterFocus)
    {
        let controls = table.controls();
        table.focus = if *action == Action::NextFilterFocus {
            table.focus.next(&controls)
        } else {
            table.focus.prev(&controls)
        };
        page_input.clear();
        return true;
    }
    if *mode == Mode::FilterInput {
        if let Some(dropdown) = table.focused_dropdown() {
            let len = dropdown.options.len().max(1);
            match action {
                Action::NextItem | Action::ToggleFilterCheckbox => {
                    dropdown.highlighted = (dropdown.highlighted + 1) % len;
                    return true;
                }
                Action::PrevItem => {
                    dropdown.highlighted = (dropdown.highlighted + len - 1) % len;
                    return true;
                }
                // The list takes no text.
                Action::FilterInput(_) | Action::FilterBackspace | Action::DeleteWord => {
                    return true
                }
                _ => {}
            }
        }
    }
    if *mode == Mode::FilterInput && *action == Action::DeleteWord {
        if table.focus == InputFocus::Filter {
            table.rows.filter_clear();
        } else {
            page_input.clear();
        }
        return true;
    }
    if *mode == Mode::Normal && *action == Action::StartFilter {
        table.focus = InputFocus::Filter;
        page_input.clear();
        *mode = Mode::FilterInput;
        return true;
    }
    let filtered_count = table.filtered_len();
    inventory::handle_action(
        InventoryInput {
            table: &mut table.rows,
            focus: &mut table.focus,
            mode,
            page_input,
            error_message,
            error_scroll,
            filtered_count,
            selected_arn,
            clipboard,
        },
        action,
    )
}

fn clean(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// A cell as shown: control characters blanked, empty as `-`.
pub(crate) fn value(text: &str) -> String {
    if text.is_empty() {
        "-".into()
    } else {
        clean(text)
    }
}

/// A table title with its count: `Functions (120)`, or `Functions (3/120)`
/// (rows shown / rows read) while a filter hides rows; `+` when more pages
/// remain (`(25+)`, `(3/25+)`).
pub(crate) fn count_title(name: &str, shown: usize, read: usize, more: bool) -> String {
    let more = if more { "+" } else { "" };
    if shown < read {
        format!("{name} ({shown}/{read}{more})")
    } else {
        format!("{name} ({read}{more})")
    }
}

/// Texts of one table: its title, filter placeholder and empty-result line.
pub(crate) struct Texts<'a> {
    pub(crate) title: &'a str,
    pub(crate) placeholder: &'a str,
    pub(crate) no_items: &'a str,
}

/// The filter bar, then the table. `style` colors a cell by its text.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render<T: 'static>(
    frame: &mut Frame,
    app: &App,
    table: &Table<T>,
    texts: Texts<'_>,
    status: ReadStatus,
    error: Option<&str>,
    style: fn(&str) -> Style,
    area: Rect,
) {
    let parts = Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).split(area);
    let prepared = table
        .rows
        .prepare_view(table.filtered(), TableWindow::SelectedPage);
    // A table read a page at a time: the pages read, the one the cursor
    // moved on to while it reads, and `...` while the service has more.
    let more = table.rows.next_token.is_some();
    let pagination = if more {
        let pages = prepared.total_pages.max(prepared.current_page + 1);
        format!(
            "{} ...",
            render_pagination_text(prepared.current_page, pages)
        )
    } else {
        render_pagination_text(prepared.current_page, prepared.total_pages)
    };
    let mut controls: Vec<FilterControl> = table
        .dropdowns
        .iter()
        .map(|dropdown| FilterControl {
            text: dropdown.label.clone(),
            is_focused: table.focus == InputFocus::Dropdown(dropdown.id),
        })
        .collect();
    controls.push(FilterControl {
        text: pagination.clone(),
        is_focused: table.focus == InputFocus::Pagination,
    });
    render_filter_bar(
        frame,
        FilterConfig {
            filter_text: &table.rows.filter,
            placeholder: texts.placeholder,
            mode: app.mode,
            is_input_focused: table.focus == InputFocus::Filter,
            controls,
            area: parts[0],
        },
    );
    let spec = table.spec();
    let dots = !table.marked;
    let columns: Vec<Box<dyn Column<T>>> = spec
        .iter()
        .filter(|(id, ..)| table.visible.contains(id))
        .map(|(name, cell)| {
            let cell = *cell;
            // Fit the header and the rows on screen, with no upper bound.
            Box::new(ui::table::OwnedColumn::new(
                table.key(name).unwrap_or(name),
                name,
                u16::MAX,
                true,
                move |row: &T| {
                    let text = value(&cell(row));
                    let color = style(&text);
                    if dots {
                        (ui::palette::dotted(text, color), color)
                    } else {
                        (text, color)
                    }
                },
            )) as Box<dyn Column<T>>
        })
        .collect();
    let details = table.details;
    let order = table.order();
    let sort_header = (table.label(order.column), order.direction);
    let labels: Vec<String> = spec.iter().map(|(name, _)| table.label(name)).collect();
    render_table(
        frame,
        TableConfig {
            items: prepared.items,
            selected_index: prepared.selected_index,
            expanded_index: prepared.expanded_index,
            columns: &columns,
            sort_column: &sort_header.0,
            sort_direction: sort_header.1,
            title: ui::format_title(&count_title(
                texts.title,
                prepared.total_items,
                table.len(),
                table.partial || more,
            )),
            area: parts[1],
            get_expanded_content: Some(Box::new(move |row: &T| {
                let columns = spec
                    .iter()
                    .zip(&labels)
                    .map(|((_, cell), name)| format!("{name}: {}", value(&cell(row))));
                let extra = details.map(|lines| lines(row)).unwrap_or_default();
                columns
                    .chain(extra.iter().map(|line| clean(line)))
                    .map(|line| (line, Style::default()))
                    .collect()
            })),
            is_active: app.mode == Mode::Normal,
            column_scroll: Some(&app.column_scroll),
            matches: if table.query {
                crate::ui::table::Matches::none()
            } else {
                crate::ui::table::Matches::text(&table.rows.filter).named(table.names())
            },
            row_scroll: &app.row_scroll,
        },
        status,
        texts.title,
        error,
        ui::loading::EmptyState {
            no_items: texts.no_items,
            has_unfiltered_items: !table.rows.items.is_empty(),
        },
    );
    // The open list, drawn last so it lies over the table.
    if app.mode != Mode::FilterInput {
        return;
    }
    let Some(at) = table
        .dropdowns
        .iter()
        .position(|d| table.focus == InputFocus::Dropdown(d.id))
    else {
        return;
    };
    let dropdown = &table.dropdowns[at];
    if dropdown.options.is_empty() {
        return;
    }
    // Right of the list: a separator before each later control, the pages
    // and the border.
    let later: u16 = table.dropdowns[at + 1..]
        .iter()
        .map(|d| 3 + d.label.chars().count() as u16)
        .sum();
    let after = later + 3 + pagination.chars().count() as u16 + 2;
    crate::common::render_dropdown(
        frame,
        &dropdown.options,
        dropdown.highlighted,
        parts[0],
        after,
    );
}

#[cfg(test)]
mod title_tests {
    use super::count_title;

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
}

#[cfg(test)]
mod cost_tests {
    //! Moving through a long list must cost the same as through a short one:
    //! no key but `y` may order the rows or read a cell while no filter is
    //! typed. Cells here count their reads.
    use super::*;
    use std::cell::Cell as Count;

    thread_local! {
        static READS: Count<usize> = const { Count::new(0) };
    }

    struct Row(String);

    fn name(row: &Row) -> String {
        READS.with(|reads| reads.set(reads.get() + 1));
        row.0.clone()
    }

    const SPEC: Spec<Row> = &[("Name", name)];

    fn table(rows: usize) -> Table<Row> {
        let mut table = Table::new(SPEC);
        table.rows.items = (0..rows).map(|i| Row(format!("row-{i:05}"))).collect();
        table
    }

    /// Cell reads `action` costs on `table` in Normal mode.
    fn reads(table: &mut Table<Row>, action: &Action) -> usize {
        let (mut mode, mut page, mut error, mut scroll) = (Mode::Normal, String::new(), None, 0);
        let clipboard = crate::clipboard::ClipboardState::default();
        READS.with(|reads| reads.set(0));
        let selected = on_yank(action, || {
            let rows = table.filtered();
            table.rows.get_selected(&rows).map(|row| row.0.clone())
        });
        let keys = Keys {
            mode: &mut mode,
            page_input: &mut page,
            error_message: &mut error,
            error_scroll: &mut scroll,
            clipboard: &clipboard,
            selected_arn: selected,
        };
        input(table, keys, action);
        READS.with(Count::get)
    }

    #[test]
    fn moving_through_rows_reads_none_of_them() {
        let mut table = table(10_000);
        for action in [
            Action::NextItem,
            Action::PrevItem,
            Action::PageDown,
            Action::PageUp,
            Action::ExpandRow,
            Action::CollapseRow,
        ] {
            assert_eq!(reads(&mut table, &action), 0, "{action:?}");
        }
        assert_eq!(table.rows.selected, 0, "back where it started");
    }

    #[test]
    fn only_y_orders_the_rows() {
        let mut table = table(100);
        assert!(reads(&mut table, &Action::Yank) >= 100);
        assert_eq!(reads(&mut table, &Action::NextItem), 0);
    }

    #[test]
    fn a_typed_filter_counts_its_rows_without_ordering_them() {
        let mut table = table(100);
        table.rows.filter = "row-0009".into();
        assert_eq!(table.filtered_len(), 10);
        // Before a draw: one read per row to match, none for an order.
        assert_eq!(reads(&mut table, &Action::NextItem), 100);
        // Once drawn, the order on screen gives the count.
        assert_eq!(table.filtered().len(), 10);
        assert_eq!(reads(&mut table, &Action::NextItem), 0);
        assert_eq!(table.filtered_len(), 10);
    }

    #[test]
    fn a_query_table_counts_every_row() {
        let mut table = table(7).querying();
        table.rows.filter = "anything".into();
        assert_eq!(table.filtered_len(), 7);
    }
}
