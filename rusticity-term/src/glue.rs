//! Glue › ETL jobs: the AWS Glue jobs of the Region on the shared spec
//! table, then one job with its Details and its Runs and Tags tabs. Enter
//! opens a job; one read fills the page, its runs and tags failing on their
//! own, see `rusticity_core::glue::GlueJobDetail`. No job argument is ever
//! shown, and nothing runs. The list and page behavior is shared, see
//! `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::CyclicEnum,
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    keymap::Action,
    spec_table::{AnyTable, Keys, Spec, Table, Texts},
    ui::{number, palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    glue::{GlueJob, GlueJobDetail, GlueJobRun},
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

/// The Runs columns, without a run's arguments or error text.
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
];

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
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Runs, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Runs", "Tags"];
}

/// The tables of an entered job.
pub struct Tables {
    pub tab: Tab,
    pub(crate) runs: Table<GlueJobRun>,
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
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.runs.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &GlueJobDetail) {
        self.runs.rows.items = d.runs.clone().unwrap_or_default().into();
        let tags = d.tags.as_deref().unwrap_or_default();
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match self.tab {
            Tab::Runs => &self.runs,
            Tab::Tags => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match self.tab {
            Tab::Runs => &mut self.runs,
            Tab::Tags => &mut self.tags,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            Tab::Runs => crate::spec_table::input(&mut self.runs, keys, action),
            Tab::Tags => crate::spec_table::input(&mut self.tags, keys, action),
        }
    }

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn tabs(&self) -> (&'static [&'static str], usize) {
        (Tab::NAMES, self.tab as usize)
    }

    fn section_error<'a>(&self, d: &'a GlueJobDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Runs => d.runs.as_ref().err(),
            Tab::Tags => d.tags.as_ref().err(),
        };
        error.map(String::as_str)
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
        ("Created", f(|d| d.job.created.clone())),
        ("Last modified", f(|d| d.job.modified.clone())),
    ]
}

#[cfg(test)]
mod tests;
