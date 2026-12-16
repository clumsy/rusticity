use crate::apig::api::{self, RestApi};
use crate::apig::resource::Resource as ApigResource;
use crate::apig::route::Route;
use crate::app::App;
use crate::keymap::Mode;
use crate::spec_table::{Table, Texts};
use crate::table::TableState;
use crate::ui::filter::{render_simple_filter, SimpleFilterConfig};
use crate::ui::tree::TreeItem;
use ratatui::prelude::*;
use ratatui::widgets::Row;
use std::collections::{HashMap, HashSet};

pub struct State {
    /// The APIs, on the shared spec table: rows, filter, columns and order.
    pub(crate) list: Table<RestApi>,
    /// The APIs read (see `crate::apig::inventory`).
    pub(crate) inventory: crate::inventory_read::OwnedInventory<RestApi>,
    pub current_api: Option<RestApi>,
    pub routes: TableState<Route>,
    pub expanded_routes: HashSet<String>,
    pub route_children: HashMap<String, Vec<Route>>,
    pub resources: TableState<ApigResource>,
    pub expanded_resources: HashSet<String>,
    pub resource_children: HashMap<String, Vec<ApigResource>>,
    pub route_filter: String,
    /// The routes or resources read of the entered API.
    pub(crate) tree_read: Option<crate::elb::DetailRead<crate::apig::detail::Page>>,
    /// The tab of the entered API and its tables beside the tree.
    pub(crate) tab: crate::apig::tabs::ApiTab,
    pub(crate) tables: crate::apig::tabs::Tables,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    /// The tree read of an entered API, else the APIs read.
    pub(crate) fn load_status(&self) -> crate::async_read::ReadStatus {
        crate::apig::detail::status(self).unwrap_or_else(|| self.inventory.status(&self.list.rows))
    }

    pub fn new() -> Self {
        Self {
            // The console's columns; the rest are in preferences.
            list: Table::new(api::COLUMNS)
                .marked()
                .showing(api::VISIBLE)
                .labeled(api::LABELS),
            inventory: Default::default(),
            current_api: None,
            routes: TableState::new(),
            expanded_routes: HashSet::new(),
            route_children: HashMap::new(),
            resources: TableState::new(),
            expanded_resources: HashSet::new(),
            resource_children: HashMap::new(),
            route_filter: String::new(),
            tree_read: None,
            tab: Default::default(),
            tables: Default::default(),
        }
    }
}

/// The APIs on screen: filtered on every column, in the chosen order.
pub fn filtered_apis(app: &App) -> Vec<&RestApi> {
    app.apig_state.list.filtered()
}

pub fn render_apis(frame: &mut Frame, app: &App, area: Rect) {
    // Check if we're in detail view
    if app.apig_state.current_api.is_some() {
        render_api_detail(frame, app, area);
        return;
    }
    let state = &app.apig_state;
    crate::spec_table::render(
        frame,
        app,
        &state.list,
        Texts {
            title: "APIs",
            placeholder: "Find APIs",
            no_items: "No APIs in this Region.",
        },
        state.inventory.status(&state.list.rows),
        state.inventory.error(),
        crate::vpc::list::style,
        area,
    );
}

fn render_api_detail(frame: &mut Frame, app: &App, area: Rect) {
    if let Some(api) = &app.apig_state.current_api {
        // The fixed Details pane, then one table, Routes or Resources: no
        // ribbon. The row read for the list holds every field.
        let header = crate::elb::view::summary("Details", api::fields(api));
        let rest = api.protocol_type.eq_ignore_ascii_case("REST");
        let state = &app.apig_state;
        let names: Vec<&str> = crate::apig::tabs::ApiTab::of(rest)
            .iter()
            .map(|t| t.name(rest))
            .collect();
        let tabs: Vec<(&str, usize)> = names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
        let selected = crate::apig::tabs::ApiTab::of(rest)
            .iter()
            .position(|t| *t == state.tab)
            .unwrap_or(0);
        let inner = crate::elb::view::frame_detail(frame, header, &tabs, selected, area);
        if state.tab != crate::apig::tabs::ApiTab::Tree {
            render_table_tab(frame, app, inner);
            return;
        }

        // Format status with color
        let (_status_text, _status_color) = crate::apig::format_status(&api.status);

        // Show API details based on selected tab
        // Split for filter and content
        let route_chunks = Layout::default()
            .direction(ratatui::layout::Direction::Vertical)
            .constraints([
                Constraint::Length(3), // Filter
                Constraint::Min(0),    // Content
            ])
            .split(inner);

        // Render filter
        render_simple_filter(
            frame,
            route_chunks[0],
            SimpleFilterConfig {
                filter_text: &app.apig_state.route_filter,
                placeholder: "Search",
                pagination: "",
                mode: app.mode,
                is_input_focused: app.mode == Mode::FilterInput
                    && app.apig_state.current_api.is_some(),
                is_pagination_focused: false,
            },
        );

        let content_area = route_chunks[1];
        let state = &app.apig_state;
        let read = crate::apig::detail::status(state).unwrap_or_default();
        if crate::ui::loading::render(
            frame,
            content_area,
            read,
            crate::apig::detail::label(state),
            crate::apig::detail::error(state),
        ) {
            return;
        }

        // Check if this is a REST API (v1) - they have resources, not routes
        if api.protocol_type.to_uppercase() == "REST" {
            if app.apig_state.resources.items.is_empty() {
                let empty = ratatui::widgets::Paragraph::new("No resources found")
                    .style(Style::default().fg(Color::Yellow));
                frame.render_widget(empty, content_area);
            } else {
                use crate::ui::tree::TreeRenderer;

                // Apply filter
                let (filtered_items, filtered_children) = filter_tree_items(
                    &app.apig_state.resources.items,
                    &app.apig_state.resource_children,
                    &app.apig_state.route_filter,
                );

                let renderer = TreeRenderer::<ApigResource>::new(
                    &filtered_items,
                    &app.apig_state.expanded_resources,
                    &filtered_children,
                    app.apig_state.resources.selected,
                    0,
                );

                use crate::apig::resource::Column as ResourceColumn;
                use crate::ui::table::Column as TableColumn;

                // Get visible columns - always include first column (Resource)
                let mut visible_columns: Vec<ResourceColumn> = vec![ResourceColumn::Path];
                visible_columns.extend(
                    app.apig_resource_visible_column_ids
                        .iter()
                        .filter_map(|id| ResourceColumn::from_id(id))
                        .filter(|col| *col != ResourceColumn::Path),
                );

                // A `column:value` term marks only its own column.
                let marks = crate::ui::table::Matches::text(&app.apig_state.route_filter)
                    .headed(ApigResource::headers())
                    .columns();
                let tree_rows = renderer.render(|resource, tree_prefix| {
                    visible_columns
                        .iter()
                        .enumerate()
                        .map(|(i, col)| {
                            let (text, _) = col.render(resource);
                            let prefix = if i == 0 {
                                tree_prefix.to_string()
                            } else {
                                String::new()
                            };
                            marks
                                .labeled(&col.name())
                                .cell(prefix, &text, Style::default())
                        })
                        .collect()
                });

                let header_labels: Vec<_> = visible_columns.iter().map(|col| col.name()).collect();
                let headers: Vec<&str> = header_labels.iter().map(|s| s.as_ref()).collect();

                let widths: Vec<Constraint> = visible_columns
                    .iter()
                    .map(|col| Constraint::Length(col.width()))
                    .collect();

                let rows: Vec<Row> = tree_rows
                    .into_iter()
                    .map(|(cells, style)| Row::new(cells).style(style))
                    .collect();

                crate::ui::table::render_tree_table(
                    frame,
                    content_area,
                    format!("{} - Resources ", api.name),
                    headers,
                    rows,
                    widths,
                    app.mode != Mode::FilterInput,
                );
            }
        } else {
            // Render routes tree for HTTP/WebSocket APIs
            if app.apig_state.routes.items.is_empty() {
                let message = vec![
                    Line::from(""),
                    Line::from("No routes found for this API."),
                    Line::from(""),
                    Line::from(format!("API ID: {}", api.id)),
                    Line::from(format!("Protocol: {}", api.protocol_type)),
                ];
                let paragraph = ratatui::widgets::Paragraph::new(message)
                    .style(Style::default().fg(Color::Yellow));
                frame.render_widget(paragraph, content_area);
            } else {
                use crate::ui::tree::TreeRenderer;
                use ratatui::widgets::Row;

                // Apply filter
                let (filtered_items, filtered_children) = filter_tree_items(
                    &app.apig_state.routes.items,
                    &app.apig_state.route_children,
                    &app.apig_state.route_filter,
                );

                let renderer = TreeRenderer::new(
                    &filtered_items,
                    &app.apig_state.expanded_routes,
                    &filtered_children,
                    app.apig_state.routes.selected,
                    0,
                );

                use crate::apig::route::Column as RouteColumn;
                use crate::ui::table::Column as TableColumn;

                // Get visible columns - always include first column (Route)
                let mut visible_columns: Vec<RouteColumn> = vec![RouteColumn::RouteKey];
                visible_columns.extend(
                    app.apig_route_visible_column_ids
                        .iter()
                        .filter_map(|id| RouteColumn::from_id(id))
                        .filter(|col| *col != RouteColumn::RouteKey), // Skip if already added
                );

                // A `column:value` term marks only its own column.
                let marks = crate::ui::table::Matches::text(&app.apig_state.route_filter)
                    .headed(crate::apig::route::Route::headers())
                    .columns();
                let tree_rows = renderer.render(|route, tree_prefix| {
                    visible_columns
                        .iter()
                        .enumerate()
                        .map(|(i, col)| {
                            // First column gets tree prefix
                            let (text, _) = col.render(route);
                            let prefix = if i == 0 {
                                tree_prefix.to_string()
                            } else {
                                String::new()
                            };
                            marks
                                .labeled(&col.name())
                                .cell(prefix, &text, Style::default())
                        })
                        .collect()
                });

                let header_labels: Vec<_> = visible_columns.iter().map(|col| col.name()).collect();
                let headers: Vec<&str> = header_labels.iter().map(|s| s.as_ref()).collect();

                let widths: Vec<Constraint> = visible_columns
                    .iter()
                    .map(|col| Constraint::Length(col.width()))
                    .collect();

                let rows: Vec<Row> = tree_rows
                    .into_iter()
                    .map(|(cells, style)| Row::new(cells).style(style))
                    .collect();

                crate::ui::table::render_tree_table(
                    frame,
                    content_area,
                    format!("{} - Routes ", api.name),
                    headers,
                    rows,
                    widths,
                    app.mode != Mode::FilterInput,
                );
            }
        }
    }
}

/// The table of the selected tab beside the tree, its own error kept apart.
fn render_table_tab(frame: &mut Frame, app: &App, area: Rect) {
    use crate::apig::tabs::ApiTab;
    use crate::elb::view::tab_table;
    let state = &app.apig_state;
    let status = crate::apig::detail::status(state).unwrap_or_default();
    let error = crate::apig::detail::error(state);
    let section = state.tables.error(state.tab);
    let tables = &state.tables;
    let texts = |title, placeholder, no_items| Texts {
        title,
        placeholder,
        no_items,
    };
    match state.tab {
        ApiTab::Tree => {}
        ApiTab::Stages => tab_table(
            frame,
            app,
            &tables.stages,
            texts("Stages", "Filter stages", "This API has no stages."),
            status,
            error,
            section,
            area,
        ),
        ApiTab::Deployments => tab_table(
            frame,
            app,
            &tables.deployments,
            texts(
                "Deployments",
                "Filter deployments",
                "This API has no deployments.",
            ),
            status,
            error,
            section,
            area,
        ),
        ApiTab::Authorizers => tab_table(
            frame,
            app,
            &tables.authorizers,
            texts(
                "Authorizers",
                "Filter authorizers",
                "This API has no authorizers.",
            ),
            status,
            error,
            section,
            area,
        ),
        ApiTab::Integrations => tab_table(
            frame,
            app,
            &tables.integrations,
            texts(
                "Integrations",
                "Filter integrations",
                "This API has no integrations.",
            ),
            status,
            error,
            section,
            area,
        ),
        ApiTab::Models => tab_table(
            frame,
            app,
            &tables.models,
            texts("Models", "Filter models", "This API has no models."),
            status,
            error,
            section,
            area,
        ),
        ApiTab::GatewayResponses => tab_table(
            frame,
            app,
            &tables.responses,
            texts(
                "Gateway responses",
                "Filter gateway responses",
                "This API has no gateway responses.",
            ),
            status,
            error,
            section,
            area,
        ),
    }
}

/// Build hierarchical structure from flat route list based on path segments
pub fn build_route_hierarchy(routes: Vec<Route>) -> (Vec<Route>, HashMap<String, Vec<Route>>) {
    let mut all_routes: HashMap<String, Route> = HashMap::new();
    let mut children_map: HashMap<String, Vec<Route>> = HashMap::new();

    // First pass: collect all actual routes and split method from path
    for route in routes {
        let route_key = &route.route_key;

        // Check if route has HTTP method prefix
        if route_key.contains(' ') {
            let parts: Vec<&str> = route_key.split_whitespace().collect();
            if parts.len() == 2 {
                let method = parts[0];
                let path = parts[1];

                // Store the path node (without method)
                if !all_routes.contains_key(path) {
                    let display = if path == "/" {
                        "/".to_string()
                    } else {
                        path.rsplit('/')
                            .next()
                            .map(|s| format!("/{}", s))
                            .unwrap_or(path.to_string())
                    };

                    all_routes.insert(
                        path.to_string(),
                        Route {
                            route_id: String::new(), // Virtual parent has no ID
                            route_key: path.to_string(),
                            target: String::new(),
                            authorization_type: String::new(),
                            api_key_required: false,
                            display_name: display,
                            arn: String::new(), // Virtual parent has no ARN
                            ..Default::default()
                        },
                    );
                }

                // Create method child node
                let method_route = Route {
                    route_id: route.route_id.clone(),
                    route_key: method.to_string(),
                    target: route.target.clone(),
                    authorization_type: route.authorization_type.clone(),
                    api_key_required: route.api_key_required,
                    display_name: method.to_string(),
                    arn: route.arn.clone(),
                    ..Default::default()
                };

                children_map
                    .entry(path.to_string())
                    .or_default()
                    .push(method_route);
                continue;
            }
        }

        // Regular route without method prefix - set display_name
        let route_key_clone = route_key.clone();
        let mut route_with_display = route;
        if route_with_display.display_name.is_empty() {
            route_with_display.display_name = if route_key_clone == "/" {
                "/".to_string()
            } else if route_key_clone.starts_with('/') {
                route_key_clone
                    .rsplit('/')
                    .next()
                    .map(|s| format!("/{}", s))
                    .unwrap_or(route_key_clone.clone())
            } else {
                route_key_clone.clone()
            };
        }
        all_routes.insert(route_key_clone, route_with_display);
    }

    // Second pass: create all virtual parent nodes
    let route_keys: Vec<String> = all_routes.keys().cloned().collect();

    for route_key in &route_keys {
        // Special routes (WebSocket) have no parents
        if route_key.starts_with('$') {
            continue;
        }

        // Extract path from route key (may include HTTP method like "GET /path")
        let path = if route_key.contains(' ') {
            // Format: "GET /path" - extract path part
            route_key.split_whitespace().nth(1).unwrap_or(route_key)
        } else {
            // Format: "/path"
            route_key.as_str()
        };

        // Split path into segments
        let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

        // Create all parent levels
        for i in 1..segments.len() {
            let parent_segments = &segments[..i];
            let parent_path = format!("/{}", parent_segments.join("/"));

            // Create virtual parent if it doesn't exist
            if !all_routes.contains_key(&parent_path) {
                let display = format!("/{}", segments[i - 1]);
                all_routes.insert(
                    parent_path.clone(),
                    Route {
                        route_id: String::new(), // Virtual parent has no ID
                        route_key: parent_path.clone(),
                        target: String::new(),
                        authorization_type: String::new(),
                        api_key_required: false,
                        display_name: display,
                        arn: String::new(),
                        ..Default::default()
                    },
                );
            }
        }
    }

    // Third pass: build parent-child relationships
    let all_route_keys: Vec<String> = all_routes.keys().cloned().collect();

    for route_key in &all_route_keys {
        // Special routes (WebSocket) have no parents
        if route_key.starts_with('$') {
            continue;
        }

        // Extract path from route key
        let path = if route_key.contains(' ') {
            route_key.split_whitespace().nth(1).unwrap_or(route_key)
        } else {
            route_key.as_str()
        };

        let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

        if segments.len() > 1 {
            // Parent is all segments except last
            let parent_segments = &segments[..segments.len() - 1];
            let parent_path = format!("/{}", parent_segments.join("/"));

            // Add this route as child of parent
            if let Some(route) = all_routes.get(route_key) {
                children_map
                    .entry(parent_path)
                    .or_default()
                    .push(route.clone());
            }
        }
    }

    // Collect root routes (single segment or WebSocket)
    let mut root_routes = Vec::new();
    for (route_key, route) in &all_routes {
        if route_key.starts_with('$') {
            root_routes.push(route.clone());
            continue;
        }

        let path = if route_key.contains(' ') {
            route_key.split_whitespace().nth(1).unwrap_or(route_key)
        } else {
            route_key.as_str()
        };

        let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if segments.len() == 1 {
            root_routes.push(route.clone());
        }
    }

    (root_routes, children_map)
}

pub fn build_resource_hierarchy(
    mut resources: Vec<ApigResource>,
) -> (Vec<ApigResource>, HashMap<String, Vec<ApigResource>>) {
    let mut children_map: HashMap<String, Vec<ApigResource>> = HashMap::new();

    // Mark resources that have children
    let parent_ids: std::collections::HashSet<String> = resources
        .iter()
        .filter_map(|r| r.parent_id.clone())
        .collect();

    for resource in &mut resources {
        if parent_ids.contains(&resource.id) && resource.methods.is_empty() {
            resource.methods.push("_has_children".to_string());
        }
    }

    let mut root_resources = Vec::new();

    for resource in resources {
        // Create method children for this resource (skip marker)
        let mut method_children = Vec::new();
        for method in &resource.methods {
            if method != "_has_children" {
                method_children.push(ApigResource {
                    id: format!("{}#{}", resource.id, method),
                    path: method.clone(),
                    parent_id: Some(resource.id.clone()),
                    methods: vec![],
                    display_name: method.clone(),
                    arn: String::new(), // Method children don't have ARNs
                });
            }
        }

        if !method_children.is_empty() {
            children_map.insert(resource.id.clone(), method_children);
        }

        // Add resource to parent or root
        if let Some(parent_id) = &resource.parent_id {
            children_map
                .entry(parent_id.clone())
                .or_default()
                .push(resource);
        } else {
            root_resources.push(resource);
        }
    }

    (root_resources, children_map)
}

/// The items the filter keeps, each with the children it keeps: an item
/// whose name holds the free text, and whose cells hold each `column:value`
/// term, keeps all its children; any other item stays while a child stays.
pub fn filter_tree_items<T: TreeItem + Clone>(
    items: &[T],
    children_map: &HashMap<String, Vec<T>>,
    filter: &str,
) -> (Vec<T>, HashMap<String, Vec<T>>) {
    if filter.is_empty() {
        return (items.to_vec(), children_map.clone());
    }

    let headers = T::headers();
    let terms = crate::column_filter::ColumnFilter::parse(
        filter,
        headers.iter().map(|h| (h.as_str(), h.as_str())),
    );
    let free = terms.free().to_lowercase();
    let mut filtered_items = Vec::new();
    let mut filtered_children = HashMap::new();

    for item in items {
        if matches_filter(item, children_map, &free, &terms, &mut filtered_children) {
            filtered_items.push(item.clone());
        }
    }

    (filtered_items, filtered_children)
}

fn matches_filter<T: TreeItem + Clone>(
    item: &T,
    children_map: &HashMap<String, Vec<T>>,
    filter: &str,
    terms: &crate::column_filter::ColumnFilter<'_, &str>,
    filtered_children: &mut HashMap<String, Vec<T>>,
) -> bool {
    // Check if item itself matches
    if item.display_name().to_lowercase().contains(filter) && terms.holds(|h| item.cell(h)) {
        // Include all children
        if let Some(children) = children_map.get(item.id()) {
            filtered_children.insert(item.id().to_string(), children.clone());
        }
        return true;
    }

    // Check if any child matches
    if let Some(children) = children_map.get(item.id()) {
        let mut matching_children = Vec::new();
        for child in children {
            if matches_filter(child, children_map, filter, terms, filtered_children) {
                matching_children.push(child.clone());
            }
        }

        if !matching_children.is_empty() {
            filtered_children.insert(item.id().to_string(), matching_children);
            return true;
        }
    }

    false
}
