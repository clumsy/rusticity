//! Glue › ETL jobs: the AWS Glue jobs of the Region on the shared spec
//! table, then one job with its Details and its Runs, Schedules and Tags tabs. Enter
//! opens a job; one read fills the page, its runs and tags failing on their
//! own, see `rusticity_core::glue::GlueJobDetail`. Of the job's arguments only
//! the console settings are shown, and nothing runs. The list and page behavior is shared, see
//! `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    common::CyclicEnum,
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    keymap::{Action, Mode},
    more::{self, More},
    spec_table::{Keys, Spec, Table, Texts},
    ui::{flag, number, palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    glue::{GlueJob, GlueJobDetail, GlueJobRun, GlueTrigger},
    AwsConfig, GlueClient,
};

/// The console columns the list reads, then more from the job.
pub(crate) const COLUMNS: Spec<GlueJob> = &[
    ("Job name", |j| j.name.clone()),
    ("Type", |j| kind(&j.command)),
    ("Last modified", |j| j.modified.clone()),
    ("Glue version", |j| j.glue_version.clone()),
    ("Worker type", |j| j.worker_type.clone()),
    ("Workers", |j| number::count(j.workers)),
    ("Job mode", |j| words::sentence(&j.job_mode)),
    ("Created", |j| j.created.clone()),
    ("ARN", |j| j.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Job name",
    "Type",
    "Last modified",
    "Glue version",
    "Worker type",
];

/// The Runs columns, without a run's arguments.
pub(crate) const RUN_COLUMNS: Spec<GlueJobRun> = &[
    ("Start time", |r| r.started.clone()),
    ("Run ID", |r| r.id.clone()),
    ("Run status", |r| words::sentence(&r.state)),
    ("Attempt", |r| r.attempt.to_string()),
    ("Trigger", |r| r.trigger.clone()),
    ("End time", |r| r.completed.clone()),
    ("Execution time", |r| {
        crate::ui::duration::seconds(Some(i64::from(r.execution_time)))
    }),
    ("Worker type", |r| r.worker_type.clone()),
    ("Workers", |r| number::count(r.workers)),
    ("Glue version", |r| r.glue_version.clone()),
    ("Execution class", |r| words::sentence(&r.execution_class)),
    ("Timeout", |r| number::unit(r.timeout, "minutes")),
    ("Max capacity", |r| number::unit(r.max_capacity, "DPUs")),
    ("DPU hours", |r| dpu_hours(r.dpu_seconds)),
    ("Security configuration", |r| {
        r.security_configuration.clone()
    }),
    ("Error message", |r| r.error.clone()),
    ("State detail", |r| r.state_detail.clone()),
    ("Previous run ID", |r| r.previous_run_id.clone()),
    ("Last modified", |r| r.modified.clone()),
    ("Log group name", |r| r.log_group.clone()),
];

/// The Schedules columns: the triggers that start the job.
pub(crate) const TRIGGER_COLUMNS: Spec<GlueTrigger> = &[
    ("Name", |t| t.name.clone()),
    ("Trigger type", |t| words::sentence(&t.kind)),
    ("Status", |t| words::sentence(&t.state)),
    ("Schedule", |t| t.schedule.clone()),
    ("Description", |t| t.description.clone()),
    ("Workflow", |t| t.workflow.clone()),
];

/// DPU-seconds as DPU hours, as the console shows them.
fn dpu_hours(seconds: Option<f64>) -> String {
    number::count(seconds.map(|s| format!("{:.2}", s / 3600.0)))
}

/// Succeeded green; under way yellow; failed red.
pub(crate) const STATES: Palette = Palette {
    good: &["Succeeded"],
    busy: &["Starting", "Running", "Stopping", "Waiting"],
    bad: &["Failed", "Timeout", "Error", "Expired"],
};

/// The console name of a job type.
fn kind(command: &str) -> String {
    match command {
        "glueetl" => "Spark".into(),
        "gluestreaming" => "Spark Streaming".into(),
        "pythonshell" => "Python shell".into(),
        "glueray" => "Ray".into(),
        other => other.into(),
    }
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Runs,
    Schedules,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Runs, Self::Schedules, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Runs", "Schedules", "Tags"];
}

/// The tables of an entered job.
pub struct Tables {
    pub tab: Tab,
    pub(crate) runs: Table<GlueJobRun>,
    runs_more: More<GlueJobRun>,
    pub(crate) triggers: Table<GlueTrigger>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered job.
pub type View = page::View<Tables>;
/// Embedded at `app.glue_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = GlueJob;
    type Detail = GlueJobDetail;

    const SERVICE: Service = Service::GlueJobs;
    const ROOT: &'static str = "Glue";
    const LIST_KEY: &'static str = "inventory:glue-jobs";
    const READ_PREFIX: &'static str = "glue";
    const KIND: &'static str = "job";
    const TITLE: &'static str = "ETL jobs";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Jobs",
        placeholder: "Search jobs",
        no_items: "No Glue jobs in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::GlueJob);
    const LIST_READ: &'static str = "Glue jobs read";
    const PAGE_READ: &'static str = "Glue job read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&GlueJob>) -> String {
        let route = match entered {
            Some(j) => format!("/editor/job/{}/details", component(&j.name)),
            None => "/jobs".into(),
        };
        ConsoleUrl::regional(region, "/gluestudio/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.glue_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.glue_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, glue_state, selected)
    }

    fn list_table() -> Table<GlueJob> {
        list::table(COLUMNS, SHOWN, "Job name")
    }

    fn id(row: &GlueJob) -> &str {
        &row.name
    }

    fn arn(row: &GlueJob) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<GlueJob>> {
        GlueClient::new(config).list_jobs().await
    }

    fn read_page(
        config: AwsConfig,
        row: &GlueJob,
    ) -> impl std::future::Future<Output = anyhow::Result<GlueJobDetail>> + Send + 'static {
        let name = row.name.clone();
        async move { GlueClient::new(config).job_details(&name).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            // Latest first, as the console lists them.
            runs: Table::new(RUN_COLUMNS)
                .sorting("Execution time", |r| {
                    crate::ui::duration::sort_key(Some(i64::from(r.execution_time)))
                })
                .sorted_by(crate::sort::SortOrder::new(
                    "Start time",
                    crate::common::SortDirection::Desc,
                )),
            runs_more: More::default(),
            triggers: Table::new(TRIGGER_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.runs.clear();
        self.runs_more = More::default();
        self.triggers.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &GlueJobDetail) {
        for tab in 0..Tab::ALL.len() {
            self.fill_tab(d, tab);
        }
    }

    /// Only the tab that landed, so the runs loaded with more stay.
    fn fill_tab(&mut self, d: &GlueJobDetail, tab: usize) {
        match Tab::ALL.get(tab) {
            Some(Tab::Runs) => {
                self.runs.rows.items = page::lazy_rows(&d.runs).into();
                self.runs.rows.next_token = d.runs_next.clone();
            }
            Some(Tab::Schedules) => self.triggers.rows.items = page::lazy_rows(&d.triggers).into(),
            Some(Tab::Tags) => {
                self.tags.rows.items = crate::elb::tag_rows(&page::lazy_rows(&d.tags)).into()
            }
            None => {}
        }
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Runs => runs,
        Tab::Schedules => triggers,
        Tab::Tags => tags,
    });

    fn more_key(&mut self, mode: Mode, action: &Action, scope: ReadScope) -> bool {
        self.tab == Tab::Runs && more::key(mode, action, &mut self.runs_more, &self.runs, scope)
    }

    fn read_more<'a>(
        &'a mut self,
        config: AwsConfig,
        source: &'a GlueJob,
        scope: &'a ReadScope,
    ) -> impl std::future::Future<Output = more::Polled> + Send + 'a {
        let name = source.name.clone();
        self.runs_more
            .poll(&mut self.runs, scope, "Glue runs", |token| async move {
                GlueClient::new(config).runs_page(&name, Some(token)).await
            })
    }

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a GlueJobDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Runs => page::lazy_error(&d.runs),
            Tab::Schedules => page::lazy_error(&d.triggers),
            Tab::Tags => page::lazy_error(&d.tags),
        };
        error.map(String::as_str)
    }

    /// Each tab reads the first time it is shown.
    fn read_tab(
        config: &AwsConfig,
        row: &GlueJob,
        d: &GlueJobDetail,
        tab: usize,
    ) -> Option<page::TabRead<GlueJobDetail>> {
        let c = GlueClient::new(config.clone());
        let id = row.name.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Runs if d.runs.is_none() => page::tab_read(
                async move { c.runs_page(&id, None).await },
                GlueJobDetail::set_runs,
            ),
            Tab::Schedules if d.triggers.is_none() => {
                page::tab_read(async move { c.triggers(&id).await }, |d, rows| {
                    d.triggers = Some(rows)
                })
            }
            Tab::Tags if d.tags.is_none() => {
                let arn = c.arn(&id);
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
        source: &GlueJob,
        detail: Option<&GlueJobDetail>,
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
            Tab::Runs => {
                let texts = Texts {
                    title: "Runs",
                    placeholder: "Filter runs",
                    no_items: "This job has not run.",
                };
                let table = &self.runs;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Schedules => {
                let texts = Texts {
                    title: "Schedules",
                    placeholder: "Filter schedules",
                    no_items: "No triggers start this job.",
                };
                let table = &self.triggers;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this job.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// `job-bookmark-enable` as `Enable`.
fn bookmark(argument: &str) -> String {
    words::sentence(argument.strip_prefix("job-bookmark-").unwrap_or(argument))
}

/// An argument that is `true` or `false` as `Enabled` or `Disabled`.
fn on(argument: &str) -> String {
    match argument {
        "true" => "Enabled".into(),
        "false" => "Disabled".into(),
        other => other.into(),
    }
}

/// The Details pane. The name comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &GlueJob,
    detail: Option<&GlueJobDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&GlueJobDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Name", value(&source.name)),
        ("Description", f(|d| d.job.description.clone())),
        ("ARN", f(|d| d.job.arn.clone())),
        ("Type", f(|d| kind(&d.job.command))),
        ("Job mode", f(|d| words::sentence(&d.job.job_mode))),
        ("Script location", f(|d| d.job.script_location.clone())),
        ("Language", f(|d| words::sentence(&d.job.settings.language))),
        ("Python version", f(|d| d.job.python_version.clone())),
        ("Glue version", f(|d| d.job.glue_version.clone())),
        ("Worker type", f(|d| d.job.worker_type.clone())),
        ("Number of workers", f(|d| number::count(d.job.workers))),
        (
            "Maximum capacity",
            f(|d| number::unit(d.job.max_capacity, "DPUs")),
        ),
        ("Job timeout", f(|d| number::unit(d.job.timeout, "minutes"))),
        ("Number of retries", f(|d| d.job.max_retries.to_string())),
        ("IAM role", f(|d| d.job.role.clone())),
        (
            "Security configuration",
            f(|d| d.job.security_configuration.clone()),
        ),
        ("Connections", f(|d| d.job.connections.join(", "))),
        (
            "Execution class",
            f(|d| words::sentence(&d.job.execution_class)),
        ),
        ("Job bookmark", f(|d| bookmark(&d.job.settings.bookmark))),
        ("Job run queuing", f(|d| flag::enabled(d.job.queuing))),
        (
            "Maximum concurrency",
            f(|d| number::count(d.job.max_concurrency)),
        ),
        (
            "Delay notification threshold",
            f(|d| number::unit(d.job.notify_delay_after, "minutes")),
        ),
        ("Spark UI", f(|d| on(&d.job.settings.spark_ui))),
        (
            "Spark UI logs path",
            f(|d| d.job.settings.spark_ui_path.clone()),
        ),
        ("Temporary path", f(|d| d.job.settings.temp_dir.clone())),
        (
            "Continuous logging",
            f(|d| on(&d.job.settings.continuous_logging)),
        ),
        ("Log URI", f(|d| d.job.log_uri.clone())),
        (
            "Use Glue Data Catalog as the Hive metastore",
            f(|d| on(&d.job.settings.hive_metastore)),
        ),
        (
            "Python library path",
            f(|d| d.job.settings.py_files.clone()),
        ),
        ("Referenced files path", f(|d| d.job.settings.files.clone())),
        ("Dependent JARs path", f(|d| d.job.settings.jars.clone())),
        (
            "Automatically scale the number of workers",
            f(|d| on(&d.job.settings.auto_scaling)),
        ),
        (
            "Maintenance window",
            f(|d| d.job.maintenance_window.clone()),
        ),
        ("Profile name", f(|d| d.job.profile_name.clone())),
        ("Created", f(|d| d.job.created.clone())),
        ("Last modified", f(|d| d.job.modified.clone())),
    ]
}

#[cfg(test)]
mod tests;
