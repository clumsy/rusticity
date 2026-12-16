use crate::app::App;
use crate::common::{
    filter_by_fields, format_bytes, format_duration_seconds, format_memory_mb,
    render_pagination_text, ColumnId, CyclicEnum, InputFocus, SortDirection,
};
use crate::keymap::Mode;
use crate::lambda::{
    format_architecture, format_runtime, parse_layer_arn, Alias, AliasColumn,
    Application as LambdaApplication, ApplicationColumn, Function as LambdaFunction,
    FunctionColumn as LambdaColumn, Layer, LayerColumn, Resource, ResourceColumn, Version,
    VersionColumn,
};
use crate::table::{TableState, TableWindow};
use crate::ui::filter::{render_simple_filter, SimpleFilterConfig};
use crate::ui::table::{
    expanded_from_columns, plain_expanded_content, Column as TableColumn, TableConfig,
};
use crate::ui::{
    calculate_dynamic_height, format_expansion_text, format_title, labeled_field,
    render_fields_with_dynamic_columns, render_tabs, section_header, vertical,
};
use ratatui::{prelude::*, widgets::*};

pub const FILTER_CONTROLS: [InputFocus; 2] = [InputFocus::Filter, InputFocus::Pagination];

pub struct State {
    /// Chosen in Preferences; see `crate::sort::Choice`.
    pub sort: crate::sort::Choice,
    pub table: TableState<LambdaFunction>,
    /// Tab-owned background read backing `table`.
    pub(crate) inventory: crate::inventory_read::OwnedInventory<LambdaFunction>,
    pub current_function: Option<String>,
    pub current_version: Option<String>,
    pub current_alias: Option<String>,
    pub detail_tab: DetailTab,
    pub version_detail_tab: VersionDetailTab,
    pub function_visible_column_ids: Vec<ColumnId>,
    pub function_column_ids: Vec<ColumnId>,
    pub version_table: TableState<Version>,
    pub version_visible_column_ids: Vec<String>,
    pub version_column_ids: Vec<String>,
    pub alias_table: TableState<Alias>,
    pub alias_visible_column_ids: Vec<String>,
    pub alias_column_ids: Vec<String>,
    pub layer_visible_column_ids: Vec<String>,
    pub layer_column_ids: Vec<String>,
    pub input_focus: InputFocus,
    pub version_input_focus: InputFocus,
    pub alias_input_focus: InputFocus,
    pub layer_selected: usize,
    pub layer_expanded: Option<usize>,
    pub monitoring_scroll: usize,
    /// Rows of the General configuration pane scrolled off the top, and the
    /// most the last render could scroll.
    pub config_scroll: usize,
    pub config_scroll_max: std::cell::Cell<usize>,
    pub metric_data_invocations: Vec<(i64, f64)>,
    pub metric_data_duration_min: Vec<(i64, f64)>,
    pub metric_data_duration_avg: Vec<(i64, f64)>,
    pub metric_data_duration_max: Vec<(i64, f64)>,
    pub metric_data_errors: Vec<(i64, f64)>,
    pub metric_data_success_rate: Vec<(i64, f64)>,
    pub metric_data_throttles: Vec<(i64, f64)>,
    pub metric_data_concurrent_executions: Vec<(i64, f64)>,
    pub metric_data_recursive_invocations_dropped: Vec<(i64, f64)>,
    pub metric_data_async_event_age_min: Vec<(i64, f64)>,
    pub metric_data_async_event_age_avg: Vec<(i64, f64)>,
    pub metric_data_async_event_age_max: Vec<(i64, f64)>,
    pub metric_data_async_events_received: Vec<(i64, f64)>,
    pub metric_data_async_events_dropped: Vec<(i64, f64)>,
    pub metric_data_destination_delivery_failures: Vec<(i64, f64)>,
    pub metric_data_dead_letter_errors: Vec<(i64, f64)>,
    pub metric_data_iterator_age: Vec<(i64, f64)>,
    /// Tab-owned reads of the entered function: Versions, Aliases, Monitor.
    pub(crate) detail: crate::lambda::detail::Reads,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    /// Tab indicator status: the read the entered function shows, else the
    /// root inventory read, which owns the rows a function is opened from.
    pub(crate) fn load_status(&self) -> crate::async_read::ReadStatus {
        crate::lambda::detail::status(self).unwrap_or_else(|| self.inventory.status(&self.table))
    }

    /// A Monitor read is queued or running.
    pub(crate) fn is_metrics_loading(&self) -> bool {
        crate::lambda::detail::metrics_busy(self)
    }

    pub fn new() -> Self {
        Self {
            sort: Default::default(),
            table: TableState::new(),
            inventory: Default::default(),
            current_function: None,
            current_version: None,
            current_alias: None,
            detail_tab: DetailTab::Code,
            version_detail_tab: VersionDetailTab::Code,
            function_visible_column_ids: LambdaColumn::visible(),
            function_column_ids: LambdaColumn::ids(),
            version_table: TableState::new(),
            version_visible_column_ids: VersionColumn::shown()
                .iter()
                .map(|c| c.name().to_string())
                .collect(),
            version_column_ids: VersionColumn::all()
                .iter()
                .map(|c| c.name().to_string())
                .collect(),
            alias_table: TableState::new(),
            alias_visible_column_ids: AliasColumn::shown()
                .iter()
                .map(|c| c.name().to_string())
                .collect(),
            alias_column_ids: AliasColumn::all()
                .iter()
                .map(|c| c.name().to_string())
                .collect(),
            layer_visible_column_ids: LayerColumn::all()
                .iter()
                .map(|c| c.name().to_string())
                .collect(),
            layer_column_ids: LayerColumn::all()
                .iter()
                .map(|c| c.name().to_string())
                .collect(),
            input_focus: InputFocus::Filter,
            version_input_focus: InputFocus::Filter,
            alias_input_focus: InputFocus::Filter,
            layer_selected: 0,
            layer_expanded: None,
            monitoring_scroll: 0,
            config_scroll: 0,
            config_scroll_max: Default::default(),
            metric_data_invocations: Vec::new(),
            metric_data_duration_min: Vec::new(),
            metric_data_duration_avg: Vec::new(),
            metric_data_duration_max: Vec::new(),
            metric_data_errors: Vec::new(),
            metric_data_success_rate: Vec::new(),
            metric_data_throttles: Vec::new(),
            metric_data_concurrent_executions: Vec::new(),
            metric_data_recursive_invocations_dropped: Vec::new(),
            metric_data_async_event_age_min: Vec::new(),
            metric_data_async_event_age_avg: Vec::new(),
            metric_data_async_event_age_max: Vec::new(),
            metric_data_async_events_received: Vec::new(),
            metric_data_async_events_dropped: Vec::new(),
            metric_data_destination_delivery_failures: Vec::new(),
            metric_data_dead_letter_errors: Vec::new(),
            metric_data_iterator_age: Vec::new(),
            detail: Default::default(),
        }
    }

    /// Drop every Monitor chart series and scroll back to the first chart.
    pub(crate) fn clear_metrics(&mut self) {
        self.monitoring_scroll = 0;
        self.metric_data_invocations.clear();
        self.metric_data_duration_min.clear();
        self.metric_data_duration_avg.clear();
        self.metric_data_duration_max.clear();
        self.metric_data_errors.clear();
        self.metric_data_success_rate.clear();
        self.metric_data_throttles.clear();
        self.metric_data_concurrent_executions.clear();
        self.metric_data_recursive_invocations_dropped.clear();
        self.metric_data_async_event_age_min.clear();
        self.metric_data_async_event_age_avg.clear();
        self.metric_data_async_event_age_max.clear();
        self.metric_data_async_events_received.clear();
        self.metric_data_async_events_dropped.clear();
        self.metric_data_destination_delivery_failures.clear();
        self.metric_data_dead_letter_errors.clear();
        self.metric_data_iterator_age.clear();
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DetailTab {
    Code,
    Monitor,
    Configuration,
    Aliases,
    Versions,
}

impl CyclicEnum for DetailTab {
    const ALL: &'static [Self] = &[
        Self::Code,
        Self::Monitor,
        Self::Configuration,
        Self::Aliases,
        Self::Versions,
    ];
}

impl DetailTab {
    pub const VERSION_TABS: &'static [Self] = &[Self::Code, Self::Monitor, Self::Configuration];

    pub fn name(&self) -> &'static str {
        match self {
            DetailTab::Code => "Code",
            DetailTab::Monitor => "Monitor",
            DetailTab::Configuration => "Configuration",
            DetailTab::Aliases => "Aliases",
            DetailTab::Versions => "Versions",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VersionDetailTab {
    Code,
    Monitor,
    Configuration,
}

impl CyclicEnum for VersionDetailTab {
    const ALL: &'static [Self] = &[Self::Code, Self::Monitor, Self::Configuration];
}

impl VersionDetailTab {
    pub fn name(&self) -> &'static str {
        match self {
            VersionDetailTab::Code => "Code",
            VersionDetailTab::Monitor => "Monitor",
            VersionDetailTab::Configuration => "Configuration",
        }
    }

    pub fn to_detail_tab(&self) -> DetailTab {
        match self {
            VersionDetailTab::Code => DetailTab::Code,
            VersionDetailTab::Monitor => DetailTab::Monitor,
            VersionDetailTab::Configuration => DetailTab::Configuration,
        }
    }

    pub fn from_detail_tab(tab: DetailTab) -> Self {
        match tab {
            DetailTab::Code => VersionDetailTab::Code,
            DetailTab::Monitor => VersionDetailTab::Monitor,
            _ => VersionDetailTab::Configuration,
        }
    }
}

pub struct ApplicationState {
    /// Chosen in Preferences; see `crate::sort::Choice`.
    pub sort: crate::sort::Choice,
    pub table: TableState<LambdaApplication>,
    /// Tab-owned background read backing `table`.
    pub(crate) inventory: crate::inventory_read::OwnedInventory<LambdaApplication>,
    pub input_focus: InputFocus,
    pub current_application: Option<String>,
    pub detail_tab: ApplicationDetailTab,
    /// The stack resources of the entered application.
    pub resources: TableState<Resource>,
    /// Tab-owned background read backing `resources`.
    pub(crate) resources_read: crate::inventory_read::OwnedInventory<Resource>,
    pub resource_input_focus: InputFocus,
}

#[derive(Debug, Clone, Copy, PartialEq)]
/// The application tabs Rusticity reads; Deployments and Monitoring are
/// not read, so they are not shown.
pub enum ApplicationDetailTab {
    Overview,
}

impl CyclicEnum for ApplicationDetailTab {
    const ALL: &'static [Self] = &[Self::Overview];
}

impl ApplicationDetailTab {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Overview => "Overview",
        }
    }
}

impl Default for ApplicationState {
    fn default() -> Self {
        Self::new()
    }
}

impl ApplicationState {
    /// Tab indicator status: the resources read of the entered application,
    /// else the application list read.
    pub(crate) fn load_status(&self) -> crate::async_read::ReadStatus {
        if self.current_application.is_some() {
            self.resources_read.status(&self.resources)
        } else {
            self.inventory.status(&self.table)
        }
    }

    pub fn new() -> Self {
        Self {
            sort: Default::default(),
            table: TableState::new(),
            inventory: Default::default(),
            input_focus: InputFocus::Filter,
            current_application: None,
            detail_tab: ApplicationDetailTab::Overview,
            resources: TableState::new(),
            resources_read: Default::default(),
            resource_input_focus: InputFocus::Filter,
        }
    }
}

pub fn render_functions(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    if app.lambda_state.current_alias.is_some() {
        render_alias_detail(frame, app, area);
        return;
    }

    if app.lambda_state.current_version.is_some() {
        render_version_detail(frame, app, area);
        return;
    }

    if app.lambda_state.current_function.is_some() {
        render_detail(frame, app, area);
        return;
    }

    let chunks = vertical(
        [
            Constraint::Length(3), // Filter
            Constraint::Min(0),    // Table
        ],
        area,
    );

    // Filter
    // The rows Enter, `y` and the keys act on, in the order chosen.
    let view = app
        .lambda_state
        .table
        .prepare_view(filtered_lambda_functions(app), TableWindow::SelectedPage);
    let pagination = render_pagination_text(view.current_page, view.total_pages);

    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &app.lambda_state.table.filter,
            placeholder: "Filter by attributes or search by keyword",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.lambda_state.input_focus == InputFocus::Filter,
            is_pagination_focused: app.lambda_state.input_focus == InputFocus::Pagination,
        },
    );

    // Table

    let title = format_title(&crate::ui::title::count(
        "Lambda functions",
        view.total_items,
        view.read_items,
        false,
    ));

    let mut columns: Vec<Box<dyn TableColumn<LambdaFunction>>> = vec![];
    for col_id in &app.lambda_state.function_visible_column_ids {
        if let Some(column) = LambdaColumn::from_id(col_id) {
            columns.push(Box::new(column));
        }
    }

    let sort_header = app.lambda_state.sort.header(
        default_sort(),
        &app.lambda_state.function_visible_column_ids,
        |id| crate::sort::name::<LambdaFunction, _>(LambdaColumn::from_id(id)),
    );
    let config = TableConfig {
        items: view.items,
        selected_index: view.selected_index,
        expanded_index: view.expanded_index,
        columns: &columns,
        sort_column: &sort_header.0,
        sort_direction: sort_header.1,
        title,
        area: chunks[1],
        get_expanded_content: Some(Box::new(|func: &LambdaFunction| {
            expanded_from_columns(&columns, func)
        })),
        column_scroll: Some(&app.column_scroll),
        matches: crate::column_filter::marks::<LambdaFunction, _>(
            &app.lambda_state.table.filter,
            LambdaColumn::all(),
        ),
        row_scroll: &app.row_scroll,
        is_active: app.mode != Mode::FilterInput,
    };

    crate::ui::loading::render_table(
        frame,
        config,
        app.lambda_state.load_status(),
        "Lambda functions",
        app.lambda_state.inventory.error(),
        crate::ui::loading::EmptyState {
            no_items: "No functions in this Region.",
            has_unfiltered_items: !app.lambda_state.table.items.is_empty(),
        },
    );
}

pub fn render_detail(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    // Build overview lines first to calculate height
    let overview_lines = current_function(app)
        .map(|func| function_overview_lines(app, func))
        .unwrap_or_default();

    let overview_height = if overview_lines.is_empty() {
        0
    } else {
        calculate_dynamic_height(&overview_lines, area.width.saturating_sub(4)) + 2
    };

    let chunks = vertical(
        [
            Constraint::Length(overview_height),
            Constraint::Length(1), // Tabs
            Constraint::Min(0),    // Content
        ],
        area,
    );

    // Function overview
    if !overview_lines.is_empty() {
        let overview_block = Block::default()
            .title(format_title("Function overview"))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default());

        let overview_inner = overview_block.inner(chunks[0]);
        frame.render_widget(overview_block, chunks[0]);
        render_fields_with_dynamic_columns(frame, overview_inner, overview_lines);
    }

    // Tabs
    let tabs: Vec<(&str, DetailTab)> = DetailTab::ALL
        .iter()
        .map(|tab| (tab.name(), *tab))
        .collect();

    render_tabs(frame, chunks[1], &tabs, &app.lambda_state.detail_tab);

    // Content area
    if app.lambda_state.detail_tab == DetailTab::Code {
        render_code(frame, app, chunks[2]);
    } else if app.lambda_state.detail_tab == DetailTab::Monitor {
        render_monitor(frame, app, chunks[2]);
    } else if app.lambda_state.detail_tab == DetailTab::Configuration {
        render_general_configuration(frame, app, chunks[2]);
    } else if app.lambda_state.detail_tab == DetailTab::Versions {
        // Versions tab
        let version_chunks = vertical(
            [
                Constraint::Length(3), // Filter
                Constraint::Min(0),    // Table
            ],
            chunks[2],
        );

        // Filter
        let view = app
            .lambda_state
            .version_table
            .prepare_view(filtered_versions(app), TableWindow::SelectedPage);
        let pagination = render_pagination_text(view.current_page, view.total_pages);

        render_simple_filter(
            frame,
            version_chunks[0],
            SimpleFilterConfig {
                filter_text: &app.lambda_state.version_table.filter,
                placeholder: "Filter by attributes or search by keyword",
                pagination: &pagination,
                mode: app.mode,
                is_input_focused: app.lambda_state.version_input_focus == InputFocus::Filter,
                is_pagination_focused: app.lambda_state.version_input_focus
                    == InputFocus::Pagination,
            },
        );

        // Table

        let title = format_title(&crate::ui::title::count(
            "Versions",
            view.total_items,
            view.read_items,
            false,
        ));

        let mut columns: Vec<Box<dyn TableColumn<Version>>> = vec![];
        for col_name in &app.lambda_state.version_visible_column_ids {
            let column = match col_name.as_str() {
                "Version" => Some(VersionColumn::Version),
                "Aliases" => Some(VersionColumn::Aliases),
                "Description" => Some(VersionColumn::Description),
                "Last modified" => Some(VersionColumn::LastModified),
                "Architecture" => Some(VersionColumn::Architecture),
                "Runtime" => Some(VersionColumn::Runtime),
                "Code size" => Some(VersionColumn::CodeSize),
                "Code SHA256" => Some(VersionColumn::CodeSha256),
                _ => None,
            };
            if let Some(c) = column {
                columns.push(c.to_column());
            }
        }

        let config = TableConfig {
            items: view.items,
            selected_index: view.selected_index,
            expanded_index: view.expanded_index,
            columns: &columns,
            sort_column: "Version",
            sort_direction: SortDirection::Desc,
            title,
            area: version_chunks[1],
            get_expanded_content: Some(Box::new(|ver: &Version| {
                expanded_from_columns(&columns, ver)
            })),
            column_scroll: Some(&app.column_scroll),
            matches: crate::ui::table::Matches::text(&app.lambda_state.version_table.filter)
                .headed(VersionColumn::all().map(|c| c.name())),
            row_scroll: &app.row_scroll,
            is_active: app.mode != Mode::FilterInput,
        };

        render_detail_table(
            frame,
            app,
            config,
            "Versions",
            crate::ui::loading::EmptyState {
                no_items: "No versions for this function.",
                has_unfiltered_items: !app.lambda_state.version_table.items.is_empty(),
            },
        );
    } else if app.lambda_state.detail_tab == DetailTab::Aliases {
        // Aliases tab
        let alias_chunks = vertical(
            [
                Constraint::Length(3), // Filter
                Constraint::Min(0),    // Table
            ],
            chunks[2],
        );

        // Filter
        let view = app
            .lambda_state
            .alias_table
            .prepare_view(filtered_aliases(app), TableWindow::SelectedPage);
        let pagination = render_pagination_text(view.current_page, view.total_pages);

        render_simple_filter(
            frame,
            alias_chunks[0],
            SimpleFilterConfig {
                filter_text: &app.lambda_state.alias_table.filter,
                placeholder: "Filter by attributes or search by keyword",
                pagination: &pagination,
                mode: app.mode,
                is_input_focused: app.lambda_state.alias_input_focus == InputFocus::Filter,
                is_pagination_focused: app.lambda_state.alias_input_focus == InputFocus::Pagination,
            },
        );

        // Table

        let title = format_title(&crate::ui::title::count(
            "Aliases",
            view.total_items,
            view.read_items,
            false,
        ));

        let mut columns: Vec<Box<dyn TableColumn<Alias>>> = vec![];
        for col_name in &app.lambda_state.alias_visible_column_ids {
            let column = match col_name.as_str() {
                "Name" => Some(AliasColumn::Name),
                "Versions" => Some(AliasColumn::Versions),
                "Description" => Some(AliasColumn::Description),
                "Alias ARN" => Some(AliasColumn::Arn),
                "Revision ID" => Some(AliasColumn::RevisionId),
                _ => None,
            };
            if let Some(c) = column {
                columns.push(c.to_column());
            }
        }

        let config = TableConfig {
            items: view.items,
            selected_index: view.selected_index,
            expanded_index: view.expanded_index,
            columns: &columns,
            sort_column: "Name",
            sort_direction: SortDirection::Asc,
            title,
            area: alias_chunks[1],
            get_expanded_content: Some(Box::new(|alias: &Alias| {
                expanded_from_columns(&columns, alias)
            })),
            column_scroll: Some(&app.column_scroll),
            matches: crate::ui::table::Matches::text(&app.lambda_state.alias_table.filter)
                .headed(AliasColumn::all().map(|c| c.name())),
            row_scroll: &app.row_scroll,
            is_active: app.mode != Mode::FilterInput,
        };

        render_detail_table(
            frame,
            app,
            config,
            "Aliases",
            crate::ui::loading::EmptyState {
                no_items: "No aliases for this function.",
                has_unfiltered_items: !app.lambda_state.alias_table.items.is_empty(),
            },
        );
    }
}

pub fn render_alias_detail(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    // Build overview lines first to calculate height
    let mut overview_lines = vec![];
    if let Some(func_name) = &app.lambda_state.current_function {
        if let Some(func) = app
            .lambda_state
            .table
            .items
            .iter()
            .find(|f| f.name == *func_name)
        {
            if let Some(alias_name) = &app.lambda_state.current_alias {
                if let Some(alias) = app
                    .lambda_state
                    .alias_table
                    .items
                    .iter()
                    .find(|a| a.name == *alias_name)
                {
                    overview_lines.push(labeled_field("Description", &alias.description));

                    // Parse versions
                    let versions_parts: Vec<&str> =
                        alias.versions.split(',').map(|s| s.trim()).collect();
                    if let Some(first_version) = versions_parts.first() {
                        overview_lines.push(labeled_field("Version", *first_version));
                    }
                    if versions_parts.len() > 1 {
                        if let Some(second_version) = versions_parts.get(1) {
                            overview_lines
                                .push(labeled_field("Additional version", *second_version));
                        }
                    }

                    overview_lines.push(labeled_field("Function ARN", &func.arn));
                    overview_lines.extend(application_line(app));
                    overview_lines.push(labeled_field("Function URL", function_url(app)));
                }
            }
        }
    }

    // Build config lines to calculate height
    let mut config_lines = vec![];
    if let Some(_func_name) = &app.lambda_state.current_function {
        if let Some(alias_name) = &app.lambda_state.current_alias {
            if let Some(alias) = app
                .lambda_state
                .alias_table
                .items
                .iter()
                .find(|a| a.name == *alias_name)
            {
                config_lines.push(labeled_field("Name", &alias.name));
                config_lines.push(labeled_field("Description", &alias.description));

                // Parse versions
                let versions_parts: Vec<&str> =
                    alias.versions.split(',').map(|s| s.trim()).collect();
                if let Some(first_version) = versions_parts.first() {
                    config_lines.push(labeled_field("Version", *first_version));
                }
                if versions_parts.len() > 1 {
                    if let Some(second_version) = versions_parts.get(1) {
                        config_lines.push(labeled_field("Additional version", *second_version));
                    }
                }
            }
        }
    }

    let config_height = if config_lines.is_empty() {
        0
    } else {
        calculate_dynamic_height(&config_lines, area.width.saturating_sub(4)) + 2
    };

    let overview_height =
        calculate_dynamic_height(&overview_lines, area.width.saturating_sub(4)) + 2;

    let chunks = vertical(
        [
            Constraint::Length(overview_height),
            Constraint::Length(config_height),
            Constraint::Min(0), // Empty space
        ],
        area,
    );

    // Function overview
    if let Some(func_name) = &app.lambda_state.current_function {
        if let Some(_func) = app
            .lambda_state
            .table
            .items
            .iter()
            .find(|f| f.name == *func_name)
        {
            if let Some(alias_name) = &app.lambda_state.current_alias {
                if let Some(_alias) = app
                    .lambda_state
                    .alias_table
                    .items
                    .iter()
                    .find(|a| a.name == *alias_name)
                {
                    let overview_block = Block::default()
                        .title(format_title("Function overview"))
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded)
                        .border_style(Style::default());

                    let overview_inner = overview_block.inner(chunks[0]);
                    frame.render_widget(overview_block, chunks[0]);

                    render_fields_with_dynamic_columns(frame, overview_inner, overview_lines);
                }
            }
        }
    }

    // General configuration
    if !config_lines.is_empty() {
        let config_block = Block::default()
            .title(format_title("General configuration"))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded);

        let config_inner = config_block.inner(chunks[1]);
        frame.render_widget(config_block, chunks[1]);
        render_fields_with_dynamic_columns(frame, config_inner, config_lines);
    }
}

pub fn render_version_detail(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    // Build overview lines first to calculate height
    let mut overview_lines = vec![];
    if let Some(func_name) = &app.lambda_state.current_function {
        if let Some(func) = app
            .lambda_state
            .table
            .items
            .iter()
            .find(|f| f.name == *func_name)
        {
            if let Some(version_num) = &app.lambda_state.current_version {
                let version_arn = format!("{}:{}", func.arn, version_num);

                overview_lines.push(labeled_field("Name", &func.name));
                overview_lines.extend(application_line(app));
                overview_lines.extend(vec![
                    labeled_field("ARN", version_arn),
                    labeled_field("Version", version_num),
                ]);
            }
        }
    }

    let overview_height = if overview_lines.is_empty() {
        0
    } else {
        calculate_dynamic_height(&overview_lines, area.width.saturating_sub(4)) + 2
    };

    let chunks = vertical(
        [
            Constraint::Length(overview_height),
            Constraint::Length(1), // Tabs (Code, Configuration only)
            Constraint::Min(0),    // Content
        ],
        area,
    );

    // Function overview
    if !overview_lines.is_empty() {
        let overview_block = Block::default()
            .title(format_title("Function overview"))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default());

        let overview_inner = overview_block.inner(chunks[0]);
        frame.render_widget(overview_block, chunks[0]);
        render_fields_with_dynamic_columns(frame, overview_inner, overview_lines);
    }

    // Tabs - only Code, Monitor, and Configuration
    let tabs: Vec<(&str, VersionDetailTab)> = VersionDetailTab::ALL
        .iter()
        .map(|tab| (tab.name(), *tab))
        .collect();

    render_tabs(
        frame,
        chunks[1],
        &tabs,
        &app.lambda_state.version_detail_tab,
    );

    // Content area - the same panes as the function, from the version read
    if app.lambda_state.detail_tab == DetailTab::Code {
        render_code(frame, app, chunks[2]);
    } else if app.lambda_state.detail_tab == DetailTab::Monitor {
        render_monitor(frame, app, chunks[2]);
    } else if app.lambda_state.detail_tab == DetailTab::Configuration
        && current_function(app).is_some()
    {
        if let Some(version_num) = &app.lambda_state.current_version {
            // Version Configuration: its configuration, then the
            // aliases that point to it.
            let config_height = general_configuration_lines(app)
                .map_or(3, |lines| {
                    calculate_dynamic_height(&lines, chunks[2].width.saturating_sub(4)) + 2
                })
                .min(chunks[2].height.saturating_sub(CONFIG_ROOM).max(5));
            let chunks_content = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(config_height),
                    Constraint::Length(3), // Filter
                    Constraint::Min(0),    // Aliases table
                ])
                .split(chunks[2]);

            render_general_configuration(frame, app, chunks_content[0]);

            // Filter for aliases
            // The aliases of this version (see `filtered_aliases`).
            let view = app
                .lambda_state
                .alias_table
                .prepare_view(filtered_aliases(app), TableWindow::SelectedPage);
            let pagination = render_pagination_text(view.current_page, view.total_pages);

            render_simple_filter(
                frame,
                chunks_content[1],
                SimpleFilterConfig {
                    filter_text: &app.lambda_state.alias_table.filter,
                    placeholder: "Filter by attributes or search by keyword",
                    pagination: &pagination,
                    mode: app.mode,
                    is_input_focused: app.lambda_state.alias_input_focus == InputFocus::Filter,
                    is_pagination_focused: app.lambda_state.alias_input_focus
                        == InputFocus::Pagination,
                },
            );

            // Aliases table - filter to show only aliases pointing to this version

            let title = format_title(&crate::ui::title::count(
                "Aliases",
                view.total_items,
                view.read_items,
                false,
            ));

            let mut columns: Vec<Box<dyn TableColumn<Alias>>> = vec![];
            for col_name in &app.lambda_state.alias_visible_column_ids {
                let column = match col_name.as_str() {
                    "Name" => Some(AliasColumn::Name),
                    "Versions" => Some(AliasColumn::Versions),
                    "Description" => Some(AliasColumn::Description),
                    "Alias ARN" => Some(AliasColumn::Arn),
                    "Revision ID" => Some(AliasColumn::RevisionId),
                    _ => None,
                };
                if let Some(c) = column {
                    columns.push(c.to_column());
                }
            }

            let config = TableConfig {
                items: view.items,
                selected_index: view.selected_index,
                expanded_index: view.expanded_index,
                columns: &columns,
                sort_column: "Name",
                sort_direction: SortDirection::Asc,
                title,
                area: chunks_content[2],
                get_expanded_content: Some(Box::new(|alias: &Alias| {
                    expanded_from_columns(&columns, alias)
                })),
                column_scroll: Some(&app.column_scroll),
                matches: crate::ui::table::Matches::text(&app.lambda_state.alias_table.filter)
                    .headed(AliasColumn::all().map(|c| c.name())),
                row_scroll: &app.row_scroll,
                is_active: app.mode != Mode::FilterInput,
            };

            let for_version = app
                .lambda_state
                .alias_table
                .items
                .iter()
                .any(|a| a.versions.contains(version_num));
            render_detail_table(
                frame,
                app,
                config,
                "Aliases",
                crate::ui::loading::EmptyState {
                    no_items: "No aliases for this version.",
                    has_unfiltered_items: for_version,
                },
            );
        }
    }
}

/// The entered function as the list read it.
fn current_function(app: &App) -> Option<&LambdaFunction> {
    let name = app.lambda_state.current_function.as_ref()?;
    app.lambda_state
        .table
        .items
        .iter()
        .find(|f| f.name == *name)
}

/// The Function overview of the function page.
fn function_overview_lines(app: &App, func: &LambdaFunction) -> Vec<Line<'static>> {
    let mut lines = vec![
        labeled_field(
            "Description",
            if func.description.is_empty() {
                "-".to_string()
            } else {
                func.description.clone()
            },
        ),
        labeled_field("Last modified", func.last_modified.clone()),
        labeled_field("Function ARN", func.arn.clone()),
    ];
    lines.extend(application_line(app));
    if let Some(d) = crate::lambda::detail::config(&app.lambda_state) {
        let settings = &d.settings;
        if !settings.state.is_empty() {
            lines.push(labeled_field("State", settings.state.clone()));
        }
        if !settings.state_reason.is_empty() {
            lines.push(labeled_field("State reason", settings.state_reason.clone()));
        }
        if !settings.last_update_status.is_empty() {
            lines.push(labeled_field(
                "Last update status",
                settings.last_update_status.clone(),
            ));
        }
        if !settings.last_update_status_reason.is_empty() {
            lines.push(labeled_field(
                "Last update status reason",
                settings.last_update_status_reason.clone(),
            ));
        }
    }
    lines
}

/// `Application` once the configuration read says the function belongs to
/// one (the CloudFormation stack in its tags); nothing before or without.
fn application_line(app: &App) -> Option<Line<'static>> {
    let detail = crate::lambda::detail::config(&app.lambda_state)?;
    match &detail.application {
        Ok(Some(stack)) => Some(labeled_field("Application", stack.clone())),
        Ok(None) => None,
        Err(_) => Some(labeled_field("Application", "unavailable".to_string())),
    }
}

/// The function URL of the alias on screen, from its read.
fn function_url(app: &App) -> String {
    let state = &app.lambda_state;
    match crate::lambda::detail::config_status(state).0 {
        crate::async_read::ReadStatus::Failed => return "unavailable".into(),
        crate::async_read::ReadStatus::Ready { .. } => {}
        _ => return crate::ui::field::PENDING.into(),
    }
    match crate::lambda::detail::config(state).and_then(|d| d.function_url.as_ref()) {
        Some(Ok(Some(url))) => url.clone(),
        Some(Ok(None)) => "-".into(),
        Some(Err(_)) | None => "unavailable".into(),
    }
}

/// A field of the configuration read, or `-` when the API left it out.
fn or_dash(text: &str) -> String {
    if text.is_empty() {
        "-".into()
    } else {
        text.into()
    }
}

/// General configuration, in console order, once the read has it.
fn general_configuration_lines(app: &App) -> Option<Vec<Line<'static>>> {
    let d = crate::lambda::detail::config(&app.lambda_state)?;
    let opt = |v: Option<i32>, f: fn(i32) -> String| v.map_or_else(|| "-".to_string(), f);
    let mut lines = vec![
        labeled_field("Description", or_dash(&d.description)),
        labeled_field("Memory", opt(d.memory_mb, format_memory_mb)),
        labeled_field(
            "Ephemeral storage",
            opt(d.ephemeral_storage_mb, format_memory_mb),
        ),
        labeled_field("Timeout", opt(d.timeout_seconds, format_duration_seconds)),
        labeled_field("SnapStart", or_dash(&d.snap_start)),
        labeled_field("Package type", or_dash(&d.package_type)),
        labeled_field("Execution role", or_dash(&d.settings.role)),
        labeled_field("Tenancy", or_dash(&d.settings.tenancy)),
        labeled_field(
            "Environment variables",
            or_dash(&d.settings.environment_keys.join(", ")),
        ),
    ];
    lines.extend(
        crate::ui::network::Network::new()
            .vpc(&d.settings.vpc_id)
            .subnets(&d.settings.subnets)
            .security_groups(&d.settings.security_groups)
            .fields()
            .into_iter()
            .map(|(label, value)| labeled_field(label, or_dash(&value))),
    );
    lines.extend([
        labeled_field("Logging format", or_dash(&d.settings.log_format)),
        labeled_field("Log group", or_dash(&d.settings.log_group)),
        labeled_field(
            "Application log level",
            or_dash(&d.settings.application_log_level),
        ),
        labeled_field("System log level", or_dash(&d.settings.system_log_level)),
        labeled_field("Active tracing", or_dash(&d.settings.tracing_mode)),
        labeled_field("Dead-letter queue", or_dash(&d.settings.dead_letter_target)),
        labeled_field(
            "File systems",
            or_dash(
                &d.settings
                    .file_systems
                    .iter()
                    .map(|(arn, path)| format!("{arn} at {path}"))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        ),
    ]);
    if let Some(extras) = &d.extras {
        lines.extend(extras_lines(extras));
    }
    Some(lines)
}

/// The settings only the function itself reads; a failed read says so.
fn extras_lines(e: &rusticity_core::lambda::detail::LambdaFunctionExtras) -> Vec<Line<'static>> {
    let unavailable = || "unavailable".to_string();
    let number = |n: Option<i32>| n.map_or_else(|| "-".to_string(), |n| n.to_string());
    let mut lines = vec![labeled_field(
        "Reserved concurrency",
        match &e.reserved_concurrency {
            Ok(n) => number(*n),
            Err(_) => unavailable(),
        },
    )];
    match &e.async_invoke {
        Ok(Some(a)) => {
            lines.push(labeled_field(
                "Maximum age of event",
                a.maximum_event_age_seconds
                    .map_or_else(|| "-".to_string(), format_duration_seconds),
            ));
            lines.push(labeled_field(
                "Retry attempts",
                number(a.maximum_retry_attempts),
            ));
            lines.push(labeled_field("On success", or_dash(&a.on_success)));
            lines.push(labeled_field("On failure", or_dash(&a.on_failure)));
        }
        Ok(None) => lines.push(labeled_field("Asynchronous invocation", "-".to_string())),
        Err(_) => lines.push(labeled_field("Asynchronous invocation", unavailable())),
    }
    match &e.function_url {
        Ok(Some(u)) => {
            lines.push(labeled_field("Function URL", u.url.clone()));
            lines.push(labeled_field("Auth type", or_dash(&u.auth_type)));
            lines.push(labeled_field("Invoke mode", or_dash(&u.invoke_mode)));
        }
        Ok(None) => lines.push(labeled_field("Function URL", "-".to_string())),
        Err(_) => lines.push(labeled_field("Function URL", unavailable())),
    }
    lines.push(labeled_field(
        "Provisioned concurrency",
        match &e.provisioned {
            Ok(p) if p.is_empty() => "-".to_string(),
            Ok(p) => p
                .iter()
                .map(|c| {
                    let version = c.arn.rsplit(':').next().unwrap_or_default();
                    let n = |n: Option<i32>| n.map_or_else(|| "-".to_string(), |n| n.to_string());
                    format!(
                        "{version}: {} of {} allocated ({})",
                        n(c.allocated),
                        n(c.requested),
                        crate::ui::words::sentence(&c.status)
                    )
                })
                .collect::<Vec<_>>()
                .join(", "),
            Err(_) => unavailable(),
        },
    ));
    match &e.code_signing {
        Ok(Some(c)) => {
            lines.push(labeled_field("Code signing configuration", c.arn.clone()));
            lines.push(labeled_field(
                "Signing profile versions",
                or_dash(&c.signing_profile_version_arns.join(", ")),
            ));
            lines.push(labeled_field(
                "Signature validation policy",
                or_dash(&c.untrusted_artifact_policy),
            ));
        }
        Ok(None) => lines.push(labeled_field("Code signing configuration", "-".to_string())),
        Err(_) => lines.push(labeled_field("Code signing configuration", unavailable())),
    }
    lines.push(labeled_field(
        "Recursive loop detection",
        match &e.recursion {
            Ok(r) => or_dash(r.as_deref().unwrap_or_default()),
            Err(_) => unavailable(),
        },
    ));
    lines.push(labeled_field(
        "Triggers",
        match &e.triggers {
            Ok(t) if t.is_empty() => "-".to_string(),
            Ok(t) => t
                .iter()
                .map(|t| {
                    let state = if t.state.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", t.state)
                    };
                    format!("{}{state}", t.source_arn)
                })
                .collect::<Vec<_>>()
                .join(", "),
            Err(_) => unavailable(),
        },
    ));
    lines
}

/// A titled pane of `lines`, or the state of the read until it is fresh.
fn render_read_pane(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    title: &str,
    lines: Option<Vec<Line<'static>>>,
    scroll: u16,
) {
    let block = Block::default()
        .title(format_title(title))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    match lines {
        Some(lines) => {
            crate::ui::render_fields_scrolled(frame, inner, lines, scroll);
        }
        None => {
            let (status, error) = crate::lambda::detail::config_status(&app.lambda_state);
            crate::ui::loading::render(frame, inner, status, "function", error);
        }
    }
}

/// Rows kept for what sits under the General configuration pane.
const CONFIG_ROOM: u16 = 8;

/// The Configuration tab of a function or version.
fn render_general_configuration(frame: &mut Frame, app: &App, area: Rect) {
    let lines = general_configuration_lines(app);
    let natural = lines.as_ref().map_or(3, |lines| {
        calculate_dynamic_height(lines, area.width.saturating_sub(4)) + 2
    });
    // A long pane leaves the rows below it and scrolls (Ctrl+D / Ctrl+U).
    let height = natural.min(area.height.saturating_sub(CONFIG_ROOM).max(5));
    let max = usize::from(natural - height);
    app.lambda_state.config_scroll_max.set(max);
    let scroll = app.lambda_state.config_scroll.min(max) as u16;
    let parts = vertical([Constraint::Length(height), Constraint::Min(0)], area);
    render_read_pane(frame, app, parts[0], "General configuration", lines, scroll);
    if let Some(extras) =
        crate::lambda::detail::config(&app.lambda_state).and_then(|d| d.extras.as_ref())
    {
        render_permissions(frame, app, extras, parts[1]);
    }
}

/// The statements of the resource-based policy, as the Permissions pane
/// of the console lists them.
fn render_permissions(
    frame: &mut Frame,
    app: &App,
    extras: &rusticity_core::lambda::detail::LambdaFunctionExtras,
    area: Rect,
) {
    // Resource is not in the console's Permissions table.
    let columns = crate::ui::policy::columns(
        crate::ui::policy::COLUMNS,
        &["Statement ID", "Effect", "Principal", "Action", "Condition"],
    );
    let (rows, status, error) = match &extras.policy {
        Ok(rows) => (rows.clone(), crate::async_read::ReadStatus::UNTIMED, None),
        Err(error) => (
            Vec::new(),
            crate::async_read::ReadStatus::Failed,
            Some(error.as_str()),
        ),
    };
    let config = TableConfig {
        items: rows.iter().collect(),
        selected_index: 0,
        expanded_index: None,
        columns: &columns,
        sort_column: "",
        sort_direction: SortDirection::Asc,
        title: format_title(&format!(
            "Resource-based policy statements ({})",
            rows.len()
        )),
        area,
        get_expanded_content: None,
        column_scroll: Some(&app.column_scroll),
        matches: crate::ui::table::Matches::none(),
        row_scroll: &app.row_scroll,
        is_active: false,
    };
    crate::ui::loading::render_table(
        frame,
        config,
        status,
        "Permissions",
        error,
        crate::ui::loading::EmptyState {
            no_items: "No resource-based policy statements.",
            has_unfiltered_items: !rows.is_empty(),
        },
    );
}

/// The Code tab of a function or version: code properties, runtime settings
/// and layers, every field from the configuration read.
fn render_code(frame: &mut Frame, app: &App, area: Rect) {
    let Some(d) = crate::lambda::detail::config(&app.lambda_state) else {
        let (status, error) = crate::lambda::detail::config_status(&app.lambda_state);
        crate::ui::loading::render(frame, area, status, "function", error);
        return;
    };
    let width = area.width.saturating_sub(2);
    let mut code_lines = vec![
        labeled_field("Package size", format_bytes(d.code_size)),
        labeled_field("SHA256 hash", or_dash(&d.code_sha256)),
        labeled_field("Last modified", or_dash(&d.last_modified)),
    ];
    if !d.kms_key_arn.is_empty() {
        code_lines.push(section_header(
            "Encryption with AWS KMS customer managed KMS key",
            width,
        ));
        code_lines.push(labeled_field("AWS KMS key ARN", d.kms_key_arn.clone()));
    }
    if !d.settings.signing_profile_version_arn.is_empty() {
        code_lines.push(labeled_field(
            "Signing profile version ARN",
            d.settings.signing_profile_version_arn.clone(),
        ));
    }
    if !d.settings.signing_job_arn.is_empty() {
        code_lines.push(labeled_field(
            "Signing job ARN",
            d.settings.signing_job_arn.clone(),
        ));
    }
    let mut runtime_lines = Vec::new();
    if !d.runtime.is_empty() {
        runtime_lines.push(labeled_field("Runtime", format_runtime(&d.runtime)));
    }
    if !d.handler.is_empty() {
        runtime_lines.push(labeled_field("Handler", d.handler.clone()));
    }
    runtime_lines.push(labeled_field(
        "Architecture",
        format_architecture(&d.architecture),
    ));
    if d.package_type == "Image" {
        let list = |values: &[String]| or_dash(&values.join(" "));
        runtime_lines.push(section_header("Container image overrides", width));
        runtime_lines.push(labeled_field(
            "Entrypoint",
            list(&d.settings.image_entry_point),
        ));
        runtime_lines.push(labeled_field("Command", list(&d.settings.image_command)));
        runtime_lines.push(labeled_field(
            "Working directory",
            or_dash(&d.settings.image_working_directory),
        ));
    }
    match &d.runtime_update {
        Ok(None) => {}
        update => {
            runtime_lines.push(section_header("Runtime management configuration", width));
            runtime_lines.push(labeled_field(
                "Runtime version ARN",
                or_dash(&d.runtime_version_arn),
            ));
            runtime_lines.push(labeled_field(
                "Update runtime version",
                match update {
                    Ok(Some(mode)) => mode.clone(),
                    _ => "unavailable".to_string(),
                },
            ));
        }
    }
    let pane = |lines: &[Line]| calculate_dynamic_height(lines, area.width.saturating_sub(4)) + 2;
    let parts = vertical(
        [
            Constraint::Length(pane(&code_lines)),
            Constraint::Length(pane(&runtime_lines)),
            Constraint::Min(0),
        ],
        area,
    );
    for (title, lines, at) in [
        ("Code properties", code_lines, parts[0]),
        ("Runtime settings", runtime_lines, parts[1]),
    ] {
        let block = Block::default()
            .title(format_title(title))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded);
        let inner = block.inner(at);
        frame.render_widget(block, at);
        render_fields_with_dynamic_columns(frame, inner, lines);
    }

    let rows: Vec<Layer> = d
        .layers
        .as_ref()
        .map(|layers| {
            layers
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    let (name, version) = parse_layer_arn(&l.arn);
                    Layer {
                        merge_order: (i + 1).to_string(),
                        name,
                        layer_version: version,
                        compatible_runtimes: l.compatible_runtimes.join(", "),
                        compatible_architectures: l.compatible_architectures.join(", "),
                        version_arn: l.arn.clone(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let columns: Vec<Box<dyn TableColumn<Layer>>> = vec![
        Box::new(LayerColumn::MergeOrder),
        Box::new(LayerColumn::Name),
        Box::new(LayerColumn::LayerVersion),
        Box::new(LayerColumn::CompatibleRuntimes),
        Box::new(LayerColumn::CompatibleArchitectures),
        Box::new(LayerColumn::VersionArn),
    ];
    let (status, error) = match &d.layers {
        Ok(_) => (crate::async_read::ReadStatus::UNTIMED, None),
        Err(error) => (crate::async_read::ReadStatus::Failed, Some(error.as_str())),
    };
    let config = TableConfig {
        items: rows.iter().collect(),
        selected_index: app.lambda_state.layer_selected,
        expanded_index: app.lambda_state.layer_expanded,
        columns: &columns,
        sort_column: "",
        sort_direction: SortDirection::Asc,
        title: format_title(&crate::ui::title::count(
            "Layers",
            rows.len(),
            rows.len(),
            false,
        )),
        area: parts[2],
        get_expanded_content: Some(Box::new(|layer: &Layer| {
            format_expansion_text(&[
                ("Merge order", layer.merge_order.clone()),
                ("Name", layer.name.clone()),
                ("Layer version", layer.layer_version.clone()),
                ("Compatible runtimes", layer.compatible_runtimes.clone()),
                (
                    "Compatible architectures",
                    layer.compatible_architectures.clone(),
                ),
                ("Version ARN", layer.version_arn.clone()),
            ])
        })),
        column_scroll: Some(&app.column_scroll),
        matches: crate::ui::table::Matches::none(),
        row_scroll: &app.row_scroll,
        is_active: app.lambda_state.detail_tab == DetailTab::Code,
    };
    crate::ui::loading::render_table(
        frame,
        config,
        status,
        "Layers",
        error,
        crate::ui::loading::EmptyState {
            no_items: "No layers.",
            has_unfiltered_items: !rows.is_empty(),
        },
    );
}

pub fn render_applications(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    if app.lambda_application_state.current_application.is_some() {
        render_application_detail(frame, app, area);
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(0)])
        .split(area);

    // Filter with pagination
    let view = app
        .lambda_application_state
        .table
        .prepare_view(filtered_lambda_applications(app), TableWindow::SelectedPage);
    let pagination = render_pagination_text(view.current_page, view.total_pages);

    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &app.lambda_application_state.table.filter,
            placeholder: "Filter by attributes or search by keyword",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.lambda_application_state.input_focus == InputFocus::Filter,
            is_pagination_focused: app.lambda_application_state.input_focus
                == InputFocus::Pagination,
        },
    );

    // Table
    let title = format_title(&crate::ui::title::count(
        "Applications",
        view.total_items,
        view.read_items,
        false,
    ));

    let mut columns: Vec<Box<dyn TableColumn<LambdaApplication>>> = vec![];
    for col_id in &app.lambda_application_visible_column_ids {
        if let Some(column) = ApplicationColumn::from_id(col_id) {
            columns.push(Box::new(column));
        }
    }

    let app_sort_header = app.lambda_application_state.sort.header(
        applications_default_sort(),
        &app.lambda_application_visible_column_ids,
        |id| {
            crate::sort::name::<LambdaApplication, _>(crate::lambda::ApplicationColumn::from_id(id))
        },
    );
    let config = TableConfig {
        items: view.items,
        selected_index: view.selected_index,
        expanded_index: view.expanded_index,
        columns: &columns,
        sort_column: &app_sort_header.0,
        sort_direction: app_sort_header.1,
        title,
        area: chunks[1],
        get_expanded_content: Some(Box::new(|app: &LambdaApplication| {
            expanded_from_columns(&columns, app)
        })),
        column_scroll: Some(&app.column_scroll),
        matches: crate::column_filter::marks::<LambdaApplication, _>(
            &app.lambda_application_state.table.filter,
            ApplicationColumn::all(),
        ),
        row_scroll: &app.row_scroll,
        is_active: app.mode != Mode::FilterInput,
    };

    crate::ui::loading::render_table(
        frame,
        config,
        app.lambda_application_state.load_status(),
        "Applications",
        app.lambda_application_state.inventory.error(),
        crate::ui::loading::EmptyState {
            no_items: "No applications in this Region.",
            has_unfiltered_items: !app.lambda_application_state.table.items.is_empty(),
        },
    );
}

/// A Versions or Aliases table of the entered function, with the state of
/// the read that fills it in place of its rows until that read succeeds.
fn render_detail_table<T>(
    frame: &mut Frame,
    app: &App,
    config: TableConfig<T>,
    label: &str,
    empty: crate::ui::loading::EmptyState<'_>,
) {
    let state = &app.lambda_state;
    crate::ui::loading::render_table(
        frame,
        config,
        crate::lambda::detail::tab_status(state).unwrap_or_default(),
        label,
        crate::lambda::detail::error(state),
        empty,
    );
}

/// The Monitor charts once a fresh read has filled them; until then the
/// pane shows the state of that read and no chart.
fn render_monitor(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.lambda_state;
    let status = crate::lambda::detail::tab_status(state).unwrap_or_default();
    let error = crate::lambda::detail::error(state);
    if !crate::ui::loading::render(frame, area, status, "metrics", error) {
        render_lambda_monitoring_charts(frame, app, area);
    }
}

// Lambda-specific helper functions
pub fn filtered_lambda_functions(app: &App) -> Vec<&LambdaFunction> {
    let state = &app.lambda_state;
    let order = state
        .sort
        .order(default_sort(), &state.function_visible_column_ids);
    let table = &state.table;
    table.ordered(crate::table::order_key((&table.filter, order)), |items| {
        let terms =
            crate::column_filter::of::<LambdaFunction, _>(&table.filter, LambdaColumn::all());
        let mut rows = filter_by_fields(items, terms.free(), |f| {
            [&f.name, &f.description, &f.runtime]
        });
        terms.retain(&mut rows, |row, column| column.render(row).0);
        crate::sort::apply(&mut rows, order, |row, id| {
            crate::sort::cell(LambdaColumn::from_id(id), row)
        });
        rows
    })
}

pub fn filtered_lambda_applications(app: &App) -> Vec<&LambdaApplication> {
    let order = app.lambda_application_state.sort.order(
        applications_default_sort(),
        &app.lambda_application_visible_column_ids,
    );
    let table = &app.lambda_application_state.table;
    table.ordered(crate::table::order_key((&table.filter, order)), |items| {
        let terms = crate::column_filter::of::<LambdaApplication, _>(
            &table.filter,
            ApplicationColumn::all(),
        );
        let mut rows = filter_by_fields(items, terms.free(), |a| {
            [&a.name, &a.description, &a.status]
        });
        terms.retain(&mut rows, |row, column| column.render(row).0);
        crate::sort::apply(&mut rows, order, |row, id| {
            crate::sort::cell(crate::lambda::ApplicationColumn::from_id(id), row)
        });
        rows
    })
}

/// The versions of the entered function the filter keeps, in the order
/// read: shared by the table, its keys and Enter.
pub fn filtered_versions(app: &App) -> Vec<&Version> {
    let table = &app.lambda_state.version_table;
    let terms = crate::column_filter::ColumnFilter::parse(
        &table.filter,
        VersionColumn::all().map(|c| (c, c.name())),
    );
    let mut rows = filter_by_fields(&table.items, terms.free(), |v| {
        [&v.version, &v.aliases, &v.description]
    });
    terms.retain(&mut rows, |row, column| column.to_column().render(row).0);
    rows
}

/// The aliases the filter keeps, in the order read: those of the entered
/// version on its page, else every alias of the function. Shared by the
/// table, its keys and Enter.
pub fn filtered_aliases(app: &App) -> Vec<&Alias> {
    let state = &app.lambda_state;
    let version = state.current_version.as_deref();
    let table = &state.alias_table;
    let terms = crate::column_filter::ColumnFilter::parse(
        &table.filter,
        AliasColumn::all().map(|c| (c, c.name())),
    );
    let mut rows: Vec<&Alias> = filter_by_fields(&table.items, terms.free(), |a| {
        [&a.name, &a.versions, &a.description]
    })
    .into_iter()
    .filter(|a| version.is_none_or(|v| a.versions.contains(v)))
    .collect();
    terms.retain(&mut rows, |row, column| column.to_column().render(row).0);
    rows
}

/// The resources of the entered application the filter keeps, in the order
/// read: shared by the table and its keys.
pub fn filtered_resources(app: &App) -> Vec<&Resource> {
    let table = &app.lambda_application_state.resources;
    let terms = crate::column_filter::of::<Resource, _>(&table.filter, ResourceColumn::all());
    let mut rows = filter_by_fields(&table.items, terms.free(), |r| {
        [
            &r.logical_id,
            &r.physical_id,
            &r.resource_type,
            &r.last_modified,
        ]
    });
    terms.retain(&mut rows, |row, column| column.render(row).0);
    rows
}

pub async fn load_lambda_functions(app: &mut App) -> anyhow::Result<()> {
    let functions = app.aws.lambda_client.list_functions().await?;
    app.lambda_state.table.items = function_rows(functions).into();
    Ok(())
}

/// Map the core function list onto table rows, newest first; shared by the
/// in-line and the tab-owned background read.
pub(crate) fn function_rows(
    functions: Vec<rusticity_core::lambda::LambdaFunction>,
) -> Vec<LambdaFunction> {
    let mut functions: Vec<LambdaFunction> = functions
        .into_iter()
        .map(|f| LambdaFunction {
            name: f.name,
            arn: f.arn,
            description: f.description,
            package_type: f.package_type,
            runtime: f.runtime,
            architecture: f.architecture,
            code_size: f.code_size,
            code_sha256: f.code_sha256,
            memory_mb: f.memory_mb,
            timeout_seconds: f.timeout_seconds,
            last_modified: f.last_modified,
        })
        .collect();

    // Sort by last_modified DESC
    functions.sort_by(|a, b| b.last_modified.cmp(&a.last_modified));
    functions
}

/// Map the core application list onto table rows; the table applies the
/// order chosen in Preferences.
pub(crate) fn application_rows(
    applications: Vec<rusticity_core::lambda::LambdaApplication>,
) -> Vec<LambdaApplication> {
    applications
        .into_iter()
        .map(|a| LambdaApplication {
            name: a.name,
            arn: a.arn,
            description: a.description,
            status: a.status,
            last_modified: a.last_modified,
            created: a.created,
            updated: a.updated,
        })
        .collect()
}

pub fn render_application_detail(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    // The details come from the application's row of the list.
    let state = &app.lambda_application_state;
    let row = state
        .current_application
        .as_ref()
        .and_then(|name| state.table.items.iter().find(|a| a.name == *name));
    let details: Vec<Line> = row
        .map(|a| {
            vec![
                labeled_field("Application name", a.name.clone()),
                labeled_field("Description", or_dash(&a.description)),
                labeled_field("Status", or_dash(&a.status)),
                labeled_field("Stack ARN", or_dash(&a.arn)),
                labeled_field("Created", or_dash(&a.created)),
                labeled_field("Last updated", or_dash(&a.updated)),
            ]
        })
        .unwrap_or_default();
    let details_height = if details.is_empty() {
        1
    } else {
        calculate_dynamic_height(&details, area.width.saturating_sub(4)) + 2
    };
    let chunks = vertical(
        [
            Constraint::Length(details_height), // Details
            Constraint::Length(1),              // Tabs
            Constraint::Min(0),                 // Content
        ],
        area,
    );

    // Details; the bare name until the row is in.
    if details.is_empty() {
        if let Some(app_name) = &app.lambda_application_state.current_application {
            frame.render_widget(Paragraph::new(app_name.as_str()), chunks[0]);
        }
    } else {
        let block = Block::default()
            .title(format_title("Details"))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded);
        let inner = block.inner(chunks[0]);
        frame.render_widget(block, chunks[0]);
        render_fields_with_dynamic_columns(frame, inner, details);
    }

    // Tabs
    let tabs: Vec<(&str, ApplicationDetailTab)> = ApplicationDetailTab::ALL
        .iter()
        .map(|tab| (tab.name(), *tab))
        .collect();
    render_tabs(
        frame,
        chunks[1],
        &tabs,
        &app.lambda_application_state.detail_tab,
    );

    // Content
    if app.lambda_application_state.detail_tab == ApplicationDetailTab::Overview {
        let chunks_content = vertical(
            [
                Constraint::Length(3), // Filter
                Constraint::Min(0),    // Table
            ],
            chunks[2],
        );

        // Filter with pagination
        let view = app
            .lambda_application_state
            .resources
            .prepare_view(filtered_resources(app), TableWindow::SelectedPage);
        let pagination = render_pagination_text(view.current_page, view.total_pages);

        render_simple_filter(
            frame,
            chunks_content[0],
            SimpleFilterConfig {
                filter_text: &app.lambda_application_state.resources.filter,
                placeholder: "Filter by attributes or search by keyword",
                pagination: &pagination,
                mode: app.mode,
                is_input_focused: app.lambda_application_state.resource_input_focus
                    == InputFocus::Filter,
                is_pagination_focused: app.lambda_application_state.resource_input_focus
                    == InputFocus::Pagination,
            },
        );

        // Resources table
        let title = format!(
            " {} ",
            crate::ui::title::count("Resources", view.total_items, view.read_items, false)
        );

        let columns: Vec<Box<dyn TableColumn<Resource>>> = app
            .lambda_resource_visible_column_ids
            .iter()
            .filter_map(|col_id| {
                ResourceColumn::from_id(col_id)
                    .map(|col| Box::new(col) as Box<dyn TableColumn<Resource>>)
            })
            .collect();
        let config = TableConfig {
            items: view.items,
            selected_index: view.selected_index,
            expanded_index: view.expanded_index,
            columns: &columns,
            sort_column: "Logical ID",
            sort_direction: SortDirection::Asc,
            title,
            area: chunks_content[1],
            get_expanded_content: Some(Box::new(|res: &Resource| {
                plain_expanded_content(format!(
                    "Logical ID: {}\nPhysical ID: {}\nType: {}\nStatus: {}\nModule: {}\nLast modified: {}",
                    res.logical_id,
                    res.physical_id,
                    res.resource_type,
                    res.status,
                    res.module,
                    res.last_modified
                ))
            })),
            column_scroll: Some(&app.column_scroll),
            matches: crate::column_filter::marks::<Resource, _>(
                &app.lambda_application_state.resources.filter,
                ResourceColumn::all(),
            ),
            row_scroll: &app.row_scroll,
            is_active: true,
        };

        let state = &app.lambda_application_state;
        crate::ui::loading::render_table(
            frame,
            config,
            state.resources_read.status(&state.resources),
            "Resources",
            state.resources_read.error(),
            crate::ui::loading::EmptyState {
                no_items: "No resources in this application.",
                has_unfiltered_items: !state.resources.items.is_empty(),
            },
        );
    }
}

fn render_lambda_monitoring_charts(frame: &mut Frame, app: &App, area: Rect) {
    use crate::ui::monitoring::{
        render_monitoring_tab, DualAxisChart, MetricChart, MultiDatasetChart,
    };

    // Calculate all labels (same logic as inline version)
    let invocations_sum: f64 = app
        .lambda_state
        .metric_data_invocations
        .iter()
        .map(|(_, v)| v)
        .sum();
    let invocations_label = format!("Invocations [sum: {:.0}]", invocations_sum);

    let duration_min: f64 = app
        .lambda_state
        .metric_data_duration_min
        .iter()
        .map(|(_, v)| v)
        .fold(f64::INFINITY, |a, &b| a.min(b));
    let duration_avg: f64 = if !app.lambda_state.metric_data_duration_avg.is_empty() {
        app.lambda_state
            .metric_data_duration_avg
            .iter()
            .map(|(_, v)| v)
            .sum::<f64>()
            / app.lambda_state.metric_data_duration_avg.len() as f64
    } else {
        0.0
    };
    let duration_max: f64 = app
        .lambda_state
        .metric_data_duration_max
        .iter()
        .map(|(_, v)| v)
        .fold(f64::NEG_INFINITY, |a, &b| a.max(b));
    let duration_label = format!(
        "Minimum [{:.0}], Average [{:.0}], Maximum [{:.0}]",
        if duration_min.is_finite() {
            duration_min
        } else {
            0.0
        },
        duration_avg,
        if duration_max.is_finite() {
            duration_max
        } else {
            0.0
        }
    );

    let async_event_age_min: f64 = app
        .lambda_state
        .metric_data_async_event_age_min
        .iter()
        .map(|(_, v)| v)
        .fold(f64::INFINITY, |a, &b| a.min(b));
    let async_event_age_avg: f64 = if !app.lambda_state.metric_data_async_event_age_avg.is_empty() {
        app.lambda_state
            .metric_data_async_event_age_avg
            .iter()
            .map(|(_, v)| v)
            .sum::<f64>()
            / app.lambda_state.metric_data_async_event_age_avg.len() as f64
    } else {
        0.0
    };
    let async_event_age_max: f64 = app
        .lambda_state
        .metric_data_async_event_age_max
        .iter()
        .map(|(_, v)| v)
        .fold(f64::NEG_INFINITY, |a, &b| a.max(b));
    let async_event_age_label = format!(
        "Minimum [{:.0}], Average [{:.0}], Maximum [{:.0}]",
        if async_event_age_min.is_finite() {
            async_event_age_min
        } else {
            0.0
        },
        async_event_age_avg,
        if async_event_age_max.is_finite() {
            async_event_age_max
        } else {
            0.0
        }
    );

    let async_events_received_sum: f64 = app
        .lambda_state
        .metric_data_async_events_received
        .iter()
        .map(|(_, v)| v)
        .sum();
    let async_events_dropped_sum: f64 = app
        .lambda_state
        .metric_data_async_events_dropped
        .iter()
        .map(|(_, v)| v)
        .sum();
    let async_events_label = format!(
        "Received [sum: {:.0}], Dropped [sum: {:.0}]",
        async_events_received_sum, async_events_dropped_sum
    );

    let destination_delivery_failures_sum: f64 = app
        .lambda_state
        .metric_data_destination_delivery_failures
        .iter()
        .map(|(_, v)| v)
        .sum();
    let dead_letter_errors_sum: f64 = app
        .lambda_state
        .metric_data_dead_letter_errors
        .iter()
        .map(|(_, v)| v)
        .sum();
    let async_delivery_failures_label = format!(
        "Destination delivery failures [sum: {:.0}], Dead letter queue failures [sum: {:.0}]",
        destination_delivery_failures_sum, dead_letter_errors_sum
    );

    let iterator_age_max: f64 = app
        .lambda_state
        .metric_data_iterator_age
        .iter()
        .map(|(_, v)| v)
        .fold(f64::NEG_INFINITY, |a, &b| a.max(b));
    let iterator_age_label = format!(
        "Maximum [{}]",
        if iterator_age_max.is_finite() {
            format!("{:.0}", iterator_age_max)
        } else {
            "--".to_string()
        }
    );

    let error_max: f64 = app
        .lambda_state
        .metric_data_errors
        .iter()
        .map(|(_, v)| v)
        .fold(f64::NEG_INFINITY, |a, &b| a.max(b));
    let success_rate_min: f64 = app
        .lambda_state
        .metric_data_success_rate
        .iter()
        .map(|(_, v)| v)
        .fold(f64::INFINITY, |a, &b| a.min(b));
    let error_label = format!(
        "Errors [max: {:.0}] and Success rate [min: {:.0}%]",
        if error_max.is_finite() {
            error_max
        } else {
            0.0
        },
        if success_rate_min.is_finite() {
            success_rate_min
        } else {
            0.0
        }
    );

    let throttles_max: f64 = app
        .lambda_state
        .metric_data_throttles
        .iter()
        .map(|(_, v)| v)
        .fold(f64::NEG_INFINITY, |a, &b| a.max(b));
    let throttles_label = format!(
        "Throttles [max: {:.0}]",
        if throttles_max.is_finite() {
            throttles_max
        } else {
            0.0
        }
    );

    let concurrent_max: f64 = app
        .lambda_state
        .metric_data_concurrent_executions
        .iter()
        .map(|(_, v)| v)
        .fold(f64::NEG_INFINITY, |a, &b| a.max(b));
    let concurrent_label = format!(
        "Concurrent executions [max: {}]",
        if concurrent_max.is_finite() {
            format!("{:.0}", concurrent_max)
        } else {
            "--".to_string()
        }
    );

    let recursive_sum: f64 = app
        .lambda_state
        .metric_data_recursive_invocations_dropped
        .iter()
        .map(|(_, v)| v)
        .sum();
    let recursive_label = format!(
        "Dropped [sum: {}]",
        if recursive_sum > 0.0 {
            format!("{:.0}", recursive_sum)
        } else {
            "--".to_string()
        }
    );

    render_monitoring_tab(
        frame,
        area,
        &[MetricChart {
            title: "Invocations",
            data: &app.lambda_state.metric_data_invocations,
            y_axis_label: "Count",
            x_axis_label: Some(invocations_label),
            ..Default::default()
        }],
        &[MultiDatasetChart {
            title: "Duration",
            datasets: vec![
                ("Minimum", &app.lambda_state.metric_data_duration_min),
                ("Average", &app.lambda_state.metric_data_duration_avg),
                ("Maximum", &app.lambda_state.metric_data_duration_max),
            ],
            y_axis_label: "Milliseconds",
            y_axis_step: 1000,
            x_axis_label: Some(duration_label),
        }],
        &[DualAxisChart {
            title: "Error count and success rate",
            left_dataset: ("Errors", &app.lambda_state.metric_data_errors),
            right_dataset: ("Success rate", &app.lambda_state.metric_data_success_rate),
            left_y_label: "Count",
            right_y_label: "%",
            x_axis_label: Some(error_label),
        }],
        &[
            MetricChart {
                title: "Throttles",
                data: &app.lambda_state.metric_data_throttles,
                y_axis_label: "Count",
                x_axis_label: Some(throttles_label),
                ..Default::default()
            },
            MetricChart {
                title: "Total concurrent executions",
                data: &app.lambda_state.metric_data_concurrent_executions,
                y_axis_label: "Count",
                x_axis_label: Some(concurrent_label),
                ..Default::default()
            },
            MetricChart {
                title: "Recursive invocations",
                data: &app.lambda_state.metric_data_recursive_invocations_dropped,
                y_axis_label: "Count",
                x_axis_label: Some(recursive_label),
                ..Default::default()
            },
            MetricChart {
                title: "Async event age",
                data: &app.lambda_state.metric_data_async_event_age_avg,
                y_axis_label: "Milliseconds",
                x_axis_label: Some(async_event_age_label),
                ..Default::default()
            },
            MetricChart {
                title: "Async events",
                data: &app.lambda_state.metric_data_async_events_received,
                y_axis_label: "Count",
                x_axis_label: Some(async_events_label),
                ..Default::default()
            },
            MetricChart {
                title: "Async delivery failures",
                data: &app.lambda_state.metric_data_destination_delivery_failures,
                y_axis_label: "Count",
                x_axis_label: Some(async_delivery_failures_label),
                ..Default::default()
            },
            MetricChart {
                title: "Iterator age",
                data: &app.lambda_state.metric_data_iterator_age,
                y_axis_label: "Milliseconds",
                x_axis_label: Some(iterator_age_label),
                ..Default::default()
            },
        ],
        app.lambda_state.monitoring_scroll,
    );
}

/// The order until a column is chosen in Sort by.
pub fn default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new(LambdaColumn::LastModified.id(), SortDirection::Desc)
}

/// The order of Lambda › Applications until a column is chosen.
pub fn applications_default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new(
        crate::lambda::ApplicationColumn::LastModified.id(),
        SortDirection::Desc,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detail_tab_monitoring_in_all() {
        let tabs = DetailTab::ALL;
        assert_eq!(tabs.len(), 5);
        assert_eq!(tabs[0], DetailTab::Code);
        assert_eq!(tabs[1], DetailTab::Monitor);
        assert_eq!(tabs[2], DetailTab::Configuration);
        assert_eq!(tabs[3], DetailTab::Aliases);
        assert_eq!(tabs[4], DetailTab::Versions);
    }

    #[test]
    fn test_detail_tab_monitoring_name() {
        assert_eq!(DetailTab::Monitor.name(), "Monitor");
    }

    #[test]
    fn test_detail_tab_monitoring_navigation() {
        let tab = DetailTab::Code;
        assert_eq!(tab.next(), DetailTab::Monitor);

        let tab = DetailTab::Monitor;
        assert_eq!(tab.next(), DetailTab::Configuration);
        assert_eq!(tab.prev(), DetailTab::Code);
    }

    #[test]
    fn test_state_monitoring_fields_initialized() {
        let state = State::new();
        assert_eq!(state.monitoring_scroll, 0);
        assert!(state.metric_data_invocations.is_empty());
        assert!(state.metric_data_duration_min.is_empty());
        assert!(state.metric_data_duration_avg.is_empty());
        assert!(state.metric_data_duration_max.is_empty());
        assert!(state.metric_data_errors.is_empty());
        assert!(state.metric_data_success_rate.is_empty());
        assert!(state.metric_data_throttles.is_empty());
        assert!(state.metric_data_concurrent_executions.is_empty());
        assert!(state.metric_data_recursive_invocations_dropped.is_empty());
    }

    #[test]
    fn test_state_monitoring_scroll() {
        let mut state = State::new();
        assert_eq!(state.monitoring_scroll, 0);

        state.monitoring_scroll = 1;
        assert_eq!(state.monitoring_scroll, 1);

        state.monitoring_scroll = 2;
        assert_eq!(state.monitoring_scroll, 2);
    }

    #[test]
    fn test_state_metric_data() {
        let mut state = State::new();
        state.metric_data_invocations = vec![(1700000000, 10.0), (1700000060, 15.0)];
        state.metric_data_duration_min = vec![(1700000000, 100.0), (1700000060, 150.0)];
        state.metric_data_duration_avg = vec![(1700000000, 200.0), (1700000060, 250.0)];
        state.metric_data_duration_max = vec![(1700000000, 300.0), (1700000060, 350.0)];
        state.metric_data_errors = vec![(1700000000, 1.0), (1700000060, 2.0)];
        state.metric_data_success_rate = vec![(1700000000, 90.0), (1700000060, 85.0)];
        state.metric_data_throttles = vec![(1700000000, 0.0), (1700000060, 1.0)];
        state.metric_data_concurrent_executions = vec![(1700000000, 5.0), (1700000060, 10.0)];
        state.metric_data_recursive_invocations_dropped =
            vec![(1700000000, 0.0), (1700000060, 0.0)];

        assert_eq!(state.metric_data_invocations.len(), 2);
        assert_eq!(state.metric_data_duration_min.len(), 2);
        assert_eq!(state.metric_data_duration_avg.len(), 2);
        assert_eq!(state.metric_data_duration_max.len(), 2);
        assert_eq!(state.metric_data_errors.len(), 2);
        assert_eq!(state.metric_data_success_rate.len(), 2);
        assert_eq!(state.metric_data_throttles.len(), 2);
        assert_eq!(state.metric_data_concurrent_executions.len(), 2);
        assert_eq!(state.metric_data_recursive_invocations_dropped.len(), 2);
    }

    #[test]
    fn test_invocations_sum_calculation() {
        let data = [(1700000000, 10.0), (1700000060, 15.0), (1700000120, 5.0)];
        let sum: f64 = data.iter().map(|(_, v)| v).sum();
        assert_eq!(sum, 30.0);
    }

    #[test]
    fn test_invocations_label_format() {
        let sum = 1234.5;
        let label = format!("Invocations [sum: {:.0}]", sum);
        assert_eq!(label, "Invocations [sum: 1234]");
    }

    #[test]
    fn test_invocations_sum_empty() {
        let data: Vec<(i64, f64)> = vec![];
        let sum: f64 = data.iter().map(|(_, v)| v).sum();
        assert_eq!(sum, 0.0);
    }

    #[test]
    fn test_duration_label_formatting() {
        let min = 100.5;
        let avg = 250.7;
        let max = 450.2;
        let label = format!(
            "Minimum [{:.0}], Average [{:.0}], Maximum [{:.0}]",
            min, avg, max
        );
        assert_eq!(label, "Minimum [100], Average [251], Maximum [450]");
    }

    #[test]
    fn test_duration_min_with_infinity() {
        let data: Vec<(i64, f64)> = vec![];
        let min: f64 = data
            .iter()
            .map(|(_, v)| v)
            .fold(f64::INFINITY, |a, &b| a.min(b));
        assert!(min.is_infinite());
        let result = if min.is_finite() { min } else { 0.0 };
        assert_eq!(result, 0.0);
    }

    #[test]
    fn test_duration_max_with_neg_infinity() {
        let data: Vec<(i64, f64)> = vec![];
        let max: f64 = data
            .iter()
            .map(|(_, v)| v)
            .fold(f64::NEG_INFINITY, |a, &b| a.max(b));
        assert!(max.is_infinite());
        let result = if max.is_finite() { max } else { 0.0 };
        assert_eq!(result, 0.0);
    }

    #[test]
    fn test_duration_avg_empty_data() {
        let data: Vec<(i64, f64)> = vec![];
        let avg: f64 = if !data.is_empty() {
            data.iter().map(|(_, v)| v).sum::<f64>() / data.len() as f64
        } else {
            0.0
        };
        assert_eq!(avg, 0.0);
    }

    #[test]
    fn test_duration_metrics_with_data() {
        let min_data = [(1700000000, 100.0), (1700000060, 90.0), (1700000120, 110.0)];
        let avg_data = [
            (1700000000, 200.0),
            (1700000060, 210.0),
            (1700000120, 190.0),
        ];
        let max_data = [
            (1700000000, 300.0),
            (1700000060, 320.0),
            (1700000120, 310.0),
        ];

        let min: f64 = min_data
            .iter()
            .map(|(_, v)| v)
            .fold(f64::INFINITY, |a, &b| a.min(b));
        let avg: f64 = avg_data.iter().map(|(_, v)| v).sum::<f64>() / avg_data.len() as f64;
        let max: f64 = max_data
            .iter()
            .map(|(_, v)| v)
            .fold(f64::NEG_INFINITY, |a, &b| a.max(b));

        assert_eq!(min, 90.0);
        assert_eq!(avg, 200.0);
        assert_eq!(max, 320.0);
    }

    #[test]
    fn test_success_rate_calculation() {
        let errors: f64 = 5.0;
        let invocations: f64 = 100.0;
        let max_val = errors.max(invocations);
        let success_rate = 100.0 - 100.0 * errors / max_val;
        assert_eq!(success_rate, 95.0);
    }

    #[test]
    fn test_success_rate_with_zero_invocations() {
        let errors: f64 = 0.0;
        let invocations: f64 = 0.0;
        let max_val = errors.max(invocations);
        assert_eq!(max_val, 0.0);
    }

    #[test]
    fn test_error_label_format() {
        let error_max = 10.0;
        let success_rate_min = 85.5;
        let label = format!(
            "Errors [max: {:.0}] and Success rate [min: {:.0}%]",
            error_max, success_rate_min
        );
        assert_eq!(label, "Errors [max: 10] and Success rate [min: 86%]");
    }

    #[test]
    fn test_load_lambda_metrics_builds_resource_string() {
        // Test that version parameter creates correct resource format
        let function_name = "test-function";
        let version = Some("1");
        let resource = version.map(|v| format!("{}:{}", function_name, v));
        assert_eq!(resource, Some("test-function:1".to_string()));

        // Test without version
        let version: Option<&str> = None;
        let resource = version.map(|v| format!("{}:{}", function_name, v));
        assert_eq!(resource, None);
    }

    #[test]
    fn test_detail_tab_next_version_tab() {
        assert_eq!(VersionDetailTab::Code.next(), VersionDetailTab::Monitor);
        assert_eq!(
            VersionDetailTab::Monitor.next(),
            VersionDetailTab::Configuration
        );
        assert_eq!(
            VersionDetailTab::Configuration.next(),
            VersionDetailTab::Code
        );
    }

    #[test]
    fn test_detail_tab_prev_version_tab() {
        assert_eq!(
            VersionDetailTab::Code.prev(),
            VersionDetailTab::Configuration
        );
        assert_eq!(
            VersionDetailTab::Configuration.prev(),
            VersionDetailTab::Monitor
        );
        assert_eq!(VersionDetailTab::Monitor.prev(), VersionDetailTab::Code);
    }

    #[test]
    fn test_rounded_block_helper_usage() {
        use crate::ui::titled_block;
        use ratatui::prelude::Rect;
        // Verify rounded_block helper creates proper block structure
        let block = titled_block("Function overview");
        let area = Rect::new(0, 0, 100, 20);
        let inner = block.inner(area);
        assert_eq!(inner.width, 98); // 2 less for borders
        assert_eq!(inner.height, 18); // 2 less for borders
    }

    #[test]
    fn test_overview_height_uses_dynamic_calculation() {
        use crate::ui::labeled_field;
        // Verify height is calculated based on column layout, not just field count
        let fields = vec![
            labeled_field("Name", "test-function"),
            labeled_field("Runtime", "python3.11"),
            labeled_field("Handler", "lambda_function.lambda_handler"),
            labeled_field("Memory", "128 MB"),
        ];
        let width = 200; // Wide enough for 2 columns
        let height = calculate_dynamic_height(&fields, width);
        // With 4 fields and wide width, should fit in 2 rows (2 columns)
        assert!(height <= 2, "Expected 2 rows or less, got {}", height);
    }

    #[test]
    fn test_code_properties_uses_dynamic_height() {
        use crate::ui::labeled_field;
        // Verify Code properties and Runtime settings use dynamic height
        let code_lines = vec![
            labeled_field("Package size", "17.86 MB"),
            labeled_field("SHA256 hash", "abc123"),
            labeled_field("Last modified", "2025-12-11"),
        ];
        let width = 200;
        let height = calculate_dynamic_height(&code_lines, width);
        // With 3 fields and wide width, should pack into 2 rows or less
        assert!(
            height <= 2,
            "Expected 2 rows or less for code properties, got {}",
            height
        );
    }
}

#[cfg(test)]
mod prepared_detail_tests {
    use super::*;
    use crate::common::PageSize;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn versions_and_aliases_use_prepared_page_bounds_and_expansion() {
        let mut app = App::new_without_client("test".into(), None);
        app.mode = Mode::Normal;
        app.lambda_state.current_function = Some("fn".into());
        app.lambda_state.version_table.page_size = PageSize::Ten;
        app.lambda_state.alias_table.page_size = PageSize::Ten;
        app.lambda_state.version_table.items = (0..25)
            .map(|i| Version {
                version: format!("v{i:02}"),
                aliases: String::new(),
                description: String::new(),
                last_modified: String::new(),
                architecture: String::new(),
                ..Default::default()
            })
            .collect();
        app.lambda_state.alias_table.items = (0..25)
            .map(|i| Alias {
                name: format!("alias{i:02}"),
                versions: "1".into(),
                description: String::new(),
                ..Default::default()
            })
            .collect();
        for (tab, name) in [(DetailTab::Versions, "v"), (DetailTab::Aliases, "alias")] {
            app.lambda_state.detail_tab = tab;
            app.lambda_state.version_table.selected = 12;
            app.lambda_state.alias_table.selected = 12;
            app.lambda_state.version_table.expanded_item = Some(11);
            app.lambda_state.alias_table.expanded_item = Some(11);
            let mut terminal = Terminal::new(TestBackend::new(240, 40)).unwrap();
            terminal
                .draw(|f| render_functions(f, &app, f.area()))
                .unwrap();
            let text: String = terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|c| c.symbol())
                .collect();
            assert!(text.contains("1 [2] 3"));
            assert!(text.contains(&format!("► {name}12")));
            assert!(text.contains(&format!("▼ {name}11")));
            assert!(!text.contains(&format!("{name}09")));
            assert!(!text.contains(&format!("{name}20")));
            app.lambda_state.version_table.filter = "absent".into();
            app.lambda_state.alias_table.filter = "absent".into();
            terminal
                .draw(|f| render_functions(f, &app, f.area()))
                .unwrap();
            app.lambda_state.version_table.filter.clear();
            app.lambda_state.alias_table.filter.clear();
        }
    }
}

#[cfg(test)]
mod prepared_application_tests {
    use super::*;
    use crate::common::PageSize;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn application_resources_use_safe_page_relative_rows() {
        let mut app = App::new_without_client("test".into(), None);
        app.lambda_application_state.current_application = Some("application".into());
        app.lambda_application_state.resources.page_size = PageSize::Ten;
        app.lambda_application_state.resources.items = (0..25)
            .map(|i| Resource {
                logical_id: format!("r{i:02}"),
                physical_id: String::new(),
                resource_type: "hidden-type".into(),
                last_modified: String::new(),
                ..Default::default()
            })
            .collect();
        app.lambda_application_state
            .resources_read
            .mark_loaded(crate::async_read::ReadScope::from_app(&app, "test"));
        app.lambda_resource_visible_column_ids = vec![ResourceColumn::LogicalId.id()];
        let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
        app.lambda_application_state.resources.selected = 12;
        app.lambda_application_state.resources.expanded_item = Some(11);
        terminal
            .draw(|frame| render_application_detail(frame, &app, frame.area()))
            .unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("1 [2] 3"));
        assert!(text.contains("► r12"));
        assert!(text.contains("▼ r11"));
        assert!(!text.contains("r09") && !text.contains("r20"));
        assert!(!text.contains("Deployments"), "Deployments is not read");
        app.lambda_application_state.resources.expanded_item = None;
        terminal
            .draw(|frame| render_application_detail(frame, &app, frame.area()))
            .unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(
            !text.contains("hidden-type"),
            "resource column visibility must be honored"
        );
    }
}
