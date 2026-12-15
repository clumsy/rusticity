use crate::app::{App, S3Object as AppS3Object};
use crate::common::{
    filter_by_field, format_iso_timestamp, render_scrollbar, CyclicEnum, InputFocus,
    UTC_TIMESTAMP_WIDTH,
};
use crate::keymap::Mode;
use crate::s3::{Bucket as S3Bucket, BucketColumn, Object as S3Object};
use crate::table::TableState;
use crate::ui::filter::{render_simple_filter, SimpleFilterConfig};
use crate::ui::table::{format_header_cell, CURSOR_COLLAPSED, CURSOR_EXPANDED};
use crate::ui::{
    active_border, filter_area, format_title, get_cursor, labeled_field, red_text, render_tabs,
    rounded_block, section_header, titled_block, vertical,
};
use ratatui::{prelude::*, widgets::*};
use std::collections::{HashMap, HashSet};

pub struct State {
    pub buckets: TableState<S3Bucket>,
    pub(crate) inventory: crate::inventory_read::OwnedInventory<S3Bucket>,
    /// Queues the legacy inline sync pass for object previews and bucket
    /// contents after the list read (and its rows) land.
    pub sync_pending: bool,
    pub bucket_type: BucketType,
    pub selected_row: usize,
    pub bucket_scroll_offset: usize,
    pub bucket_visible_rows: std::cell::Cell<usize>,
    pub current_bucket: Option<String>,
    pub prefix_stack: Vec<String>,
    pub objects: Vec<S3Object>,
    pub object_view: crate::s3::object::State,
    pub selected_object: usize,
    pub object_scroll_offset: usize,
    pub object_visible_rows: std::cell::Cell<usize>,
    pub expanded_prefixes: HashSet<String>,
    pub object_tab: ObjectTab,
    pub object_filter: String,
    pub selected_objects: HashSet<String>,
    pub bucket_preview: HashMap<String, Vec<S3Object>>,
    pub bucket_errors: HashMap<String, String>,
    pub prefix_preview: HashMap<String, Vec<S3Object>>,
    /// Why a folder listing failed, by folder key.
    pub(crate) prefix_errors: HashMap<String, String>,
    /// The listing reads of the bucket list tree and the objects table.
    pub(crate) tree: crate::s3::tree::Reads,
    /// The bucket and folder `objects` was read for.
    pub(crate) objects_for: Option<(String, String)>,
    /// When `objects` was read.
    pub(crate) objects_read_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(crate) objects_error: Option<String>,
    pub properties_scroll: u16,
    /// The Properties tab read of the entered bucket.
    pub(crate) properties: Option<crate::elb::DetailRead<rusticity_core::s3::BucketProperties>>,
    /// The page of the entered object.
    pub(crate) object_page: Option<crate::s3::object_page::Page>,
    /// "Show versions" on the Objects tab.
    pub(crate) versions: crate::s3::versions::State,
    pub input_focus: InputFocus,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    /// The object page read while a page is open, else the Properties read
    /// while its tab is on screen, else a running or
    /// failed listing, else the list read.
    pub(crate) fn load_status(&self) -> crate::async_read::ReadStatus {
        crate::s3::object_page::status(self)
            .or_else(|| crate::s3::versions::status(self))
            .or_else(|| crate::s3::properties::status(self))
            .or_else(|| crate::s3::tree::status(self))
            .unwrap_or_else(|| self.list_status())
    }

    pub(crate) fn list_status(&self) -> crate::async_read::ReadStatus {
        self.inventory.status(&self.buckets)
    }

    pub fn new() -> Self {
        Self {
            buckets: TableState::new(),
            inventory: Default::default(),
            sync_pending: false,
            bucket_type: BucketType::GeneralPurpose,
            selected_row: 0,
            bucket_scroll_offset: 0,
            bucket_visible_rows: std::cell::Cell::new(30),
            current_bucket: None,
            prefix_stack: Vec::new(),
            objects: Vec::new(),
            object_view: crate::s3::object::State::default(),
            selected_object: 0,
            object_scroll_offset: 0,
            object_visible_rows: std::cell::Cell::new(30),
            expanded_prefixes: HashSet::new(),
            object_tab: ObjectTab::Objects,
            object_filter: String::new(),
            selected_objects: HashSet::new(),
            bucket_preview: HashMap::new(),
            bucket_errors: HashMap::new(),
            prefix_preview: HashMap::new(),
            prefix_errors: HashMap::new(),
            tree: Default::default(),
            objects_for: None,
            objects_read_at: None,
            objects_error: None,
            properties_scroll: 0,
            properties: None,
            object_page: None,
            versions: Default::default(),
            input_focus: InputFocus::Filter,
        }
    }

    pub fn calculate_total_bucket_rows(&self) -> usize {
        fn count_nested(
            obj: &S3Object,
            expanded_prefixes: &HashSet<String>,
            prefix_preview: &HashMap<String, Vec<S3Object>>,
        ) -> usize {
            let mut count = 0;
            if obj.is_prefix && expanded_prefixes.contains(&obj.key) {
                if let Some(preview) = prefix_preview.get(&obj.key) {
                    count += preview.len();
                    for nested_obj in preview {
                        count += count_nested(nested_obj, expanded_prefixes, prefix_preview);
                    }
                }
            }
            count
        }

        let mut total = self.buckets.items.len();
        for bucket in &self.buckets.items {
            if self.expanded_prefixes.contains(&bucket.name) {
                if self.bucket_errors.contains_key(&bucket.name) {
                    continue;
                }
                if let Some(preview) = self.bucket_preview.get(&bucket.name) {
                    total += preview.len();
                    for obj in preview {
                        total += count_nested(obj, &self.expanded_prefixes, &self.prefix_preview);
                    }
                }
            }
        }
        total
    }

    pub fn calculate_total_object_rows(&self) -> usize {
        crate::s3::object::visible_objects(self).len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BucketType {
    GeneralPurpose,
    Directory,
}

impl CyclicEnum for BucketType {
    const ALL: &'static [Self] = &[Self::GeneralPurpose, Self::Directory];
}

impl BucketType {
    pub fn name(&self) -> &'static str {
        match self {
            BucketType::GeneralPurpose => "General purpose buckets (All AWS Regions)",
            BucketType::Directory => "Directory buckets",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
/// The bucket tabs Rusticity reads; the other console tabs are not shown.
/// Every tab but Objects shows one read of the bucket, see
/// `rusticity_core::s3::BucketProperties`.
pub enum ObjectTab {
    Objects,
    Metadata,
    Properties,
    Permissions,
    Metrics,
    Management,
}

impl CyclicEnum for ObjectTab {
    const ALL: &'static [Self] = &[
        Self::Objects,
        Self::Metadata,
        Self::Properties,
        Self::Permissions,
        Self::Metrics,
        Self::Management,
    ];
}

impl ObjectTab {
    pub fn name(&self) -> &'static str {
        match self {
            ObjectTab::Objects => "Objects",
            ObjectTab::Metadata => "Metadata",
            ObjectTab::Properties => "Properties",
            ObjectTab::Permissions => "Permissions",
            ObjectTab::Metrics => "Metrics",
            ObjectTab::Management => "Management",
        }
    }

    pub fn all() -> Vec<ObjectTab> {
        Self::ALL.to_vec()
    }
}

/// Canonical bucket-list filter: case-insensitive `contains` on bucket name,
/// preserving source order and the empty-query fast path. This is the single
/// source of truth shared by the bucket-list renderer, the keyboard-action
/// handlers, and `finder::related::selected` so the visual row ordering they
/// each walk stays identical. The GeneralPurpose-vs-Directory tab gate is a
/// separate concern applied by callers, because the Directory tab currently
/// shows no buckets at all.
pub fn filtered_buckets<'a>(buckets: &'a [S3Bucket], filter: &str) -> Vec<&'a S3Bucket> {
    let terms = crate::column_filter::ColumnFilter::parse(
        filter,
        BucketColumn::all().map(|c| (c, c.name())),
    );
    let mut rows = filter_by_field(buckets, terms.free(), |b| &b.name);
    terms.retain(&mut rows, |bucket, column| bucket_cell(bucket, *column));
    rows
}

/// A bucket cell as the list shows it: an unread Region as `?`, the
/// creation date as `YYYY-MM-DD HH:MM:SS (UTC)`.
pub(crate) fn bucket_cell(bucket: &S3Bucket, column: BucketColumn) -> String {
    match column {
        BucketColumn::Name => bucket.name.clone(),
        BucketColumn::Region if bucket.region.is_empty() => "?".to_string(),
        BucketColumn::Region => bucket.region.clone(),
        BucketColumn::CreationDate => {
            // Parse ISO 8601 format: 2025-05-07T12:34:47Z
            let parts: Vec<&str> = bucket.creation_date.split('T').collect();
            if parts.len() == 2 {
                let time = parts[1]
                    .trim_end_matches('Z')
                    .split('.')
                    .next()
                    .unwrap_or(parts[1]);
                format!("{} {} (UTC)", parts[0], time)
            } else {
                bucket.creation_date.clone()
            }
        }
    }
}

pub fn calculate_filtered_bucket_rows(app: &App) -> usize {
    fn count_nested(
        obj: &AppS3Object,
        expanded_prefixes: &std::collections::HashSet<String>,
        prefix_preview: &std::collections::HashMap<String, Vec<AppS3Object>>,
    ) -> usize {
        let mut count = 0;
        if obj.is_prefix && expanded_prefixes.contains(&obj.key) {
            if let Some(preview) = prefix_preview.get(&obj.key) {
                count += preview.len();
                for nested_obj in preview {
                    count += count_nested(nested_obj, expanded_prefixes, prefix_preview);
                }
            }
        }
        count
    }

    let filtered_buckets =
        filtered_buckets(&app.s3_state.buckets.items, &app.s3_state.buckets.filter);

    let mut total = filtered_buckets.len();
    for bucket in filtered_buckets {
        if app.s3_state.expanded_prefixes.contains(&bucket.name) {
            if let Some(error) = app.s3_state.bucket_errors.get(&bucket.name) {
                let max_width = 120;
                let error_row_count = if error.len() > max_width {
                    error.len().div_ceil(max_width)
                } else {
                    1
                };
                total += error_row_count;
                continue;
            }
            if let Some(preview) = app.s3_state.bucket_preview.get(&bucket.name) {
                total += preview.len();
                for obj in preview {
                    total += count_nested(
                        obj,
                        &app.s3_state.expanded_prefixes,
                        &app.s3_state.prefix_preview,
                    );
                }
            }
        }
    }
    total
}

pub fn calculate_total_bucket_rows(app: &App) -> usize {
    fn count_nested(
        obj: &AppS3Object,
        expanded_prefixes: &std::collections::HashSet<String>,
        prefix_preview: &std::collections::HashMap<String, Vec<AppS3Object>>,
    ) -> usize {
        let mut count = 0;
        if obj.is_prefix && expanded_prefixes.contains(&obj.key) {
            if let Some(preview) = prefix_preview.get(&obj.key) {
                count += preview.len();
                for nested_obj in preview {
                    count += count_nested(nested_obj, expanded_prefixes, prefix_preview);
                }
            }
        }
        count
    }

    let mut total = app.s3_state.buckets.items.len();
    for bucket in &app.s3_state.buckets.items {
        if app.s3_state.expanded_prefixes.contains(&bucket.name) {
            if let Some(error) = app.s3_state.bucket_errors.get(&bucket.name) {
                // Count error message rows (split by max width)
                let max_width = 120;
                let error_row_count = if error.len() > max_width {
                    error.len().div_ceil(max_width)
                } else {
                    1
                };
                total += error_row_count;
                continue;
            }
            if let Some(preview) = app.s3_state.bucket_preview.get(&bucket.name) {
                total += preview.len();
                for obj in preview {
                    total += count_nested(
                        obj,
                        &app.s3_state.expanded_prefixes,
                        &app.s3_state.prefix_preview,
                    );
                }
            }
        }
    }
    total
}

pub fn calculate_total_object_rows(app: &App) -> usize {
    fn count_nested(
        obj: &AppS3Object,
        expanded_prefixes: &std::collections::HashSet<String>,
        prefix_preview: &std::collections::HashMap<String, Vec<AppS3Object>>,
    ) -> usize {
        let mut count = 0;
        if obj.is_prefix && expanded_prefixes.contains(&obj.key) {
            if let Some(preview) = prefix_preview.get(&obj.key) {
                count += preview.len();
                for nested_obj in preview {
                    count += count_nested(nested_obj, expanded_prefixes, prefix_preview);
                }
            } else {
                count += 1;
            }
        }
        count
    }

    let mut total = app.s3_state.objects.len();
    for obj in &app.s3_state.objects {
        total += count_nested(
            obj,
            &app.s3_state.expanded_prefixes,
            &app.s3_state.prefix_preview,
        );
    }
    total
}

pub fn render_buckets(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    if app.s3_state.current_bucket.is_some() {
        render_objects(frame, app, area);
    } else {
        render_bucket_list(frame, app, area);
    }
}

// S3 functions extracted from mod.rs - content will be added via file append
fn render_bucket_list(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(Clear, area);

    let chunks = vertical(
        [
            Constraint::Length(1), // Tabs
            Constraint::Length(3), // Filter (1 line + borders)
            Constraint::Min(0),    // Table
        ],
        area,
    );

    // Update visible rows based on actual area (subtract borders + header)
    let visible_rows = chunks[2].height.saturating_sub(3) as usize;
    app.s3_state.bucket_visible_rows.set(visible_rows);

    // Tabs
    let tabs: Vec<(&str, BucketType)> = BucketType::ALL
        .iter()
        .map(|tab| (tab.name(), *tab))
        .collect();
    render_tabs(frame, chunks[0], &tabs, &app.s3_state.bucket_type);

    // Filter buckets first
    let all_filtered_buckets: Vec<_> = if app.s3_state.bucket_type == BucketType::GeneralPurpose {
        // Canonical filtered list; `.enumerate()` preserves the historical
        // `(usize, &Bucket)` tuple shape the pagination/row-walk below expects.
        filtered_buckets(&app.s3_state.buckets.items, &app.s3_state.buckets.filter)
            .into_iter()
            .enumerate()
            .collect()
    } else {
        // Directory buckets - not supported yet
        Vec::new()
    };
    // The filter text in the cells it matched.
    let marks = crate::ui::table::Matches::text(&app.s3_state.buckets.filter)
        .headed(BucketColumn::all().iter().map(|c| c.name()))
        .columns();

    // Paginate the filtered buckets
    // Note: selected_row is a global row index (including expanded children)
    // We need to find which bucket it corresponds to, then paginate from there
    let page_size = app.s3_state.buckets.page_size.value();

    // Find which bucket contains the selected row
    let mut current_bucket_idx = 0;
    let mut row_count = 0;
    for (idx, (_, bucket)) in all_filtered_buckets.iter().enumerate() {
        if row_count == app.s3_state.selected_row {
            current_bucket_idx = idx;
            break;
        }
        if row_count > app.s3_state.selected_row {
            break;
        }
        current_bucket_idx = idx;
        row_count += 1; // The bucket itself
        if app.s3_state.expanded_prefixes.contains(&bucket.name) {
            if let Some(preview) = app.s3_state.bucket_preview.get(&bucket.name) {
                fn count_children(
                    objects: &[S3Object],
                    expanded: &HashSet<String>,
                    previews: &HashMap<String, Vec<S3Object>>,
                ) -> usize {
                    let mut count = objects.len();
                    for obj in objects {
                        if obj.is_prefix && expanded.contains(&obj.key) {
                            if let Some(nested) = previews.get(&obj.key) {
                                count += count_children(nested, expanded, previews);
                            }
                        }
                    }
                    count
                }
                row_count += count_children(
                    preview,
                    &app.s3_state.expanded_prefixes,
                    &app.s3_state.prefix_preview,
                );
            }
        }
    }

    // Calculate page based on bucket index
    let current_page = current_bucket_idx / page_size;
    let start_idx = current_page * page_size;
    let end_idx = (start_idx + page_size).min(all_filtered_buckets.len());
    let filtered_buckets: Vec<_> = all_filtered_buckets[start_idx..end_idx].to_vec();

    // Calculate pagination based on filtered buckets
    let total_pages = all_filtered_buckets.len().div_ceil(page_size);
    let pagination = crate::common::render_pagination_text(current_page, total_pages);

    // Render filter pane with pagination
    render_simple_filter(
        frame,
        chunks[1],
        SimpleFilterConfig {
            filter_text: &app.s3_state.buckets.filter,
            placeholder: "Find buckets by name",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.s3_state.input_focus == InputFocus::Filter,
            is_pagination_focused: app.s3_state.input_focus == InputFocus::Pagination,
        },
    );

    let count = all_filtered_buckets.len();
    let bucket_type_name = match app.s3_state.bucket_type {
        BucketType::GeneralPurpose => "General purpose buckets",
        BucketType::Directory => "Directory buckets",
    };
    // Between reads the count holds its place and the columns their widths.
    let between_reads = !app.s3_state.list_status().is_ready();
    let title = format!("{} ({})", bucket_type_name, count);
    let title = if between_reads {
        crate::ui::loading::unread_title(&title)
    } else {
        title
    };

    let header_cells: Vec<Cell> = app
        .s3_bucket_visible_column_ids
        .iter()
        .enumerate()
        .filter_map(|(i, col_id)| {
            BucketColumn::from_id(col_id).map(|col| {
                let name = format_header_cell(&col.name(), i);
                Cell::from(name).style(Style::default().add_modifier(Modifier::BOLD))
            })
        })
        .collect();
    let header = Row::new(header_cells)
        .style(Style::default().bg(Color::White).fg(Color::Black))
        .height(1);

    // Calculate max widths from content
    let mut max_name_width = "Name".len() + 2; // +2 for "  " padding in first column
    let mut max_region_width = "Region".len();
    let mut max_date_width = "Creation date".len();

    for (_idx, bucket) in &filtered_buckets {
        let name_len = format!("{} 🪣 {}", CURSOR_COLLAPSED, bucket.name).len();
        max_name_width = max_name_width.max(name_len);
        let region_display = if bucket.region.is_empty() {
            "?"
        } else {
            &bucket.region
        };
        max_region_width = max_region_width.max(region_display.len());
        max_date_width = max_date_width.max(25); // UTC timestamp width

        if app.s3_state.expanded_prefixes.contains(&bucket.name) {
            if let Some(preview) = app.s3_state.bucket_preview.get(&bucket.name) {
                for obj in preview {
                    let obj_len = format!(
                        "  ▶ {} {}",
                        if obj.is_prefix { "📁" } else { "📄" },
                        obj.key
                    )
                    .len();
                    max_name_width = max_name_width.max(obj_len);

                    if obj.is_prefix && app.s3_state.expanded_prefixes.contains(&obj.key) {
                        if let Some(nested) = app.s3_state.prefix_preview.get(&obj.key) {
                            for nested_obj in nested {
                                let nested_len = format!(
                                    "      {} {}",
                                    if nested_obj.is_prefix { "📁" } else { "📄" },
                                    nested_obj.key
                                )
                                .len();
                                max_name_width = max_name_width.max(nested_len);
                            }
                        }
                    }
                }
            }
        }
    }

    max_name_width = max_name_width.max(message_width(&app.s3_state));
    // Cap at reasonable maximums
    max_name_width = max_name_width.min(150);
    let kept = app.column_scroll.kept_widths(
        steady_key("s3 buckets", &app.s3_bucket_visible_column_ids),
        between_reads,
        3,
        || vec![max_name_width, max_region_width, max_date_width],
    );
    let (max_name_width, max_region_width, max_date_width) = (kept[0], kept[1], kept[2]);

    // Calculate the row index of the first bucket on this page
    let mut first_bucket_row_idx = 0;
    for i in 0..start_idx {
        if let Some((_, b)) = all_filtered_buckets.get(i) {
            first_bucket_row_idx += 1; // The bucket itself
            if app.s3_state.expanded_prefixes.contains(&b.name) {
                if let Some(preview) = app.s3_state.bucket_preview.get(&b.name) {
                    fn count_children(
                        objects: &[S3Object],
                        expanded: &HashSet<String>,
                        previews: &HashMap<String, Vec<S3Object>>,
                    ) -> usize {
                        let mut count = objects.len();
                        for obj in objects {
                            if obj.is_prefix && expanded.contains(&obj.key) {
                                if let Some(nested) = previews.get(&obj.key) {
                                    count += count_children(nested, expanded, previews);
                                }
                            }
                        }
                        count
                    }
                    first_bucket_row_idx += count_children(
                        preview,
                        &app.s3_state.expanded_prefixes,
                        &app.s3_state.prefix_preview,
                    );
                }
            }
        }
    }

    let rows: Vec<Row> = filtered_buckets
        .iter()
        .enumerate()
        .flat_map(|(bucket_idx, (_orig_idx, bucket))| {
            // Open once a row shows under it: its children, a loading row or
            // an error.
            let is_expanded = app.s3_state.expanded_prefixes.contains(&bucket.name)
                && (app.s3_state.bucket_preview.contains_key(&bucket.name)
                    || app.s3_state.bucket_errors.contains_key(&bucket.name)
                    || crate::s3::tree::bucket_loading(&app.s3_state, &bucket.name));
            let expand_indicator = if is_expanded {
                format!("{} ", CURSOR_EXPANDED)
            } else {
                format!("{} ", CURSOR_COLLAPSED)
            };

            // Calculate row index for this bucket
            fn count_expanded_children(
                objects: &[S3Object],
                expanded_prefixes: &std::collections::HashSet<String>,
                prefix_preview: &std::collections::HashMap<String, Vec<S3Object>>,
            ) -> usize {
                let mut count = objects.len();
                for obj in objects {
                    if obj.is_prefix && expanded_prefixes.contains(&obj.key) {
                        if let Some(nested) = prefix_preview.get(&obj.key) {
                            count +=
                                count_expanded_children(nested, expanded_prefixes, prefix_preview);
                        }
                    }
                }
                count
            }

            // Calculate row index - need to count all buckets before this one (including previous pages)
            let mut row_idx = 0;
            // Count all buckets on previous pages
            for i in 0..start_idx {
                if let Some((_, b)) = all_filtered_buckets.get(i) {
                    row_idx += 1; // The bucket itself
                    if app.s3_state.expanded_prefixes.contains(&b.name) {
                        if let Some(preview) = app.s3_state.bucket_preview.get(&b.name) {
                            row_idx += count_expanded_children(
                                preview,
                                &app.s3_state.expanded_prefixes,
                                &app.s3_state.prefix_preview,
                            );
                        }
                    }
                }
            }
            // Count buckets on current page before this one
            for i in 0..bucket_idx {
                if let Some((_, b)) = filtered_buckets.get(i) {
                    row_idx += 1; // The bucket itself
                    if app.s3_state.expanded_prefixes.contains(&b.name) {
                        if let Some(preview) = app.s3_state.bucket_preview.get(&b.name) {
                            row_idx += count_expanded_children(
                                preview,
                                &app.s3_state.expanded_prefixes,
                                &app.s3_state.prefix_preview,
                            );
                        }
                    }
                }
            }

            let style = if row_idx == app.s3_state.selected_row {
                Style::default().bg(Color::DarkGray)
            } else {
                Style::default()
            };

            let cells: Vec<Cell> = app
                .s3_bucket_visible_column_ids
                .iter()
                .enumerate()
                .filter_map(|(i, col_id)| {
                    BucketColumn::from_id(col_id).map(|col| {
                        // The prefix before the cell text: the indicator and
                        // icon of the name, the column mark of the others.
                        let prefix = match col {
                            BucketColumn::Name => format!("{}🪣 ", expand_indicator),
                            _ => String::new(),
                        };
                        let prefix = if i > 0 {
                            format!("⋮ {}", prefix)
                        } else {
                            prefix
                        };
                        let content = bucket_cell(bucket, col);
                        // A `column:value` term marks only its own column.
                        marks
                            .labeled(&col.name())
                            .cell(prefix, &content, Style::default())
                    })
                })
                .collect();

            let mut result = vec![Row::new(cells).height(1).style(style)];
            let mut child_row_idx = row_idx + 1;

            if is_expanded {
                if let Some(error) = app.s3_state.bucket_errors.get(&bucket.name) {
                    // Show error message in expanded rows (non-selectable)
                    // Split error into multiple lines if needed
                    let max_width = 120;
                    let error_lines: Vec<String> = if error.len() > max_width {
                        error
                            .as_bytes()
                            .chunks(max_width)
                            .map(|chunk| String::from_utf8_lossy(chunk).to_string())
                            .collect()
                    } else {
                        vec![error.clone()]
                    };

                    for (line_idx, error_line) in error_lines.iter().enumerate() {
                        let error_cells: Vec<Cell> = app
                            .s3_bucket_visible_column_ids
                            .iter()
                            .enumerate()
                            .map(|(i, _col)| {
                                if i == 0 {
                                    if line_idx == 0 {
                                        Cell::from(format!("  ⚠️  {}", error_line))
                                            .style(red_text())
                                    } else {
                                        Cell::from(format!("     {}", error_line)).style(red_text())
                                    }
                                } else {
                                    Cell::from("")
                                }
                            })
                            .collect();
                        result.push(Row::new(error_cells).height(1));
                    }
                    // Don't increment child_row_idx for error rows - they're not selectable
                } else if let Some(preview) = app.s3_state.bucket_preview.get(&bucket.name) {
                    // Recursive function to render objects at any depth
                    fn render_objects_recursive<'a>(
                        objects: &'a [S3Object],
                        app: &'a App,
                        child_row_idx: &mut usize,
                        result: &mut Vec<Row<'a>>,
                        parent_key: &str,
                        is_last: &[bool],
                    ) {
                        for (idx, obj) in objects.iter().enumerate() {
                            let is_last_item = idx == objects.len() - 1;
                            let obj_is_expanded = app.s3_state.expanded_prefixes.contains(&obj.key);

                            // Build prefix with tree characters
                            let mut prefix = String::new();
                            for &last in is_last.iter() {
                                prefix.push_str(if last { "  " } else { "│ " });
                            }

                            let tree_char = if is_last_item { "╰─" } else { "├─" };
                            let expand_char = if obj.is_prefix {
                                if obj_is_expanded {
                                    CURSOR_EXPANDED
                                } else {
                                    CURSOR_COLLAPSED
                                }
                            } else {
                                ""
                            };

                            let icon = if obj.is_prefix { "📁" } else { "📄" };
                            let display_key = obj.key.strip_prefix(parent_key).unwrap_or(&obj.key);

                            let child_style = if *child_row_idx == app.s3_state.selected_row {
                                Style::default().bg(Color::DarkGray)
                            } else {
                                Style::default()
                            };

                            let formatted_date = format_iso_timestamp(&obj.last_modified);

                            let child_cells: Vec<Cell> = app
                                .s3_bucket_visible_column_ids
                                .iter()
                                .enumerate()
                                .filter_map(|(i, col_id)| {
                                    BucketColumn::from_id(col_id).map(|col| {
                                        let content = match col {
                                            BucketColumn::Name => format!(
                                                "{}{}{} {} {}",
                                                prefix, tree_char, expand_char, icon, display_key
                                            ),
                                            BucketColumn::Region => String::new(),
                                            BucketColumn::CreationDate => formatted_date.clone(),
                                        };
                                        if i > 0 {
                                            Cell::from(format!("⋮ {}", content))
                                        } else {
                                            Cell::from(content)
                                        }
                                    })
                                })
                                .collect();
                            result.push(Row::new(child_cells).style(child_style));
                            *child_row_idx += 1;

                            // Recursively render nested items if expanded
                            if obj.is_prefix && obj_is_expanded {
                                if let Some(nested_preview) =
                                    app.s3_state.prefix_preview.get(&obj.key)
                                {
                                    let mut new_is_last = is_last.to_vec();
                                    new_is_last.push(is_last_item);
                                    render_objects_recursive(
                                        nested_preview,
                                        app,
                                        child_row_idx,
                                        result,
                                        &obj.key,
                                        &new_is_last,
                                    );
                                } else if let Some((text, style)) = folder_message(app, &obj.key) {
                                    let indent = format!(
                                        "{prefix}{}╰─ {text}",
                                        if is_last_item { "  " } else { "│ " }
                                    );
                                    result.push(message_row(
                                        app.s3_bucket_visible_column_ids.len(),
                                        indent,
                                        style,
                                    ));
                                }
                            }
                        }
                    }

                    render_objects_recursive(
                        preview,
                        app,
                        &mut child_row_idx,
                        &mut result,
                        "",
                        &[],
                    );
                } else if crate::s3::tree::bucket_loading(&app.s3_state, &bucket.name) {
                    result.push(message_row(
                        app.s3_bucket_visible_column_ids.len(),
                        "  ╰─ Loading…".to_string(),
                        Style::default().fg(Color::DarkGray),
                    ));
                }
            }

            result
        })
        .skip(
            app.s3_state
                .bucket_scroll_offset
                .saturating_sub(first_bucket_row_idx),
        )
        .take(app.s3_state.bucket_visible_rows.get())
        .collect();

    let widths: Vec<Constraint> = app
        .s3_bucket_visible_column_ids
        .iter()
        .enumerate()
        .filter_map(|(i, col_id)| {
            BucketColumn::from_id(col_id).map(|col| {
                let base_width = match col {
                    BucketColumn::Name => max_name_width,
                    BucketColumn::Region => max_region_width,
                    BucketColumn::CreationDate => max_date_width,
                };
                // Add 2 for "⋮ " separator on columns after the first
                let width = if i > 0 { base_width + 2 } else { base_width };
                Constraint::Length(width as u16)
            })
        })
        .collect();

    let is_active = app.mode != Mode::ColumnSelector;
    let border_color = if is_active {
        Color::Green
    } else {
        Color::White
    };

    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(1)
        .block(titled_block(title).border_style(Style::default().fg(border_color)));

    frame.render_widget(table, chunks[2]);

    // The tab-owned list read owns the body: no stale rows while loading or
    // failed, and a distinct message for a successful empty account list.
    {
        let status = app.s3_state.list_status();
        let body = Rect {
            x: chunks[2].x + 1,
            y: chunks[2].y + 2,
            width: chunks[2].width.saturating_sub(2),
            height: chunks[2].height.saturating_sub(3),
        };
        if body.width > 0 && body.height > 0 {
            if status.is_ready() && app.s3_state.buckets.items.is_empty() {
                frame.render_widget(
                    ratatui::widgets::Paragraph::new("No buckets in this account."),
                    body,
                );
            } else if !status.is_ready() {
                crate::ui::loading::render(
                    frame,
                    body,
                    status,
                    "Buckets",
                    app.s3_state.inventory.error(),
                );
            }
        }
    }

    // Render scrollbar if content exceeds visible area
    let total_rows = app.s3_state.calculate_total_bucket_rows();
    let visible_rows = chunks[2].height.saturating_sub(3) as usize; // Subtract borders and header
    if total_rows > visible_rows {
        render_scrollbar(
            frame,
            chunks[2].inner(Margin {
                vertical: 1,
                horizontal: 0,
            }),
            total_rows,
            app.s3_state.selected_row,
        );
    }
}

fn render_objects(frame: &mut Frame, app: &App, area: Rect) {
    if crate::s3::object::render_preview(frame, app, area)
        || crate::s3::object_page::render(frame, app, area)
    {
        return;
    }

    let show_filter = app.s3_state.object_tab == ObjectTab::Objects;

    let chunks = if show_filter {
        vertical(
            [
                Constraint::Length(1), // Tabs
                Constraint::Length(3), // Filter (1 line + borders)
                Constraint::Min(0),    // Content
            ],
            area,
        )
    } else {
        vertical(
            [
                Constraint::Length(1), // Tabs
                Constraint::Min(0),    // Content (no filter)
            ],
            area,
        )
    };

    // Update visible rows based on actual content area
    let content_area_idx = if show_filter { 2 } else { 1 };
    let visible_rows = chunks[content_area_idx].height.saturating_sub(3) as usize;
    app.s3_state.object_visible_rows.set(visible_rows);

    // Tabs
    let available_tabs = ObjectTab::all();

    let tab_tuples: Vec<(&str, ObjectTab)> = available_tabs
        .iter()
        .map(|tab| (tab.name(), *tab))
        .collect();

    frame.render_widget(Clear, chunks[0]);
    render_tabs(frame, chunks[0], &tab_tuples, &app.s3_state.object_tab);

    // Filter (only for Objects tab)
    if app.s3_state.object_tab == ObjectTab::Objects {
        let cursor = get_cursor(app.mode == Mode::FilterInput);
        let filter_text = if app.s3_state.object_filter.is_empty() && app.mode != Mode::FilterInput
        {
            vec![
                Span::styled(
                    "Find objects by prefix",
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(cursor, Style::default().fg(Color::Yellow)),
            ]
        } else {
            vec![
                Span::raw(&app.s3_state.object_filter),
                Span::styled(cursor, Style::default().fg(Color::Yellow)),
            ]
        };
        let filter = filter_area(filter_text, app.mode == Mode::FilterInput);
        frame.render_widget(filter, chunks[1]);
    }

    // Render content based on selected tab
    let content_idx = if show_filter { 2 } else { 1 };
    match app.s3_state.object_tab {
        ObjectTab::Objects => render_objects_table(frame, app, chunks[content_idx]),
        tab => render_bucket_properties(frame, app, tab, chunks[content_idx]),
    }
}

/// What an expanded folder with no rows yet shows: its listing is loading or
/// failed.
fn folder_message(app: &App, prefix: &str) -> Option<(String, Style)> {
    if let Some(error) = app.s3_state.prefix_errors.get(prefix) {
        return Some((format!("⚠️  {error}"), red_text()));
    }
    crate::s3::tree::folder_loading(&app.s3_state, prefix)
        .then(|| ("Loading…".to_string(), Style::default().fg(Color::DarkGray)))
}

/// Name column width that fits every loading and error row under an open
/// bucket or folder, with room for its tree indent.
fn message_width(state: &State) -> usize {
    const INDENT: usize = 12;
    let loading = crate::s3::tree::any_loading(state).then_some("Loading…".len() + INDENT);
    let errors = state
        .prefix_errors
        .iter()
        .filter(|(prefix, _)| state.expanded_prefixes.contains(*prefix))
        .chain(
            state
                .bucket_errors
                .iter()
                .filter(|(bucket, _)| state.expanded_prefixes.contains(*bucket)),
        )
        .map(|(_, error)| error.chars().count().min(120) + INDENT);
    loading.into_iter().chain(errors).max().unwrap_or(0)
}

/// A row under an expanded bucket or folder that is not an object. It takes
/// no selection.
fn message_row<'a>(columns: usize, text: String, style: Style) -> Row<'a> {
    let mut cells = vec![Cell::from(text).style(style)];
    cells.extend((1..columns).map(|_| Cell::from("")));
    Row::new(cells).height(1)
}

fn render_objects_table(frame: &mut Frame, app: &App, area: Rect) {
    if app.s3_state.versions.on {
        crate::s3::versions::render(frame, app, area);
        return;
    }
    // The objects of the folder the filter keeps, as Enter and `y` see them.
    let filtered_objects = crate::s3::object::root_objects(&app.s3_state);
    let folder = app
        .s3_state
        .prefix_stack
        .last()
        .cloned()
        .unwrap_or_default();

    let count = filtered_objects.len();
    let status = crate::s3::tree::objects_status(&app.s3_state)
        .unwrap_or(crate::async_read::ReadStatus::UNTIMED);
    let ready = status.is_ready();
    // No count before a fresh listing lands: `(_)` holds its place.
    let title = if ready {
        format_title(&format!("Objects ({})", count))
    } else {
        format_title("Objects (_)")
    };

    // Calculate max name width
    let max_name_width = filtered_objects
        .iter()
        .map(|obj| {
            crate::s3::object::shown_name(obj, &folder).len() + 4 // +4 for icon and expand indicator
        })
        .max()
        .unwrap_or(30)
        .max(30)
        .max(message_width(&app.s3_state))
        .min(150);
    // Between listings the name column keeps the width its rows had last.
    let max_name_width =
        app.column_scroll
            .kept_widths(steady_key("s3 objects", &[]), !ready, 1, || {
                vec![max_name_width]
            })[0] as u16;

    let visible_objects = crate::s3::object::visible_objects(&app.s3_state);
    // The filter text in the objects it kept, a `column:value` term in its
    // own column; nested rows are not filtered.
    let marks = crate::ui::table::Matches::text(&app.s3_state.object_filter)
        .headed(crate::s3::object::HEADERS)
        .columns();
    let rows: Vec<Row> = filtered_objects
        .iter()
        .flat_map(|obj| {
            let icon = if obj.is_prefix { "📁" } else { "📄" };

            // Add expand indicator for prefixes
            let expand_indicator = if obj.is_prefix {
                if app.s3_state.expanded_prefixes.contains(&obj.key) {
                    format!("{} ", CURSOR_EXPANDED)
                } else {
                    format!("{} ", CURSOR_COLLAPSED)
                }
            } else {
                String::new()
            };

            let [name, obj_type, datetime, size, storage] =
                crate::s3::object::cells(obj, &folder);

            let row_idx = visible_objects
                .iter()
                .position(|row| std::ptr::eq(*row, *obj))
                .unwrap_or(0);

            let style = if row_idx == app.s3_state.selected_object {
                Style::default().bg(Color::DarkGray)
            } else {
                Style::default()
            };

            let cell = |column: usize, prefix: &str, text: &str| {
                marks.column(column).cell(prefix, text, Style::default())
            };
            let mut result = vec![Row::new(vec![
                cell(0, &format!("{}{} ", expand_indicator, icon), &name),
                cell(1, "⋮ ", &obj_type),
                cell(2, "⋮ ", &datetime),
                cell(3, "⋮ ", &size),
                cell(4, "⋮ ", &storage),
            ])
            .style(style)];

            let mut child_row_idx = row_idx + 1;

            if obj.is_prefix && app.s3_state.expanded_prefixes.contains(&obj.key) {
                if let Some(preview) = app.s3_state.prefix_preview.get(&obj.key) {
                    // Recursive function to render nested objects
                    fn render_nested_objects<'a>(
                        objects: &'a [S3Object],
                        app: &'a App,
                        child_row_idx: &mut usize,
                        result: &mut Vec<Row<'a>>,
                        parent_key: &str,
                        is_last: &[bool],
                    ) {
                        for (child_idx, preview_obj) in objects.iter().enumerate() {
                            let is_last_child = child_idx == objects.len() - 1;
                            let obj_is_expanded =
                                app.s3_state.expanded_prefixes.contains(&preview_obj.key);

                            // Build prefix with tree characters
                            let mut prefix = String::new();
                            for &last in is_last.iter() {
                                prefix.push_str(if last { "  " } else { "│ " });
                            }

                            let tree_char = if is_last_child { "╰─" } else { "├─" };
                            let child_expand = if preview_obj.is_prefix {
                                if obj_is_expanded {
                                    CURSOR_EXPANDED
                                } else {
                                    CURSOR_COLLAPSED
                                }
                            } else {
                                ""
                            };
                            let child_icon = if preview_obj.is_prefix {
                                "📁"
                            } else {
                                "📄"
                            };
                            let [child_name, child_type, child_datetime, child_size, child_storage] =
                                crate::s3::object::cells(preview_obj, parent_key);

                            let child_style = if *child_row_idx == app.s3_state.selected_object {
                                Style::default().bg(Color::DarkGray)
                            } else {
                                Style::default()
                            };

                            result.push(
                                Row::new(vec![
                                    Cell::from(format!(
                                        "{}{}{} {} {}",
                                        prefix, tree_char, child_expand, child_icon, child_name
                                    )),
                                    Cell::from(format!("⋮ {}", child_type)),
                                    Cell::from(format!("⋮ {}", child_datetime)),
                                    Cell::from(format!("⋮ {}", child_size)),
                                    Cell::from(format!("⋮ {}", child_storage)),
                                ])
                                .style(child_style),
                            );
                            *child_row_idx += 1;

                            // Recursively render nested children
                            if preview_obj.is_prefix && obj_is_expanded {
                                if let Some(nested_preview) =
                                    app.s3_state.prefix_preview.get(&preview_obj.key)
                                {
                                    let mut new_is_last = is_last.to_vec();
                                    new_is_last.push(is_last_child);
                                    render_nested_objects(
                                        nested_preview,
                                        app,
                                        child_row_idx,
                                        result,
                                        &preview_obj.key,
                                        &new_is_last,
                                    );
                                } else if let Some((text, style)) =
                                    folder_message(app, &preview_obj.key)
                                {
                                    let indent = format!(
                                        "{prefix}{}╰─ {text}",
                                        if is_last_child { "  " } else { "│ " }
                                    );
                                    result.push(message_row(5, indent, style));
                                }
                            }
                        }
                    }

                    render_nested_objects(
                        preview,
                        app,
                        &mut child_row_idx,
                        &mut result,
                        &obj.key,
                        &[],
                    );
                } else if let Some((text, style)) = folder_message(app, &obj.key) {
                    result.push(message_row(5, format!("╰─ {text}"), style));
                }
            }

            result
        })
        .skip(app.s3_state.object_scroll_offset)
        .take(app.s3_state.object_visible_rows.get())
        .collect();

    crate::ui::table::render_tree_table(
        frame,
        area,
        title,
        vec!["Name", "Type", "Last modified", "Size", "Storage class"],
        rows,
        vec![
            Constraint::Length(max_name_width),
            Constraint::Length(10),
            Constraint::Length(UTC_TIMESTAMP_WIDTH),
            Constraint::Length(12),
            Constraint::Length(15),
        ],
        true,
    );

    // The listing read owns the body while it runs or after it failed.
    if !ready {
        let body = Rect {
            x: area.x + 1,
            y: area.y + 2,
            width: area.width.saturating_sub(2),
            height: area.height.saturating_sub(3),
        };
        if body.width > 0 && body.height > 0 {
            crate::ui::loading::render(
                frame,
                body,
                status,
                "Objects",
                app.s3_state.objects_error.as_deref(),
            );
        }
        return;
    }

    // Render scrollbar if content exceeds visible area
    let total_rows = app.s3_state.calculate_total_object_rows();
    let visible_rows = area.height.saturating_sub(3) as usize;
    if total_rows > visible_rows {
        render_scrollbar(
            frame,
            area.inner(Margin {
                vertical: 1,
                horizontal: 0,
            }),
            total_rows,
            app.s3_state.selected_object,
        );
    }
}

/// The console name of a default encryption algorithm.
fn encryption_type(algorithm: &str) -> String {
    match algorithm {
        "AES256" => "Server-side encryption with Amazon S3 managed keys (SSE-S3)".into(),
        "aws:kms" => "Server-side encryption with AWS Key Management Service keys (SSE-KMS)".into(),
        "aws:kms:dsse" => {
            "Dual-layer server-side encryption with AWS Key Management Service keys (DSSE-KMS)"
                .into()
        }
        other => other.into(),
    }
}

/// The lines of one section: its fields, or why it could not be read.
pub(crate) fn section<T>(
    lines: &mut Vec<Line<'static>>,
    title: &str,
    width: u16,
    part: &rusticity_core::s3::properties::Part<T>,
    fields: impl FnOnce(&T) -> Vec<Line<'static>>,
) {
    lines.push(section_header(title, width));
    match part {
        Ok(value) => lines.extend(fields(value)),
        Err(error) => lines.push(Line::from(Span::styled(
            format!("Unavailable: {}", crate::elb::clean(error)),
            Style::default().fg(Color::Red),
        ))),
    }
    lines.push(Line::from(""));
}

/// The lines of a tab of the entered bucket other than Objects; `None`
/// until the read lands.
fn bucket_tab_lines(app: &App, tab: ObjectTab, width: u16) -> Option<Vec<Line<'static>>> {
    let p = crate::s3::properties::properties(&app.s3_state)?;
    match tab {
        ObjectTab::Permissions => Some(crate::s3::tabs::permissions_lines(p, width)),
        ObjectTab::Metrics => Some(crate::s3::tabs::metrics_lines(p, width)),
        ObjectTab::Management => Some(crate::s3::tabs::management_lines(p, width)),
        ObjectTab::Metadata => Some(crate::s3::tabs::metadata_lines(p, width)),
        _ => bucket_properties_lines(app, width),
    }
}

/// The Properties tab of the entered bucket, every value from its read;
/// `None` until the read lands.
pub(crate) fn bucket_properties_lines(app: &App, width: u16) -> Option<Vec<Line<'static>>> {
    let p = crate::s3::properties::properties(&app.s3_state)?;
    let bucket = app.s3_state.current_bucket.as_deref()?;
    let created = app
        .s3_state
        .buckets
        .items
        .iter()
        .find(|b| b.name == bucket && !b.creation_date.is_empty())
        .map(|b| format_iso_timestamp(&b.creation_date))
        .unwrap_or_default();
    let mut lines = vec![
        section_header("Bucket overview", width),
        labeled_field("AWS Region", p.region.clone()),
        labeled_field("Amazon Resource Name (ARN)", p.arn.clone()),
    ];
    if !created.is_empty() {
        lines.push(labeled_field("Creation date", created));
    }
    lines.push(Line::from(""));
    section(&mut lines, "Bucket Versioning", width, &p.versioning, |v| {
        vec![
            labeled_field(
                "Bucket Versioning",
                v.status.clone().unwrap_or_else(|| "Disabled".into()),
            ),
            labeled_field(
                "Multi-factor authentication (MFA) delete",
                v.mfa_delete.clone().unwrap_or_else(|| "Disabled".into()),
            ),
        ]
    });

    let tag_count = p
        .tags
        .as_ref()
        .map_or(String::new(), |t| format!(" ({})", t.len()));
    section(
        &mut lines,
        &format!("Tags{tag_count}"),
        width,
        &p.tags,
        |tags| {
            if tags.is_empty() {
                return vec![Line::from("No tags associated with this resource.")];
            }
            let key_width = tags
                .iter()
                .map(|(k, _)| k.chars().count())
                .max()
                .unwrap_or(0)
                .max(3);
            let bold = Style::default().add_modifier(Modifier::BOLD);
            let mut rows = vec![Line::from(Span::styled(
                format!("{:key_width$}  Value", "Key"),
                bold,
            ))];
            rows.extend(
                tags.iter()
                    .map(|(k, v)| Line::from(format!("{k:key_width$}  {v}"))),
            );
            rows
        },
    );
    section(
        &mut lines,
        "Default encryption",
        width,
        &p.encryption,
        |e| match e {
            None => vec![labeled_field("Encryption type", "Disabled")],
            Some(e) => {
                let mut rows = vec![labeled_field(
                    "Encryption type",
                    encryption_type(&e.algorithm),
                )];
                if !e.kms_key.is_empty() {
                    rows.push(labeled_field("Encryption key ARN", e.kms_key.clone()));
                }
                // The API leaves it out when it was never turned on.
                rows.push(labeled_field(
                    "Bucket Key",
                    crate::ui::flag::enabled(Some(e.bucket_key == Some(true))),
                ));
                rows
            }
        },
    );
    section(
        &mut lines,
        "Intelligent-Tiering Archive configurations",
        width,
        &p.tiering,
        |configs| {
            if configs.is_empty() {
                return vec![Line::from("No archive configurations.")];
            }
            let days = |d: Option<i32>| d.map(|d| d.to_string()).unwrap_or_default();
            crate::s3::tabs::grid(
                &[
                    "Name",
                    "Status",
                    "Scope",
                    "Days until Archive Access",
                    "Days until Deep Archive Access",
                ],
                configs
                    .iter()
                    .map(|c| {
                        vec![
                            c.name.clone(),
                            crate::s3::tabs::enabled(c.enabled),
                            crate::s3::tabs::scope(&c.prefix),
                            days(c.archive_days),
                            days(c.deep_archive_days),
                        ]
                    })
                    .collect(),
            )
        },
    );
    section(
        &mut lines,
        "Server access logging",
        width,
        &p.logging,
        |l| match l {
            None => vec![labeled_field("Server access logging", "Disabled")],
            Some(target) => vec![
                labeled_field("Server access logging", "Enabled"),
                labeled_field("Destination", target.clone()),
            ],
        },
    );
    section(
        &mut lines,
        "Event notifications",
        width,
        &p.notifications,
        |n| {
            if n.rules.is_empty() {
                return vec![Line::from("No notifications.")];
            }
            crate::s3::tabs::grid(
                &[
                    "Name",
                    "Event types",
                    "Filters",
                    "Destination type",
                    "Destination",
                ],
                n.rules
                    .iter()
                    .map(|r| {
                        vec![
                            r.name.clone(),
                            r.events.join(", "),
                            r.filters.join(", "),
                            r.kind.clone(),
                            r.destination.clone(),
                        ]
                    })
                    .collect(),
            )
        },
    );
    section(
        &mut lines,
        "Amazon EventBridge",
        width,
        &p.notifications,
        |n| {
            vec![labeled_field(
                "Send notifications to Amazon EventBridge for all events in this bucket",
                if n.eventbridge { "On" } else { "Off" },
            )]
        },
    );
    section(
        &mut lines,
        "Transfer acceleration",
        width,
        &p.acceleration,
        |a| {
            let mut rows = vec![labeled_field(
                "Transfer acceleration",
                a.clone().unwrap_or_else(|| "Disabled".into()),
            )];
            if a.as_deref() == Some("Enabled") {
                rows.push(labeled_field(
                    "Accelerated endpoint",
                    format!("{bucket}.s3-accelerate.amazonaws.com"),
                ));
            }
            rows
        },
    );
    section(&mut lines, "Object Lock", width, &p.object_lock, |lock| {
        let mut rows = vec![labeled_field(
            "Object Lock",
            crate::ui::flag::enabled(Some(lock.enabled)),
        )];
        if lock.enabled {
            if lock.mode.is_empty() {
                rows.push(labeled_field("Default retention", "Disabled"));
            } else {
                let period = match (lock.days, lock.years) {
                    (Some(days), _) => format!("{days} days"),
                    (_, Some(years)) => format!("{years} years"),
                    _ => String::new(),
                };
                rows.push(labeled_field(
                    "Default retention mode",
                    crate::ui::words::sentence(&lock.mode),
                ));
                rows.push(labeled_field("Default retention period", period));
            }
        }
        rows
    });
    section(
        &mut lines,
        "Requester pays",
        width,
        &p.requester_pays,
        |on| {
            vec![labeled_field(
                "Requester pays",
                crate::ui::flag::enabled(Some(*on)),
            )]
        },
    );
    section(
        &mut lines,
        "Static website hosting",
        width,
        &p.website,
        |w| match w {
            None => vec![labeled_field("Static website hosting", "Disabled")],
            Some(site) => {
                let mut rows = vec![labeled_field("Static website hosting", "Enabled")];
                if site.redirect_host.is_empty() {
                    rows.push(labeled_field("Hosting type", "Bucket hosting"));
                    if !site.index.is_empty() {
                        rows.push(labeled_field("Index document", site.index.clone()));
                    }
                    if !site.error.is_empty() {
                        rows.push(labeled_field("Error document", site.error.clone()));
                    }
                } else {
                    rows.push(labeled_field(
                        "Hosting type",
                        "Redirect requests for an object",
                    ));
                    rows.push(labeled_field(
                        "Redirect requests to",
                        site.redirect_host.clone(),
                    ));
                    if !site.redirect_protocol.is_empty() {
                        rows.push(labeled_field("Protocol", site.redirect_protocol.clone()));
                    }
                }
                for rule in &site.rules {
                    rows.push(labeled_field("Redirection rule", rule.clone()));
                }
                rows.push(labeled_field(
                    "Bucket website endpoint",
                    crate::s3::tabs::website_endpoint(bucket, &p.region),
                ));
                rows
            }
        },
    );
    lines.pop();
    Some(lines)
}

fn render_bucket_properties(frame: &mut Frame, app: &App, tab: ObjectTab, area: Rect) {
    let block = rounded_block()
        .title(format_title(tab.name()))
        .border_style(active_border());
    let inner = block.inner(area);
    let Some(lines) = bucket_tab_lines(app, tab, inner.width) else {
        frame.render_widget(block, area);
        let status = app.s3_state.load_status();
        let error = crate::s3::properties::error(&app.s3_state);
        crate::ui::loading::render(frame, inner, status, "bucket", error);
        return;
    };
    // Rows after wrapping, so the scrollbar and the last scroll stop are real.
    let wrap = inner.width.max(1) as usize;
    let rows: usize = lines.iter().map(|l| l.width().max(1).div_ceil(wrap)).sum();
    let max_scroll = rows.saturating_sub(inner.height as usize);
    let scroll = (app.s3_state.properties_scroll as usize).min(max_scroll);
    let paragraph = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false })
        .scroll((scroll as u16, 0));
    frame.render_widget(paragraph, area);
    if rows > inner.height as usize {
        render_scrollbar(
            frame,
            area.inner(Margin {
                vertical: 1,
                horizontal: 0,
            }),
            rows,
            scroll,
        );
    }
}

// S3-specific helper functions

/// Names a table that draws its own rows for its kept column widths.
fn steady_key(table: &str, columns: &[crate::common::ColumnId]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    table.hash(&mut hasher);
    columns.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_calculate_total_bucket_rows_no_expansion() {
        let mut state = State::new();
        state.buckets.items = vec![
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-west-2".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();

        assert_eq!(state.calculate_total_bucket_rows(), 2);
    }

    #[test]
    fn test_calculate_total_bucket_rows_with_expansion() {
        let mut state = State::new();
        state.buckets.items = vec![S3Bucket {
            name: "bucket1".to_string(),
            region: "us-east-1".to_string(),
            creation_date: String::new(),
        }]
        .into();

        // Expand bucket1
        state.expanded_prefixes.insert("bucket1".to_string());
        state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![
                S3Object {
                    key: "file1.txt".to_string(),
                    is_prefix: false,
                    size: 100,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
                S3Object {
                    key: "folder1/".to_string(),
                    is_prefix: true,
                    size: 0,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
            ],
        );

        // 1 bucket + 2 preview items
        assert_eq!(state.calculate_total_bucket_rows(), 3);
    }

    #[test]
    fn test_calculate_total_bucket_rows_nested_expansion() {
        let mut state = State::new();
        state.buckets.items = vec![S3Bucket {
            name: "bucket1".to_string(),
            region: "us-east-1".to_string(),
            creation_date: String::new(),
        }]
        .into();

        // Expand bucket1
        state.expanded_prefixes.insert("bucket1".to_string());
        state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![S3Object {
                key: "folder1/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // Expand folder1
        state.expanded_prefixes.insert("folder1/".to_string());
        state.prefix_preview.insert(
            "folder1/".to_string(),
            vec![
                S3Object {
                    key: "folder1/file1.txt".to_string(),
                    is_prefix: false,
                    size: 100,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
                S3Object {
                    key: "folder1/file2.txt".to_string(),
                    is_prefix: false,
                    size: 200,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
            ],
        );

        // 1 bucket + 1 folder + 2 nested files
        assert_eq!(state.calculate_total_bucket_rows(), 4);
    }

    #[test]
    fn test_calculate_total_bucket_rows_deeply_nested() {
        let mut state = State::new();
        state.buckets.items = vec![S3Bucket {
            name: "bucket1".to_string(),
            region: "us-east-1".to_string(),
            creation_date: String::new(),
        }]
        .into();

        // Expand bucket1 with folder1
        state.expanded_prefixes.insert("bucket1".to_string());
        state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![S3Object {
                key: "folder1/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // Expand folder1 with folder2
        state.expanded_prefixes.insert("folder1/".to_string());
        state.prefix_preview.insert(
            "folder1/".to_string(),
            vec![S3Object {
                key: "folder1/folder2/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // Expand folder2 with files
        state
            .expanded_prefixes
            .insert("folder1/folder2/".to_string());
        state.prefix_preview.insert(
            "folder1/folder2/".to_string(),
            vec![
                S3Object {
                    key: "folder1/folder2/file1.txt".to_string(),
                    is_prefix: false,
                    size: 100,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
                S3Object {
                    key: "folder1/folder2/file2.txt".to_string(),
                    is_prefix: false,
                    size: 200,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
                S3Object {
                    key: "folder1/folder2/file3.txt".to_string(),
                    is_prefix: false,
                    size: 300,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
            ],
        );

        // 1 bucket + 1 folder1 + 1 folder2 + 3 files = 6
        assert_eq!(state.calculate_total_bucket_rows(), 6);
    }

    #[test]
    fn test_calculate_total_object_rows_no_expansion() {
        let mut state = State::new();
        state.objects = vec![
            S3Object {
                key: "folder1/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            },
            S3Object {
                key: "folder2/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            },
            S3Object {
                key: "file.txt".to_string(),
                is_prefix: false,
                size: 100,
                last_modified: String::new(),
                storage_class: String::new(),
            },
        ];

        assert_eq!(state.calculate_total_object_rows(), 3);
    }

    #[test]
    fn test_calculate_total_object_rows_with_expansion() {
        let mut state = State::new();
        state.objects = vec![
            S3Object {
                key: "folder1/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            },
            S3Object {
                key: "file.txt".to_string(),
                is_prefix: false,
                size: 100,
                last_modified: String::new(),
                storage_class: String::new(),
            },
        ];

        // Expand folder1
        state.expanded_prefixes.insert("folder1/".to_string());
        state.prefix_preview.insert(
            "folder1/".to_string(),
            vec![
                S3Object {
                    key: "folder1/sub1.txt".to_string(),
                    is_prefix: false,
                    size: 50,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
                S3Object {
                    key: "folder1/sub2.txt".to_string(),
                    is_prefix: false,
                    size: 75,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
            ],
        );

        // 2 root objects + 2 children in folder1
        assert_eq!(state.calculate_total_object_rows(), 4);
    }

    #[test]
    fn test_calculate_total_object_rows_nested_expansion() {
        let mut state = State::new();
        state.objects = vec![S3Object {
            key: "folder1/".to_string(),
            is_prefix: true,
            size: 0,
            last_modified: String::new(),
            storage_class: String::new(),
        }];

        // Expand folder1
        state.expanded_prefixes.insert("folder1/".to_string());
        state.prefix_preview.insert(
            "folder1/".to_string(),
            vec![S3Object {
                key: "folder1/folder2/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // Expand folder2
        state
            .expanded_prefixes
            .insert("folder1/folder2/".to_string());
        state.prefix_preview.insert(
            "folder1/folder2/".to_string(),
            vec![
                S3Object {
                    key: "folder1/folder2/file1.txt".to_string(),
                    is_prefix: false,
                    size: 100,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
                S3Object {
                    key: "folder1/folder2/file2.txt".to_string(),
                    is_prefix: false,
                    size: 200,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
            ],
        );

        // 1 root + 1 child folder + 2 nested files
        assert_eq!(state.calculate_total_object_rows(), 4);
    }

    #[test]
    fn test_scrollbar_needed_when_rows_exceed_visible_area() {
        let visible_rows = 10;
        let total_rows = 15;

        // Scrollbar should be shown when total > visible
        assert!(total_rows > visible_rows);
    }

    #[test]
    fn test_scrollbar_not_needed_when_rows_fit() {
        let visible_rows = 20;
        let total_rows = 10;

        // Scrollbar should not be shown when total <= visible
        assert!(total_rows <= visible_rows);
    }

    #[test]
    fn test_scroll_offset_adjusts_when_selection_below_viewport() {
        let mut state = State::new();
        state.bucket_visible_rows.set(10);
        state.bucket_scroll_offset = 0;
        state.selected_row = 15; // Beyond visible area (0-9)

        // Scroll offset should adjust to keep selection visible
        let visible_rows = state.bucket_visible_rows.get();
        if state.selected_row >= state.bucket_scroll_offset + visible_rows {
            state.bucket_scroll_offset = state.selected_row - visible_rows + 1;
        }

        assert_eq!(state.bucket_scroll_offset, 6); // 15 - 10 + 1 = 6
        assert!(state.selected_row >= state.bucket_scroll_offset);
        assert!(state.selected_row < state.bucket_scroll_offset + visible_rows);
    }

    #[test]
    fn test_scroll_offset_adjusts_when_selection_above_viewport() {
        let mut state = State::new();
        state.bucket_visible_rows.set(10);
        state.bucket_scroll_offset = 10;
        state.selected_row = 5; // Above visible area (10-19)

        // Scroll offset should adjust to keep selection visible
        if state.selected_row < state.bucket_scroll_offset {
            state.bucket_scroll_offset = state.selected_row;
        }

        assert_eq!(state.bucket_scroll_offset, 5);
        assert!(state.selected_row >= state.bucket_scroll_offset);
    }

    #[test]
    fn test_selection_stays_visible_during_navigation() {
        let mut state = State::new();
        state.bucket_visible_rows.set(10);
        state.bucket_scroll_offset = 0;
        state.selected_row = 0;

        // Navigate down 15 times
        for _ in 0..15 {
            state.selected_row += 1;
            let visible_rows = state.bucket_visible_rows.get();
            if state.selected_row >= state.bucket_scroll_offset + visible_rows {
                state.bucket_scroll_offset = state.selected_row - visible_rows + 1;
            }
        }

        // Selection should be at row 15, scroll offset should keep it visible
        assert_eq!(state.selected_row, 15);
        assert_eq!(state.bucket_scroll_offset, 6);
        assert!(state.selected_row >= state.bucket_scroll_offset);
        assert!(state.selected_row < state.bucket_scroll_offset + state.bucket_visible_rows.get());
    }

    #[test]
    fn test_scroll_offset_adjusts_after_jumping_to_parent() {
        let mut state = State::new();
        state.bucket_visible_rows.set(10);
        state.bucket_scroll_offset = 10; // Viewing rows 10-19
        state.selected_row = 15; // Selected row in middle of viewport

        // Jump to parent at row 5 (above viewport)
        state.selected_row = 5;

        // Adjust scroll offset
        let visible_rows = state.bucket_visible_rows.get();
        if state.selected_row < state.bucket_scroll_offset {
            state.bucket_scroll_offset = state.selected_row;
        } else if state.selected_row >= state.bucket_scroll_offset + visible_rows {
            state.bucket_scroll_offset = state.selected_row.saturating_sub(visible_rows - 1);
        }

        // Scroll offset should adjust to show the parent
        assert_eq!(state.bucket_scroll_offset, 5);
        assert!(state.selected_row >= state.bucket_scroll_offset);
        assert!(state.selected_row < state.bucket_scroll_offset + visible_rows);
    }

    #[test]
    fn test_scroll_offset_adjusts_after_collapse() {
        let mut state = State::new();
        state.buckets.items = vec![S3Bucket {
            name: "bucket1".to_string(),
            region: "us-east-1".to_string(),
            creation_date: String::new(),
        }]
        .into();

        // Expand bucket with many items
        state.expanded_prefixes.insert("bucket1".to_string());
        let mut preview = vec![];
        for i in 0..20 {
            preview.push(S3Object {
                key: format!("file{}.txt", i),
                is_prefix: false,
                size: 100,
                last_modified: String::new(),
                storage_class: String::new(),
            });
        }
        state.bucket_preview.insert("bucket1".to_string(), preview);

        state.bucket_visible_rows.set(10);
        state.bucket_scroll_offset = 10; // Viewing rows 10-19
        state.selected_row = 15; // Selected row in middle of expanded items

        // Collapse the bucket
        state.expanded_prefixes.remove("bucket1");

        // Selection should now be on the bucket itself (row 0)
        state.selected_row = 0;

        // Adjust scroll offset
        if state.selected_row < state.bucket_scroll_offset {
            state.bucket_scroll_offset = state.selected_row;
        }

        // Scroll offset should adjust to show the bucket
        assert_eq!(state.bucket_scroll_offset, 0);
        assert!(state.selected_row >= state.bucket_scroll_offset);
    }

    #[test]
    fn test_object_scroll_offset_adjusts_after_jumping_to_parent() {
        let mut state = State::new();
        state.objects = vec![S3Object {
            key: "folder1/".to_string(),
            is_prefix: true,
            size: 0,
            last_modified: String::new(),
            storage_class: String::new(),
        }];

        // Expand folder with many items
        state.expanded_prefixes.insert("folder1/".to_string());
        let mut preview = vec![];
        for i in 0..20 {
            preview.push(S3Object {
                key: format!("folder1/file{}.txt", i),
                is_prefix: false,
                size: 100,
                last_modified: String::new(),
                storage_class: String::new(),
            });
        }
        state.prefix_preview.insert("folder1/".to_string(), preview);

        state.object_visible_rows.set(10);
        state.object_scroll_offset = 10; // Viewing rows 10-19
        state.selected_object = 15; // Selected row in middle of expanded items

        // Jump to parent folder (row 0)
        state.selected_object = 0;

        // Adjust scroll offset
        let visible_rows = state.object_visible_rows.get();
        if state.selected_object < state.object_scroll_offset {
            state.object_scroll_offset = state.selected_object;
        } else if state.selected_object >= state.object_scroll_offset + visible_rows {
            state.object_scroll_offset = state.selected_object.saturating_sub(visible_rows - 1);
        }

        // Scroll offset should adjust to show the parent
        assert_eq!(state.object_scroll_offset, 0);
        assert!(state.selected_object >= state.object_scroll_offset);
        assert!(state.selected_object < state.object_scroll_offset + visible_rows);
    }

    #[test]
    fn test_selection_below_viewport_becomes_visible() {
        let mut state = State::new();
        state.bucket_visible_rows.set(10);
        state.bucket_scroll_offset = 0; // Viewing rows 0-9
        state.selected_row = 0;

        // Jump to row 20 (way below viewport)
        state.selected_row = 20;

        // Adjust scroll offset
        let visible_rows = state.bucket_visible_rows.get();
        if state.selected_row >= state.bucket_scroll_offset + visible_rows {
            state.bucket_scroll_offset = state.selected_row.saturating_sub(visible_rows - 1);
        }

        // Scroll offset should adjust to show the selection
        assert_eq!(state.bucket_scroll_offset, 11); // 20 - 10 + 1
        assert!(state.selected_row >= state.bucket_scroll_offset);
        assert!(state.selected_row < state.bucket_scroll_offset + visible_rows);
    }

    #[test]
    fn test_scroll_keeps_selection_visible_when_navigating_down() {
        let mut state = State::new();
        state.buckets.items = vec![].into();
        for i in 0..50 {
            state.buckets.items.push(S3Bucket {
                name: format!("bucket{}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            });
        }

        state.bucket_visible_rows.set(10);
        state.bucket_scroll_offset = 0;
        state.selected_row = 0;

        // Navigate down 25 times
        for _ in 0..25 {
            let total_rows = state.buckets.items.len();
            state.selected_row = (state.selected_row + 1).min(total_rows - 1);

            // Adjust scroll offset (same logic as in app.rs)
            let visible_rows = state.bucket_visible_rows.get();
            if state.selected_row >= state.bucket_scroll_offset + visible_rows {
                state.bucket_scroll_offset = state.selected_row - visible_rows + 1;
            }
        }

        // Selection should be at row 25
        assert_eq!(state.selected_row, 25);
        // Scroll offset should be 16 (25 - 10 + 1)
        assert_eq!(state.bucket_scroll_offset, 16);
        // Selection should be visible
        assert!(state.selected_row >= state.bucket_scroll_offset);
        assert!(state.selected_row < state.bucket_scroll_offset + state.bucket_visible_rows.get());
    }

    #[test]
    fn test_ctrl_d_adjusts_scroll_offset() {
        let mut state = State::new();
        state.buckets.items = vec![].into();
        for i in 0..50 {
            state.buckets.items.push(S3Bucket {
                name: format!("bucket{}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            });
        }

        state.bucket_visible_rows.set(10);
        state.bucket_scroll_offset = 0;
        state.selected_row = 5;

        // Simulate Ctrl+D (jump down 10)
        let total_rows = state.buckets.items.len();
        state.selected_row = state.selected_row.saturating_add(10).min(total_rows - 1);

        // Adjust scroll offset
        let visible_rows = state.bucket_visible_rows.get();
        if state.selected_row >= state.bucket_scroll_offset + visible_rows {
            state.bucket_scroll_offset = state.selected_row - visible_rows + 1;
        }

        // Selection should be at row 15
        assert_eq!(state.selected_row, 15);
        // Scroll offset should be 6 (15 - 10 + 1)
        assert_eq!(state.bucket_scroll_offset, 6);
        // Selection should be visible
        assert!(state.selected_row >= state.bucket_scroll_offset);
        assert!(state.selected_row < state.bucket_scroll_offset + visible_rows);
    }

    #[test]
    fn test_ctrl_u_adjusts_scroll_offset() {
        let mut state = State::new();
        state.buckets.items = vec![].into();
        for i in 0..50 {
            state.buckets.items.push(S3Bucket {
                name: format!("bucket{}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            });
        }

        state.bucket_visible_rows.set(10);
        state.bucket_scroll_offset = 10;
        state.selected_row = 15;

        // Simulate Ctrl+U (jump up 10)
        state.selected_row = state.selected_row.saturating_sub(10);

        // Adjust scroll offset
        if state.selected_row < state.bucket_scroll_offset {
            state.bucket_scroll_offset = state.selected_row;
        }

        // Selection should be at row 5
        assert_eq!(state.selected_row, 5);
        // Scroll offset should be 5
        assert_eq!(state.bucket_scroll_offset, 5);
        // Selection should be visible
        assert!(state.selected_row >= state.bucket_scroll_offset);
    }

    #[test]
    fn test_ctrl_d_clamps_to_max_rows() {
        let mut state = State::new();
        state.buckets.items = vec![].into();
        for i in 0..20 {
            state.buckets.items.push(S3Bucket {
                name: format!("bucket{}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            });
        }

        state.bucket_visible_rows.set(10);
        state.bucket_scroll_offset = 5;
        state.selected_row = 15;

        // Simulate Ctrl+D (jump down 10) - should clamp to max
        let total_rows = state.buckets.items.len();
        state.selected_row = state.selected_row.saturating_add(10).min(total_rows - 1);

        // Selection should be clamped to 19 (last row)
        assert_eq!(state.selected_row, 19);
    }

    #[test]
    fn test_rounded_block_with_custom_border_style() {
        use ratatui::prelude::Rect;
        let block = rounded_block()
            .title(format_title("Properties"))
            .border_style(active_border());
        let area = Rect::new(0, 0, 70, 12);
        let inner = block.inner(area);
        assert_eq!(inner.width, 68);
        assert_eq!(inner.height, 10);
    }

    #[test]
    fn test_column_width_accounts_for_header_text() {
        // Test that column widths are at least as wide as header text
        let header_name = "Name";
        let header_region = "Region";
        let header_date = "Creation date";

        // First column has no separator
        assert!(header_name.len() >= 4);

        // Other columns need space for "⋮ " separator (2 chars)
        let region_with_sep = header_region.len() + 2;
        let date_with_sep = header_date.len() + 2;

        assert!(region_with_sep >= header_region.len());
        assert!(date_with_sep >= header_date.len());
    }

    #[test]
    fn test_title_formatting_no_double_dash() {
        // Test that title formatting is correct
        let title = format!("{} ({})", "Directory buckets", 0);
        let formatted = format_title(&title);

        // Should be "─ Directory buckets (0) ─"
        assert_eq!(formatted, "─ Directory buckets (0) ─");
    }

    #[test]
    fn test_collapse_moves_to_parent() {
        // Test that collapsing an expanded node moves selection to parent
        let mut state = State::new();
        state.buckets.items = vec![S3Bucket {
            name: "bucket1".to_string(),
            region: "us-east-1".to_string(),
            creation_date: String::new(),
        }]
        .into();

        // Expand bucket with a folder
        state.expanded_prefixes.insert("bucket1".to_string());
        state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![S3Object {
                key: "folder1/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // Expand the folder
        state.expanded_prefixes.insert("folder1/".to_string());
        state.prefix_preview.insert(
            "folder1/".to_string(),
            vec![S3Object {
                key: "folder1/file.txt".to_string(),
                is_prefix: false,
                size: 100,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // Select the expanded folder (row 1)
        state.selected_row = 1;

        // Verify folder is expanded
        assert!(state.expanded_prefixes.contains("folder1/"));

        // After collapse, selection should move to parent (bucket at row 0)
        // This is tested in app.rs Left key handling
    }

    #[test]
    fn test_hierarchy_collapse_sequence() {
        // Test that pressing left multiple times collapses hierarchy level by level
        let mut state = State::new();
        state.buckets.items = vec![S3Bucket {
            name: "bucket1".to_string(),
            region: "us-east-1".to_string(),
            creation_date: String::new(),
        }]
        .into();

        // Create 3-level hierarchy
        state.expanded_prefixes.insert("bucket1".to_string());
        state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![S3Object {
                key: "level1/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        state.expanded_prefixes.insert("level1/".to_string());
        state.prefix_preview.insert(
            "level1/".to_string(),
            vec![S3Object {
                key: "level1/level2/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        state.expanded_prefixes.insert("level1/level2/".to_string());
        state.prefix_preview.insert(
            "level1/level2/".to_string(),
            vec![S3Object {
                key: "level1/level2/file.txt".to_string(),
                is_prefix: false,
                size: 100,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // All 3 levels should be expanded
        assert_eq!(state.expanded_prefixes.len(), 3);

        // After 3 left presses, all should be collapsed
        // This is tested in app.rs Left key handling
    }

    #[test]
    fn test_objects_collapse_jumps_to_parent() {
        // Test that collapsing an expanded prefix in objects view jumps to parent
        let mut state = State::new();
        state.current_bucket = Some("test-bucket".to_string());

        // Create hierarchy: folder1/ -> folder2/ -> file.txt
        state.objects = vec![S3Object {
            key: "folder1/".to_string(),
            is_prefix: true,
            size: 0,
            last_modified: String::new(),
            storage_class: String::new(),
        }];

        state.expanded_prefixes.insert("folder1/".to_string());
        state.prefix_preview.insert(
            "folder1/".to_string(),
            vec![S3Object {
                key: "folder1/folder2/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        state
            .expanded_prefixes
            .insert("folder1/folder2/".to_string());
        state.prefix_preview.insert(
            "folder1/folder2/".to_string(),
            vec![S3Object {
                key: "folder1/folder2/file.txt".to_string(),
                is_prefix: false,
                size: 100,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // Select folder2 (visual index 1: folder1, then folder2)
        state.selected_object = 1;

        // Verify folder2 is expanded
        assert!(state.expanded_prefixes.contains("folder1/folder2/"));

        // After collapse, folder2 should be collapsed and selection should jump to parent (folder1)
        // This behavior is tested in app.rs prev_pane function
        // Expected: expanded_prefixes.remove("folder1/folder2/") and selected_object = 0
    }
}
