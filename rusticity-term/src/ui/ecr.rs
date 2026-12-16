use crate::app::App;
use crate::common::{
    filter_by_field, filter_by_fields, render_pagination_text, CyclicEnum, InputFocus,
    SortDirection,
};
use crate::ecr::image::{self, Image as EcrImage};
use crate::ecr::repo::{self, Repository as EcrRepository};
use crate::keymap::Mode;
use crate::table::{TableState, TableWindow};
use crate::ui::filter::{render_simple_filter, SimpleFilterConfig};
use crate::ui::table::{expanded_from_columns, render_table, Column, TableConfig};
use crate::ui::{format_title, render_tabs};
use ratatui::{prelude::*, widgets::*};

pub const FILTER_CONTROLS: [InputFocus; 2] = [InputFocus::Filter, InputFocus::Pagination];

pub struct State {
    /// Chosen in Preferences; see `crate::sort::Choice`.
    pub sort: crate::sort::Choice,
    pub repositories: TableState<EcrRepository>,
    pub(crate) inventory: crate::inventory_read::OwnedInventory<EcrRepository>,
    pub tab: Tab,
    pub current_repository: Option<String>,
    pub current_repository_uri: Option<String>,
    pub images: TableState<EcrImage>,
    pub input_focus: InputFocus,
    pub scan: crate::ecr::scan::State,
    pub page: crate::ecr::page::State,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    pub(crate) fn load_status(&self) -> crate::async_read::ReadStatus {
        self.inventory.status(&self.repositories)
    }

    pub fn new() -> Self {
        Self {
            sort: Default::default(),
            repositories: TableState::new(),
            inventory: Default::default(),
            tab: Tab::Private,
            current_repository: None,
            current_repository_uri: None,
            images: TableState::new(),
            input_focus: InputFocus::Filter,
            scan: crate::ecr::scan::State::default(),
            page: crate::ecr::page::State::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tab {
    Private,
    Public,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Private, Self::Public];
}

impl Tab {
    pub fn name(&self) -> &'static str {
        match self {
            Tab::Private => "Private",
            Tab::Public => "Public",
        }
    }
}

pub fn filtered_ecr_repositories(app: &App) -> Vec<&EcrRepository> {
    let order = app
        .ecr_state
        .sort
        .order(default_sort(), &app.ecr_repo_visible_column_ids);
    let table = &app.ecr_state.repositories;
    table.ordered(crate::table::order_key((&table.filter, order)), |items| {
        let filter = crate::column_filter::of::<EcrRepository, _>(
            &table.filter,
            crate::ecr::repo::Column::all(),
        );
        let mut rows = filter_by_field(items, filter.free(), |r| &r.name);
        filter.retain(&mut rows, |row, column| column.render(row).0);
        crate::sort::apply(&mut rows, order, |row, id| {
            crate::sort::cell(crate::ecr::repo::Column::from_id(id), row)
        });
        rows
    })
}

pub fn filtered_ecr_images(app: &App) -> Vec<&EcrImage> {
    let filter = crate::column_filter::of::<EcrImage, _>(
        &app.ecr_state.images.filter,
        crate::ecr::image::Column::all(),
    );
    let mut rows = filter_by_fields(&app.ecr_state.images.items, filter.free(), |img| {
        [&img.tag, &img.digest]
    });
    filter.retain(&mut rows, |row, column| column.render(row).0);
    rows
}

pub fn render_repositories(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    if app.ecr_state.current_repository.is_some() {
        if crate::ecr::scan::render(frame, app, area) {
            return;
        }
        if !crate::ecr::page::applicable(app) {
            return render_images(frame, app, area);
        }
        let parts = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).split(area);
        crate::ecr::page::ribbon(frame, app, parts[0]);
        match crate::ecr::page::tab(app) {
            crate::ecr::page::RepoTab::Images => render_images(frame, app, parts[1]),
            _ => crate::ecr::page::render(frame, app, parts[1]),
        }
    } else {
        render_repository_list(frame, app, area);
    }
}

pub fn render_repository_list(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Tabs
            Constraint::Length(3), // Filter
            Constraint::Min(0),    // Table
        ])
        .split(area);

    let tabs: Vec<(&str, Tab)> = Tab::ALL.iter().map(|tab| (tab.name(), *tab)).collect();
    render_tabs(frame, chunks[0], &tabs, &app.ecr_state.tab);

    let view = app
        .ecr_state
        .repositories
        .prepare_view(filtered_ecr_repositories(app), TableWindow::SelectedPage);
    let pagination = render_pagination_text(view.current_page, view.total_pages);

    render_simple_filter(
        frame,
        chunks[1],
        SimpleFilterConfig {
            filter_text: &app.ecr_state.repositories.filter,
            placeholder: "Search by repository substring",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.ecr_state.input_focus == InputFocus::Filter,
            is_pagination_focused: app.ecr_state.input_focus == InputFocus::Pagination,
        },
    );

    let tab_label = match app.ecr_state.tab {
        Tab::Private => "Private",
        Tab::Public => "Public",
    };
    let title = format_title(&format!(
        "{} repositories ({})",
        tab_label, view.total_items
    ));

    let columns: Vec<Box<dyn Column<EcrRepository>>> = app
        .ecr_repo_visible_column_ids
        .iter()
        .filter_map(|col_id| {
            repo::Column::from_id(col_id).map(|col| Box::new(col) as Box<dyn Column<EcrRepository>>)
        })
        .collect();

    let config = TableConfig {
        items: view.items,
        selected_index: view.selected_index,
        expanded_index: view.expanded_index,
        columns: &columns,
        sort_column: &repo_sort_header(app).0,
        sort_direction: repo_sort_header(app).1,
        title,
        area: chunks[2],
        get_expanded_content: Some(Box::new(|repo: &EcrRepository| {
            expanded_from_columns(&columns, repo)
        })),
        column_scroll: Some(&app.column_scroll),
        matches: crate::column_filter::marks::<EcrRepository, _>(
            &app.ecr_state.repositories.filter,
            crate::ecr::repo::Column::all(),
        ),
        row_scroll: &app.row_scroll,
        is_active: app.mode != Mode::FilterInput,
    };

    crate::ui::loading::render_table(
        frame,
        config,
        app.ecr_state.load_status(),
        tab_label,
        app.ecr_state.inventory.error(),
        crate::ui::loading::EmptyState {
            no_items: "No repositories in this account and Region.",
            has_unfiltered_items: !app.ecr_state.repositories.items.is_empty(),
        },
    );
}

pub fn render_images(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).split(area);
    let view = app
        .ecr_state
        .images
        .prepare_view(filtered_ecr_images(app), TableWindow::SelectedPage);
    let pagination = render_pagination_text(view.current_page, view.total_pages);
    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &app.ecr_state.images.filter,
            placeholder: "Search artifacts",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: true,
            is_pagination_focused: false,
        },
    );
    let columns: Vec<Box<dyn Column<EcrImage>>> = app
        .ecr_image_visible_column_ids
        .iter()
        .filter_map(|id| {
            image::Column::from_id(id).map(|col| Box::new(col) as Box<dyn Column<EcrImage>>)
        })
        .collect();
    render_table(
        frame,
        TableConfig {
            items: view.items,
            selected_index: view.selected_index,
            expanded_index: view.expanded_index,
            columns: &columns,
            sort_column: "Pushed at",
            sort_direction: SortDirection::Desc,
            title: format_title(&crate::ui::title::count(
                "Images",
                view.total_items,
                view.read_items,
                false,
            )),
            area: chunks[1],
            get_expanded_content: Some(Box::new(|image| expanded_from_columns(&columns, image))),
            column_scroll: Some(&app.column_scroll),
            matches: crate::column_filter::marks::<EcrImage, _>(
                &app.ecr_state.images.filter,
                crate::ecr::image::Column::all(),
            ),
            row_scroll: &app.row_scroll,
            is_active: app.mode != Mode::FilterInput,
        },
    );
}

/// Header of the order in effect: the chosen column, else the table default.
fn repo_sort_header(app: &App) -> (String, SortDirection) {
    app.ecr_state
        .sort
        .header(default_sort(), &app.ecr_repo_visible_column_ids, |id| {
            crate::sort::name::<EcrRepository, _>(crate::ecr::repo::Column::from_id(id))
        })
}

/// The order until a column is chosen in Sort by.
pub fn default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new(crate::ecr::repo::Column::Name.id(), SortDirection::Asc)
}

#[cfg(test)]
mod prepared_image_tests {
    use super::*;
    use crate::common::PageSize;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn images_use_their_own_page_size_and_safe_relative_selection() {
        let mut app = App::new_without_client("test".into(), None);
        app.ecr_state.repositories.page_size = PageSize::OneHundred;
        app.ecr_state.images.page_size = PageSize::Ten;
        app.ecr_state.images.items = (0..25)
            .map(|i| EcrImage {
                tag: format!("tag{i:02}"),
                digest: format!("digest{i:02}"),
                artifact_type: "Image".into(),
                pushed_at: String::new(),
                size_bytes: 0,
                uri: String::new(),
                last_pull_time: String::new(),
                ..Default::default()
            })
            .collect();
        app.ecr_state.images.selected = 12;
        app.ecr_state.images.expanded_item = Some(11);
        app.ecr_state.images.scroll_offset = 200; // Legacy scroll offsets must not underflow.
        let mut terminal = Terminal::new(TestBackend::new(240, 40)).unwrap();
        terminal.draw(|f| render_images(f, &app, f.area())).unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(text.contains("1 [2] 3"));
        assert!(text.contains("► tag12"));
        assert!(text.contains("▼ tag11"));
        assert!(!text.contains("tag09"));
        assert!(!text.contains("tag20"));
        app.ecr_state.images.filter = "no match".into();
        terminal.draw(|f| render_images(f, &app, f.area())).unwrap();
    }
}

#[cfg(test)]
mod image_filter_tests {
    use super::*;

    fn image(tag: &str, digest: &str) -> EcrImage {
        EcrImage {
            tag: tag.to_string(),
            digest: digest.to_string(),
            artifact_type: "Image".into(),
            pushed_at: String::new(),
            size_bytes: 0,
            uri: String::new(),
            last_pull_time: String::new(),
            ..Default::default()
        }
    }

    fn app_with(images: Vec<EcrImage>, filter: &str) -> App {
        let mut app = App::new_without_client("test".into(), None);
        app.ecr_state.images.items = images.into();
        app.ecr_state.images.filter = filter.to_string();
        app
    }

    #[test]
    fn matches_tag_or_digest_case_insensitively_and_preserves_order() {
        let app = app_with(
            vec![
                image("Latest", "sha256:AAA"),
                image("stable", "sha256:bbb"),
                image("dev", "sha256:ccc"),
            ],
            "SHA256:BBB",
        );
        let filtered = filtered_ecr_images(&app);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].tag, "stable");

        // Only tag/digest are searched — no new fields leaked in.
        let app = app_with(vec![image("v1", "sha256:ddd")], "LATEST");
        assert!(filtered_ecr_images(&app).is_empty());
    }

    #[test]
    fn empty_filter_returns_all_in_source_order() {
        let app = app_with(vec![image("b", "d2"), image("a", "d1")], "");
        let filtered = filtered_ecr_images(&app);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].tag, "b");
        assert_eq!(filtered[1].tag, "a");
    }

    #[test]
    fn unicode_case_insensitive_and_whitespace_is_significant() {
        let app = app_with(vec![image("café-build", "sha256:x")], "CAFÉ");
        assert_eq!(filtered_ecr_images(&app).len(), 1);
        // Whitespace is not trimmed — a padded query must not match a tight tag.
        let app = app_with(vec![image("cafe", "sha256:x")], " cafe ");
        assert!(filtered_ecr_images(&app).is_empty());
    }
}
