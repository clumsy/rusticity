use crate::app::App;
use crate::common::{
    filter_by_fields, render_pagination_text, CyclicEnum, InputFocus, SortDirection,
};
use crate::efs::fs::{self, FileSystem as EfsFileSystem};
use crate::table::{TableState, TableWindow};
use crate::tags::{self, TagSort, TagsConfig};
use crate::ui::filter::{render_simple_filter, SimpleFilterConfig};
use crate::ui::format_title;
use crate::ui::render_tabs;
use crate::ui::table::{expanded_from_columns, Column, TableConfig};
use crate::ui::Summary;
use ratatui::{prelude::*, widgets::*};

pub const FILTER_CONTROLS: [InputFocus; 2] = [InputFocus::Filter, InputFocus::Pagination];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DetailTab {
    MeteredSize,
    Monitoring,
    Tags,
    FileSystemPolicy,
    AccessPoints,
    Network,
    Replication,
    LifecycleManagement,
}

impl CyclicEnum for DetailTab {
    const ALL: &'static [Self] = &[
        Self::MeteredSize,
        Self::Monitoring,
        Self::Tags,
        Self::FileSystemPolicy,
        Self::AccessPoints,
        Self::Network,
        Self::Replication,
        Self::LifecycleManagement,
    ];
}

impl DetailTab {
    pub fn name(&self) -> &'static str {
        match self {
            DetailTab::MeteredSize => "Metered size",
            DetailTab::Monitoring => "Monitoring",
            DetailTab::Tags => "Tags",
            DetailTab::FileSystemPolicy => "File system policy",
            DetailTab::AccessPoints => "Access points",
            DetailTab::Network => "Network",
            DetailTab::Replication => "Replication",
            DetailTab::LifecycleManagement => "Lifecycle management",
        }
    }
}

pub struct State {
    /// Chosen in Preferences; see `crate::sort::Choice`.
    pub sort: crate::sort::Choice,
    pub file_systems: TableState<EfsFileSystem>,
    pub(crate) inventory: crate::inventory_read::OwnedInventory<EfsFileSystem>,
    pub input_focus: InputFocus,
    pub current_file_system: Option<String>,
    pub detail_tab: DetailTab,
    pub tags_table: TableState<(String, String)>,
    // ── Access points ──
    pub access_points: TableState<rusticity_core::efs::EfsAccessPoint>,
    pub ap_column_ids: Vec<crate::common::ColumnId>,
    pub ap_visible_column_ids: Vec<crate::common::ColumnId>,
    // ── Network (mount targets) ──
    pub mount_targets: TableState<rusticity_core::efs::EfsMountTarget>,
    pub mt_column_ids: Vec<crate::common::ColumnId>,
    pub mt_visible_column_ids: Vec<crate::common::ColumnId>,
    // ── Replication ──
    pub replication_document: String,
    // ── Lifecycle management ──
    pub lifecycle: Option<rusticity_core::efs::EfsLifecycle>,
    // ── File system policy ──
    pub policy_document: String,
    pub policy_scroll: usize,
    // ── Monitoring ──
    pub monitoring_scroll: usize,
    pub metric_throughput_utilization: Vec<(i64, f64)>,
    pub metric_iops_data_write: Vec<(i64, f64)>,
    pub metric_iops_data_read: Vec<(i64, f64)>,
    pub metric_iops_metadata: Vec<(i64, f64)>,
    pub metric_throughput_data_write: Vec<(i64, f64)>,
    pub metric_throughput_data_read: Vec<(i64, f64)>,
    pub metric_throughput_metadata: Vec<(i64, f64)>,
    pub metric_iops_utilization: Vec<(i64, f64)>,
    pub metric_client_connections: Vec<(i64, f64)>,
    pub metric_storage_standard: Vec<(i64, f64)>,
    pub metric_storage_ia: Vec<(i64, f64)>,
    pub metric_storage_archive: Vec<(i64, f64)>,
    /// The read of the tab on screen (see `crate::efs::detail`).
    pub(crate) tab_read: Option<crate::elb::DetailRead<crate::efs::detail::TabData>>,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    /// The read of the tab on screen, once the list read that fills the
    /// page is done; else the list read.
    pub(crate) fn load_status(&self) -> crate::async_read::ReadStatus {
        let list = self.inventory.status(&self.file_systems);
        match crate::efs::detail::tab_status(self) {
            Some(tab) if list.is_ready() => tab,
            _ => list,
        }
    }

    pub fn new() -> Self {
        Self {
            sort: Default::default(),
            file_systems: TableState::new(),
            inventory: Default::default(),
            input_focus: InputFocus::Filter,
            current_file_system: None,
            detail_tab: DetailTab::MeteredSize,
            tags_table: TableState::new(),
            access_points: TableState::new(),
            ap_column_ids: crate::efs::access_point::Column::ids(),
            ap_visible_column_ids: crate::efs::access_point::Column::default_visible_ids(),
            mount_targets: TableState::new(),
            mt_column_ids: crate::efs::mount_target::Column::ids(),
            mt_visible_column_ids: crate::efs::mount_target::Column::default_visible_ids(),
            replication_document: String::new(),
            lifecycle: None,
            policy_document: String::new(),
            policy_scroll: 0,
            monitoring_scroll: 0,
            metric_throughput_utilization: Vec::new(),
            metric_iops_data_write: Vec::new(),
            metric_iops_data_read: Vec::new(),
            metric_iops_metadata: Vec::new(),
            metric_throughput_data_write: Vec::new(),
            metric_throughput_data_read: Vec::new(),
            metric_throughput_metadata: Vec::new(),
            metric_iops_utilization: Vec::new(),
            metric_client_connections: Vec::new(),
            metric_storage_standard: Vec::new(),
            metric_storage_ia: Vec::new(),
            metric_storage_archive: Vec::new(),
            tab_read: None,
        }
    }
}

impl State {
    /// A Monitoring read is queued or running.
    pub(crate) fn is_metrics_loading(&self) -> bool {
        crate::efs::detail::metrics_busy(self)
    }

    pub(crate) fn clear_metrics(&mut self) {
        self.metric_throughput_utilization.clear();
        self.metric_iops_data_write.clear();
        self.metric_iops_data_read.clear();
        self.metric_iops_metadata.clear();
        self.metric_throughput_data_write.clear();
        self.metric_throughput_data_read.clear();
        self.metric_throughput_metadata.clear();
        self.metric_iops_utilization.clear();
        self.metric_client_connections.clear();
        self.metric_storage_standard.clear();
        self.metric_storage_ia.clear();
        self.metric_storage_archive.clear();
    }
}

pub fn filtered_efs_file_systems(app: &App) -> Vec<&EfsFileSystem> {
    let order = app
        .efs_state
        .sort
        .order(default_sort(), &app.efs_visible_column_ids);
    let table = &app.efs_state.file_systems;
    table.ordered(crate::table::order_key((&table.filter, order)), |items| {
        let filter = crate::column_filter::of::<EfsFileSystem, _>(&table.filter, fs::Column::all());
        let mut rows = filter_by_fields(items, filter.free(), |fs| {
            [&fs.name, &fs.file_system_id, &fs.availability_zone]
        });
        filter.retain(&mut rows, |row, column| column.render(row).0);
        crate::sort::apply(&mut rows, order, |row, id| {
            crate::sort::cell(crate::efs::fs::Column::from_id(id), row)
        });
        rows
    })
}

pub fn render_file_systems(frame: &mut Frame, app: &App, area: Rect) {
    if app.efs_state.current_file_system.is_some() {
        render_file_system_detail(frame, app, area);
    } else {
        render_file_systems_list(frame, app, area);
    }
}

pub fn render_file_system_detail(frame: &mut Frame, app: &App, area: Rect) {
    let fs = app.efs_state.current_file_system.as_deref().and_then(|id| {
        app.efs_state
            .file_systems
            .items
            .iter()
            .find(|f| f.file_system_id == id)
    });

    let tabs: Vec<(&str, DetailTab)> = DetailTab::ALL.iter().map(|t| (t.name(), *t)).collect();

    if let Some(fs) = fs {
        // General summary always visible at top — compute its height
        let summary = Summary::new("General", build_general_lines(fs));
        let summary_height = summary
            .height(area.width)
            .min(area.height.saturating_sub(2));

        // Layout: [Summary] [Ribbon] [Tab content]
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(summary_height), // General summary
                Constraint::Length(1),              // Ribbon
                Constraint::Min(0),                 // Tab content
            ])
            .split(area);

        // Always render General summary
        summary.render(frame, chunks[0]);

        // Always render ribbon
        render_tabs(frame, chunks[1], &tabs, &app.efs_state.detail_tab);

        // Render tab-specific content below
        match app.efs_state.detail_tab {
            DetailTab::MeteredSize => {
                render_metered_size_tab(frame, fs, chunks[2]);
            }
            DetailTab::Monitoring => {
                if !render_tab_read(frame, app, chunks[2], "metrics") {
                    render_efs_monitoring_charts(frame, app, chunks[2]);
                }
            }
            DetailTab::Tags => {
                render_tags_tab(frame, app, fs, chunks[2]);
            }
            DetailTab::FileSystemPolicy => {
                if !render_tab_read(frame, app, chunks[2], "file system policy") {
                    render_file_system_policy_tab(frame, app, chunks[2]);
                }
            }
            DetailTab::AccessPoints => {
                render_access_points_tab(frame, app, chunks[2]);
            }
            DetailTab::Network => {
                render_network_tab(frame, app, chunks[2]);
            }
            DetailTab::Replication => {
                if !render_tab_read(frame, app, chunks[2], "replication") {
                    render_replication_tab(frame, app, chunks[2]);
                }
            }
            DetailTab::LifecycleManagement => {
                if !render_tab_read(frame, app, chunks[2], "lifecycle management") {
                    render_lifecycle_tab(frame, app, chunks[2]);
                }
            }
        }
    } else {
        // The list is reading again: the page waits for a fresh row.
        let state = &app.efs_state;
        let status = state.inventory.status(&state.file_systems);
        if !crate::ui::loading::render(frame, area, status, "file system", state.inventory.error())
        {
            let id = state.current_file_system.as_deref().unwrap_or_default();
            frame.render_widget(
                Paragraph::new(format!("File system {id} no longer exists.")),
                area,
            );
        }
    }
}

/// Draw the state of the tab read in place of the tab until it succeeds.
/// Returns true when that state took the area.
fn render_tab_read(frame: &mut Frame, app: &App, area: Rect, label: &str) -> bool {
    let state = &app.efs_state;
    let status = crate::efs::detail::tab_status(state).unwrap_or_default();
    crate::ui::loading::render(
        frame,
        area,
        status,
        label,
        crate::efs::detail::tab_error(state),
    )
}

fn build_general_lines(fs: &EfsFileSystem) -> Vec<ratatui::text::Line<'static>> {
    use crate::ui::{labeled_field, labeled_field_colored};

    let az_display = if fs.availability_zone.is_empty() {
        "Regional".to_string()
    } else {
        fs.availability_zone.clone()
    };

    // Encrypted: show KMS key ARN if encrypted, colored green/yellow
    // Encrypted: green=Yes (no KMS), white=KMS ARN, yellow=No
    let (encrypted_text, encrypted_color) = if fs.encrypted == "Yes" || fs.encrypted == "YES" {
        if fs.kms_key_id.is_empty() {
            ("Yes".to_string(), ratatui::style::Color::Green)
        } else {
            (fs.kms_key_id.clone(), ratatui::style::Color::White)
        }
    } else if fs.encrypted == "No" || fs.encrypted == "NO" {
        ("No".to_string(), ratatui::style::Color::Yellow)
    } else {
        (fs.encrypted.clone(), ratatui::style::Color::White)
    };

    // File system state color — SDK Debug gives lowercase ("available", "creating" etc.)
    let (state_text, state_color) = match fs.life_cycle_state.as_str() {
        "available" | "Available" | "AVAILABLE" => {
            ("✅ Available".to_string(), ratatui::style::Color::Green)
        }
        "creating" | "Creating" | "CREATING" => {
            ("⏳ Creating".to_string(), ratatui::style::Color::Yellow)
        }
        "deleting" | "Deleting" | "DELETING" => {
            ("🗑 Deleting".to_string(), ratatui::style::Color::Red)
        }
        "deleted" | "Deleted" | "DELETED" => ("🗑 Deleted".to_string(), ratatui::style::Color::Red),
        "updating" | "Updating" | "UPDATING" => {
            ("🔄 Updating".to_string(), ratatui::style::Color::Yellow)
        }
        "error" | "Error" | "ERROR" => ("⚠ Error".to_string(), ratatui::style::Color::Red),
        s => (s.to_string(), ratatui::style::Color::White),
    };

    // Replication overwrite protection color
    let (rep_text, rep_color) = match fs.replication_overwrite_protection.as_str() {
        "Enabled" | "ENABLED" => ("Enabled".to_string(), ratatui::style::Color::Green),
        "Disabled" | "DISABLED" => ("Disabled".to_string(), ratatui::style::Color::Yellow),
        "Replicating" | "REPLICATING" => ("Replicating".to_string(), ratatui::style::Color::Cyan),
        s => (s.to_string(), ratatui::style::Color::White),
    };

    vec![
        labeled_field("ARN", fs.file_system_arn.clone()),
        labeled_field(
            "Performance mode",
            format_performance_mode_display(&fs.performance_mode),
        ),
        labeled_field("Throughput mode", fs.throughput_mode.clone()),
        labeled_field(
            "Provisioned throughput",
            if fs.provisioned_throughput.is_empty() {
                "-".to_string()
            } else {
                format!("{} MiB/s", fs.provisioned_throughput)
            },
        ),
        labeled_field("Availability zone", az_display),
        labeled_field_colored("Encrypted", encrypted_text, encrypted_color),
        labeled_field_colored("File system state", state_text, state_color),
        labeled_field("DNS name", fs.dns_name.clone()),
        labeled_field_colored("Replication overwrite protection", rep_text, rep_color),
        labeled_field("File system ID", fs.file_system_id.clone()),
        labeled_field("Creation time", fs.creation_time.clone()),
    ]
}

/// Format a raw byte count AWS-console style: two decimals for KiB/MiB/GiB,
/// and "N Bytes" below 1 KiB (so 0 renders as "0 Bytes").
fn fmt_metered_bytes(bytes: i64) -> String {
    const GIB: f64 = (1u64 << 30) as f64;
    const MIB: f64 = (1u64 << 20) as f64;
    const KIB: f64 = (1u64 << 10) as f64;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.2} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.2} KiB", b / KIB)
    } else {
        format!("{} Bytes", bytes)
    }
}

/// Percentage of `part` relative to `total` (0.0 when total is 0).
fn metered_pct(part: i64, total: i64) -> f64 {
    if total > 0 {
        (part as f64 / total as f64) * 100.0
    } else {
        0.0
    }
}

/// The value shown for a storage-class field: size plus percentage of total.
fn metered_field_value(bytes: i64, total: i64) -> String {
    format!(
        "{} ({:.0}%)",
        fmt_metered_bytes(bytes),
        metered_pct(bytes, total)
    )
}

fn render_metered_size_tab(frame: &mut Frame, fs: &EfsFileSystem, area: Rect) {
    use crate::ui::labeled_field;

    let total = fs.total_size_bytes.max(0);
    let field_lines: Vec<Line> = vec![
        labeled_field("Total size", fmt_metered_bytes(fs.total_size_bytes)),
        labeled_field(
            "Size in Standard",
            metered_field_value(fs.size_in_standard_bytes, total),
        ),
        labeled_field(
            "Size in IA",
            metered_field_value(fs.size_in_ia_bytes, total),
        ),
        labeled_field(
            "Size in Archive",
            metered_field_value(fs.size_in_archive_bytes, total),
        ),
    ];

    Summary::new("Metered size", field_lines).render(frame, area);
}

/// Access points filtered by the current filter (name, access point ID, or path).
pub fn filtered_access_points(app: &App) -> Vec<&rusticity_core::efs::EfsAccessPoint> {
    let filter = crate::column_filter::of::<rusticity_core::efs::EfsAccessPoint, _>(
        &app.efs_state.access_points.filter,
        crate::efs::access_point::Column::all(),
    );
    let mut rows = filter_by_fields(&app.efs_state.access_points.items, filter.free(), |ap| {
        [&ap.name, &ap.access_point_id, &ap.path]
    });
    filter.retain(&mut rows, |row, column| column.render(row).0);
    rows
}

fn render_access_points_tab(frame: &mut Frame, app: &App, area: Rect) {
    use rusticity_core::efs::EfsAccessPoint;

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(0)])
        .split(area);

    let view = app
        .efs_state
        .access_points
        .prepare_view(filtered_access_points(app), TableWindow::SelectedPage);
    let pagination = render_pagination_text(view.current_page, view.total_pages);

    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &app.efs_state.access_points.filter,
            placeholder: "Search by name, access point ID, or path",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.efs_state.input_focus == InputFocus::Filter,
            is_pagination_focused: app.efs_state.input_focus == InputFocus::Pagination,
        },
    );

    let columns: Vec<Box<dyn Column<EfsAccessPoint>>> = app
        .efs_state
        .ap_visible_column_ids
        .iter()
        .filter_map(|id| {
            crate::efs::access_point::Column::from_id(id)
                .map(|c| Box::new(c) as Box<dyn Column<EfsAccessPoint>>)
        })
        .collect();

    let config = TableConfig {
        items: view.items,
        selected_index: view.selected_index,
        expanded_index: view.expanded_index,
        columns: &columns,
        sort_column: "Name",
        sort_direction: SortDirection::Asc,
        title: format_title(&crate::ui::title::count(
            "Access points",
            view.total_items,
            view.read_items,
            false,
        )),
        area: chunks[1],
        get_expanded_content: Some(Box::new(|ap: &EfsAccessPoint| {
            expanded_from_columns(&columns, ap)
        })),
        column_scroll: Some(&app.column_scroll),
        matches: crate::column_filter::marks::<rusticity_core::efs::EfsAccessPoint, _>(
            &app.efs_state.access_points.filter,
            crate::efs::access_point::Column::all(),
        ),
        row_scroll: &app.row_scroll,
        is_active: app.mode != crate::keymap::Mode::FilterInput,
    };
    let state = &app.efs_state;
    crate::ui::loading::render_table(
        frame,
        config,
        crate::efs::detail::tab_status(state).unwrap_or_default(),
        "Access points",
        crate::efs::detail::tab_error(state),
        crate::ui::loading::EmptyState {
            no_items: "No access points.",
            has_unfiltered_items: !state.access_points.items.is_empty(),
        },
    );
}

fn render_network_tab(frame: &mut Frame, app: &App, area: Rect) {
    use rusticity_core::efs::EfsMountTarget;

    // No filter for the Network tab; the list is already sorted by AZ ascending.
    let items: Vec<&EfsMountTarget> = app.efs_state.mount_targets.items.iter().collect();
    let count = items.len();

    let columns: Vec<Box<dyn Column<EfsMountTarget>>> = app
        .efs_state
        .mt_visible_column_ids
        .iter()
        .filter_map(|id| {
            crate::efs::mount_target::Column::from_id(id)
                .map(|c| Box::new(c) as Box<dyn Column<EfsMountTarget>>)
        })
        .collect();

    let selected = app
        .efs_state
        .mount_targets
        .selected
        .min(count.saturating_sub(1));

    let config = TableConfig {
        items,
        selected_index: selected,
        expanded_index: app.efs_state.mount_targets.expanded_item,
        columns: &columns,
        sort_column: "Availability zone (AZ-ID)",
        sort_direction: SortDirection::Asc,
        title: format_title(&crate::ui::title::count(
            "Mount targets",
            count,
            count,
            false,
        )),
        area,
        get_expanded_content: Some(Box::new(|mt: &EfsMountTarget| {
            expanded_from_columns(&columns, mt)
        })),
        column_scroll: Some(&app.column_scroll),
        matches: crate::ui::table::Matches::none(),
        row_scroll: &app.row_scroll,
        is_active: app.mode != crate::keymap::Mode::FilterInput,
    };
    let state = &app.efs_state;
    crate::ui::loading::render_table(
        frame,
        config,
        crate::efs::detail::tab_status(state).unwrap_or_default(),
        "Mount targets",
        crate::efs::detail::tab_error(state),
        crate::ui::loading::EmptyState {
            no_items: "No mount targets.",
            has_unfiltered_items: !state.mount_targets.items.is_empty(),
        },
    );
}

/// Text shown on the Replication tab: either the replication configuration
/// output, or a placeholder when the file system is not being replicated.
/// Returns `(text, is_placeholder)`.
fn replication_text(doc: &str) -> (String, bool) {
    if doc.trim().is_empty() {
        (
            "No replication\nThis file system is not being replicated.".to_string(),
            true,
        )
    } else {
        (doc.to_string(), false)
    }
}

fn render_replication_tab(frame: &mut Frame, app: &App, area: Rect) {
    let block = crate::ui::titled_block(" Replication ");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let (text, is_placeholder) = replication_text(&app.efs_state.replication_document);
    if is_placeholder {
        let msg = Paragraph::new(text)
            .style(Style::default().fg(Color::DarkGray))
            .alignment(Alignment::Center);
        frame.render_widget(msg, inner);
    } else {
        frame.render_widget(Paragraph::new(text), inner);
    }
}

/// `AFTER_30_DAYS` as `30 days since last access`, `AFTER_1_DAY` as `1 day
/// since last access`, `AFTER_1_ACCESS` as `On first access`; none as `None`.
fn lifecycle_rule(raw: &str) -> String {
    match raw {
        "" => "None".into(),
        "AFTER_1_ACCESS" => "On first access".into(),
        "AFTER_1_DAY" => "1 day since last access".into(),
        other => match other
            .strip_prefix("AFTER_")
            .and_then(|n| n.strip_suffix("_DAYS"))
        {
            Some(days) => format!("{days} days since last access"),
            None => crate::ui::words::sentence(other),
        },
    }
}

/// Render the Lifecycle management tab: the lifecycle rules and the
/// automatic backups status.
fn render_lifecycle_tab(frame: &mut Frame, app: &App, area: Rect) {
    use crate::ui::labeled_field;
    let Some(lifecycle) = app.efs_state.lifecycle.as_ref() else {
        return;
    };
    let backups = match &lifecycle.backup {
        Ok(status) if status.is_empty() => "-".to_string(),
        Ok(status) => crate::ui::words::sentence(status),
        Err(error) => error.clone(),
    };
    Summary::new(
        "Lifecycle management",
        vec![
            labeled_field(
                "Transition into IA",
                lifecycle_rule(&lifecycle.transition_to_ia),
            ),
            labeled_field(
                "Transition into Archive",
                lifecycle_rule(&lifecycle.transition_to_archive),
            ),
            labeled_field(
                "Transition into Standard",
                lifecycle_rule(&lifecycle.transition_to_standard),
            ),
            labeled_field("Automatic backups", backups),
        ],
    )
    .render(frame, area);
}

/// Render the File system policy tab as a scrollable, syntax-highlighted JSON
/// control. Shows a placeholder when the file system has no resource policy.
fn render_file_system_policy_tab(frame: &mut Frame, app: &App, area: Rect) {
    let policy = &app.efs_state.policy_document;
    if policy.is_empty() {
        let block = crate::ui::titled_block(" File system policy ");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let msg = Paragraph::new("No file system policy attached")
            .style(Style::default().fg(Color::DarkGray))
            .alignment(Alignment::Center);
        frame.render_widget(msg, inner);
        return;
    }
    crate::text_viewer::render(
        frame,
        app,
        area,
        policy,
        app.efs_state.policy_scroll,
        "File system policy",
        app.mode != crate::keymap::Mode::FilterInput,
        crate::ui::Highlight::Json,
    );
}

/// Compute a `>= 1` y-axis step for a multi-dataset chart from its max value,
/// aiming for ~10 gridlines. Guards the widget's label loop against a 0 step.
fn multi_y_step(max: f64) -> u32 {
    if max <= 10.0 {
        1
    } else {
        ((max / 10.0).ceil() as u32).max(1)
    }
}

fn render_efs_monitoring_charts(frame: &mut Frame, app: &App, area: Rect) {
    use crate::ui::monitoring::{render_monitoring_tab, MetricChart, MultiDatasetChart};

    let s = &app.efs_state;

    // Graph 6 — convert storage bytes to GiB for a readable y-axis.
    const GIB: f64 = (1u64 << 30) as f64;
    let to_gib = |series: &[(i64, f64)]| -> Vec<(i64, f64)> {
        series.iter().map(|(t, v)| (*t, v / GIB)).collect()
    };
    let storage_standard = to_gib(&s.metric_storage_standard);
    let storage_ia = to_gib(&s.metric_storage_ia);
    let storage_archive = to_gib(&s.metric_storage_archive);

    // Steps for the percentage charts (0–100) and the storage chart.
    let pct_step = 10;
    let storage_max = storage_standard
        .iter()
        .chain(storage_ia.iter())
        .chain(storage_archive.iter())
        .map(|(_, v)| *v)
        .fold(0.0_f64, f64::max);
    let storage_step = multi_y_step(storage_max);

    // Single-value charts (grouped first by the shared widget).
    let single = [
        MetricChart {
            title: "Throughput utilization (%)",
            data: &s.metric_throughput_utilization,
            y_axis_label: "%",
            x_axis_label: None,
            threshold: Some(75.0),
        },
        MetricChart {
            title: "IOPS utilization (%)",
            data: &s.metric_iops_utilization,
            y_axis_label: "%",
            x_axis_label: None,
            ..Default::default()
        },
        MetricChart {
            title: "Client connections",
            data: &s.metric_client_connections,
            y_axis_label: "Count",
            x_axis_label: None,
            ..Default::default()
        },
    ];

    // Multi-dataset charts.
    let multi = [
        MultiDatasetChart {
            title: "IOPS by type (%)",
            datasets: vec![
                ("Data write", s.metric_iops_data_write.as_slice()),
                ("Data read", s.metric_iops_data_read.as_slice()),
                ("Metadata", s.metric_iops_metadata.as_slice()),
            ],
            y_axis_label: "%",
            y_axis_step: pct_step,
            x_axis_label: None,
        },
        MultiDatasetChart {
            title: "Throughput by type (%)",
            datasets: vec![
                ("Data write", s.metric_throughput_data_write.as_slice()),
                ("Data read", s.metric_throughput_data_read.as_slice()),
                ("Metadata", s.metric_throughput_metadata.as_slice()),
            ],
            y_axis_label: "%",
            y_axis_step: pct_step,
            x_axis_label: None,
        },
        MultiDatasetChart {
            title: "Storage bytes (GiB)",
            datasets: vec![
                ("Standard", storage_standard.as_slice()),
                ("IA", storage_ia.as_slice()),
                ("Archive", storage_archive.as_slice()),
            ],
            y_axis_label: "GiB",
            y_axis_step: storage_step,
            x_axis_label: None,
        },
    ];

    render_monitoring_tab(frame, area, &single, &multi, &[], &[], s.monitoring_scroll);
}

fn render_tags_tab(frame: &mut Frame, app: &App, fs: &EfsFileSystem, area: Rect) {
    tags::render(
        frame,
        area,
        TagsConfig {
            table: &app.efs_state.tags_table,
            items: &fs.tags,
            columns: tags::columns(),
            sort: TagSort::Key,
            direction: crate::common::SortDirection::Asc,
            window: crate::table::TableWindow::SelectedPage,
            focus: app.efs_state.input_focus,
            mode: app.mode,
            row_scroll: &app.row_scroll,
            loading: false,
            read: None,
        },
    );
}

fn format_performance_mode_display(mode: &str) -> String {
    match mode {
        "GeneralPurpose" => "General Purpose".to_string(),
        "MaxIo" => "Max I/O".to_string(),
        s => s.to_string(),
    }
}

pub fn render_file_systems_list(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // Filter
            Constraint::Min(0),    // Table
        ])
        .split(area);

    let view = app
        .efs_state
        .file_systems
        .prepare_view(filtered_efs_file_systems(app), TableWindow::SelectedPage);
    let pagination = render_pagination_text(view.current_page, view.total_pages);

    render_simple_filter(
        frame,
        chunks[0],
        SimpleFilterConfig {
            filter_text: &app.efs_state.file_systems.filter,
            placeholder: "Search by name, file system ID, or availability zone",
            pagination: &pagination,
            mode: app.mode,
            is_input_focused: app.efs_state.input_focus == InputFocus::Filter,
            is_pagination_focused: app.efs_state.input_focus == InputFocus::Pagination,
        },
    );

    let title = format_title(&crate::ui::title::count(
        "File Systems",
        view.total_items,
        view.read_items,
        false,
    ));

    let columns: Vec<Box<dyn Column<EfsFileSystem>>> = app
        .efs_visible_column_ids
        .iter()
        .filter_map(|col_id| {
            fs::Column::from_id(col_id).map(|col| Box::new(col) as Box<dyn Column<EfsFileSystem>>)
        })
        .collect();

    let config = TableConfig {
        items: view.items,
        selected_index: view.selected_index,
        expanded_index: view.expanded_index,
        columns: &columns,
        sort_column: &fs_sort_header(app).0,
        sort_direction: fs_sort_header(app).1,
        title,
        area: chunks[1],
        get_expanded_content: Some(Box::new(|fs: &EfsFileSystem| {
            expanded_from_columns(&columns, fs)
        })),
        column_scroll: Some(&app.column_scroll),
        matches: crate::column_filter::marks::<EfsFileSystem, _>(
            &app.efs_state.file_systems.filter,
            fs::Column::all(),
        ),
        row_scroll: &app.row_scroll,
        is_active: app.mode != crate::keymap::Mode::FilterInput,
    };

    crate::ui::loading::render_table(
        frame,
        config,
        app.efs_state.load_status(),
        "File systems",
        app.efs_state.inventory.error(),
        crate::ui::loading::EmptyState {
            no_items: "No file systems in this Region.",
            has_unfiltered_items: !app.efs_state.file_systems.items.is_empty(),
        },
    );
}

/// Header of the order in effect: the chosen column, else the table default.
fn fs_sort_header(app: &App) -> (String, SortDirection) {
    app.efs_state
        .sort
        .header(default_sort(), &app.efs_visible_column_ids, |id| {
            crate::sort::name::<EfsFileSystem, _>(crate::efs::fs::Column::from_id(id))
        })
}

/// The order until a column is chosen in Sort by.
pub fn default_sort() -> crate::sort::SortOrder {
    crate::sort::SortOrder::new(
        crate::efs::fs::Column::CreationTime.id(),
        SortDirection::Desc,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_state_default() {
        let state = State::new();
        assert_eq!(state.input_focus, InputFocus::Filter);
        assert!(state.file_systems.items.is_empty());
    }

    #[test]
    fn test_filtered_efs_by_name() {
        use crate::app::App;
        let mut app = App::new_without_client("default".to_string(), None);
        app.efs_state.file_systems.items = vec![
            make_fs("fs-001", "prod-efs", "us-east-1a"),
            make_fs("fs-002", "dev-efs", "us-east-1b"),
        ]
        .into();

        app.efs_state.file_systems.filter = "prod".to_string();
        let filtered = filtered_efs_file_systems(&app);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "prod-efs");
    }

    #[test]
    fn test_filtered_efs_by_id() {
        use crate::app::App;
        let mut app = App::new_without_client("default".to_string(), None);
        app.efs_state.file_systems.items = vec![
            make_fs("fs-aabbcc", "alpha", "us-east-1a"),
            make_fs("fs-ddeeff", "beta", "us-east-1b"),
        ]
        .into();

        app.efs_state.file_systems.filter = "aabb".to_string();
        let filtered = filtered_efs_file_systems(&app);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].file_system_id, "fs-aabbcc");
    }

    #[test]
    fn test_filtered_efs_empty_filter_returns_all() {
        use crate::app::App;
        let mut app = App::new_without_client("default".to_string(), None);
        app.efs_state.file_systems.items = vec![
            make_fs("fs-001", "a", "us-east-1a"),
            make_fs("fs-002", "b", "us-east-1b"),
        ]
        .into();
        let filtered = filtered_efs_file_systems(&app);
        assert_eq!(filtered.len(), 2);
    }

    #[test]
    fn test_filtered_efs_unicode_case_insensitive_and_no_trim() {
        use crate::app::App;
        let mut app = App::new_without_client("default".to_string(), None);
        app.efs_state.file_systems.items = vec![make_fs("fs-001", "café-efs", "us-east-1a")].into();

        app.efs_state.file_systems.filter = "CAFÉ".to_string();
        assert_eq!(filtered_efs_file_systems(&app).len(), 1);

        // Whitespace is significant — no trimming.
        app.efs_state.file_systems.filter = " café-efs ".to_string();
        assert!(filtered_efs_file_systems(&app).is_empty());
    }

    fn make_fs(id: &str, name: &str, az: &str) -> EfsFileSystem {
        EfsFileSystem {
            file_system_id: id.to_string(),
            name: name.to_string(),
            creation_token: String::new(),
            encrypted: "Yes".to_string(),
            kms_key_id: String::new(),
            total_size: String::new(),
            size_in_standard: String::new(),
            size_in_ia: String::new(),
            size_in_archive: String::new(),
            provisioned_throughput: String::new(),
            throughput_mode: String::new(),
            life_cycle_state: "Available".to_string(),
            number_of_mount_targets: "0".to_string(),
            owner_id: String::new(),
            creation_time: String::new(),
            performance_mode: String::new(),
            availability_zone: az.to_string(),
            replication_overwrite_protection: String::new(),
            file_system_arn: String::new(),
            dns_name: String::new(),
            tags: vec![],
            total_size_bytes: 0,
            size_in_standard_bytes: 0,
            size_in_ia_bytes: 0,
            size_in_archive_bytes: 0,
        }
    }

    #[test]
    fn test_yank_in_list_view_copies_file_system_id() {
        use crate::app::App;
        use crate::efs::actions::yank;
        let mut app = App::new_without_client("default".to_string(), None);
        app.efs_state.file_systems.items = vec![make_fs("fs-001", "my-efs", "us-east-1a")].into();
        app.efs_state.file_systems.selected = 0;
        app.efs_state.current_file_system = None;
        // List view: yank should select file_system_id (no clipboard in tests,
        // but we verify it doesn't panic and state is unchanged)
        yank(&app);
        assert_eq!(app.efs_state.current_file_system, None);
    }

    #[test]
    fn test_yank_in_detail_view_uses_arn() {
        use crate::app::App;
        use crate::efs::actions::yank;
        let mut app = App::new_without_client("default".to_string(), None);
        let mut fs = make_fs("fs-001", "my-efs", "us-east-1a");
        fs.file_system_arn =
            "arn:aws:elasticfilesystem:us-east-1:123456789012:file-system/fs-001".to_string();
        app.efs_state.file_systems.items = vec![fs].into();
        app.efs_state.current_file_system = Some("fs-001".to_string());
        // Detail view: yank uses ARN. Verify it doesn't panic.
        yank(&app);
        // State unchanged — yank is a side-effect (clipboard)
        assert_eq!(
            app.efs_state.current_file_system,
            Some("fs-001".to_string())
        );
    }

    #[test]
    fn test_general_pane_height_fits_content() {
        // The General pane must be sized to content height, not the full available area.
        // With 10 fields and a wide terminal, all fields fit in 1 row (dynamic columns).
        // With a narrow terminal, fields stack into more rows.
        use crate::ui::calculate_dynamic_height;
        use crate::ui::labeled_field;

        let fields: Vec<ratatui::text::Line> = vec![
            labeled_field(
                "ARN",
                "arn:aws:elasticfilesystem:us-east-1:123:file-system/fs-001",
            ),
            labeled_field("Performance mode", "General Purpose"),
            labeled_field("Throughput mode", "Bursting"),
            labeled_field("Availability zone", "Regional"),
            labeled_field("Encrypted", "Yes"),
            labeled_field("File system state", "Available"),
            labeled_field("DNS name", "fs-001.efs.us-east-1.amazonaws.com"),
            labeled_field("Replication overwrite protection", "Enabled"),
            labeled_field("File system ID", "fs-001"),
            labeled_field("Creation time", "2024-01-01T00:00:00Z"),
        ];

        // Wide terminal: fields should fit in fewer rows
        let wide_height = calculate_dynamic_height(&fields, 300);
        // Narrow terminal: fields stack into more rows
        let narrow_height = calculate_dynamic_height(&fields, 60);

        assert!(
            wide_height <= narrow_height,
            "wide terminal should need <= rows than narrow: wide={wide_height} narrow={narrow_height}"
        );

        // Block height = content + 2 borders; must be <= available height
        let block_height = (wide_height + 2).min(50);
        assert!(
            block_height <= 50,
            "block height must fit in available area"
        );
        assert!(
            block_height >= 3,
            "block height must be at least 3 (1 row + 2 borders)"
        );
    }

    #[test]
    fn test_fmt_metered_bytes() {
        assert_eq!(fmt_metered_bytes(0), "0 Bytes");
        assert_eq!(fmt_metered_bytes(512), "512 Bytes");
        assert_eq!(fmt_metered_bytes(36 * 1024), "36.00 KiB");
        assert_eq!(fmt_metered_bytes(1024 * 1024), "1.00 MiB");
        assert_eq!(fmt_metered_bytes(3 * 1024 * 1024 * 1024), "3.00 GiB");
    }

    #[test]
    fn test_metered_pct() {
        assert_eq!(metered_pct(0, 0), 0.0);
        assert_eq!(metered_pct(50, 0), 0.0);
        assert_eq!(metered_pct(36864, 36864), 100.0);
        assert_eq!(metered_pct(0, 36864), 0.0);
        assert_eq!(metered_pct(25, 100), 25.0);
    }

    #[test]
    fn test_metered_field_value() {
        // 36 KiB total, all Standard.
        let total = 36 * 1024;
        assert_eq!(metered_field_value(36 * 1024, total), "36.00 KiB (100%)");
        assert_eq!(metered_field_value(0, total), "0 Bytes (0%)");
        // Zero total => 0%.
        assert_eq!(metered_field_value(0, 0), "0 Bytes (0%)");
    }

    #[test]
    fn test_multi_y_step_never_zero() {
        // The MultiDatasetChart y-axis label loop increments by this step; a 0
        // step would spin forever. It must always be >= 1.
        assert_eq!(multi_y_step(0.0), 1);
        assert_eq!(multi_y_step(5.0), 1);
        assert_eq!(multi_y_step(10.0), 1);
        assert!(multi_y_step(100.0) >= 1);
        assert!(multi_y_step(1_000_000.0) >= 1);
        // Tiny fractional maxima (e.g. a near-empty file system) still yield >= 1.
        assert_eq!(multi_y_step(0.0001), 1);
    }

    #[test]
    fn test_console_url_policy_tab_has_tab_id() {
        let url = crate::efs::console_url_file_system_with_tab(
            "us-east-2",
            "fs-06320e1e17dfe0398",
            DetailTab::FileSystemPolicy,
        );
        assert!(url.contains("fs-06320e1e17dfe0398"), "url has fs id: {url}");
        assert!(
            url.contains("tabId=fileSystemPolicy"),
            "url has tabId: {url}"
        );
        assert!(url.contains("region=us-east-2"), "url has region: {url}");
    }

    #[test]
    fn test_console_url_metered_size_tab_has_tab_id() {
        let url = crate::efs::console_url_file_system_with_tab(
            "us-east-2",
            "fs-123",
            DetailTab::MeteredSize,
        );
        assert!(url.contains("tabId=meteredSize"), "url: {url}");
        assert!(url.contains("#/file-systems/fs-123"), "url: {url}");
    }

    #[test]
    fn test_replication_placeholder_when_empty() {
        let (text, is_placeholder) = replication_text("");
        assert!(is_placeholder);
        assert!(text.contains("No replication"));
        assert!(text.contains("This file system is not being replicated."));
        // Whitespace-only is also treated as empty.
        assert!(replication_text("   \n  ").1);
    }

    #[test]
    fn test_replication_shows_output_when_present() {
        let doc = "Source file system: fs-123\nDestinations:\n  • fs-456 (us-west-2) — Enabled";
        let (text, is_placeholder) = replication_text(doc);
        assert!(!is_placeholder);
        assert_eq!(text, doc);
    }

    #[test]
    fn test_default_detail_tab_is_not_general() {
        // General tab was removed; default detail tab is Metered size.
        let state = State::new();
        assert_eq!(state.detail_tab, DetailTab::MeteredSize);
        // The ribbon no longer contains a General tab.
        assert!(DetailTab::ALL.iter().all(|t| t.name() != "General"));
    }

    #[test]
    fn test_filtered_access_points_by_name_id_path() {
        use crate::app::App;
        use rusticity_core::efs::EfsAccessPoint;
        let mut app = App::new_without_client("default".to_string(), None);
        let mk = |id: &str, name: &str, path: &str| EfsAccessPoint {
            access_point_id: id.to_string(),
            name: name.to_string(),
            path: path.to_string(),
            posix_user: String::new(),
            creation_info: String::new(),
            life_cycle_state: "available".to_string(),
        };
        app.efs_state.access_points.items = vec![
            mk("fsap-001", "prod-ap", "/prod"),
            mk("fsap-002", "dev-ap", "/dev"),
        ]
        .into();

        app.efs_state.access_points.filter = "prod".to_string();
        assert_eq!(filtered_access_points(&app).len(), 1);

        app.efs_state.access_points.filter = "fsap-002".to_string();
        assert_eq!(filtered_access_points(&app).len(), 1);

        app.efs_state.access_points.filter = "/dev".to_string();
        assert_eq!(filtered_access_points(&app).len(), 1);

        app.efs_state.access_points.filter = String::new();
        assert_eq!(filtered_access_points(&app).len(), 2);
    }
}
