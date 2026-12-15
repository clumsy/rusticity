//! The page of an entered state machine: the Details pane from
//! `DescribeStateMachine`, and the tabs below it. The row of the list gives
//! the name, ARN and type at once; every other field comes only from the
//! fresh read, as in the other pages (see `crate::hyperpod`).
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::CyclicEnum,
    elb::view::{fresh, tab_table},
    spec_table::{value, AnyTable, Spec, Table, Texts},
    ui::{flag, palette::Palette, words},
};
use ratatui::{prelude::*, style::Color};
use rusticity_core::{
    StateMachineAlias, StateMachineDetail, StateMachineMetadata, StateMachineVersion, StateRow,
};

/// A state machine that can run is green; one being removed is yellow.
const STATES: Palette = Palette {
    good: &["Active"],
    busy: &["Deleting"],
    bad: &[],
};

/// The color of a Details value: states, then Enabled and Disabled.
pub(crate) fn color(_label: &str, text: &str) -> Option<Color> {
    STATES.color(text).or_else(|| match text {
        "Enabled" | "Disabled" => Some(flag::color(text)),
        _ => None,
    })
}

/// The console tabs below the Details pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Executions,
    Definition,
    Aliases,
    Versions,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Executions,
        Self::Definition,
        Self::Aliases,
        Self::Versions,
        Self::Tags,
    ];
}

impl Tab {
    pub(crate) const NAMES: &'static [&'static str] =
        &["Executions", "Definition", "Aliases", "Versions", "Tags"];
}

/// What the Definition tab shows: the document, or its states as a table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    #[default]
    Json,
    States,
}

impl CyclicEnum for Part {
    const ALL: &'static [Self] = &[Self::Json, Self::States];
}

impl Part {
    pub(crate) const NAMES: &'static [&'static str] = &["Definition", "States"];
}

/// The States table, in the console's words.
pub(crate) const STATE_COLUMNS: Spec<StateRow> = &[
    ("State name", |s| s.name.clone()),
    ("Type", |s| s.kind.clone()),
    ("Resource", |s| s.resource.clone()),
    ("Next/End", |s| s.next.clone()),
];

/// The Aliases table. The routing names each version and its share.
pub(crate) const ALIAS_COLUMNS: Spec<StateMachineAlias> = &[
    ("Name", |a| a.name.clone()),
    ("Description", |a| a.description.clone()),
    ("Routing", |a| routing(&a.routing)),
    ("Created", |a| a.created.clone()),
    ("Updated", |a| a.updated.clone()),
];

/// `Version 3 (90%), Version 2 (10%)`.
fn routing(routing: &[(String, i32)]) -> String {
    routing
        .iter()
        .map(|(version, weight)| format!("Version {version} ({weight}%)"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The Versions table, newest first.
pub(crate) const VERSION_COLUMNS: Spec<StateMachineVersion> = &[
    ("Version", |v| v.version.clone()),
    ("Description", |v| v.description.clone()),
    ("Created", |v| v.created.clone()),
];

/// What the tabs of an entered machine show once its read is in.
pub struct Tables {
    pub tab: Tab,
    pub part: Part,
    /// The definition as pretty JSON, for the text viewer.
    pub definition: String,
    pub definition_scroll: usize,
    pub(crate) states: Table<StateRow>,
    pub(crate) aliases: Table<StateMachineAlias>,
    pub(crate) versions: Table<StateMachineVersion>,
    pub(crate) tags: Table<crate::elb::TagRow>,
}

impl Default for Tables {
    fn default() -> Self {
        Self {
            tab: Tab::default(),
            part: Part::default(),
            definition: String::new(),
            definition_scroll: 0,
            // Definition order until another column is chosen.
            states: Table::new(STATE_COLUMNS)
                .sorting("State name", |s| format!("{:08}", s.position)),
            tags: Table::new(crate::elb::TAG_COLUMNS),
            aliases: Table::new(ALIAS_COLUMNS),
            // Newest first, by the number, so 10 comes before 9.
            versions: Table::new(VERSION_COLUMNS)
                .sorting("Version", |v| {
                    format!("{:012}", v.version.parse::<u64>().unwrap_or(0))
                })
                .sorted_by(crate::sort::SortOrder::new(
                    "Version",
                    crate::common::SortDirection::Desc,
                )),
        }
    }
}

impl Tables {
    /// Drop what a read filled.
    pub(crate) fn clear(&mut self) {
        self.definition.clear();
        self.definition_scroll = 0;
        self.states.clear();
        self.aliases.clear();
        self.versions.clear();
        self.tags.clear();
    }

    pub(crate) fn fill(&mut self, detail: &StateMachineDetail) {
        self.tags.rows.items =
            crate::elb::tag_rows(detail.tags.as_deref().unwrap_or_default()).into();
        self.aliases.rows.items = detail.aliases.clone().unwrap_or_default().into();
        self.versions.rows.items = detail.versions.clone().unwrap_or_default().into();
        self.definition = rusticity_core::pretty_definition(&detail.definition);
        self.states.rows.items = rusticity_core::definition_states(&detail.definition).into();
    }

    /// The table on screen, none on the Executions tab and on the document.
    pub(crate) fn table(&self) -> Option<&dyn AnyTable> {
        match (self.tab, self.part) {
            (Tab::Definition, Part::States) => Some(&self.states),
            (Tab::Aliases, _) => Some(&self.aliases),
            (Tab::Versions, _) => Some(&self.versions),
            (Tab::Tags, _) => Some(&self.tags),
            _ => None,
        }
    }

    pub(crate) fn table_mut(&mut self) -> Option<&mut dyn AnyTable> {
        match (self.tab, self.part) {
            (Tab::Definition, Part::States) => Some(&mut self.states),
            (Tab::Aliases, _) => Some(&mut self.aliases),
            (Tab::Versions, _) => Some(&mut self.versions),
            (Tab::Tags, _) => Some(&mut self.tags),
            _ => None,
        }
    }
}

/// The table of the tab on screen, for preferences and sort.
pub(crate) fn table(app: &App) -> Option<&dyn AnyTable> {
    let state = &app.stepfunctions_state.executions;
    if let Some(view) = &state.execution {
        return view.table().map(|t| t as &dyn AnyTable);
    }
    state.machine.as_ref().and_then(|_| state.tables.table())
}

pub(crate) fn table_mut(app: &mut App) -> Option<&mut dyn AnyTable> {
    let state = &mut app.stepfunctions_state.executions;
    if let Some(view) = &mut state.execution {
        return view.table_mut().map(|t| t as &mut dyn AnyTable);
    }
    state.machine.as_ref().and(state.tables.table_mut())
}

/// Status bar label for `f`/`F` while the Definition tab is on screen.
pub(crate) fn table_focus_hint(app: &App) -> Option<&'static str> {
    let state = &app.stepfunctions_state.executions;
    (app.service_selected
        && app.current_service == Service::StepFunctionsStateMachines
        && state.machine.is_some()
        && state.execution.is_none()
        && state.tables.tab == Tab::Definition)
        .then_some("document / states")
}

/// The definition on screen in the shared text viewer, once read.
pub(crate) fn viewer_text(app: &App) -> Option<&str> {
    let state = &app.stepfunctions_state.executions;
    let on_screen = app.service_selected
        && app.current_service == Service::StepFunctionsStateMachines
        && state.machine.is_some()
        && state.execution.is_none()
        && state.tables.tab == Tab::Definition
        && state.tables.part == Part::Json
        && state.detail.as_ref().is_some_and(|d| d.status().is_ready());
    (on_screen && !state.tables.definition.is_empty()).then_some(state.tables.definition.as_str())
}

/// The Aliases and Versions tabs: a table each, or why it is unavailable.
pub(crate) fn render_tab(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.stepfunctions_state.executions;
    let (status, error) = match &state.detail {
        Some(read) => (read.status(), read.error()),
        None => (ReadStatus::Idle, None),
    };
    let detail = state.detail.as_ref().and_then(|read| read.detail());
    match state.tables.tab {
        Tab::Aliases => {
            let texts = Texts {
                title: "Aliases",
                placeholder: "Filter aliases",
                no_items: "This state machine has no aliases.",
            };
            let section = detail.and_then(|d| d.aliases.as_ref().err().map(String::as_str));
            tab_table(
                frame,
                app,
                &state.tables.aliases,
                texts,
                status,
                error,
                section,
                area,
            );
        }
        Tab::Tags => {
            let texts = Texts {
                title: "Tags",
                placeholder: "Filter tags",
                no_items: "No tags are associated with this state machine.",
            };
            let section = detail.and_then(|d| d.tags.as_ref().err().map(String::as_str));
            tab_table(
                frame,
                app,
                &state.tables.tags,
                texts,
                status,
                error,
                section,
                area,
            );
        }
        _ => {
            let texts = Texts {
                title: "Versions",
                placeholder: "Filter versions",
                no_items: "This state machine has no published versions.",
            };
            let section = detail.and_then(|d| d.versions.as_ref().err().map(String::as_str));
            tab_table(
                frame,
                app,
                &state.tables.versions,
                texts,
                status,
                error,
                section,
                area,
            );
        }
    }
}

/// The Definition tab: the document in the shared text viewer, or its States.
pub(crate) fn render_definition(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.stepfunctions_state.executions;
    let parts = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).split(area);
    let ribbon: Vec<(&str, usize)> = Part::NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| (*name, i))
        .collect();
    crate::ui::render_tabs(frame, parts[0], &ribbon, &(state.tables.part as usize));
    let body = parts[1];
    let (status, error) = match &state.detail {
        Some(read) => (read.status(), read.error()),
        None => (ReadStatus::Idle, None),
    };
    match state.tables.part {
        Part::Json => {
            if crate::ui::loading::render(frame, body, status, "definition", error) {
                return;
            }
            crate::text_viewer::render(
                frame,
                app,
                body,
                &state.tables.definition,
                state.tables.definition_scroll,
                "Definition",
                true,
                crate::ui::Highlight::Json,
            );
        }
        Part::States => {
            let texts = Texts {
                title: "States",
                placeholder: "Filter states",
                no_items: "This definition has no states.",
            };
            tab_table(
                frame,
                app,
                &state.tables.states,
                texts,
                status,
                error,
                None,
                body,
            );
        }
    }
}

/// The Details pane, in console order.
pub(crate) fn fields(
    source: &StateMachineMetadata,
    detail: Option<&StateMachineDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    let f = |read: fn(&StateMachineDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Name", value(&source.name)),
        ("ARN", value(&source.arn)),
        ("Status", f(|d| words::sentence(&d.status))),
        ("Type", value(&words::sentence(&source.machine_type))),
        ("IAM role ARN", f(|d| d.role_arn.clone())),
        ("Description", f(|d| d.description.clone())),
        ("Creation date", f(|d| d.creation_date.clone())),
        ("X-Ray tracing", f(|d| flag::enabled(d.tracing))),
        ("Log level", f(|d| words::sentence(&d.log_level))),
        (
            "Include execution data",
            f(|d| flag::enabled(d.include_execution_data)),
        ),
        ("Log destination", f(|d| d.log_groups.join(", "))),
        ("Encryption", f(encryption)),
        ("Revision ID", f(|d| d.revision_id.clone())),
    ]
}

/// The AWS owned key, or the customer managed KMS key by its ARN.
fn encryption(d: &StateMachineDetail) -> String {
    let kind = match d.encryption_type.as_str() {
        "AWS_OWNED_KEY" => "AWS owned key".into(),
        "CUSTOMER_MANAGED_KMS_KEY" => "Customer managed key".into(),
        other => words::sentence(other),
    };
    match (kind.as_str(), d.kms_key.as_str()) {
        ("", key) => key.into(),
        (kind, "") => kind.into(),
        (kind, key) => format!("{kind} ({key})"),
    }
}

#[cfg(test)]
mod tests;
