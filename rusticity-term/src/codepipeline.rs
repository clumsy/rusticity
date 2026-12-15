//! CodePipeline › Pipelines: the pipelines of the Region on the shared
//! spec table, then one pipeline with its Details and its Stages,
//! Executions, Triggers, Variables, Settings and Tags tabs. Enter opens a pipeline; one read fills the
//! page, the stage state, executions and tags failing on their own, see
//! `rusticity_core::codepipeline::PipelineDetail`. Nothing is ever started,
//! stopped or approved. The list and page behavior is shared, see
//! `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    codebuild::{section, Setting, SETTING_COLUMNS},
    common::CyclicEnum,
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    spec_table::{Keys, Spec, Table, Texts},
    ui::words,
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    codepipeline::{
        PipelineAction, PipelineDetail, PipelineExecution, PipelineTrigger, PipelineVariable,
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

/// The tables of an entered pipeline.
pub struct Tables {
    pub tab: Tab,
    pub(crate) actions: Table<PipelineAction>,
    pub(crate) executions: Table<PipelineExecution>,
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
            // In declaration order.
            triggers: Table::new(TRIGGER_COLUMNS).sorting("Source action", |_| String::new()),
            variables: Table::new(VARIABLE_COLUMNS).sorting("Name", |_| String::new()),
            settings: Table::new(SETTING_COLUMNS).sorting("Section", |_| String::new()),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.actions.clear();
        self.executions.clear();
        self.triggers.clear();
        self.variables.clear();
        self.settings.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &PipelineDetail) {
        self.actions.rows.items = d.actions.clone().unwrap_or_default().into();
        self.executions.rows.items = d.executions.clone().unwrap_or_default().into();
        self.triggers.rows.items = d.triggers.clone().into();
        self.variables.rows.items = d.variables.clone().into();
        self.settings.rows.items = settings(d).into();
        let tags = d.tags.as_deref().unwrap_or_default();
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Stages => actions,
        Tab::Executions => executions,
        Tab::Triggers => triggers,
        Tab::Variables => variables,
        Tab::Settings => settings,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a PipelineDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Stages => d.actions.as_ref().err(),
            Tab::Executions => d.executions.as_ref().err(),
            Tab::Triggers | Tab::Variables | Tab::Settings => None,
            Tab::Tags => d.tags.as_ref().err(),
        };
        error.map(String::as_str)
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

crate::vpc::page::surface!(Tables, scope, handle_action);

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
