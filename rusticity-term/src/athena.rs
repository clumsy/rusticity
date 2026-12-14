//! Athena › Workgroups: the Amazon Athena workgroups of the Region on the
//! shared spec table, then one workgroup with its Details and its Recent
//! queries and Tags tabs. Enter opens a workgroup; one read fills the page,
//! its queries and tags failing on their own, see
//! `rusticity_core::athena::WorkgroupDetail`. No query text or result is
//! ever shown, and nothing runs. The list and page behavior is shared, see
//! `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::{format_bytes, CyclicEnum},
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    keymap::Action,
    spec_table::{AnyTable, Keys, Spec, Table, Texts},
    ui::{flag, number, palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    athena::{QueryRun, Workgroup, WorkgroupDetail},
    AthenaClient, AwsConfig,
};

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Workgroup> = &[
    ("Name", |w| w.name.clone()),
    ("State", |w| words::sentence(&w.state)),
    ("Description", |w| w.description.clone()),
    ("Engine version", |w| w.engine_version.clone()),
    ("Creation time", |w| w.created.clone()),
    ("ARN", |w| w.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Name",
    "State",
    "Description",
    "Engine version",
    "Creation time",
];

/// The Recent queries columns, without the query text.
pub(crate) const QUERY_COLUMNS: Spec<QueryRun> = &[
    ("Submitted", |q| q.submitted.clone()),
    ("Execution ID", |q| q.id.clone()),
    ("Status", |q| words::sentence(&q.state)),
    ("Statement type", |q| q.statement_type.clone()),
    ("Database", |q| q.database.clone()),
    ("Run time", |q| run_time(q.run_time_ms)),
    ("Data scanned", |q| {
        q.data_scanned.map(format_bytes).unwrap_or_default()
    }),
];

/// Enabled and Succeeded green; Queued and Running yellow; the rest red.
pub(crate) const STATES: Palette = Palette {
    good: &["Enabled", "Succeeded"],
    busy: &["Queued", "Running"],
    bad: &["Disabled", "Failed", "Cancelled"],
};

/// `1.25 sec` of 1250 ms, as the console writes it.
fn run_time(ms: Option<i64>) -> String {
    ms.map(|ms| format!("{:.2} sec", ms as f64 / 1000.0))
        .unwrap_or_default()
}

/// The console words of an encryption option, `Disabled` when off.
fn encryption(option: &str) -> String {
    match option {
        "" => "Disabled".into(),
        "SSE_S3" => "SSE-S3".into(),
        "SSE_KMS" => "SSE-KMS".into(),
        "CSE_KMS" => "CSE-KMS".into(),
        other => other.into(),
    }
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Queries,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Queries, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Recent queries", "Tags"];
}

/// The tables of an entered workgroup.
pub struct Tables {
    pub tab: Tab,
    pub(crate) queries: Table<QueryRun>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered workgroup.
pub type View = page::View<Tables>;
/// Embedded at `app.athena_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Workgroup;
    type Detail = WorkgroupDetail;

    const SERVICE: Service = Service::AthenaWorkgroups;
    const ROOT: &'static str = "Athena";
    const LIST_KEY: &'static str = "inventory:athena-workgroups";
    const READ_PREFIX: &'static str = "athena";
    const KIND: &'static str = "workgroup";
    const TITLE: &'static str = "Workgroups";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Workgroups",
        placeholder: "Search workgroups",
        no_items: "No Athena workgroups in this Region.",
    };
    const LIST_READ: &'static str = "Athena workgroups read";
    const PAGE_READ: &'static str = "Athena workgroup read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Workgroup>) -> String {
        let route = match entered {
            Some(w) => format!("/workgroups/details/{}", component(&w.name)),
            None => "/workgroups".into(),
        };
        ConsoleUrl::regional(region, "/athena/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.athena_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.athena_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, athena_state, selected)
    }

    fn list_table() -> Table<Workgroup> {
        list::table(COLUMNS, SHOWN, "Name")
    }

    fn id(row: &Workgroup) -> &str {
        &row.name
    }

    fn arn(row: &Workgroup) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Workgroup>> {
        AthenaClient::new(config).list_workgroups().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Workgroup,
    ) -> impl std::future::Future<Output = anyhow::Result<WorkgroupDetail>> + Send + 'static {
        let name = row.name.clone();
        async move { AthenaClient::new(config).workgroup_details(&name).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            // Latest first, as the console lists them.
            queries: Table::new(QUERY_COLUMNS).sorted_by(crate::sort::SortOrder::new(
                "Submitted",
                crate::common::SortDirection::Desc,
            )),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.queries.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &WorkgroupDetail) {
        self.queries.rows.items = d.queries.clone().unwrap_or_default().into();
        let tags = d.tags.as_deref().unwrap_or_default();
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match self.tab {
            Tab::Queries => &self.queries,
            Tab::Tags => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match self.tab {
            Tab::Queries => &mut self.queries,
            Tab::Tags => &mut self.tags,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            Tab::Queries => crate::spec_table::input(&mut self.queries, keys, action),
            Tab::Tags => crate::spec_table::input(&mut self.tags, keys, action),
        }
    }

    fn move_tab(&mut self, forward: bool) {
        self.tab = if forward {
            self.tab.next()
        } else {
            self.tab.prev()
        };
    }

    fn tabs(&self) -> (&'static [&'static str], usize) {
        (Tab::NAMES, self.tab as usize)
    }

    fn section_error<'a>(&self, d: &'a WorkgroupDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Queries => d.queries.as_ref().err(),
            Tab::Tags => d.tags.as_ref().err(),
        };
        error.map(String::as_str)
    }

    fn list_style(text: &str) -> Style {
        STATES.style(text)
    }

    fn fields(
        source: &Workgroup,
        detail: Option<&WorkgroupDetail>,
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
            Tab::Queries => {
                let texts = Texts {
                    title: "Recent queries",
                    placeholder: "Filter queries",
                    no_items: "No queries ran in this workgroup.",
                };
                let table = &self.queries;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this workgroup.",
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
    source: &Workgroup,
    detail: Option<&WorkgroupDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&WorkgroupDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Name", value(&source.name)),
        ("State", f(|d| words::sentence(&d.workgroup.state))),
        ("Description", f(|d| d.workgroup.description.clone())),
        ("ARN", f(|d| d.workgroup.arn.clone())),
        ("Engine version", f(|d| d.workgroup.engine_version.clone())),
        ("Creation time", f(|d| d.workgroup.created.clone())),
        (
            "Query result location",
            f(|d| d.settings.output_location.clone()),
        ),
        ("Encryption", f(|d| encryption(&d.settings.encryption))),
        ("KMS key", f(|d| d.settings.kms_key.clone())),
        (
            "Override client-side settings",
            f(|d| flag::yes_no(d.settings.enforce)),
        ),
        (
            "Publish query metrics to CloudWatch",
            f(|d| flag::yes_no(d.settings.metrics)),
        ),
        (
            "Requester pays",
            f(|d| flag::enabled(d.settings.requester_pays)),
        ),
        (
            "Data limit per query",
            f(|d| d.settings.scan_limit.map(format_bytes).unwrap_or_default()),
        ),
        ("Execution role", f(|d| d.settings.execution_role.clone())),
        (
            "Recent queries",
            f(|d| number::count(d.queries.as_ref().ok().map(Vec::len))),
        ),
    ]
}

#[cfg(test)]
mod tests;
