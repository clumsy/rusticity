//! EMR › Clusters: the Amazon EMR clusters of the Region on the shared spec
//! table, newest first, then one cluster with its Details and its
//! Instances, Steps, Bootstrap actions and Tags tabs. Enter opens a
//! cluster; one read fills the page, its instances, steps, bootstrap
//! actions and auto-termination failing on their own, see
//! `rusticity_core::emr::ClusterDetail`. A cluster goes by its ID, as one
//! opened from its ARN does. Nothing is started, added or terminated. The
//! list and page behavior is shared, see `crate::vpc::page`.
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
    spec_table::{Keys, Spec, Table, Texts},
    ui::{duration, flag, number, palette::Palette, words},
    vpc::page,
};
use ratatui::prelude::*;
use rusticity_core::finder::ResourceKind;
use rusticity_core::{
    emr::{BootstrapAction, Cluster, ClusterDetail, InstanceGroup, Step},
    AwsConfig, EmrClient,
};

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Cluster> = &[
    ("Name", |c| c.name.clone()),
    ("Cluster ID", |c| c.id.clone()),
    ("Status", |c| words::sentence(&c.state)),
    ("Creation time", |c| c.created.clone()),
    ("Elapsed time", |c| duration::seconds(c.elapsed_seconds)),
    ("Normalized instance hours", |c| {
        number::count(c.normalized_instance_hours)
    }),
    ("ARN", |c| c.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Name",
    "Cluster ID",
    "Status",
    "Creation time",
    "Elapsed time",
    "Normalized instance hours",
];

/// The Instances columns.
pub(crate) const INSTANCE_COLUMNS: Spec<InstanceGroup> = &[
    ("Name", |g| g.name.clone()),
    ("Node type", |g| g.node_type.clone()),
    ("Purchasing option", |g| g.market.clone()),
    ("Instance type", |g| g.instance_type.clone()),
    ("Requested instance count", |g| number::count(g.requested)),
    ("Running instance count", |g| number::count(g.running)),
    ("Status", |g| words::sentence(&g.state)),
];

/// The Steps columns. A step's arguments are never shown.
pub(crate) const STEP_COLUMNS: Spec<Step> = &[
    ("Name", |s| s.name.clone()),
    ("Status", |s| words::sentence(&s.state)),
    ("Action on failure", |s| {
        words::sentence(&s.action_on_failure)
    }),
    ("Start time", |s| s.start.clone()),
    ("End time", |s| s.end.clone()),
    ("Elapsed time", |s| duration::seconds(s.elapsed_seconds)),
];

/// The Bootstrap actions columns.
pub(crate) const BOOTSTRAP_COLUMNS: Spec<BootstrapAction> = &[
    ("Name", |b| b.name.clone()),
    ("Script location", |b| b.script_path.clone()),
    ("Arguments", |b| b.args.join(" ")),
];

/// Running and waiting green; starting and ending yellow; ended with errors
/// red.
pub(crate) const STATES: Palette = Palette {
    good: &["Running", "Waiting", "Completed"],
    busy: &[
        "Starting",
        "Bootstrapping",
        "Terminating",
        "Pending",
        "Resizing",
        "Provisioning",
        "Reconfiguring",
        "Arrested",
        "Shutting down",
    ],
    bad: &[
        "Terminated with errors",
        "Failed",
        "Cancelled",
        "Interrupted",
    ],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Instances,
    Steps,
    Bootstrap,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Instances, Self::Steps, Self::Bootstrap, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Instances", "Steps", "Bootstrap actions", "Tags"];
}

/// The tables of an entered cluster.
pub struct Tables {
    pub tab: Tab,
    pub(crate) instances: Table<InstanceGroup>,
    pub(crate) steps: Table<Step>,
    pub(crate) bootstrap: Table<BootstrapAction>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered cluster.
pub type View = page::View<Tables>;
/// Embedded at `app.emr_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Cluster;
    type Detail = ClusterDetail;

    const SERVICE: Service = Service::EmrClusters;
    const ROOT: &'static str = "EMR";
    const LIST_KEY: &'static str = "inventory:emr-clusters";
    const READ_PREFIX: &'static str = "emr";
    const KIND: &'static str = "cluster";
    const TITLE: &'static str = "Clusters";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Clusters",
        placeholder: "Search clusters",
        no_items: "No EMR clusters in this Region.",
    };
    const LIST_READ: &'static str = "EMR clusters read";
    const PAGE_READ: &'static str = "EMR cluster read failed";
    const FINDER: Option<ResourceKind> = Some(ResourceKind::EmrCluster);

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Cluster>) -> String {
        let route = match entered {
            Some(c) => format!("/clusterDetails/{}", component(&c.id)),
            None => "/clusters".into(),
        };
        ConsoleUrl::regional(region, "/emr/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.emr_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.emr_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, emr_state, selected)
    }

    /// Newest first, as the console lists them.
    fn list_table() -> Table<Cluster> {
        Table::new(COLUMNS)
            .showing(SHOWN)
            .sorted_by(crate::sort::SortOrder::new(
                "Creation time",
                crate::common::SortDirection::Desc,
            ))
            .sorting("Elapsed time", |c| duration::sort_key(c.elapsed_seconds))
            .sorting("Normalized instance hours", |c| {
                number::sort_key(c.normalized_instance_hours)
            })
    }

    /// The cluster ID, as every call and a cluster opened from its ARN
    /// name it.
    fn id(row: &Cluster) -> &str {
        &row.id
    }

    /// The console names a cluster by its name.
    fn label(row: &Cluster) -> String {
        row.name.clone()
    }

    fn arn(row: &Cluster) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Cluster>> {
        EmrClient::new(config).list_clusters().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Cluster,
    ) -> impl std::future::Future<Output = anyhow::Result<ClusterDetail>> + Send + 'static {
        let id = row.id.clone();
        async move { EmrClient::new(config).cluster_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            instances: Table::new(INSTANCE_COLUMNS),
            steps: Table::new(STEP_COLUMNS)
                .sorting("Elapsed time", |s| duration::sort_key(s.elapsed_seconds)),
            bootstrap: Table::new(BOOTSTRAP_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.instances.clear();
        self.steps.clear();
        self.bootstrap.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &ClusterDetail) {
        self.instances.rows.items = page::lazy_rows(&d.instances).into();
        self.steps.rows.items = page::lazy_rows(&d.steps).into();
        self.bootstrap.rows.items = page::lazy_rows(&d.bootstrap_actions).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Instances => instances,
        Tab::Steps => steps,
        Tab::Bootstrap => bootstrap,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a ClusterDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Instances => page::lazy_error(&d.instances),
            Tab::Steps => page::lazy_error(&d.steps),
            Tab::Bootstrap => page::lazy_error(&d.bootstrap_actions),
            Tab::Tags => None,
        };
        error.map(String::as_str)
    }

    /// Instances, Steps and Bootstrap actions each read the first time they
    /// are shown; Tags come with the cluster.
    fn read_tab(
        config: &AwsConfig,
        row: &Cluster,
        d: &ClusterDetail,
        tab: usize,
    ) -> Option<page::TabRead<ClusterDetail>> {
        let emr = EmrClient::new(config.clone());
        let id = row.id.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Instances if d.instances.is_none() => {
                let fleets = EmrClient::fleets(d);
                page::tab_read(
                    async move { emr.instances(&id, fleets).await },
                    |d, rows| d.instances = Some(rows),
                )
            }
            Tab::Steps if d.steps.is_none() => {
                page::tab_read(async move { emr.steps(&id).await }, |d, rows| {
                    d.steps = Some(rows)
                })
            }
            Tab::Bootstrap if d.bootstrap_actions.is_none() => page::tab_read(
                async move { emr.bootstrap_actions(&id).await },
                |d, rows| d.bootstrap_actions = Some(rows),
            ),
            _ => return None,
        })
    }

    fn list_style(text: &str) -> Style {
        STATES.style(text)
    }

    fn fields(
        source: &Cluster,
        detail: Option<&ClusterDetail>,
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
            Tab::Instances => {
                let texts = Texts {
                    title: "Instances",
                    placeholder: "Filter instances",
                    no_items: "This cluster has no instance groups or fleets to show.",
                };
                let table = &self.instances;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Steps => {
                let texts = Texts {
                    title: "Steps",
                    placeholder: "Filter steps",
                    no_items: "No steps on this cluster.",
                };
                let table = &self.steps;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Bootstrap => {
                let texts = Texts {
                    title: "Bootstrap actions",
                    placeholder: "Filter bootstrap actions",
                    no_items: "This cluster has no bootstrap actions.",
                };
                let table = &self.bootstrap;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this cluster.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The auto-termination as the console words it: after how long idle, after
/// the last step, or off; `unavailable` when its policy read failed. Empty
/// when the API says neither.
fn auto_termination(d: &ClusterDetail) -> String {
    match (&d.idle_timeout, d.auto_terminate) {
        (Ok(Some(idle)), _) => format!("After {} idle", duration::seconds(Some(*idle))),
        (_, Some(true)) => "After the last step".into(),
        (Err(_), _) => "unavailable".into(),
        (Ok(None), Some(false)) => flag::enabled(Some(false)),
        _ => String::new(),
    }
}

/// The Details pane. The name and ID come from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &Cluster,
    detail: Option<&ClusterDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&ClusterDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Cluster name", value(&source.name)),
        ("Cluster ID", value(&source.id)),
        ("ARN", f(|d| d.cluster.arn.clone())),
        ("Status", f(|d| words::sentence(&d.cluster.state))),
        ("Status reason", f(|d| d.state_reason.clone())),
        ("Creation time", f(|d| d.cluster.created.clone())),
        ("Release label", f(|d| d.release_label.clone())),
        ("Applications", f(|d| d.applications.join(", "))),
        ("Auto-termination", f(auto_termination)),
        (
            "Step concurrency level",
            f(|d| number::count(d.step_concurrency)),
        ),
        (
            "Termination protection",
            f(|d| flag::enabled(d.termination_protected)),
        ),
        ("Log URI", f(|d| d.log_uri.clone())),
        (
            "Primary node public DNS",
            f(|d| d.primary_public_dns.clone()),
        ),
        (
            "Security configuration",
            f(|d| d.security_configuration.clone()),
        ),
        ("Amazon EMR service role", f(|d| d.service_role.clone())),
        ("EC2 instance profile", f(|d| d.instance_profile.clone())),
        ("Subnet", f(|d| d.subnet.clone())),
        (
            "Primary node security group",
            f(|d| d.primary_security_group.clone()),
        ),
        (
            "Core and task nodes security group",
            f(|d| d.core_security_group.clone()),
        ),
        (
            "Service access security group",
            f(|d| d.service_access_security_group.clone()),
        ),
        (
            "Additional primary node security groups",
            f(|d| crate::ui::network::join(&d.additional_primary_security_groups)),
        ),
        (
            "Additional core and task nodes security groups",
            f(|d| crate::ui::network::join(&d.additional_core_security_groups)),
        ),
    ]
}

#[cfg(test)]
mod tests;
