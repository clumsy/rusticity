//! CodePipeline › Pipelines: the pipelines of the Region on the shared
//! spec table, then one pipeline with its Details and its Stages,
//! Executions, Triggers, Variables, Settings and Tags tabs. Enter opens a pipeline; one read fills the
//! page, the stage state, executions and tags failing on their own, see
//! `rusticity_core::codepipeline::PipelineDetail`. Enter on an execution
//! opens it: its details, Timeline and Source revisions, from one read with
//! its action runs failing on their own, see
//! `rusticity_core::codepipeline::ExecutionDetail`. Nothing is ever started,
//! stopped, retried or approved. The list and page behavior is shared, see
//! `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    common::CyclicEnum,
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{frame_detail, fresh, summary, tab_table},
        DetailRead, TagRow, TAG_COLUMNS,
    },
    keymap::{Action, Mode},
    more::{self, More},
    spec_table::{Keys, Spec, Table, Texts},
    ui::{
        settings::{section, Setting},
        words,
    },
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    codepipeline::{
        ActionRun, ExecutionDetail, ExecutionRevision, PipelineAction, PipelineDetail,
        PipelineExecution, PipelineTrigger, PipelineVariable,
    },
    AwsConfig, CodePipelineClient, Pipeline,
};

/// The console columns the list reads, then the ARN.
pub(crate) const COLUMNS: Spec<Pipeline> = &[
    ("Name", |p| p.name.clone()),
    ("Type", |p| p.pipeline_type.clone()),
    ("Execution mode", |p| words::sentence(&p.execution_mode)),
    ("Version", |p| crate::ui::number::count(p.version)),
    ("Created", |p| p.created.clone()),
    ("Last updated", |p| p.updated.clone()),
    ("ARN", |p| p.arn.clone()),
];

/// The columns shown until Preferences changes them.
const SHOWN: &[&str] = &["Name", "Type", "Execution mode", "Created", "Last updated"];

/// The Stages columns: one row per action, in stage and run order, then
/// the ones in Preferences.
pub(crate) const ACTION_COLUMNS: Spec<PipelineAction> = &[
    ("Stage", |a| a.stage.clone()),
    ("Stage status", |a| status(&a.stage_status)),
    ("Action", |a| a.name.clone()),
    ("Status", |a| status(&a.status)),
    ("Category", |a| a.category.clone()),
    ("Provider", |a| a.provider.clone()),
    ("Run order", |a| crate::ui::number::count(a.run_order)),
    ("Last status change", |a| a.last_change.clone()),
    ("Summary", |a| a.summary.clone()),
    ("Owner", |a| owner(&a.owner)),
    ("Action execution ID", |a| a.execution_id.clone()),
    ("Percent complete", |a| {
        a.percent_complete
            .map(|p| format!("{p}%"))
            .unwrap_or_default()
    }),
    ("Error details", |a| a.error.clone()),
    ("External execution URL", |a| a.external_url.clone()),
    ("Current revision", |a| a.current_revision.clone()),
    ("Revision URL", |a| a.revision_url.clone()),
    ("Input artifacts", |a| a.input_artifacts.join(", ")),
    ("Output artifacts", |a| a.output_artifacts.join(", ")),
    ("Variable namespace", |a| a.namespace.clone()),
    ("Region", |a| a.region.clone()),
    ("Role ARN", |a| a.role_arn.clone()),
    ("Timeout", |a| {
        crate::ui::number::unit(a.timeout_minutes, "minutes")
    }),
    ("Inbound transition", |a| {
        crate::ui::flag::enabled(a.inbound_transition)
    }),
    ("Entry conditions", |a| status(&a.before_entry)),
    ("Success conditions", |a| status(&a.on_success)),
    ("Failure conditions", |a| status(&a.on_failure)),
];

/// The Stages columns shown until Preferences changes them.
const ACTIONS_SHOWN: &[&str] = &[
    "Stage",
    "Stage status",
    "Action",
    "Status",
    "Category",
    "Provider",
    "Run order",
    "Last status change",
    "Summary",
];

/// `ThirdParty` as `Third party`.
fn owner(raw: &str) -> String {
    match raw {
        "AWS" => "AWS".into(),
        other => words::camel(other),
    }
}

/// The Executions columns, then the ones in Preferences.
pub(crate) const EXECUTION_COLUMNS: Spec<PipelineExecution> = &[
    ("Execution ID", |e| e.id.clone()),
    ("Status", |e| status(&e.status)),
    ("Source revisions", |e| e.source_revisions.clone()),
    ("Trigger", |e| e.trigger.clone()),
    ("Started", |e| e.started.clone()),
    ("Duration", |e| crate::ui::duration::seconds(e.duration)),
    ("Last updated", |e| e.updated.clone()),
    ("Status summary", |e| e.status_summary.clone()),
    ("Trigger detail", |e| e.trigger_detail.clone()),
    ("Execution mode", |e| words::sentence(&e.execution_mode)),
    ("Execution type", |e| words::sentence(&e.execution_type)),
    ("Rollback target", |e| e.rollback_target.clone()),
    ("Stop reason", |e| e.stop_reason.clone()),
];

/// The Executions columns shown until Preferences changes them.
const EXECUTIONS_SHOWN: &[&str] = &[
    "Execution ID",
    "Status",
    "Source revisions",
    "Trigger",
    "Started",
    "Duration",
    "Last updated",
    "Status summary",
];

/// The Triggers columns: one row per push or pull request filter.
pub(crate) const TRIGGER_COLUMNS: Spec<PipelineTrigger> = &[
    ("Source action", |t| t.source_action.clone()),
    ("Event type", |t| words::camel(&t.event)),
    ("Pull request events", |t| {
        t.pull_request_events
            .iter()
            .map(|e| words::sentence(e))
            .collect::<Vec<_>>()
            .join(", ")
    }),
    ("Branches: include", |t| t.branches_include.join(", ")),
    ("Branches: exclude", |t| t.branches_exclude.join(", ")),
    ("Tags: include", |t| t.tags_include.join(", ")),
    ("Tags: exclude", |t| t.tags_exclude.join(", ")),
    ("File paths: include", |t| t.file_paths_include.join(", ")),
    ("File paths: exclude", |t| t.file_paths_exclude.join(", ")),
    ("Provider", |t| t.provider.clone()),
];

/// The Variables columns.
pub(crate) const VARIABLE_COLUMNS: Spec<PipelineVariable> = &[
    ("Name", |v| v.name.clone()),
    ("Default value", |v| v.default.clone()),
    ("Description", |v| v.description.clone()),
];

/// The Settings tab: General, then the artifact store of each Region.
fn settings(d: &PipelineDetail) -> Vec<Setting> {
    let p = &d.pipeline;
    let mut rows = section(
        "General",
        vec![
            ("Pipeline name", p.name.clone()),
            ("Pipeline ARN", p.arn.clone()),
            ("Pipeline type", p.pipeline_type.clone()),
            ("Execution mode", words::sentence(&p.execution_mode)),
            ("Version", crate::ui::number::count(p.version)),
            ("Service role ARN", d.role_arn.clone()),
            ("Created", p.created.clone()),
            ("Last updated", p.updated.clone()),
            ("Polling disabled at", d.polling_disabled.clone()),
        ],
    );
    for store in &d.artifact_stores {
        let key = if store.key.is_empty() {
            "Default AWS managed key".to_string()
        } else {
            store.key.clone()
        };
        let mut fields = Vec::new();
        if !store.region.is_empty() {
            fields.push(("Region", store.region.clone()));
        }
        fields.push(("Artifact store", "Amazon S3".to_string()));
        fields.push(("Location", store.location.clone()));
        fields.push(("Encryption key", key));
        rows.extend(section("Artifact store", fields));
    }
    rows
}

/// `InProgress` as `In progress`.
fn status(raw: &str) -> String {
    let mut spaced = String::new();
    for (i, c) in raw.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            spaced.push(' ');
            spaced.extend(c.to_lowercase());
        } else {
            spaced.push(c);
        }
    }
    spaced
}

/// Succeeded green; running yellow; failed red.
pub(crate) const STATES: crate::ui::palette::Palette = crate::ui::palette::Palette {
    good: &["Succeeded"],
    busy: &["In progress", "Stopping"],
    bad: &["Failed", "Abandoned"],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stages,
    Executions,
    Triggers,
    Variables,
    Settings,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Stages,
        Self::Executions,
        Self::Triggers,
        Self::Variables,
        Self::Settings,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Stages",
        "Executions",
        "Triggers",
        "Variables",
        "Settings",
        "Tags",
    ];
}

/// The Timeline columns of an execution: one row per action run.
pub(crate) const RUN_COLUMNS: Spec<ActionRun> = &[
    ("Stage", |r| r.stage.clone()),
    ("Action", |r| r.action.clone()),
    ("Status", |r| status(&r.status)),
    ("Started", |r| r.started.clone()),
    ("Duration", |r| crate::ui::duration::seconds(r.duration)),
    ("Summary", |r| r.summary.clone()),
    ("Provider", |r| r.provider.clone()),
    ("Last updated", |r| r.updated.clone()),
    ("Error details", |r| r.error.clone()),
    ("External execution URL", |r| r.external_url.clone()),
    ("Action execution ID", |r| r.id.clone()),
    ("Input artifacts", |r| r.input_artifacts.join(", ")),
    ("Output artifacts", |r| r.output_artifacts.join(", ")),
    ("Variable namespace", |r| r.namespace.clone()),
    ("Region", |r| r.region.clone()),
    ("Role ARN", |r| r.role_arn.clone()),
    ("Updated by", |r| r.updated_by.clone()),
];

/// The Timeline columns shown until Preferences changes them.
const RUNS_SHOWN: &[&str] = &[
    "Stage", "Action", "Status", "Started", "Duration", "Summary",
];

/// The Source revisions columns of an execution.
pub(crate) const REVISION_COLUMNS: Spec<ExecutionRevision> = &[
    ("Artifact", |r| r.artifact.clone()),
    ("Revision ID", |r| r.revision_id.clone()),
    ("Summary", |r| r.summary.clone()),
    ("Created", |r| r.created.clone()),
    ("Revision URL", |r| r.url.clone()),
];

/// The tabs of an execution.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExecutionTab {
    #[default]
    Timeline,
    Revisions,
}

impl CyclicEnum for ExecutionTab {
    const ALL: &'static [Self] = &[Self::Timeline, Self::Revisions];
}

impl ExecutionTab {
    const NAMES: &'static [&'static str] = &["Timeline", "Source revisions"];
}

/// The entered execution of the entered pipeline: its own read and tables.
pub struct ExecutionView {
    pub id: String,
    pub(crate) read: DetailRead<ExecutionDetail>,
    pub tab: ExecutionTab,
    pub(crate) runs: Table<ActionRun>,
    pub(crate) revisions: Table<ExecutionRevision>,
}

impl ExecutionView {
    fn new(id: String, scope: ReadScope) -> Self {
        Self {
            id,
            read: DetailRead::requested(scope),
            tab: ExecutionTab::default(),
            // In the order they started.
            runs: Table::new(RUN_COLUMNS)
                .sorting("Stage", |_| String::new())
                .sorting("Duration", |r| crate::ui::duration::sort_key(r.duration))
                .showing(RUNS_SHOWN),
            revisions: Table::new(REVISION_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.runs.clear();
        self.revisions.clear();
    }

    fn fill(&mut self) {
        let Some(d) = self.read.detail() else {
            return;
        };
        self.runs.rows.items = d.actions.clone().unwrap_or_default().into();
        self.revisions.rows.items = d.revisions.clone().into();
    }

    fn table(&self) -> &dyn crate::spec_table::AnyTable {
        match self.tab {
            ExecutionTab::Timeline => &self.runs,
            ExecutionTab::Revisions => &self.revisions,
        }
    }

    fn table_mut(&mut self) -> &mut dyn crate::spec_table::AnyTable {
        match self.tab {
            ExecutionTab::Timeline => &mut self.runs,
            ExecutionTab::Revisions => &mut self.revisions,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        use crate::spec_table::input;
        match self.tab {
            ExecutionTab::Timeline => input(&mut self.runs, keys, action),
            ExecutionTab::Revisions => input(&mut self.revisions, keys, action),
        }
    }
}

/// The tables of an entered pipeline.
pub struct Tables {
    pub tab: Tab,
    /// The execution entered from Executions.
    pub execution: Option<ExecutionView>,
    pub(crate) actions: Table<PipelineAction>,
    pub(crate) executions: Table<PipelineExecution>,
    executions_more: More<PipelineExecution>,
    pub(crate) triggers: Table<PipelineTrigger>,
    pub(crate) variables: Table<PipelineVariable>,
    pub(crate) settings: Table<Setting>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered pipeline.
pub type View = page::View<Tables>;
/// Embedded at `app.codepipeline_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Pipeline;
    type Detail = PipelineDetail;

    const SERVICE: Service = Service::CodePipelinePipelines;
    const ROOT: &'static str = "CodePipeline";
    const LIST_KEY: &'static str = "inventory:codepipeline-pipelines";
    const READ_PREFIX: &'static str = "codepipeline";
    const KIND: &'static str = "pipeline";
    const TITLE: &'static str = "Pipelines";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Pipelines",
        placeholder: "Search pipelines",
        no_items: "No pipelines in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::Pipeline);
    const LIST_READ: &'static str = "CodePipeline pipelines read";
    const PAGE_READ: &'static str = "CodePipeline pipeline read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Pipeline>) -> String {
        let path = match entered {
            Some(p) => format!(
                "/codesuite/codepipeline/pipelines/{}/view",
                component(&p.name)
            ),
            None => "/codesuite/codepipeline/pipelines".into(),
        };
        ConsoleUrl::regional(region, &path)
            .query("region", region)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.codepipeline_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.codepipeline_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, codepipeline_state, selected)
    }

    fn list_table() -> Table<Pipeline> {
        list::table(COLUMNS, SHOWN, "Name")
            // Version 10 comes after 9.
            .sorting("Version", |p| crate::ui::number::sort_key(p.version))
    }

    fn id(row: &Pipeline) -> &str {
        &row.name
    }

    fn arn(row: &Pipeline) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Pipeline>> {
        CodePipelineClient::new(config).list_pipelines().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Pipeline,
    ) -> impl std::future::Future<Output = anyhow::Result<PipelineDetail>> + Send + 'static {
        let name = row.name.clone();
        async move {
            CodePipelineClient::new(config)
                .pipeline_details(&name)
                .await
        }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            execution: None,
            // In stage and run order, as the console draws the pipeline.
            actions: Table::new(ACTION_COLUMNS)
                .sorting("Stage", |a| {
                    format!("{:05} {:05}", a.stage_order, a.run_order.unwrap_or(0))
                })
                .showing(ACTIONS_SHOWN),
            // Newest first.
            executions: Table::new(EXECUTION_COLUMNS)
                .sorted_by(crate::sort::SortOrder::new(
                    "Started",
                    crate::common::SortDirection::Desc,
                ))
                .sorting("Duration", |e| crate::ui::duration::sort_key(e.duration))
                .showing(EXECUTIONS_SHOWN),
            executions_more: More::default(),
            // In declaration order.
            triggers: Table::new(TRIGGER_COLUMNS).sorting("Source action", |_| String::new()),
            variables: Table::new(VARIABLE_COLUMNS).sorting("Name", |_| String::new()),
            settings: crate::ui::settings::table(),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.actions.clear();
        self.executions.clear();
        self.executions_more = More::default();
        self.triggers.clear();
        self.variables.clear();
        self.settings.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &PipelineDetail) {
        for tab in 0..Tab::ALL.len() {
            self.fill_tab(d, tab);
        }
    }

    /// Only the tab that landed, so the executions loaded with more stay.
    fn fill_tab(&mut self, d: &PipelineDetail, tab: usize) {
        match Tab::ALL.get(tab) {
            Some(Tab::Stages) => {
                self.actions.rows.items = d.actions.clone().unwrap_or_default().into()
            }
            Some(Tab::Executions) => {
                self.executions.rows.items = page::lazy_rows(&d.executions).into();
                self.executions.rows.next_token = d.executions_next.clone();
            }
            Some(Tab::Triggers) => self.triggers.rows.items = d.triggers.clone().into(),
            Some(Tab::Variables) => self.variables.rows.items = d.variables.clone().into(),
            Some(Tab::Settings) => crate::ui::settings::fill(&mut self.settings, settings(d)),
            Some(Tab::Tags) => {
                self.tags.rows.items = crate::elb::tag_rows(&page::lazy_rows(&d.tags)).into()
            }
            None => {}
        }
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Stages => actions,
        Tab::Executions => executions,
        Tab::Triggers => triggers,
        Tab::Variables => variables,
        Tab::Settings => settings,
        Tab::Tags => tags,
    });

    fn more_key(&mut self, mode: Mode, action: &Action, scope: ReadScope) -> bool {
        self.tab == Tab::Executions
            && more::key(
                mode,
                action,
                &mut self.executions_more,
                &self.executions,
                scope,
            )
    }

    fn read_more<'a>(
        &'a mut self,
        config: AwsConfig,
        source: &'a Pipeline,
        scope: &'a ReadScope,
    ) -> impl std::future::Future<Output = more::Polled> + Send + 'a {
        let name = source.name.clone();
        self.executions_more.poll(
            &mut self.executions,
            scope,
            "CodePipeline executions",
            |token| async move {
                let client = CodePipelineClient::new(config);
                client.executions_page(&name, Some(token)).await
            },
        )
    }

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a PipelineDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Stages => d.actions.as_ref().err(),
            Tab::Executions => page::lazy_error(&d.executions),
            Tab::Triggers | Tab::Variables | Tab::Settings => None,
            Tab::Tags => page::lazy_error(&d.tags),
        };
        error.map(String::as_str)
    }

    /// Executions and Tags each read the first time they are shown; the other tabs come with the pipeline.
    fn read_tab(
        config: &AwsConfig,
        row: &Pipeline,
        d: &PipelineDetail,
        tab: usize,
    ) -> Option<page::TabRead<PipelineDetail>> {
        let c = CodePipelineClient::new(config.clone());
        let id = row.name.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Executions if d.executions.is_none() => page::tab_read(
                async move { c.executions_page(&id, None).await },
                PipelineDetail::set_executions,
            ),
            Tab::Tags if d.tags.is_none() => {
                let arn = d.pipeline.arn.clone();
                page::tab_read(async move { c.tags(&arn).await }, |d, rows| {
                    d.tags = Some(rows)
                })
            }
            _ => return None,
        })
    }

    fn list_style(text: &str) -> Style {
        STATES.style(text)
    }

    fn fields(
        source: &Pipeline,
        detail: Option<&PipelineDetail>,
        status: ReadStatus,
    ) -> Vec<(&'static str, String)> {
        fields(source, detail, status)
    }

    fn render(
        &self,
        frame: &mut Frame,
        app: &App,
        status: ReadStatus,
        error: Option<&str>,
        section: Option<&str>,
        area: Rect,
    ) {
        match self.tab {
            Tab::Stages => {
                let texts = Texts {
                    title: "Stages",
                    placeholder: "Filter actions",
                    no_items: "This pipeline has no actions.",
                };
                let table = &self.actions;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Executions => {
                let texts = Texts {
                    title: "Latest executions",
                    placeholder: "Filter executions",
                    no_items: "This pipeline has not run yet.",
                };
                let table = &self.executions;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Triggers => {
                let texts = Texts {
                    title: "Triggers",
                    placeholder: "Filter triggers",
                    no_items: "No trigger filters: every change to a source starts the pipeline.",
                };
                let table = &self.triggers;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Variables => {
                let texts = Texts {
                    title: "Variables",
                    placeholder: "Filter variables",
                    no_items: "This pipeline declares no variables.",
                };
                let table = &self.variables;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Settings => {
                let texts = Texts {
                    title: "Settings",
                    placeholder: "Filter settings",
                    no_items: "No settings.",
                };
                let table = &self.settings;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this pipeline.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

/// Tests: the read scope of the list.
#[cfg(test)]
pub(crate) fn scope(app: &App) -> ReadScope {
    page::scope::<Tables>(app)
}

pub fn active(app: &App) -> bool {
    page::active::<Tables>(app)
}

/// True on an entered pipeline or execution.
pub(crate) fn detail_active(app: &App) -> bool {
    page::detail_active::<Tables>(app)
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    page::request::<Tables>(app)
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    page::mark_loaded::<Tables>(app)
}

/// Tests: the ARN `y` copies, the entered page, else the selected row.
#[cfg(test)]
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    page::selected_arn::<Tables>(app)
}

/// The entered execution.
fn execution_of(app: &App) -> Option<&ExecutionView> {
    app.codepipeline_state.view.as_ref()?.execution.as_ref()
}

fn execution_of_mut(app: &mut App) -> Option<&mut ExecutionView> {
    app.codepipeline_state.view.as_mut()?.execution.as_mut()
}

fn execution_scope(app: &App) -> Option<ReadScope> {
    let id = &execution_of(app)?.id;
    let name = &app.codepipeline_state.view.as_ref()?.source.name;
    let key = format!("codepipeline:execution:{name}:{id}");
    Some(ReadScope::from_app(app, key))
}

/// Enter on Executions: the highlighted execution.
fn open_execution(app: &mut App) -> bool {
    let Some(view) = app.codepipeline_state.view.as_ref() else {
        return false;
    };
    let rows = view.executions.filtered();
    let selected = view.executions.rows.selected;
    let Some(id) = rows.get(selected).map(|e| e.id.clone()) else {
        return true;
    };
    if id.is_empty() {
        return true;
    }
    let key = format!("codepipeline:execution:{}:{id}", view.source.name);
    let scope = ReadScope::from_app(app, key);
    if let Some(view) = app.codepipeline_state.view.as_mut() {
        view.execution = Some(ExecutionView::new(id, scope));
    }
    app.update_current_tab_breadcrumb();
    true
}

fn close_execution(app: &mut App) {
    if let Some(view) = app.codepipeline_state.view.as_mut() {
        view.execution = None;
    }
    app.update_current_tab_breadcrumb();
}

fn refresh_execution(app: &mut App) {
    let Some(scope) = execution_scope(app) else {
        return;
    };
    let execution = execution_of_mut(app).unwrap();
    if execution.read.matches_scope(&scope) {
        execution.clear();
        execution.read.request(scope);
    } else {
        close_execution(app);
    }
}

/// The keys of the entered execution: Esc back to the pipeline, `r` reads
/// it again and Tab moves between its tabs.
fn execution_action(app: &mut App, action: &Action) -> bool {
    if app.mode == Mode::ErrorModal {
        if crate::elb::retry_from_error(app, action) {
            refresh_execution(app);
            return true;
        }
        return false;
    }
    if app.mode == Mode::Normal {
        match action {
            Action::Refresh => {
                refresh_execution(app);
                return true;
            }
            Action::GoBack => {
                let execution = execution_of_mut(app).unwrap();
                if execution.read.is_busy() {
                    execution.read.cancel();
                    execution.clear();
                } else {
                    close_execution(app);
                }
                return true;
            }
            _ if crate::elb::global(action) => return false,
            Action::NextDetailTab | Action::PrevDetailTab => {
                let execution = execution_of_mut(app).unwrap();
                execution.tab = execution.tab.step(*action == Action::NextDetailTab);
                return true;
            }
            Action::Yank => {
                let arn = app
                    .codepipeline_state
                    .view
                    .as_ref()
                    .map(|v| v.source.arn.clone())
                    .unwrap_or_default();
                if !arn.is_empty() {
                    app.clipboard.request_text(&arn);
                }
                return true;
            }
            Action::OpenColumnSelector => return false,
            _ => {}
        }
    }
    let (state, keys) = keys!(app, codepipeline_state, None);
    let execution = state
        .view
        .as_mut()
        .and_then(|v| v.execution.as_mut())
        .unwrap();
    execution.input(keys, action)
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) {
        return false;
    }
    let keyed = matches!(
        app.mode,
        Mode::Normal | Mode::FilterInput | Mode::ErrorModal
    );
    if keyed && execution_of(app).is_some() {
        return execution_action(app, action);
    }
    let on_executions = app
        .codepipeline_state
        .view
        .as_ref()
        .is_some_and(|v| v.tab == Tab::Executions);
    if app.mode == Mode::Normal && *action == Action::Select && on_executions {
        return open_execution(app);
    }
    page::handle_action::<Tables>(app, action)
}

/// Drive the read of the level on screen; called for the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    let changed = Box::pin(page::poll::<Tables>(app)).await;
    let Some(scope) = execution_scope(app) else {
        return changed;
    };
    let config = app.aws.config.clone();
    let name = app
        .codepipeline_state
        .view
        .as_ref()
        .map(|v| v.source.name.clone())
        .unwrap_or_default();
    let execution = execution_of_mut(app).unwrap();
    if !execution.read.matches_scope(&scope) {
        // AWS context or owner moved: drop the execution with no late repaint.
        close_execution(app);
        return true;
    }
    let id = execution.id.clone();
    // Boxed: an SDK read future can take tens of KiB.
    let read = Box::pin(async move {
        CodePipelineClient::new(config)
            .execution_details(&name, &id)
            .await
    });
    let (moved, arrived) = execution
        .read
        .drive(
            &scope,
            "CodePipeline execution read failed",
            || async move { read.await.map(Box::new).map_err(|e| format!("{e:#}")) },
        )
        .await;
    if arrived {
        execution.clear();
        execution.fill();
    }
    changed | moved
}

pub fn breadcrumb(app: &App) -> Vec<String> {
    let mut parts = page::breadcrumb::<Tables>(app);
    if let Some(execution) = execution_of(app) {
        parts.push(execution.id.clone());
    }
    parts
}

/// The console page of the level on screen.
pub fn console_url(app: &App) -> String {
    let region = &app.aws.config.region;
    let view = app.codepipeline_state.view.as_ref();
    let (Some(view), Some(execution)) = (view, execution_of(app)) else {
        return page::console_url::<Tables>(app);
    };
    let path = format!(
        "/codesuite/codepipeline/pipelines/{}/executions/{}/timeline",
        component(&view.source.name),
        component(&execution.id)
    );
    ConsoleUrl::regional(region, &path)
        .query("region", region)
        .finish()
}

/// The table on screen, for preferences and sort.
pub(crate) fn table(app: &App) -> &dyn crate::spec_table::AnyTable {
    match execution_of(app) {
        Some(execution) => execution.table(),
        None => page::table::<Tables>(app),
    }
}

pub(crate) fn table_mut(app: &mut App) -> &mut dyn crate::spec_table::AnyTable {
    if execution_of(app).is_some() {
        return execution_of_mut(app).unwrap().table_mut();
    }
    page::table_mut::<Tables>(app)
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    match execution_of(app) {
        Some(execution) => render_execution(frame, app, execution, area),
        None => page::render::<Tables>(frame, app, area),
    }
}

/// The execution: its details pane, the tab ribbon, then the table of its
/// tab.
fn render_execution(frame: &mut Frame, app: &App, execution: &ExecutionView, area: Rect) {
    let status = execution.read.status();
    let header = summary("Execution details", execution_fields(execution, status));
    let tabs: Vec<(&str, usize)> = ExecutionTab::NAMES
        .iter()
        .enumerate()
        .map(|(i, n)| (*n, i))
        .collect();
    let body = frame_detail(frame, header, &tabs, execution.tab as usize, area);
    let error = execution.read.error();
    match execution.tab {
        ExecutionTab::Timeline => {
            let texts = Texts {
                title: "Timeline",
                placeholder: "Filter action runs",
                no_items: "No action has run in this execution yet.",
            };
            let section = execution
                .read
                .detail()
                .and_then(|d| d.actions.as_ref().err())
                .map(String::as_str);
            let table = &execution.runs;
            tab_table(frame, app, table, texts, status, error, section, body)
        }
        ExecutionTab::Revisions => {
            let texts = Texts {
                title: "Source revisions",
                placeholder: "Filter revisions",
                no_items: "This execution ran no source revision.",
            };
            let table = &execution.revisions;
            tab_table(frame, app, table, texts, status, error, None, body)
        }
    }
}

/// The execution details pane. The ID comes from the entered row; every
/// other field only from the fresh read.
pub(crate) fn execution_fields(
    execution: &ExecutionView,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let detail = execution.read.detail();
    let f = |read: fn(&ExecutionDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Execution ID", value(&execution.id)),
        ("Status", f(|d| self::status(&d.status))),
        ("Status summary", f(|d| d.status_summary.clone())),
        ("Trigger", f(|d| d.trigger.clone())),
        ("Trigger detail", f(|d| d.trigger_detail.clone())),
        ("Execution mode", f(|d| words::sentence(&d.execution_mode))),
        ("Execution type", f(|d| words::sentence(&d.execution_type))),
        ("Rollback target", f(|d| d.rollback_target.clone())),
        (
            "Pipeline version",
            f(|d| crate::ui::number::count(d.pipeline_version)),
        ),
    ]
}

/// The Details pane. The name comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &Pipeline,
    detail: Option<&PipelineDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&PipelineDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Name", value(&source.name)),
        ("ARN", f(|d| d.pipeline.arn.clone())),
        ("Type", f(|d| d.pipeline.pipeline_type.clone())),
        (
            "Execution mode",
            f(|d| words::sentence(&d.pipeline.execution_mode)),
        ),
        (
            "Version",
            f(|d| {
                d.pipeline
                    .version
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            }),
        ),
        ("Stages", f(|d| d.stages.to_string())),
        ("Service role", f(|d| d.role_arn.clone())),
        ("Artifact store", f(|d| d.artifact_bucket.clone())),
        ("Artifact encryption key", f(|d| d.artifact_key.clone())),
        ("Created", f(|d| d.pipeline.created.clone())),
        ("Last updated", f(|d| d.pipeline.updated.clone())),
        ("Polling disabled at", f(|d| d.polling_disabled.clone())),
    ]
}

#[cfg(test)]
mod tests;
