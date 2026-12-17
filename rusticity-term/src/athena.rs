//! Athena › Workgroups: the Amazon Athena workgroups of the Region on the
//! shared spec table, then one workgroup with its Details and its Recent
//! queries and Tags tabs. Enter opens a workgroup; one read fills the page,
//! its queries and tags failing on their own, see
//! `rusticity_core::athena::WorkgroupDetail`. No query text or result is
//! ever shown, and nothing runs. The list and page behavior is shared, see
//! `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    common::{format_bytes, CyclicEnum},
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
    athena::{QueryRun, SavedQuery, Workgroup, WorkgroupDetail},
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
    ("Identity Center application ARN", |w| {
        w.identity_center_application_arn.clone()
    }),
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
    ("Run time", |q| crate::ui::duration::millis(q.run_time_ms)),
    ("Data scanned", |q| {
        q.data_scanned.map(format_bytes).unwrap_or_default()
    }),
    ("Catalog", |q| q.catalog.clone()),
    ("Completion time", |q| q.completed.clone()),
    ("Queue time", |q| {
        crate::ui::duration::millis(q.queue_time_ms)
    }),
    ("Planning time", |q| {
        crate::ui::duration::millis(q.planning_time_ms)
    }),
    ("Processing time", |q| {
        crate::ui::duration::millis(q.processing_time_ms)
    }),
    ("DPU count", |q| q.dpu_count.clone()),
    ("DPU consumed", |q| {
        crate::ui::duration::millis(q.dpu_consumed_ms)
    }),
    ("Output location", |q| q.output_location.clone()),
    ("Engine version", |q| q.engine_version.clone()),
    ("Result reuse", |q| flag::yes_no(q.result_reused)),
];

/// The Recent queries columns shown until Preferences changes them.
const QUERIES_SHOWN: &[&str] = &[
    "Submitted",
    "Execution ID",
    "Status",
    "Statement type",
    "Database",
    "Run time",
    "Data scanned",
];

/// The Saved queries columns. The query text is never read.
pub(crate) const SAVED_COLUMNS: Spec<SavedQuery> = &[
    ("Name", |q| q.name.clone()),
    ("Description", |q| q.description.clone()),
    ("Database", |q| q.database.clone()),
    ("Query ID", |q| q.id.clone()),
];

/// Enabled and Succeeded green; Queued and Running yellow; the rest red.
pub(crate) const STATES: Palette = Palette {
    good: &["Enabled", "Succeeded"],
    busy: &["Queued", "Running"],
    bad: &["Disabled", "Failed", "Cancelled"],
};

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
    Saved,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Queries, Self::Saved, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Recent queries", "Saved queries", "Tags"];
}

/// The tables of an entered workgroup.
pub struct Tables {
    pub tab: Tab,
    pub(crate) queries: Table<QueryRun>,
    queries_more: More<QueryRun>,
    pub(crate) saved: Table<SavedQuery>,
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
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::Workgroup);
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
            queries: Table::new(QUERY_COLUMNS)
                .showing(QUERIES_SHOWN)
                .sorting("Run time", |q| crate::ui::duration::sort_key(q.run_time_ms))
                .sorting("Data scanned", |q| number::sort_key(q.data_scanned))
                .sorting("Queue time", |q| {
                    crate::ui::duration::sort_key(q.queue_time_ms)
                })
                .sorting("Planning time", |q| {
                    crate::ui::duration::sort_key(q.planning_time_ms)
                })
                .sorting("Processing time", |q| {
                    crate::ui::duration::sort_key(q.processing_time_ms)
                })
                .sorting("DPU consumed", |q| {
                    crate::ui::duration::sort_key(q.dpu_consumed_ms)
                })
                .sorted_by(crate::sort::SortOrder::new(
                    "Submitted",
                    crate::common::SortDirection::Desc,
                )),
            queries_more: More::default(),
            saved: Table::new(SAVED_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.queries.clear();
        self.queries_more = More::default();
        self.saved.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &WorkgroupDetail) {
        for tab in 0..Tab::ALL.len() {
            self.fill_tab(d, tab);
        }
    }

    /// Only the tab that landed, so the queries loaded with more stay.
    fn fill_tab(&mut self, d: &WorkgroupDetail, tab: usize) {
        match Tab::ALL.get(tab) {
            Some(Tab::Queries) => {
                self.queries.rows.items = page::lazy_rows(&d.queries).into();
                self.queries.rows.next_token = d.queries_next.clone();
            }
            Some(Tab::Saved) => self.saved.rows.items = page::lazy_rows(&d.saved).into(),
            Some(Tab::Tags) => {
                self.tags.rows.items = crate::elb::tag_rows(&page::lazy_rows(&d.tags)).into()
            }
            None => {}
        }
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Queries => queries,
        Tab::Saved => saved,
        Tab::Tags => tags,
    });

    fn more_key(&mut self, mode: Mode, action: &Action, scope: ReadScope) -> bool {
        self.tab == Tab::Queries
            && more::key(mode, action, &mut self.queries_more, &self.queries, scope)
    }

    fn read_more<'a>(
        &'a mut self,
        config: AwsConfig,
        source: &'a Workgroup,
        scope: &'a ReadScope,
    ) -> impl std::future::Future<Output = more::Polled> + Send + 'a {
        let name = source.name.clone();
        self.queries_more.poll(
            &mut self.queries,
            scope,
            "Athena queries",
            |token| async move {
                let client = AthenaClient::new(config);
                client.queries_page(&name, Some(token)).await
            },
        )
    }

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a WorkgroupDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Queries => page::lazy_error(&d.queries),
            Tab::Saved => page::lazy_error(&d.saved),
            Tab::Tags => page::lazy_error(&d.tags),
        };
        error.map(String::as_str)
    }

    /// Each tab reads the first time it is shown.
    fn read_tab(
        config: &AwsConfig,
        row: &Workgroup,
        d: &WorkgroupDetail,
        tab: usize,
    ) -> Option<page::TabRead<WorkgroupDetail>> {
        let c = AthenaClient::new(config.clone());
        let id = row.name.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Queries if d.queries.is_none() => page::tab_read(
                async move { c.queries_page(&id, None).await },
                WorkgroupDetail::set_queries,
            ),
            Tab::Saved if d.saved.is_none() => {
                page::tab_read(async move { c.saved_queries(&id).await }, |d, rows| {
                    d.saved = Some(rows)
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
            Tab::Saved => {
                let texts = Texts {
                    title: "Saved queries",
                    placeholder: "Filter saved queries",
                    no_items: "No saved queries in this workgroup.",
                };
                let table = &self.saved;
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
            "Expected bucket owner",
            f(|d| d.settings.expected_bucket_owner.clone()),
        ),
        (
            "Bucket owner full control",
            f(|d| flag::yes_no(d.settings.bucket_owner_full_control)),
        ),
        (
            "Managed query results",
            f(|d| flag::enabled(d.settings.managed_results)),
        ),
        (
            "Managed query results KMS key",
            f(|d| d.settings.managed_results_kms_key.clone()),
        ),
        (
            "Customer content KMS key",
            f(|d| d.settings.content_kms_key.clone()),
        ),
        (
            "Minimum encryption",
            f(|d| flag::enabled(d.settings.minimum_encryption)),
        ),
        (
            "CloudWatch logs",
            f(|d| flag::enabled(d.settings.cloudwatch_logs)),
        ),
        (
            "Managed logging",
            f(|d| flag::enabled(d.settings.managed_logs)),
        ),
        (
            "Identity Center application ARN",
            f(|d| d.workgroup.identity_center_application_arn.clone()),
        ),
        (
            "Recent queries",
            f(|d| {
                number::count(
                    d.queries
                        .as_ref()
                        .and_then(|q| q.as_ref().ok())
                        .map(Vec::len),
                )
            }),
        ),
    ]
}

#[cfg(test)]
mod tests;
