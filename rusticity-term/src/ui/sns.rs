use crate::async_read::{AsyncRead, ReadStatus};
use crate::{
    app::App,
    common::{filter_by_fields, render_pagination_text, ColumnId, InputFocus, SortDirection},
    keymap::Mode,
    sns::columns::Column,
    table::{TableState, TableWindow},
    ui::{
        filter::{render_simple_filter, SimpleFilterConfig},
        format_title,
        loading::render_table,
        table::{expanded_from_columns, TableConfig},
    },
};
use ratatui::prelude::*;
use rusticity_core::SnsTopic;

pub struct State {
    /// Chosen in Preferences; see `crate::sort::Choice`.
    pub sort: crate::sort::Choice,
    /// The Tags of an entered topic, Key ascending until chosen.
    pub tags_sort: crate::sort::SortOrder,
    pub topics: TableState<SnsTopic>,
    pub subscriptions: crate::sns::subscriptions::State,
    pub input_focus: InputFocus,
    pub column_ids: Vec<ColumnId>,
    pub visible_column_ids: Vec<ColumnId>,
    /// Owned background read backing the root Topics inventory.
    pub(crate) inventory: AsyncRead<Vec<SnsTopic>>,
    /// Inline error from the most recent inventory read; never an ErrorModal.
    pub(crate) inventory_error: Option<String>,
    /// Topic ARN/name a finder navigation queued to select once rows arrive.
    pub pending_focus: Option<String>,
    pub(crate) open_after_load: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            sort: Default::default(),
            tags_sort: crate::tags::default_sort(),
            topics: TableState::new(),
            subscriptions: crate::sns::subscriptions::State::default(),
            input_focus: InputFocus::Filter,
            column_ids: Column::ids(),
            visible_column_ids: Column::default_visible_ids(),
            inventory: AsyncRead::default(),
            inventory_error: None,
            pending_focus: None,
            open_after_load: false,
        }
    }
}
impl State {
    /// Root inventory read status. Legacy blocking loaders and seeded fixtures
    /// populate rows without touching the AsyncRead, leaving it Idle: treat a
    /// populated-but-Idle inventory as Ready so the table still renders, while
    /// an empty Idle inventory stays "Not loaded" rather than claiming empty.
    pub(crate) fn load_status(&self) -> ReadStatus {
        if self.subscriptions.topic.is_some() {
            // The tab on screen: its own read, or the part of it it shows.
            return self.subscriptions.tab_status().0;
        }
        match self.inventory.status() {
            ReadStatus::Ready { .. } if self.inventory_error.is_some() => ReadStatus::Failed,
            ReadStatus::Idle if !self.topics.items.is_empty() => self.inventory.ready(),
            status => status,
        }
    }
}
pub fn filtered_topics(app: &App) -> Vec<&SnsTopic> {
    let state = &app.sns_state;
    let order = state.sort.order(default_sort(), &state.visible_column_ids);
    let key = crate::table::order_key((&state.topics.filter, order));
    state
        .topics
        .ordered(key, |items| ordered_topics(state, items))
}

fn ordered_topics<'a>(state: &State, items: &'a [SnsTopic]) -> Vec<&'a SnsTopic> {
    let terms = crate::column_filter::ColumnFilter::parse(
        &state.topics.filter,
        Column::ALL.map(|c| (c, c.name())),
    );
    let mut rows = filter_by_fields(items, terms.free(), |topic| {
        [&topic.name, &topic.arn, &topic.topic_type]
    });
    terms.retain(&mut rows, |row, column| column.render(row).0);
    rows.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.arn.cmp(&b.arn)));
    state.sort.apply(
        &mut rows,
        default_sort(),
        &state.visible_column_ids,
        |row, id| {
            Column::from_id(id)
                .map(|c| c.render(row).0)
                .unwrap_or_default()
        },
    );
    rows
}
pub fn render_topics(frame: &mut Frame, app: &App, area: Rect) {
    if app.sns_state.subscriptions.topic.is_some() {
        crate::sns::subscriptions::render(frame, app, area);
        return;
    }
    let chunks = Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).split(area);
    let state = &app.sns_state;
    let view = state
        .topics
        .prepare_view(filtered_topics(app), TableWindow::SelectedPage);
    let pagination = render_pagination_text(view.current_page, view.total_pages);
    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &state.topics.filter,
            placeholder: "Search by name, ARN, or type",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: state.input_focus == InputFocus::Filter,
            is_pagination_focused: state.input_focus == InputFocus::Pagination,
        },
    );
    let columns: Vec<_> = state
        .visible_column_ids
        .iter()
        .filter_map(|id| Column::from_id(id))
        .map(Column::into_table_column)
        .collect();
    let expanded_columns: Vec<_> = Column::ALL
        .into_iter()
        .map(Column::into_table_column)
        .collect();
    let sort_header =
        app.sns_state
            .sort
            .header(default_sort(), &app.sns_state.visible_column_ids, |id| {
                Column::from_id(id).map(|c| c.name())
            });
    render_table(
        frame,
        TableConfig {
            items: view.items,
            selected_index: view.selected_index,
            expanded_index: view.expanded_index,
            columns: &columns,
            sort_column: &sort_header.0,
            sort_direction: sort_header.1,
            title: format_title(&crate::ui::title::count(
                "Topics",
                view.total_items,
                view.read_items,
                false,
            )),
            area: chunks[1],
            get_expanded_content: Some(Box::new(|topic| {
                expanded_from_columns(&expanded_columns, topic)
            })),
            column_scroll: Some(&app.column_scroll),
            matches: crate::ui::table::Matches::text(&state.topics.filter)
                .headed(Column::ALL.map(|c| c.name())),
            row_scroll: &app.row_scroll,
            is_active: app.mode == Mode::Normal,
        },
        state.load_status(),
        "Topics",
        state.inventory_error.as_deref(),
        crate::ui::loading::EmptyState {
            no_items: "No topics found.",
            has_unfiltered_items: !state.topics.items.is_empty(),
        },
    );
}

/// The order until a column is chosen in Sort by.
pub fn default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new(Column::Name.id(), SortDirection::Asc)
}

#[cfg(test)]
mod filter_tests {
    use super::*;

    fn topic(name: &str, arn: &str, topic_type: &str) -> SnsTopic {
        SnsTopic {
            name: name.to_string(),
            arn: arn.to_string(),
            topic_type: topic_type.to_string(),
        }
    }

    #[test]
    fn searches_name_arn_type_case_insensitively_and_sorts_by_name_then_arn() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.sns_state.topics.items = vec![
            topic("zeta", "arn:aws:sns:us-east-1:1:zeta", "Standard"),
            topic("alpha", "arn:aws:sns:us-east-1:1:alpha", "FIFO"),
        ]
        .into();

        // Type match (case-insensitive).
        app.sns_state.topics.filter = "fifo".to_string();
        let f = filtered_topics(&app);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].name, "alpha");

        // Shared ARN substring → both, sorted by name ascending.
        app.sns_state.topics.filter = "arn:aws:sns".to_string();
        let f = filtered_topics(&app);
        assert_eq!(
            f.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["alpha", "zeta"]
        );
    }

    #[test]
    fn empty_filter_returns_all_and_whitespace_is_significant() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.sns_state.topics.items = vec![topic("alpha", "arn:1", "Standard")].into();

        app.sns_state.topics.filter = String::new();
        assert_eq!(filtered_topics(&app).len(), 1);

        app.sns_state.topics.filter = " alpha ".to_string();
        assert!(filtered_topics(&app).is_empty());
    }
}
