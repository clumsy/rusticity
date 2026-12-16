use crate::common::PageSize;

/// Which in-memory window an existing table renders. This does not fetch data
/// or interpret a service's continuation token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableWindow {
    /// A page aligned to the current selection (most service tables).
    SelectedPage,
    /// A sliding window starting at scroll_offset (e.g. CloudWatch log groups).
    ScrollOffset,
}

/// Render-ready rows and metadata from one filtered, ordered result set.
///
/// The vector owns references, not resources, and reuses the caller's allocation.
/// Indices refer to this visible window; counts refer to the full result set.
#[derive(Debug)]
pub struct PreparedTableView<'a, T> {
    pub items: Vec<&'a T>,
    pub total_items: usize,
    /// The rows of the table, before any filter.
    pub read_items: usize,
    pub current_page: usize,
    pub total_pages: usize,
    /// Preserves the renderer's saturating selection-offset convention. A stale
    /// selection may be outside items; preparation never changes navigation state.
    pub selected_index: usize,
    pub expanded_index: Option<usize>,
}

/// The rows of a table. Reads see a `Vec`; every write, through any `Vec`
/// method or a new list, gives the rows a new revision, so an order computed
/// for them is known to be out of date without comparing any row.
pub struct Rows<T> {
    rows: Vec<T>,
    revision: u64,
}

fn next_revision() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl<T> Rows<T> {
    pub fn into_inner(self) -> Vec<T> {
        self.rows
    }

    /// Changes with every write; never repeats.
    pub fn revision(&self) -> u64 {
        self.revision
    }
}

impl<T> Default for Rows<T> {
    fn default() -> Self {
        Vec::new().into()
    }
}

impl<T> From<Vec<T>> for Rows<T> {
    fn from(rows: Vec<T>) -> Self {
        Self {
            rows,
            revision: next_revision(),
        }
    }
}

impl<T, const N: usize> From<[T; N]> for Rows<T> {
    fn from(rows: [T; N]) -> Self {
        Vec::from(rows).into()
    }
}

impl<T> FromIterator<T> for Rows<T> {
    fn from_iter<I: IntoIterator<Item = T>>(rows: I) -> Self {
        rows.into_iter().collect::<Vec<_>>().into()
    }
}

impl<T: Clone> Clone for Rows<T> {
    fn clone(&self) -> Self {
        // The same rows: an order computed for them still holds.
        Self {
            rows: self.rows.clone(),
            revision: self.revision,
        }
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Rows<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.rows.fmt(f)
    }
}

impl<T> std::ops::Deref for Rows<T> {
    type Target = Vec<T>;
    fn deref(&self) -> &Vec<T> {
        &self.rows
    }
}

impl<T> std::ops::DerefMut for Rows<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        self.revision = next_revision();
        &mut self.rows
    }
}

impl<T> IntoIterator for Rows<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        self.rows.into_iter()
    }
}

impl<'a, T> IntoIterator for &'a Rows<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.rows.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut Rows<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        std::ops::DerefMut::deref_mut(self).iter_mut()
    }
}

impl<T: PartialEq<U>, U> PartialEq<Rows<U>> for Rows<T> {
    fn eq(&self, other: &Rows<U>) -> bool {
        self.rows == other.rows
    }
}

impl<T: PartialEq<U>, U> PartialEq<Vec<U>> for Rows<T> {
    fn eq(&self, other: &Vec<U>) -> bool {
        self.rows == *other
    }
}

impl<T: PartialEq<U>, U> PartialEq<[U]> for Rows<T> {
    fn eq(&self, other: &[U]) -> bool {
        self.rows == other
    }
}

impl<T: PartialEq<U>, U> PartialEq<&[U]> for Rows<T> {
    fn eq(&self, other: &&[U]) -> bool {
        self.rows == *other
    }
}

impl<T: PartialEq<U>, U, const N: usize> PartialEq<[U; N]> for Rows<T> {
    fn eq(&self, other: &[U; N]) -> bool {
        self.rows == *other
    }
}

/// The last order a view computed for the rows, by position, with what it
/// was computed for. A copy of a table starts with none.
#[derive(Default)]
pub(crate) struct Memo(std::cell::RefCell<Option<(u64, u64, Vec<usize>)>>);

impl Clone for Memo {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for Memo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Memo")
    }
}

#[cfg(test)]
thread_local! {
    /// Orders computed, for tests that check navigation computes none.
    pub(crate) static ORDERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Generic table state for list-based services
#[derive(Debug, Clone)]
pub struct TableState<T> {
    pub items: Rows<T>,
    pub(crate) memo: Memo,
    pub selected: usize,
    pub loading: bool,
    pub filter: String,
    pub page_size: PageSize,
    pub expanded_item: Option<usize>,
    pub scroll_offset: usize,
    pub next_token: Option<String>,
}

/// Where each of `picked` sits in `rows`, or None when one is not a row of
/// `rows` (nothing to remember then) or rows take no space.
fn positions<T>(rows: &[T], picked: &[&T]) -> Option<Vec<usize>> {
    let size = std::mem::size_of::<T>();
    if size == 0 {
        return None;
    }
    let base = rows.as_ptr() as usize;
    picked
        .iter()
        .map(|row| {
            let offset = (*row as *const T as usize).checked_sub(base)?;
            let at = offset / size;
            (offset % size == 0 && at < rows.len()).then_some(at)
        })
        .collect()
}

/// The `key` of [`TableState::ordered`]: a hash of everything besides the
/// rows that the order reads.
pub fn order_key(parts: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    parts.hash(&mut hasher);
    hasher.finish()
}

impl<T> Default for TableState<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> TableState<T> {
    pub fn new() -> Self {
        Self {
            items: Rows::default(),
            memo: Memo::default(),
            selected: 0,
            loading: false,
            filter: String::new(),
            page_size: PageSize::Fifty,
            expanded_item: None,
            scroll_offset: 0,
            next_token: None,
        }
    }

    /// The rows `order` keeps, in its order. It runs again only when the
    /// rows change or `key` does: `key` names everything else the order reads
    /// (the filter, the sort, a status filter), see [`order_key`]. Moving
    /// through a list, paging or drawing it again never orders it again.
    pub fn ordered<'a>(
        &'a self,
        key: u64,
        order: impl FnOnce(&'a [T]) -> Vec<&'a T>,
    ) -> Vec<&'a T> {
        let revision = self.items.revision();
        if let Some((rows, memo_key, positions)) = &*self.memo.0.borrow() {
            if *rows == revision && *memo_key == key {
                return positions.iter().map(|&at| &self.items[at]).collect();
            }
        }
        #[cfg(test)]
        ORDERS.with(|orders| orders.set(orders.get() + 1));
        let rows = order(&self.items);
        if let Some(positions) = positions(&self.items, &rows) {
            *self.memo.0.borrow_mut() = Some((revision, key, positions));
        }
        rows
    }

    /// How many rows the order kept, while it still holds for `key`.
    pub fn ordered_len(&self, key: u64) -> Option<usize> {
        match &*self.memo.0.borrow() {
            Some((rows, memo_key, positions))
                if *rows == self.items.revision() && *memo_key == key =>
            {
                Some(positions.len())
            }
            _ => None,
        }
    }

    pub fn filtered<F>(&self, predicate: F) -> Vec<&T>
    where
        F: Fn(&T) -> bool,
    {
        self.items.iter().filter(|item| predicate(item)).collect()
    }

    /// Prepare an already filtered and sorted result set for rendering.
    ///
    /// Keep service-specific filtering/sorting in the caller so rendering and
    /// actions continue to use the same ordering. Only in-memory windowing lives
    /// here: no loading, cursor advancement, selection reset, or resource clones.
    /// Stale positions produce an empty window instead of panicking.
    pub fn prepare_view<'a>(
        &self,
        mut items: Vec<&'a T>,
        window: TableWindow,
    ) -> PreparedTableView<'a, T> {
        let total_items = items.len();
        let page_size = self.page_size.value();
        let start = match window {
            TableWindow::SelectedPage => self.selected / page_size * page_size,
            TableWindow::ScrollOffset => self.scroll_offset,
        };
        let range = self.window_range(start, total_items);
        let expanded_index = self
            .expanded_item
            .filter(|idx| range.contains(idx))
            .map(|idx| idx - start);

        // Truncate before draining so only visible references need to be shifted.
        // No second page-sized Vec allocation (unlike slice.to_vec()).
        items.truncate(range.end);
        items.drain(..range.start);

        PreparedTableView {
            items,
            total_items,
            read_items: self.items.len(),
            current_page: start / page_size,
            total_pages: self.total_pages(total_items),
            selected_index: self.selected.saturating_sub(start),
            expanded_index,
        }
    }

    fn window_range(&self, start: usize, total_items: usize) -> std::ops::Range<usize> {
        start.min(total_items)
            ..start
                .saturating_add(self.page_size.value())
                .min(total_items)
    }

    pub fn paginate<'a>(&self, filtered: &'a [&'a T]) -> &'a [&'a T] {
        &filtered[self.window_range(self.scroll_offset, filtered.len())]
    }

    pub fn current_page(&self, _total_items: usize) -> usize {
        self.scroll_offset / self.page_size.value()
    }

    pub fn total_pages(&self, total_items: usize) -> usize {
        total_items.div_ceil(self.page_size.value())
    }

    pub fn next_item(&mut self, max: usize) {
        if max > 0 {
            let new_selected = (self.selected + 1).min(max - 1);
            if new_selected != self.selected {
                self.selected = new_selected;

                // Adjust scroll_offset if selection goes below viewport.
                // Uses effective_page_size = page_size - extra rows from expanded content.
                let page_size = self.page_size.value();
                if self.selected >= self.scroll_offset + page_size {
                    self.scroll_offset = self.selected - page_size + 1;
                }
            }
        }
    }

    /// Like `next_item` but accounts for `extra_rows_before_selected` occupied by
    /// expanded content that appears BEFORE the selected item in the viewport.
    /// Ensures scroll_offset advances so the selected item stays visible.
    pub fn next_item_with_expansion(&mut self, max: usize, extra_rows_before_selected: usize) {
        if max > 0 {
            let new_selected = (self.selected + 1).min(max - 1);
            if new_selected != self.selected {
                self.selected = new_selected;

                let page_size = self.page_size.value();

                // Standard scroll: ensure selected is within [scroll_offset, scroll_offset+page_size)
                if self.selected >= self.scroll_offset + page_size {
                    self.scroll_offset = self.selected - page_size + 1;
                }

                // Extra scroll: if expanded content above pushes selected below viewport
                let selected_visual_row =
                    self.selected.saturating_sub(self.scroll_offset) + extra_rows_before_selected;
                if selected_visual_row >= page_size {
                    let overflow = selected_visual_row.saturating_sub(page_size - 1);
                    self.scroll_offset += overflow;
                }
            }
        }
    }

    pub fn prev_item(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;

            // Adjust scroll_offset if selection goes above viewport
            if self.selected < self.scroll_offset {
                self.scroll_offset = self.selected;
            }
        }
    }

    pub fn page_down(&mut self, max: usize) {
        if max > 0 {
            let page_size = self.page_size.value();
            self.selected = (self.selected + 10).min(max - 1);

            // Snap scroll_offset to page boundary
            let current_page = self.selected / page_size;
            self.scroll_offset = current_page * page_size;
        }
    }

    pub fn page_up(&mut self) {
        let page_size = self.page_size.value();
        self.selected = self.selected.saturating_sub(10);

        // Snap scroll_offset to page boundary
        let current_page = self.selected / page_size;
        self.scroll_offset = current_page * page_size;
    }

    pub fn snap_to_page(&mut self) {
        let page_size = self.page_size.value();
        let current_page = self.selected / page_size;
        self.scroll_offset = current_page * page_size;
    }

    pub fn toggle_expand(&mut self) {
        self.expanded_item = if self.expanded_item == Some(self.selected) {
            None
        } else {
            Some(self.selected)
        };
    }

    /// After expanding an item, scroll up if the detail rows would go below the viewport.
    /// `detail_rows` = number of detail lines shown for the expanded item.
    /// `viewport_height` = visible rows in the table (area.height - 3 for borders+header).
    pub fn ensure_expansion_visible(&mut self, detail_rows: usize, viewport_height: usize) {
        if self.expanded_item != Some(self.selected) || detail_rows == 0 || viewport_height == 0 {
            return;
        }
        let page_size = self.page_size.value();
        // Visual row of selected item (0-indexed within current page)
        let selected_visual = self.selected.saturating_sub(self.scroll_offset);
        // After expansion, detail rows appear at selected_visual+1 .. selected_visual+detail_rows+1
        let last_detail_row = selected_visual + detail_rows;
        // Use min of page_size and viewport_height as effective display height
        let effective_height = page_size.min(viewport_height);
        if last_detail_row >= effective_height {
            // Need to scroll up so last detail row is visible
            let overflow = last_detail_row.saturating_sub(effective_height - 1);
            self.scroll_offset = self.scroll_offset.saturating_add(overflow);
        }
    }

    pub fn collapse(&mut self) {
        self.expanded_item = None;
    }

    pub fn expand(&mut self) {
        self.expanded_item = Some(self.selected);
    }

    pub fn is_expanded(&self) -> bool {
        self.expanded_item == Some(self.selected)
    }

    pub fn has_expanded_item(&self) -> bool {
        self.expanded_item.is_some()
    }

    pub fn goto_page(&mut self, page: usize, total_items: usize) {
        let page_size = self.page_size.value();
        let target = (page - 1) * page_size;
        let max = total_items.saturating_sub(1);
        self.selected = target.min(max);
        self.scroll_offset = target.min(total_items.saturating_sub(page_size));
    }

    pub fn reset(&mut self) {
        self.selected = 0;
        self.scroll_offset = 0;
        self.expanded_item = None;
    }

    /// Change the page size and return to the first page. Keeps the filter,
    /// so the visible list starts from the top rather than jumping to a sparse
    /// last page when the selection was near the end.
    pub fn set_page_size(&mut self, page_size: PageSize) {
        self.page_size = page_size;
        self.selected = 0;
        self.scroll_offset = 0;
        self.expanded_item = None;
    }

    pub fn get_selected<'a>(&self, filtered: &'a [&'a T]) -> Option<&'a T> {
        filtered.get(self.selected).copied()
    }

    /// Push a character to the filter and reset selection
    pub fn filter_push(&mut self, c: char) {
        self.filter.push(c);
        self.reset();
    }

    /// Pop a character from the filter and reset selection
    pub fn filter_pop(&mut self) {
        self.filter.pop();
        self.reset();
    }

    /// Clear the filter and reset selection
    pub fn filter_clear(&mut self) {
        self.filter.clear();
        self.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_table_state_default() {
        let state: TableState<String> = TableState::new();
        assert_eq!(state.selected, 0);
        assert!(!state.loading);
        assert_eq!(state.filter, "");
        assert_eq!(state.page_size, PageSize::Fifty);
        assert_eq!(state.expanded_item, None);
    }

    #[test]
    fn test_filtered() {
        let mut state = TableState::new();
        state.items = vec![
            "apple".to_string(),
            "banana".to_string(),
            "apricot".to_string(),
        ]
        .into();

        let filtered = state.filtered(|item| item.starts_with('a'));
        assert_eq!(filtered.len(), 2);
    }

    #[test]
    fn test_paginate() {
        let state = TableState::<String> {
            page_size: PageSize::Ten,
            selected: 0,
            ..TableState::new()
        };

        let items: Vec<String> = (0..25).map(|i| i.to_string()).collect();
        let refs: Vec<&String> = items.iter().collect();

        let page = state.paginate(&refs);
        assert_eq!(page.len(), 10);
    }

    #[test]
    fn test_navigation() {
        let mut state = TableState::<String>::new();

        state.next_item(10);
        assert_eq!(state.selected, 1);

        state.prev_item();
        assert_eq!(state.selected, 0);

        state.page_down(100);
        assert_eq!(state.selected, 10);

        state.page_up();
        assert_eq!(state.selected, 0);
    }

    #[test]
    fn test_expand_toggle() {
        let mut state = TableState::<String>::new();

        assert!(!state.is_expanded());

        state.toggle_expand();
        assert!(state.is_expanded());

        state.toggle_expand();
        assert!(!state.is_expanded());

        state.toggle_expand();
        state.collapse();
        assert!(!state.is_expanded());
    }

    #[test]
    fn test_next_item_with_expansion_scrolls_when_selection_goes_below_viewport() {
        // Regression: when an item is expanded with N detail rows, navigating past
        // the last visible item should scroll — not leave cursor below viewport.
        //
        // Setup: page_size=10, 20 items, expansion adds 4 detail rows before selected.
        // selected=5 at visual row 5+4=9 (last visible). Navigate to 6: visual=6+4=10 >= 10 → scroll.

        let mut state = TableState::<i32>::new();
        state.page_size = crate::common::PageSize::Ten; // page_size = 10
        state.items = (0..20).collect();
        state.scroll_offset = 0;
        state.selected = 5;

        // Navigate: extra_rows=4 before new selected=6 (expanded item is before 6)
        state.next_item_with_expansion(20, 4);

        assert_eq!(state.selected, 6, "selected must advance to 6");
        assert!(
            state.scroll_offset > 0,
            "scroll_offset must advance when expansion pushes selected off viewport; got {}",
            state.scroll_offset
        );
        let in_viewport =
            state.selected >= state.scroll_offset && state.selected < state.scroll_offset + 10;
        assert!(
            in_viewport,
            "selected={} must be within [{}, {})",
            state.selected,
            state.scroll_offset,
            state.scroll_offset + 10
        );
    }
}

#[cfg(test)]
mod ordered_tests {
    //! The order is computed once per rows and key: moving through the
    //! table reuses it, and any write to the rows or a new key computes it
    //! again, so an order is never shown for rows it was not computed for.
    use super::*;
    use std::cell::Cell;

    fn table() -> TableState<u32> {
        let mut table = TableState::new();
        table.items = vec![3, 1, 2].into();
        table
    }

    /// Descending, counting the times it runs.
    fn order<'a>(runs: &Cell<usize>, items: &'a [u32]) -> Vec<&'a u32> {
        runs.set(runs.get() + 1);
        let mut rows: Vec<&u32> = items.iter().collect();
        rows.sort_by(|a, b| b.cmp(a));
        rows
    }

    fn shown(table: &TableState<u32>, key: u64, runs: &Cell<usize>) -> Vec<u32> {
        table
            .ordered(key, |items| order(runs, items))
            .into_iter()
            .copied()
            .collect()
    }

    #[test]
    fn the_same_rows_and_key_reuse_the_order() {
        let (table, runs) = (table(), Cell::new(0));
        assert_eq!(shown(&table, 1, &runs), [3, 2, 1]);
        let mut moved = table;
        for _ in 0..10 {
            moved.next_item(3);
            moved.page_down(3);
            moved.prev_item();
            moved.toggle_expand();
            assert_eq!(shown(&moved, 1, &runs), [3, 2, 1]);
        }
        assert_eq!(runs.get(), 1, "navigation never orders again");
    }

    #[test]
    fn every_write_to_the_rows_orders_again() {
        let writes: [fn(&mut TableState<u32>); 6] = [
            |t| t.items = vec![5, 9].into(),
            |t| t.items.push(7),
            |t| t.items[0] = 0,
            |t| t.items.iter_mut().for_each(|row| *row += 10),
            |t| t.items.retain(|row| *row != 1),
            |t| t.items.clear(),
        ];
        for write in writes {
            let (mut table, runs) = (table(), Cell::new(0));
            shown(&table, 1, &runs);
            write(&mut table);
            let mut fresh: Vec<u32> = table.items.to_vec();
            fresh.sort_by(|a, b| b.cmp(a));
            assert_eq!(shown(&table, 1, &runs), fresh);
            assert_eq!(runs.get(), 2);
        }
    }

    #[test]
    fn another_key_orders_again_and_a_copy_starts_fresh() {
        let (table, runs) = (table(), Cell::new(0));
        shown(&table, 1, &runs);
        shown(&table, 2, &runs);
        assert_eq!(runs.get(), 2, "a new filter or sort");
        shown(&table, 2, &runs);
        assert_eq!(runs.get(), 2);
        let copy = table.clone();
        shown(&copy, 2, &runs);
        assert_eq!(runs.get(), 3);
        assert_eq!(table.ordered_len(2), Some(3));
        assert_eq!(table.ordered_len(1), None);
    }

    #[test]
    fn rows_that_take_no_space_are_ordered_every_time() {
        let mut table = TableState::<()>::new();
        table.items = vec![(), ()].into();
        let runs = Cell::new(0);
        for _ in 0..2 {
            let rows = table.ordered(1, |items| {
                runs.set(runs.get() + 1);
                items.iter().collect()
            });
            assert_eq!(rows.len(), 2);
        }
        assert_eq!(runs.get(), 2);
    }
}

#[cfg(test)]
mod prepared_view_tests {
    use super::*;

    #[test]
    fn preparation_reuses_allocation_and_keeps_filtered_sorted_order() {
        // Deliberately not Clone: preparing a view must only move references.
        #[derive(Debug)]
        struct Item(usize);
        let state = TableState {
            items: (0..30).map(Item).collect(),
            selected: 12,
            expanded_item: Some(11),
            page_size: PageSize::Ten,
            ..TableState::new()
        };
        let mut filtered = state.filtered(|item| item.0 % 2 == 0);
        filtered.sort_by_key(|item| std::cmp::Reverse(item.0));
        let allocation = filtered.as_ptr();
        let capacity = filtered.capacity();
        let view = state.prepare_view(filtered, TableWindow::SelectedPage);
        assert_eq!(view.items.as_ptr(), allocation);
        assert_eq!(view.items.capacity(), capacity);
        assert_eq!(
            view.items.iter().map(|item| item.0).collect::<Vec<_>>(),
            [8, 6, 4, 2, 0]
        );
        assert_eq!(
            (view.total_items, view.current_page, view.total_pages),
            (15, 1, 2)
        );
        assert_eq!(view.selected_index, 2);
        assert_eq!(view.expanded_index, Some(1));
    }

    #[test]
    fn window_modes_preserve_page_vs_sliding_scroll_behavior() {
        let state = TableState {
            items: (0..25).collect::<Vec<_>>().into(),
            selected: 14,
            scroll_offset: 7,
            expanded_item: Some(9),
            page_size: PageSize::Ten,
            ..TableState::new()
        };
        let page = state.prepare_view(state.items.iter().collect(), TableWindow::SelectedPage);
        let scroll = state.prepare_view(state.items.iter().collect(), TableWindow::ScrollOffset);
        assert_eq!(
            page.items,
            (10..20).collect::<Vec<_>>().iter().collect::<Vec<_>>()
        );
        assert_eq!(
            scroll.items,
            (7..17).collect::<Vec<_>>().iter().collect::<Vec<_>>()
        );
        assert_eq!(
            (page.current_page, page.selected_index, page.expanded_index),
            (1, 4, None)
        );
        assert_eq!(
            (
                scroll.current_page,
                scroll.selected_index,
                scroll.expanded_index
            ),
            (0, 7, Some(2))
        );
        assert_eq!(
            state.paginate(&state.items.iter().collect::<Vec<_>>()),
            scroll.items
        );
    }

    #[test]
    fn expansion_is_relative_and_only_present_inside_the_window() {
        let mut state = TableState {
            items: (0..25).collect::<Vec<_>>().into(),
            selected: 12,
            page_size: PageSize::Ten,
            ..TableState::new()
        };
        for (expanded, expected) in [
            (None, None),
            (Some(9), None),
            (Some(10), Some(0)),
            (Some(19), Some(9)),
            (Some(20), None),
            (Some(usize::MAX), None),
        ] {
            state.expanded_item = expanded;
            let view = state.prepare_view(state.items.iter().collect(), TableWindow::SelectedPage);
            assert_eq!(view.expanded_index, expected);
        }
    }

    #[test]
    fn empty_and_stale_positions_are_safe_and_do_not_mutate_state() {
        for window in [TableWindow::SelectedPage, TableWindow::ScrollOffset] {
            for len in [0, 3, 10] {
                let state = TableState {
                    items: (0..len).collect::<Vec<_>>().into(),
                    selected: usize::MAX,
                    scroll_offset: usize::MAX,
                    expanded_item: Some(usize::MAX),
                    filter: "unchanged".into(),
                    next_token: Some("server-cursor".into()),
                    page_size: PageSize::Ten,
                    ..TableState::new()
                };
                let view = state.prepare_view(state.items.iter().collect(), window);
                assert!(view.items.is_empty());
                assert_eq!(view.expanded_index, None);
                assert_eq!(view.total_items, len);
                assert_eq!(view.total_pages, len.div_ceil(10));
                assert!(state
                    .paginate(&state.items.iter().collect::<Vec<_>>())
                    .is_empty());
                assert_eq!(state.selected, usize::MAX);
                assert_eq!(state.scroll_offset, usize::MAX);
                assert_eq!(state.expanded_item, Some(usize::MAX));
                assert_eq!(state.filter, "unchanged");
                assert_eq!(state.next_token.as_deref(), Some("server-cursor"));
            }
        }
    }

    #[test]
    fn prepared_views_match_existing_arithmetic_at_all_page_sizes() {
        for page_size in [
            PageSize::Ten,
            PageSize::TwentyFive,
            PageSize::Fifty,
            PageSize::OneHundred,
        ] {
            let size = page_size.value();
            for len in [0, 1, size - 1, size, size + 1, 2 * size + 3] {
                let mut state = TableState {
                    items: (0..len).collect::<Vec<_>>().into(),
                    page_size,
                    ..TableState::new()
                };
                for selected in 0..len.max(1) {
                    state.selected = selected;
                    state.scroll_offset = selected.saturating_sub(3);
                    for window in [TableWindow::SelectedPage, TableWindow::ScrollOffset] {
                        let start = match window {
                            TableWindow::SelectedPage => selected / size * size,
                            TableWindow::ScrollOffset => state.scroll_offset,
                        };
                        let end = (start + size).min(len);
                        let view = state.prepare_view(state.items.iter().collect(), window);
                        assert_eq!(
                            view.items,
                            state.items[start..end].iter().collect::<Vec<_>>()
                        );
                        assert_eq!(view.selected_index, selected.saturating_sub(start));
                        assert_eq!(view.current_page, start / size);
                        assert_eq!(view.total_pages, len.div_ceil(size));
                        assert!(view.items.len() <= size);
                    }
                }
            }
        }
    }

    #[test]
    fn scrolling_selection_before_window_keeps_saturating_convention() {
        let state = TableState {
            items: (0..20).collect::<Vec<_>>().into(),
            selected: 3,
            scroll_offset: 7,
            page_size: PageSize::Ten,
            ..TableState::new()
        };
        let view = state.prepare_view(state.items.iter().collect(), TableWindow::ScrollOffset);
        assert_eq!(view.items[0], &7);
        assert_eq!(view.selected_index, 0);
    }
}
