//! State-machine-scoped executions. Keys never await AWS input and the parent
//! State Machines table keeps its selection/filter when this view closes.
//!
//! EXPRESS state machines do not support the ListExecutions metadata API. The
//! summary view still opens for an Express machine, but it shows an explicit
//! "unsupported" message (never an empty success) and `poll` performs NO
//! request for it. STANDARD machines poll asynchronously, scoped to the active
//! profile/region/account/role: the task is aborted on context change or when
//! the service is left (except CLI output), and a cancelled or late-completing
//! read keeps previously loaded rows (stale, never silently emptied).
use crate::{
    app::{App, Service},
    async_read::{AsyncRead, ReadScope, ReadStatus},
    common::{
        filter_by_fields, render_pagination_text, translate_column, ColumnId, InputFocus,
        SortDirection,
    },
    elb::DetailRead,
    inventory::{self, InventoryInput},
    keymap::{Action, Mode},
    table::{TableState, TableWindow},
    ui::{
        self,
        filter::{render_simple_filter, SimpleFilterConfig},
        loading::render_table,
        table::{expanded_from_columns, Column as TableColumn, TableConfig},
    },
};
use ratatui::{
    prelude::*,
    widgets::{Paragraph, Wrap},
};
use rusticity_core::{
    ExecutionMetadata, StateMachineDetail, StateMachineMetadata, StepFunctionsClient,
};

/// Machine `machine_type` literal whose executions are not listable via the
/// metadata ListExecutions API. Matched case-insensitively.
const EXPRESS_TYPE: &str = "EXPRESS";

fn is_express(machine: &StateMachineMetadata) -> bool {
    machine.machine_type.eq_ignore_ascii_case(EXPRESS_TYPE)
}

/// Human-readable execution duration. `None` (no stop date yet, or the service
/// omitted it) renders as "-" — never a fabricated "elapsed since now" value.
fn format_duration(duration_millis: Option<u64>) -> String {
    match duration_millis {
        Some(ms) => crate::ui::duration::millis(Some(ms.min(i64::MAX as u64) as i64)),
        None => "-".into(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Name,
    Status,
    Started,
    Ended,
    Duration,
    Version,
    Alias,
    RedriveCount,
    LastRedriveTime,
}
impl Column {
    pub const ALL: [Self; 9] = [
        Self::Name,
        Self::Status,
        Self::Started,
        Self::Ended,
        Self::Duration,
        Self::Version,
        Self::Alias,
        Self::RedriveCount,
        Self::LastRedriveTime,
    ];
    fn definition(self) -> (ColumnId, &'static str, u16) {
        match self {
            Self::Name => ("column.stepfunctions.execution.name", "Name", 40),
            Self::Status => ("column.stepfunctions.execution.status", "Status", 14),
            Self::Started => ("column.stepfunctions.execution.started", "Start Time", 26),
            Self::Ended => ("column.stepfunctions.execution.ended", "End Time", 26),
            Self::Duration => ("column.stepfunctions.execution.duration", "Duration", 14),
            Self::Version => ("column.stepfunctions.execution.version", "Version", 10),
            Self::Alias => ("column.stepfunctions.execution.alias", "Alias", 24),
            Self::RedriveCount => (
                "column.stepfunctions.execution.redrive_count",
                "Redrive count",
                15,
            ),
            Self::LastRedriveTime => (
                "column.stepfunctions.execution.last_redrive_time",
                "Last redrive time",
                26,
            ),
        }
    }
    pub fn id(self) -> ColumnId {
        self.definition().0
    }
    pub fn default_name(self) -> &'static str {
        self.definition().1
    }
    pub fn name(self) -> String {
        translate_column(self.id(), self.default_name())
    }
    pub fn ids() -> Vec<ColumnId> {
        Self::ALL.into_iter().map(Self::id).collect()
    }
    pub fn default_visible_ids() -> Vec<ColumnId> {
        [
            Self::Name,
            Self::Status,
            Self::Started,
            Self::Ended,
            Self::Duration,
        ]
        .into_iter()
        .map(Self::id)
        .collect()
    }
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }
    pub fn render(self, execution: &ExecutionMetadata) -> (String, Style) {
        let value = match self {
            Self::Name => execution.name.clone(),
            Self::Status => execution.status.clone(),
            Self::Started => execution.start_date.clone(),
            Self::Ended => execution.stop_date.clone(),
            Self::Duration => {
                return (
                    format_duration(execution.duration_millis),
                    status_style(execution),
                )
            }
            Self::Version => qualifier(
                &execution.state_machine_version_arn,
                &execution.state_machine_arn,
            )
            .into(),
            Self::Alias => qualifier(
                &execution.state_machine_alias_arn,
                &execution.state_machine_arn,
            )
            .into(),
            Self::RedriveCount => execution
                .redrive_count
                .map(|count| count.to_string())
                .unwrap_or_default(),
            Self::LastRedriveTime => execution.redrive_date.clone(),
        };
        let text = if value.is_empty() {
            "-".into()
        } else {
            value
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect()
        };
        let style = if self == Self::Status {
            status_style(execution)
        } else {
            Style::default()
        };
        (text, style)
    }
    pub fn into_table_column(self) -> Box<dyn TableColumn<ExecutionMetadata>> {
        Box::new(crate::ui::table::OwnedColumn::new(
            self.id(),
            self.default_name(),
            self.definition().2,
            true,
            move |item: &ExecutionMetadata| self.render(item),
        ))
    }
}

/// Show the version number or alias name, not the whole qualified ARN.
/// Only strip a qualifier from this execution's exact parent identity.
fn qualifier<'a>(arn: &'a str, parent: &str) -> &'a str {
    if parent.is_empty() {
        return "";
    }
    arn.strip_prefix(parent)
        .and_then(|rest| rest.strip_prefix(':'))
        .filter(|value| !value.is_empty() && !value.contains(':'))
        .unwrap_or("")
}

fn status_style(execution: &ExecutionMetadata) -> Style {
    let color = match execution.status.as_str() {
        "SUCCEEDED" => Color::Green,
        "RUNNING" | "PENDING_REDRIVE" => Color::Cyan,
        "FAILED" | "TIMED_OUT" | "ABORTED" => Color::Red,
        _ => Color::White,
    };
    Style::default().fg(color)
}

pub struct State {
    pub machine: Option<StateMachineMetadata>,
    pub table: TableState<ExecutionMetadata>,
    pub input_focus: InputFocus,
    pub column_ids: Vec<ColumnId>,
    pub visible_column_ids: Vec<ColumnId>,
    pub error: Option<String>,
    read: AsyncRead<Vec<ExecutionMetadata>>,
    /// `DescribeStateMachine` of the entered machine, which fills Details.
    pub(crate) detail: Option<DetailRead<StateMachineDetail>>,
    /// The tab on screen and what the machine read filled in the others.
    pub(crate) tables: super::machine::Tables,
    /// The entered execution, which takes the place of the machine's page.
    pub(crate) execution: Option<super::execution::View>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            machine: None,
            table: TableState::new(),
            input_focus: InputFocus::Filter,
            column_ids: Column::ids(),
            visible_column_ids: Column::default_visible_ids(),
            error: None,
            read: AsyncRead::default(),
            detail: None,
            tables: Default::default(),
            execution: None,
        }
    }
}
impl State {
    pub fn busy(&self) -> bool {
        self.read.is_busy()
    }
    /// View-facing read state, never inferred from row count. An Express machine
    /// is a Ready (its explicit "unsupported" notice is rendered separately, not
    /// as a failed read). Otherwise: Loading while busy, Failed on the last
    /// read's failure, Ready once completed, Idle when no machine is entered.
    pub(crate) fn read_status(&self) -> ReadStatus {
        if self.unsupported() {
            // Nothing is read for it.
            return ReadStatus::UNTIMED;
        }
        if self.read.is_busy() {
            self.read.status()
        } else if self.error.is_some() {
            ReadStatus::Failed
        } else {
            self.read.status()
        }
    }
    /// True when the entered machine is Express, whose executions the metadata
    /// API cannot list. Rendering shows an explicit message and `poll` never
    /// issues a request in this case.
    pub fn unsupported(&self) -> bool {
        self.machine.as_ref().is_some_and(is_express)
    }
    pub fn close(&mut self) {
        *self = State::default();
    }
    /// Clear results immediately for a refresh of the SAME machine: drop old
    /// rows, selection and error so nothing stale is shown while the fresh read
    /// runs. Only resource identity, filter and column preferences survive.
    fn clear_for_refresh(&mut self) {
        self.table.items.clear();
        self.table.reset();
        self.error = None;
    }
    /// Test-only: drive the view to a completed (Ready) state with `rows`,
    /// exactly as a real poll completion would (status becomes Ready via the
    /// shared read, no flags hand-set, no AWS). `scope` is the entered machine's
    /// read scope. Runs the trivial future on a local current-thread runtime.
    #[cfg(test)]
    pub(super) fn test_ready_with(&mut self, scope: ReadScope, rows: Vec<ExecutionMetadata>) {
        self.read = AsyncRead::resolved(scope, true);
        self.table.items = rows.into();
        self.table.loading = false;
        self.table.reset();
        self.error = None;
    }
    /// Test-only: drive the view to a failed (Failed) state with `message`,
    /// exactly as a real poll failure would. Clears any rows, as production does.
    #[cfg(test)]
    pub(super) fn test_fail_with(&mut self, scope: ReadScope, message: &str) {
        self.read = AsyncRead::resolved(scope, false);
        self.table.items.clear();
        self.table.loading = false;
        self.table.reset();
        self.error = Some(message.into());
    }
}

fn scope(app: &App, machine: &StateMachineMetadata) -> ReadScope {
    ReadScope::from_app(app, machine.arn.clone())
}

/// The read of the Details pane and the tabs of the entered machine.
fn detail_scope(app: &App, machine: &StateMachineMetadata) -> ReadScope {
    ReadScope::from_app(app, format!("stepfunctions:machine:{}", machine.arn))
}

pub fn active(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::StepFunctionsStateMachines
        && app.stepfunctions_state.executions.machine.is_some()
}

pub fn filtered(app: &App) -> Vec<&ExecutionMetadata> {
    let state = &app.stepfunctions_state.executions;
    let terms = crate::column_filter::ColumnFilter::parse(
        &state.table.filter,
        Column::ALL.map(|c| (c, c.name())),
    );
    let mut rows = filter_by_fields(&state.table.items, terms.free(), |e| {
        let count = e
            .redrive_count
            .map(|count| count.to_string())
            .unwrap_or_default();
        [
            e.name.as_str(),
            e.status.as_str(),
            e.arn.as_str(),
            e.start_date.as_str(),
            e.stop_date.as_str(),
            e.state_machine_version_arn.as_str(),
            e.state_machine_alias_arn.as_str(),
            e.redrive_date.as_str(),
        ]
        .into_iter()
        .map(std::borrow::Cow::Borrowed)
        .chain(std::iter::once(std::borrow::Cow::Owned(count)))
    });
    terms.retain(&mut rows, |row, column| column.render(row).0);
    rows.sort_by(|a, b| {
        // Most recent starts first; ties broken by name then ARN for stability.
        chrono::DateTime::parse_from_rfc3339(&b.start_date)
            .ok()
            .cmp(&chrono::DateTime::parse_from_rfc3339(&a.start_date).ok())
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.arn.cmp(&b.arn))
    });
    rows
}

pub fn selected(app: &App) -> Option<&ExecutionMetadata> {
    let rows = filtered(app);
    rows.get(app.stepfunctions_state.executions.table.selected)
        .copied()
}

pub fn go_to_page(app: &mut App, page: usize) {
    let count = filtered(app).len();
    inventory::go_to_page(&mut app.stepfunctions_state.executions.table, page, count);
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !app.service_selected || app.current_service != Service::StepFunctionsStateMachines {
        return false;
    }
    if !active(app) {
        if app.mode == Mode::Normal && *action == Action::Select {
            let rows = ui::stepfunctions::filtered_machines(app);
            let Some(machine) = app
                .stepfunctions_state
                .machines
                .get_selected(&rows)
                .cloned()
            else {
                return true;
            };
            let scope = scope(app, &machine);
            let express = is_express(&machine);
            let detail = DetailRead::requested(detail_scope(app, &machine));
            let state = &mut app.stepfunctions_state.executions;
            state.close();
            // Track the scope either way so a context change still closes the
            // view. Express machines queue no request (never listed); STANDARD
            // machines queue one for the poll to spawn.
            state.read.request(scope);
            if express {
                state.read.cancel();
            }
            state.detail = Some(detail);
            state.machine = Some(machine);
            // Express machines are not listable: open the summary but do not
            // enter a loading state, so poll never issues a request for them.
            state.table.loading = !express;
            app.page_input.clear();
            app.update_current_tab_breadcrumb();
            return true;
        }
        return false;
    }
    if let Some(handled) = super::execution::handle_action(app, action) {
        return handled;
    }
    if open_selected(app, action) {
        return true;
    }
    if let Some(handled) = tab_action(app, action) {
        return handled;
    }
    if app.mode == Mode::Normal {
        match action {
            Action::GoBack => {
                app.stepfunctions_state.executions.close();
                app.page_input.clear();
                app.update_current_tab_breadcrumb();
                return true;
            }
            Action::Refresh => {
                // A refresh on an Express machine is a no-op: nothing to list.
                if !app.stepfunctions_state.executions.unsupported() {
                    let scope = app
                        .stepfunctions_state
                        .executions
                        .machine
                        .as_ref()
                        .map(|machine| scope(app, machine));
                    let state = &mut app.stepfunctions_state.executions;
                    if let Some(scope) = scope {
                        if !state.read.matches_scope(&scope) {
                            state.close();
                            app.update_current_tab_breadcrumb();
                            return true;
                        }
                        // Drop the displayed rows the instant a refresh begins so
                        // the old result is never shown during the fresh read.
                        state.clear_for_refresh();
                        state.read.request(scope);
                    }
                    state.table.loading = true;
                }
                refresh_detail(app);
                return true;
            }
            Action::Yank => {
                match selected(app) {
                    Some(e) if !e.arn.is_empty() => app.clipboard.request_text(&e.arn),
                    _ => app.clipboard.report_failure("No execution ARN selected"),
                }
                return true;
            }
            _ => {}
        }
    }
    let filtered_count = filtered(app).len();
    let selected_arn = selected(app)
        .filter(|e| !e.arn.is_empty())
        .map(|e| e.arn.clone());
    let state = &mut app.stepfunctions_state.executions;
    inventory::handle_action(
        InventoryInput {
            table: &mut state.table,
            focus: &mut state.input_focus,
            mode: &mut app.mode,
            page_input: &mut app.page_input,
            error_message: &mut app.error_message,
            error_scroll: &mut app.error_scroll,
            filtered_count,
            selected_arn,
            clipboard: &app.clipboard,
        },
        action,
    )
}

/// Open the page of the execution `arn` of the machine entered: its row is
/// built from the ARN, and the read fills the rest.
pub(crate) fn open_arn(app: &mut App, arn: &str) {
    let Some((_, rest)) = arn.split_once(":execution:") else {
        return;
    };
    let Some((_, name)) = rest.split_once(':') else {
        return;
    };
    let Some(machine) = app.stepfunctions_state.executions.machine.as_ref() else {
        return;
    };
    let source = ExecutionMetadata {
        name: name.to_string(),
        arn: arn.to_string(),
        state_machine_arn: machine.arn.clone(),
        ..Default::default()
    };
    let scope = super::execution::scope(app, arn);
    app.stepfunctions_state.executions.execution =
        Some(super::execution::View::open(source, scope));
    app.update_current_tab_breadcrumb();
}

/// Enter on an execution opens its page. Nothing is started or stopped.
fn open_selected(app: &mut App, action: &Action) -> bool {
    let state = &app.stepfunctions_state.executions;
    if app.mode != Mode::Normal
        || *action != Action::Select
        || state.tables.tab != super::machine::Tab::Executions
        || state.unsupported()
    {
        return false;
    }
    let Some(source) = selected(app).cloned() else {
        return false;
    };
    let scope = super::execution::scope(app, &source.arn);
    app.stepfunctions_state.executions.execution =
        Some(super::execution::View::open(source, scope));
    app.page_input.clear();
    app.update_current_tab_breadcrumb();
    true
}

/// Keys of the tabs beside Executions: Tab and Shift+Tab, the definition
/// viewer and the States table. `None` leaves the key to the Executions tab
/// and to the keys every tab shares (Esc, Ctrl+R).
fn tab_action(app: &mut App, action: &Action) -> Option<bool> {
    use super::machine::{Part, Tab};
    use crate::common::CyclicEnum;
    let tables = &app.stepfunctions_state.executions.tables;
    let (tab, part) = (tables.tab, tables.part);
    if tab == Tab::Definition
        && part == Part::Json
        && crate::text_viewer::handle_action(app, action)
    {
        return Some(true);
    }
    let tables = &mut app.stepfunctions_state.executions.tables;
    if app.mode == Mode::Normal {
        match action {
            Action::NextDetailTab | Action::PrevDetailTab => {
                tables.tab = tab.step(*action == Action::NextDetailTab);
                app.page_input.clear();
                return Some(true);
            }
            Action::NextTableFocus | Action::PrevTableFocus if tab == Tab::Definition => {
                tables.part = part.step(*action == Action::NextTableFocus);
                return Some(true);
            }
            Action::GoBack | Action::Refresh => return None,
            _ => {}
        }
    }
    if tab == Tab::Executions {
        return None;
    }
    if tab == Tab::Definition && part == Part::Json {
        return Some(definition_key(app, action));
    }
    let arn = app
        .stepfunctions_state
        .executions
        .machine
        .as_ref()
        .map(|machine| machine.arn.clone());
    let keys = crate::spec_table::Keys {
        mode: &mut app.mode,
        page_input: &mut app.page_input,
        error_message: &mut app.error_message,
        error_scroll: &mut app.error_scroll,
        clipboard: &app.clipboard,
        selected_arn: crate::spec_table::on_yank(action, || arn),
    };
    let tables = &mut app.stepfunctions_state.executions.tables;
    Some(match tab {
        Tab::Aliases => crate::spec_table::input(&mut tables.aliases, keys, action),
        Tab::Versions => crate::spec_table::input(&mut tables.versions, keys, action),
        Tab::Tags => crate::spec_table::input(&mut tables.tags, keys, action),
        _ => crate::spec_table::input(&mut tables.states, keys, action),
    })
}

/// The scroll keys of the definition and `y`; the viewer took its own.
fn definition_key(app: &mut App, action: &Action) -> bool {
    let tables = &mut app.stepfunctions_state.executions.tables;
    let last = tables.definition.lines().count().saturating_sub(1);
    match action {
        Action::NextItem => tables.definition_scroll = (tables.definition_scroll + 1).min(last),
        Action::PrevItem => tables.definition_scroll = tables.definition_scroll.saturating_sub(1),
        Action::PageDown | Action::ScrollDown => {
            tables.definition_scroll = (tables.definition_scroll + 10).min(last)
        }
        Action::PageUp | Action::ScrollUp => {
            tables.definition_scroll = tables.definition_scroll.saturating_sub(10)
        }
        Action::Yank => {
            let text = tables.definition.clone();
            if text.is_empty() {
                app.clipboard.report_failure("No definition read");
            } else {
                app.clipboard.request_text(&text);
            }
        }
        // A document: the filter keys have nothing to filter.
        Action::StartFilter => {}
        _ => return false,
    }
    true
}

/// Drop the shown Details and queue the read again.
fn refresh_detail(app: &mut App) {
    app.stepfunctions_state.executions.tables.clear();
    let Some(machine) = app.stepfunctions_state.executions.machine.clone() else {
        return;
    };
    let scope = detail_scope(app, &machine);
    if let Some(detail) = &mut app.stepfunctions_state.executions.detail {
        detail.request(scope);
    }
}

/// Start and take the Details read. True when something changed.
async fn poll_detail(app: &mut App, machine: &StateMachineMetadata) -> bool {
    let scope = detail_scope(app, machine);
    let config = app.aws.config.clone();
    let Some(detail) = &mut app.stepfunctions_state.executions.detail else {
        return false;
    };
    let arn = machine.arn.clone();
    let read = Box::pin(async move {
        StepFunctionsClient::new(config)
            .state_machine_detail(&arn)
            .await
            .map(Box::new)
            .map_err(|e| format!("{e:#}"))
    });
    let (moved, arrived) = detail
        .drive(&scope, "State machine read failed", || read)
        .await;
    if arrived {
        let state = &mut app.stepfunctions_state.executions;
        state.tables.clear();
        if let Some(detail) = state.detail.as_ref().and_then(|d| d.detail()) {
            state.tables.fill(detail);
        }
    }
    moved
}

pub async fn poll(app: &mut App) -> bool {
    if app.stepfunctions_state.executions.machine.is_none() {
        return false;
    }
    let machine = app
        .stepfunctions_state
        .executions
        .machine
        .as_ref()
        .unwrap()
        .clone();
    let current_scope = scope(app, &machine);
    if !app
        .stepfunctions_state
        .executions
        .read
        .matches_scope(&current_scope)
        || !app.service_selected
        || !matches!(
            app.current_service,
            Service::StepFunctionsStateMachines | Service::CliOutput(_)
        )
    {
        app.stepfunctions_state.executions.close();
        return true;
    }
    let detail_changed = poll_detail(app, &machine).await;
    let detail_changed = super::execution::poll(app).await || detail_changed;
    // Express machines are never listed: no request is ever issued for them.
    if app.stepfunctions_state.executions.unsupported() {
        if app.stepfunctions_state.executions.table.loading {
            app.stepfunctions_state.executions.table.loading = false;
            return true;
        }
        return detail_changed;
    }
    let state = &mut app.stepfunctions_state.executions;
    let mut changed = detail_changed;
    if state.table.loading && !state.read.is_busy() {
        // Shared InventoryInput can schedule a retry through table.loading.
        state.read.request(current_scope.clone());
    }
    if state.table.loading && state.read.is_pending() {
        let config = app.aws.config.clone();
        let machine = machine.clone();
        if state.read.start(async move {
            StepFunctionsClient::new(config)
                .list_executions(&machine)
                .await
                .map_err(|e| format!("{e:#}"))
        }) {
            changed = true;
        }
    }
    if let Some(result) = state.read.take_ready(&current_scope).await {
        state.table.loading = false;
        match result {
            Ok(rows) => {
                state.table.items = rows.into();
                state.error = None;
                state.table.reset();
            }
            Err(error) => {
                // Never leave stale rows behind a failed read.
                state.table.items.clear();
                state.table.reset();
                state.error = Some(
                    error
                        .into_message("Execution read failed")
                        .chars()
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .collect(),
                )
            }
        }
        changed = true;
    }
    changed
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    if app.stepfunctions_state.executions.execution.is_some() {
        super::execution::render(frame, app, area);
        return;
    }
    let state = &app.stepfunctions_state.executions;
    let Some(machine) = &state.machine else {
        return;
    };
    let (detail, status) = match &state.detail {
        Some(read) => (read.detail(), read.status()),
        None => (None, ReadStatus::Idle),
    };
    let summary = ui::field::summary(
        "Details",
        super::machine::fields(machine, detail, status),
        super::machine::color,
    );
    let tabs: Vec<(&str, usize)> = super::machine::Tab::NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| (*name, i))
        .collect();
    let selected = state.tables.tab as usize;
    let mut body = crate::elb::view::frame_detail(frame, summary, &tabs, selected, area);
    // A failed Details read says why, above the tab; the tab stays usable.
    if let Some(error) = state.detail.as_ref().and_then(|read| read.error()) {
        let parts = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).split(body);
        frame.render_widget(
            Paragraph::new(error.to_string()).style(Style::default().fg(Color::Red)),
            parts[0],
        );
        body = parts[1];
    }
    match state.tables.tab {
        super::machine::Tab::Executions => render_executions(frame, app, body),
        super::machine::Tab::Definition => super::machine::render_definition(frame, app, body),
        super::machine::Tab::Aliases
        | super::machine::Tab::Versions
        | super::machine::Tab::Tags => super::machine::render_tab(frame, app, body),
    }
}

fn render_executions(frame: &mut Frame, app: &App, body: Rect) {
    let state = &app.stepfunctions_state.executions;
    // Express: explicit unsupported notice; the executions table is not shown
    // and no request was ever issued.
    if state.unsupported() {
        frame.render_widget(
            Paragraph::new(
                "Execution history is not available for EXPRESS state machines via ListExecutions. \
                 Use CloudWatch Logs if execution logging is configured. Ctrl+O opens the state machine console.",
            )
            .style(Style::default().fg(Color::Yellow))
            .wrap(Wrap { trim: false }),
            body,
        );
        return;
    }

    let sections = Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).split(body);
    let view = state
        .table
        .prepare_view(filtered(app), TableWindow::SelectedPage);
    let pagination = render_pagination_text(view.current_page, view.total_pages);
    render_simple_filter(
        frame,
        sections[0],
        SimpleFilterConfig {
            filter_text: &state.table.filter,
            placeholder: "Search by name, status, ARN, or date",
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
    let expanded: Vec<_> = Column::ALL
        .into_iter()
        .map(Column::into_table_column)
        .collect();
    render_table(
        frame,
        TableConfig {
            items: view.items,
            selected_index: view.selected_index,
            expanded_index: view.expanded_index,
            columns: &columns,
            sort_column: &Column::Started.name(),
            sort_direction: SortDirection::Desc,
            title: ui::format_title(&crate::ui::title::count(
                "Executions",
                view.total_items,
                view.read_items,
                false,
            )),
            area: sections[1],
            get_expanded_content: Some(Box::new(|e| expanded_from_columns(&expanded, e))),
            column_scroll: Some(&app.column_scroll),
            matches: crate::ui::table::Matches::text(&state.table.filter)
                .headed(Column::ALL.map(|c| c.name())),
            row_scroll: &app.row_scroll,
            is_active: app.mode == Mode::Normal,
        },
        state.read_status(),
        "Executions",
        state.error.as_deref(),
        ui::loading::EmptyState {
            no_items: "No executions for this state machine",
            has_unfiltered_items: !state.table.items.is_empty(),
        },
    );
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
        app.aws.config.account_id = "123456789012".into();
        app.current_service = Service::StepFunctionsStateMachines;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.stepfunctions_state.machines.items = vec![StateMachineMetadata {
            name: "orders".into(),
            arn: "arn:aws:states:us-east-1:123456789012:stateMachine:orders".into(),
            machine_type: "STANDARD".into(),
            creation_date: String::new(),
        }]
        .into();
        app.handle_action(Action::Select);
        app
    }
    async fn finish(app: &mut App, result: Result<Vec<ExecutionMetadata>, String>) {
        let machine = app
            .stepfunctions_state
            .executions
            .machine
            .as_ref()
            .unwrap()
            .clone();
        let scope = scope(app, &machine);
        let state = &mut app.stepfunctions_state.executions;
        state.read.request(scope);
        assert!(state.read.start(async move { result }));
        tokio::task::yield_now().await;
        assert!(poll(app).await);
    }
    #[tokio::test]
    async fn refresh_clears_rows_immediately_and_failure_shows_no_prior_rows() {
        let mut app = app();
        finish(
            &mut app,
            Ok(vec![ExecutionMetadata {
                name: "kept".into(),
                arn: "arn:aws:states:us-east-1:123456789012:execution:orders:kept".into(),
                status: "SUCCEEDED".into(),
                ..Default::default()
            }]),
        )
        .await;
        // A refresh drops the displayed rows the instant it begins: nothing
        // stale is retained while the fresh read runs.
        app.handle_action(Action::Refresh);
        assert!(app.stepfunctions_state.executions.table.loading);
        assert!(app.stepfunctions_state.executions.table.items.is_empty());
        assert!(matches!(
            app.stepfunctions_state.executions.read_status(),
            ReadStatus::Loading { .. }
        ));
        // A failed refresh leaves no rows and reports Failed, never the old data.
        finish(&mut app, Err("AccessDenied".into())).await;
        assert!(app.stepfunctions_state.executions.table.items.is_empty());
        assert_eq!(
            app.stepfunctions_state.executions.read_status(),
            ReadStatus::Failed
        );
        assert!(app
            .stepfunctions_state
            .executions
            .error
            .as_deref()
            .unwrap()
            .contains("AccessDenied"));
        // A successful empty retry is Ready, not Idle, and clears the error.
        app.handle_action(Action::Refresh);
        finish(&mut app, Ok(vec![])).await;
        assert!(app.stepfunctions_state.executions.read_status().is_ready());
        assert!(app.stepfunctions_state.executions.table.items.is_empty());
        assert!(app.stepfunctions_state.executions.error.is_none());
    }
    #[tokio::test]
    async fn closing_or_changing_scope_aborts_running_read() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };
        for change in 0..5 {
            let mut app = app();
            // A drop guard stands in for the spawned read: aborting the task
            // (on close or scope change) drops the future and flips the flag —
            // the real cancellation signal, with no network opened.
            let aborted = Arc::new(AtomicBool::new(false));
            struct Guard(Arc<AtomicBool>);
            impl Drop for Guard {
                fn drop(&mut self) {
                    self.0.store(true, Ordering::SeqCst);
                }
            }
            let guard = Guard(aborted.clone());
            let machine = app
                .stepfunctions_state
                .executions
                .machine
                .as_ref()
                .unwrap()
                .clone();
            let scope = scope(&app, &machine);
            let state = &mut app.stepfunctions_state.executions;
            state.read.request(scope);
            assert!(state.read.start(async move {
                let _guard = guard;
                std::future::pending::<Result<Vec<ExecutionMetadata>, String>>().await
            }));
            tokio::task::yield_now().await;
            match change {
                0 => app.handle_action(Action::GoBack),
                1 => app.aws.profile = "other".into(),
                2 => app.aws.config.region = "eu-west-1".into(),
                3 => app.aws.config.account_id = "999999999999".into(),
                _ => app.aws.config.role_arn = "arn:aws:iam::123456789012:role/other".into(),
            }
            if change != 0 {
                assert!(poll(&mut app).await);
            }
            tokio::task::yield_now().await;
            assert!(aborted.load(Ordering::SeqCst));
            assert!(app.stepfunctions_state.executions.machine.is_none());
            assert!(!app.stepfunctions_state.executions.busy());
        }
    }
}
