//! The page of an entered private repository: its Images (the table every
//! repository opens on) and the console sections Details, Permissions,
//! Lifecycle policy and Tags. Each section is read when its tab is first
//! opened, on its own, and fails on its own; Ctrl+R reads the open one
//! again. Read-only: no policy is ever written. An image page, once opened,
//! takes over as before (see `super::scan`).
use crate::{
    app::{App, Service},
    common::{CyclicEnum, SortDirection},
    ecr::scan::Row,
    keymap::{Action, Mode},
    spec_table::Spec,
    table::{TableState, TableWindow},
    ui::{
        self,
        ecr::Tab,
        policy,
        table::{render_table, Column, TableConfig},
    },
};
use ratatui::{
    prelude::*,
    widgets::{Clear, Paragraph, Wrap},
};
use rusticity_core::{policy::Statement, EcrClient};
use tokio::task::JoinHandle;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RepoTab {
    #[default]
    Images,
    Details,
    Permissions,
    Lifecycle,
    Tags,
}

impl CyclicEnum for RepoTab {
    const ALL: &'static [Self] = &[
        Self::Images,
        Self::Details,
        Self::Permissions,
        Self::Lifecycle,
        Self::Tags,
    ];
}

impl RepoTab {
    pub fn name(self) -> &'static str {
        match self {
            Self::Images => "Images",
            Self::Details => "Details",
            Self::Permissions => "Permissions",
            Self::Lifecycle => "Lifecycle policy",
            Self::Tags => "Tags",
        }
    }

    /// The columns of the tab's table, with their widths.
    pub(crate) fn columns(self) -> &'static [(&'static str, u16)] {
        match self {
            Self::Images => &[],
            Self::Details => &[],
            Self::Permissions => &[
                ("Sid", 24),
                ("Effect", 9),
                ("Principal", 48),
                ("Actions", 60),
            ],
            Self::Lifecycle => &[
                ("Rule priority", 14),
                ("Description", 40),
                ("Image status", 14),
                ("Match criteria", 36),
                ("Action", 10),
            ],
            Self::Tags => &[("Key", 40), ("Value", 60)],
        }
    }

    fn empty(self) -> &'static str {
        match self {
            Self::Permissions => "This repository has no permissions policy.",
            Self::Lifecycle => "This repository has no lifecycle policy.",
            Self::Tags => "No tags are associated with this repository.",
            Self::Images | Self::Details => "Nothing to show.",
        }
    }
}

/// The parts of a permissions statement under the console's names; the
/// columns show the first four, an expanded row every part.
const PERMISSION_COLUMNS: Spec<Statement> = &[
    ("Sid", policy::sid),
    ("Effect", policy::effect),
    ("Principal", policy::principal),
    ("Actions", policy::action),
    ("Resource", policy::resource),
    ("Condition", policy::condition),
];

/// A permissions statement as a row of the Permissions tab.
fn permission_row(statement: &Statement) -> Row {
    Row(PERMISSION_COLUMNS
        .iter()
        .map(|(name, cell)| (name.to_string(), cell(statement)))
        .collect())
}

#[derive(Default)]
struct Section {
    loaded: bool,
    error: Option<String>,
    table: TableState<Row>,
}

struct Running {
    tab: RepoTab,
    task: JoinHandle<Result<Vec<Row>, String>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Default)]
pub struct State {
    pub tab: RepoTab,
    sections: [Section; 5],
    pending: Option<RepoTab>,
    running: Option<Running>,
    /// The repository, Region and account the state belongs to.
    scope: String,
}

impl State {
    /// A read of a section is queued or running.
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.running.is_some()
    }

    fn section(&self, tab: RepoTab) -> &Section {
        &self.sections[tab as usize]
    }

    fn open(&mut self, tab: RepoTab, refresh: bool) {
        self.pending = None;
        self.running = None;
        self.tab = tab;
        if tab == RepoTab::Images {
            return;
        }
        let section = &mut self.sections[tab as usize];
        if refresh {
            *section = Section::default();
        }
        if !section.loaded {
            self.pending = Some(tab);
        }
    }
}

/// An entered private repository with no image page open.
pub fn applicable(app: &App) -> bool {
    app.service_selected
        && app.current_service == Service::EcrRepositories
        && app.ecr_state.current_repository.is_some()
        && app.ecr_state.tab == Tab::Private
        && app.ecr_state.scan.view.is_none()
}

fn scope(app: &App) -> String {
    format!(
        "{:?}",
        (
            &app.aws.profile,
            &app.aws.config.region,
            &app.aws.config.account_id,
            &app.aws.config.role_arn,
            &app.ecr_state.current_repository,
        )
    )
}

/// The tab on screen: Images unless the page state belongs to this
/// repository.
pub fn tab(app: &App) -> RepoTab {
    if app.ecr_state.page.scope == scope(app) {
        app.ecr_state.page.tab
    } else {
        RepoTab::Images
    }
}

fn arn(app: &App) -> String {
    let name = app.ecr_state.current_repository.as_deref();
    app.ecr_state
        .repositories
        .items
        .iter()
        .find(|r| Some(r.name.as_str()) == name)
        .map(|r| r.arn.clone())
        .unwrap_or_default()
}

/// Consume the page actions before the image list sees them.
pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !applicable(app) || app.mode != Mode::Normal {
        return false;
    }
    let here = scope(app);
    if app.ecr_state.page.scope != here {
        app.ecr_state.page = State {
            scope: here,
            ..State::default()
        };
    }
    let page = &mut app.ecr_state.page;
    let tab = page.tab;
    match action {
        Action::NextDetailTab => page.open(tab.next(), false),
        Action::PrevDetailTab => page.open(tab.prev(), false),
        _ if tab == RepoTab::Images => return false,
        Action::Refresh => page.open(tab, true),
        Action::GoBack => page.open(RepoTab::Images, false),
        // Never opens an image of the hidden list.
        Action::Select | Action::ExpandRow => page.sections[tab as usize].table.toggle_expand(),
        Action::CollapseRow => page.sections[tab as usize].table.collapse(),
        Action::NextItem => {
            let count = page.section(tab).table.items.len();
            page.sections[tab as usize].table.next_item(count);
        }
        Action::PrevItem => page.sections[tab as usize].table.prev_item(),
        Action::PageDown => {
            let count = page.section(tab).table.items.len();
            page.sections[tab as usize].table.page_down(count);
        }
        Action::PageUp => page.sections[tab as usize].table.page_up(),
        Action::StartFilter => {}
        _ => return false,
    }
    app.update_current_tab_breadcrumb();
    true
}

/// Start a queued read and take in a finished one. True when the screen
/// changed.
pub async fn poll(app: &mut App) -> bool {
    if app.ecr_state.page.scope.is_empty() {
        return false;
    }
    if !applicable(app) || app.ecr_state.page.scope != scope(app) {
        app.ecr_state.page = State::default();
        return true;
    }
    let mut changed = false;
    if let Some(tab) = app.ecr_state.page.pending.take() {
        let config = app.aws.config.clone();
        let name = app.ecr_state.current_repository.clone().unwrap_or_default();
        let arn = arn(app);
        app.ecr_state.page.running = Some(Running {
            tab,
            task: tokio::spawn(async move {
                let client = EcrClient::new(config);
                let rows = match tab {
                    RepoTab::Details => client.repository_details(&name).await,
                    RepoTab::Permissions => {
                        return client
                            .repository_permissions(&name)
                            .await
                            .map(|statements| statements.iter().map(permission_row).collect())
                            .map_err(|error| clean(&format!("{error:#}")));
                    }
                    RepoTab::Lifecycle => client.repository_lifecycle(&name).await,
                    RepoTab::Tags => client.repository_tags(&arn).await,
                    RepoTab::Images => return Ok(Vec::new()),
                };
                rows.map(|r| r.rows.into_iter().map(Row).collect())
                    .map_err(|error| clean(&format!("{error:#}")))
            }),
        });
        changed = true;
    }
    let page = &mut app.ecr_state.page;
    if page
        .running
        .as_ref()
        .is_some_and(|running| running.task.is_finished())
    {
        let mut running = page.running.take().unwrap();
        let result = match (&mut running.task).await {
            Ok(result) => result,
            Err(error) => Err(format!("Read unavailable: {}", clean(&error.to_string()))),
        };
        let section = &mut page.sections[running.tab as usize];
        section.loaded = true;
        match result {
            Ok(rows) => section.table.items = rows.into(),
            Err(error) => section.error = Some(error),
        }
        changed = true;
    }
    changed
}

fn clean(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

struct Field(&'static str, u16);

impl Column<Row> for Field {
    fn name(&self) -> std::borrow::Cow<'_, str> {
        self.0.into()
    }

    fn width(&self) -> u16 {
        self.1
    }

    fn render(&self, row: &Row) -> (String, Style) {
        let text = row
            .0
            .iter()
            .find(|(key, _)| key == self.0)
            .map(|(_, value)| value.as_str())
            .filter(|value| !value.is_empty())
            .unwrap_or("-");
        if self.0 == "Effect" {
            let style = policy::style(text);
            return (ui::palette::dotted(clean(text), style), style);
        }
        (clean(text), Style::default())
    }
}

/// A Details row as a line of the shared settings table.
fn detail_setting(row: &Row) -> ui::settings::Setting {
    let read = |name: &str| {
        row.0
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    ui::settings::Setting {
        section: "Details",
        field: read("Field"),
        value: read("Value"),
    }
}

/// The ribbon of the repository page: one line.
pub fn ribbon(frame: &mut Frame, app: &App, area: Rect) {
    let tabs: Vec<(&str, RepoTab)> = RepoTab::ALL.iter().map(|t| (t.name(), *t)).collect();
    ui::render_tabs(frame, area, &tabs, &tab(app));
}

/// A section of the page: its table, or why it has none.
pub fn render(frame: &mut Frame, app: &App, mut area: Rect) {
    let tab = tab(app);
    let page = &app.ecr_state.page;
    let section = page.section(tab);
    if let Some(error) = &section.error {
        let parts = Layout::vertical([Constraint::Length(2), Constraint::Min(0)]).split(area);
        frame.render_widget(
            Paragraph::new(format!("Warning: {error}"))
                .style(Style::default().fg(Color::Yellow))
                .wrap(Wrap { trim: false }),
            parts[0],
        );
        area = parts[1];
    }
    let columns: Vec<Box<dyn Column<Row>>> = if tab == RepoTab::Details {
        ui::settings::columns(detail_setting, false)
    } else {
        tab.columns()
            .iter()
            .map(|(name, width)| Box::new(Field(name, *width)) as Box<dyn Column<Row>>)
            .collect()
    };
    let rows: Vec<&Row> = section.table.items.iter().collect();
    let prepared = section.table.prepare_view(rows, TableWindow::SelectedPage);
    let empty = prepared.items.is_empty();
    render_table(
        frame,
        TableConfig {
            items: prepared.items,
            selected_index: prepared.selected_index,
            expanded_index: prepared.expanded_index,
            columns: &columns,
            sort_column: "",
            sort_direction: SortDirection::Asc,
            title: ui::format_title(&format!("{} ({})", tab.name(), prepared.total_items)),
            area,
            get_expanded_content: Some(Box::new(|row: &Row| {
                row.0
                    .iter()
                    .map(|(label, text)| (format!("{label}: {}", clean(text)), Style::default()))
                    .collect()
            })),
            column_scroll: Some(&app.column_scroll),
            matches: ui::table::Matches::text(""),
            row_scroll: &app.row_scroll,
            is_active: app.mode == Mode::Normal,
        },
    );
    if empty && area.height > 3 && area.width > 2 {
        let inner = Rect {
            x: area.x + 1,
            y: area.y + 2,
            width: area.width - 2,
            height: area.height - 3,
        };
        let message = if page.busy() || !section.loaded {
            "Loading…"
        } else if section.error.is_some() {
            "Unavailable; Ctrl+R retries."
        } else {
            tab.empty()
        };
        frame.render_widget(Clear, inner);
        frame.render_widget(Paragraph::new(message).wrap(Wrap { trim: false }), inner);
    }
}

#[cfg(test)]
mod tests;
