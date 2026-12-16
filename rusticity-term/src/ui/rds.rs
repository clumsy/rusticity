use crate::app::App;
use crate::common::{
    filter_by_fields, render_pagination_text, ColumnId, InputFocus, SortDirection,
};
use crate::keymap::Mode;
use crate::rds::instance::Column;
use crate::table::{TableState, TableWindow};
use crate::ui::filter::{render_simple_filter, SimpleFilterConfig};
use crate::ui::format_title;
use crate::ui::loading::render_table;
use crate::ui::table::{expanded_from_columns, TableConfig};
use ratatui::prelude::*;
use rusticity_core::rds::RdsInstance;

pub const FILTER_CONTROLS: [InputFocus; 2] = [InputFocus::Filter, InputFocus::Pagination];

pub struct State {
    pub detail: crate::rds::detail::State,
    pub instances: TableState<RdsInstance>,
    pub input_focus: InputFocus,
    pub column_ids: Vec<ColumnId>,
    pub visible_column_ids: Vec<ColumnId>,
    pub(crate) inventory: crate::list_read::ListRead<RdsInstance>,
    /// ARN or identifier to enter once the list read completes.
    pub(crate) pending_focus: Option<String>,
    /// Chosen in Preferences; see `crate::sort`.
    pub sort: crate::sort::SortOrder,
}

impl Default for State {
    fn default() -> Self {
        Self {
            detail: crate::rds::detail::State::default(),
            instances: TableState::new(),
            input_focus: InputFocus::Filter,
            column_ids: Column::ids(),
            visible_column_ids: Column::default_visible_ids(),
            inventory: Default::default(),
            pending_focus: None,
            sort: default_sort(),
        }
    }
}

/// The table default order.
pub fn default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new(Column::Identifier.id(), SortDirection::Asc)
}

/// Header name and direction of the order in effect.
fn sort_header(state: &State) -> (String, SortDirection) {
    let order = state
        .sort
        .effective(default_sort(), &state.visible_column_ids);
    let name = Column::from_id(order.column)
        .map(|c| c.name())
        .unwrap_or_default();
    (name, order.direction)
}

impl State {
    /// Tab indicator status of the view on screen: the entered database, else
    /// the list.
    pub(crate) fn load_status(&self) -> crate::async_read::ReadStatus {
        if self.detail.source.is_some() {
            self.detail.read_status()
        } else {
            self.inventory.status()
        }
    }
}

pub fn filtered_instances(app: &App) -> Vec<&RdsInstance> {
    let state = &app.rds_state;
    let order = state
        .sort
        .effective(default_sort(), &state.visible_column_ids);
    let key = crate::table::order_key((&state.instances.filter, order));
    state
        .instances
        .ordered(key, |items| ordered_instances(state, items, order))
}

fn ordered_instances<'a>(
    state: &State,
    items: &'a [RdsInstance],
    order: crate::sort::SortOrder,
) -> Vec<&'a RdsInstance> {
    let terms = crate::column_filter::ColumnFilter::parse(
        &state.instances.filter,
        Column::ALL.map(|c| (c, c.name())),
    );
    let mut instances = filter_by_fields(items, terms.free(), |instance| {
        [
            &instance.identifier,
            &instance.engine,
            &instance.engine_version,
            &instance.status,
            &instance.instance_class,
            &instance.region,
            &instance.availability_zone,
            &instance.endpoint,
            &instance.arn,
            &instance.cluster_identifier,
            &instance.vpc,
            &instance.subnet_group,
        ]
    });
    terms.retain(&mut instances, |row, column| column.render(row).0);
    instances.sort_by(|a, b| a.identifier.cmp(&b.identifier));
    crate::sort::apply(&mut instances, order, |row, id| {
        Column::from_id(id)
            .map(|c| c.render(row).0)
            .unwrap_or_default()
    });
    instances
}

pub fn render_instances(frame: &mut Frame, app: &App, area: Rect) {
    if crate::rds::detail::active(app) {
        crate::rds::detail::render(frame, app, area);
        return;
    }
    let chunks = Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).split(area);
    let state = &app.rds_state;
    let sort_header = sort_header(state);
    let view = state
        .instances
        .prepare_view(filtered_instances(app), TableWindow::SelectedPage);
    let pagination = render_pagination_text(view.current_page, view.total_pages);
    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &state.instances.filter,
            placeholder: "Search by DB identifier, engine, status, class, AZ, or endpoint",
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
                "Databases",
                view.total_items,
                view.read_items,
                false,
            )),
            area: chunks[1],
            get_expanded_content: Some(Box::new(|instance| {
                expanded_from_columns(&columns, instance)
            })),
            column_scroll: Some(&app.column_scroll),
            matches: crate::ui::table::Matches::text(&state.instances.filter)
                .headed(Column::ALL.map(|c| c.name())),
            row_scroll: &app.row_scroll,
            is_active: app.mode == Mode::Normal,
        },
        state.inventory.status(),
        "Databases",
        state.inventory.error(),
        crate::ui::loading::EmptyState {
            no_items: "No databases in this Region.",
            has_unfiltered_items: !state.instances.items.is_empty(),
        },
    );
}

#[cfg(test)]
mod filter_tests {
    use super::*;

    fn instance(identifier: &str, engine: &str, status: &str) -> RdsInstance {
        RdsInstance {
            identifier: identifier.to_string(),
            engine: engine.to_string(),
            status: status.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn searches_multiple_fields_case_insensitively_and_keeps_identifier_sort() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.rds_state.instances.items = vec![
            instance("db-zeta", "postgres", "available"),
            instance("db-alpha", "mysql", "available"),
        ]
        .into();

        // Engine match returns only the mysql row.
        app.rds_state.instances.filter = "MYSQL".to_string();
        let f = filtered_instances(&app);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].identifier, "db-alpha");

        // Shared "available" status match → both, sorted by identifier ascending.
        app.rds_state.instances.filter = "available".to_string();
        let f = filtered_instances(&app);
        assert_eq!(
            f.iter().map(|i| i.identifier.as_str()).collect::<Vec<_>>(),
            ["db-alpha", "db-zeta"]
        );
    }

    #[test]
    fn empty_filter_returns_all_and_whitespace_is_significant() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.rds_state.instances.items = vec![instance("db-1", "postgres", "available")].into();

        app.rds_state.instances.filter = String::new();
        assert_eq!(filtered_instances(&app).len(), 1);

        // No trimming: a padded query must not match the tight field value.
        app.rds_state.instances.filter = " db-1 ".to_string();
        assert!(filtered_instances(&app).is_empty());
    }

    #[test]
    fn unicode_case_folding_matches() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.rds_state.instances.items = vec![instance("café-db", "postgres", "available")].into();
        app.rds_state.instances.filter = "CAFÉ".to_string();
        assert_eq!(filtered_instances(&app).len(), 1);
    }
}
