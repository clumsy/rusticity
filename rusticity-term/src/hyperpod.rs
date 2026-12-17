//! SageMaker › HyperPod clusters: the SageMaker HyperPod clusters of the
//! Region on the shared spec table, then one cluster with its Details and
//! its Instance groups, Restricted instance groups, Nodes and Tags tabs. Enter opens a cluster; one read
//! fills the page, its nodes and tags failing on their own, see
//! `rusticity_core::sagemaker::hyperpod::HyperPodClusterDetail`. A cluster
//! goes by its ARN, so one opened from its ARN or from `Ctrl+L` finds its
//! row. No node is ever reached or changed. The list and page behavior is shared, see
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
    spec_table::{Keys, Spec, Table, Texts},
    ui::{number, palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    sagemaker::hyperpod::{
        ClusterNode, HyperPodCluster, HyperPodClusterDetail, InstanceGroup, RestrictedGroup,
    },
    AwsConfig, SageMakerClient,
};

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<HyperPodCluster> = &[
    ("Name", |c| c.name.clone()),
    ("Status", |c| words::camel(&c.status)),
    ("Creation time", |c| c.created.clone()),
    ("ARN", |c| c.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &["Name", "Status", "Creation time"];

/// The Instance groups columns, as the console shows them.
pub(crate) const GROUP_COLUMNS: Spec<InstanceGroup> = &[
    ("Instance group", |g| g.name.clone()),
    ("Status", |g| words::camel(&g.status)),
    ("AMI status", |g| words::camel(&g.image_status)),
    ("AMI release version", |g| g.image_version.clone()),
    ("Instance type", |g| g.instance_type.clone()),
    ("Instance capacity", |g| g.capacity.clone()),
    ("Training plan", |g| {
        g.training_plan
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string()
    }),
    ("Current count", |g| number::count(g.current)),
    ("Target count", |g| number::count(g.target)),
    ("Availability Zone", |g| g.zones.join(", ")),
    ("Operations", |g| operations(&g.operations)),
    ("Lifecycle configuration", |g| g.lifecycle_scripts.clone()),
    ("Cluster creation scripts", |g| g.scripts.join(", ")),
    ("Execution role ARN", |g| g.execution_role.clone()),
    ("Instance storage size in GB", |g| number::count(g.storage)),
    ("GPU partition configuration", |g| g.gpu_partitions.clone()),
];

/// `Scaling (2)` for each operation in progress, on how many instances.
fn operations(ops: &[(String, i32)]) -> String {
    ops.iter()
        .map(|(op, n)| format!("{} ({n})", words::camel(op)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The Nodes columns.
pub(crate) const NODE_COLUMNS: Spec<ClusterNode> = &[
    ("Instance ID", |n| n.instance_id.clone()),
    ("Status", |n| words::camel(&n.status)),
    ("Instance group", |n| n.group.clone()),
    ("Instance type", |n| n.instance_type.clone()),
    ("Launch time", |n| n.launched.clone()),
    ("Private DNS", |n| n.private_dns.clone()),
    ("Last software update", |n| n.last_software_update.clone()),
    ("AMI release version", |n| n.image_version.clone()),
    ("AMI status", |n| words::camel(&n.image_status)),
];

/// The Restricted instance groups columns.
pub(crate) const RESTRICTED_COLUMNS: Spec<RestrictedGroup> = &[
    ("Instance group", |g| g.name.clone()),
    ("Status", |g| words::camel(&g.status)),
    ("Instance type", |g| g.instance_type.clone()),
    ("Current count", |g| number::count(g.current)),
    ("Training plan", |g| {
        g.training_plan
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string()
    }),
    ("Execution role ARN", |g| g.execution_role.clone()),
    ("Instance storage size in GB", |g| number::count(g.storage)),
];

/// In service and running green; changing yellow; failed red.
pub(crate) const STATES: Palette = Palette {
    good: &["In service", "Running", "Up to date"],
    busy: &[
        "Creating",
        "Updating",
        "System updating",
        "Rolling back",
        "Deleting",
        "Pending",
        "Shutting down",
        "Attach in progress",
        "Detach in progress",
        "Deep health check in progress",
        "Degraded",
        "Update available",
        "Scaling",
    ],
    bad: &[
        "Failed",
        "Failure",
        "Not found",
        "Security update required",
        "End of life",
    ],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Groups,
    Restricted,
    Nodes,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Groups, Self::Restricted, Self::Nodes, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Instance groups",
        "Restricted instance groups",
        "Nodes",
        "Tags",
    ];
}

/// The tables of an entered cluster.
pub struct Tables {
    pub tab: Tab,
    pub(crate) groups: Table<InstanceGroup>,
    pub(crate) restricted: Table<RestrictedGroup>,
    pub(crate) nodes: Table<ClusterNode>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered cluster.
pub type View = page::View<Tables>;
/// Embedded at `app.hyperpod_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = HyperPodCluster;
    type Detail = HyperPodClusterDetail;

    const SERVICE: Service = Service::HyperPodClusters;
    const ROOT: &'static str = "SageMaker";
    const LIST_KEY: &'static str = "inventory:hyperpod-clusters";
    const READ_PREFIX: &'static str = "hyperpod";
    const KIND: &'static str = "cluster";
    const TITLE: &'static str = "HyperPod clusters";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "HyperPod clusters",
        placeholder: "Search clusters",
        no_items: "No HyperPod clusters in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::HyperPodCluster);
    const LIST_READ: &'static str = "HyperPod clusters read";
    const PAGE_READ: &'static str = "HyperPod cluster read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&HyperPodCluster>) -> String {
        let route = match entered {
            Some(c) => format!("/cluster-management/{}", component(&c.name)),
            None => "/cluster-management".into(),
        };
        ConsoleUrl::regional(region, "/sagemaker/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.hyperpod_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.hyperpod_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, hyperpod_state, selected)
    }

    fn list_table() -> Table<HyperPodCluster> {
        list::table(COLUMNS, SHOWN, "Name")
    }

    fn identity(row: &HyperPodCluster) -> (&str, String, &str) {
        (&row.arn, row.name.clone(), &row.arn)
    }

    /// The ARN, as a cluster opened from its ARN goes by: the ARN ends in
    /// the cluster ID, not the name.
    fn id(row: &HyperPodCluster) -> &str {
        &row.arn
    }

    /// The console names a cluster by its name.
    fn label(row: &HyperPodCluster) -> String {
        row.name.clone()
    }

    fn arn(row: &HyperPodCluster) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<HyperPodCluster>> {
        SageMakerClient::new(config).list_clusters().await
    }

    fn read_page(
        config: AwsConfig,
        row: &HyperPodCluster,
    ) -> impl std::future::Future<Output = anyhow::Result<HyperPodClusterDetail>> + Send + 'static
    {
        let name = row.name.clone();
        async move { SageMakerClient::new(config).cluster_details(&name).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            groups: Table::new(GROUP_COLUMNS),
            restricted: Table::new(RESTRICTED_COLUMNS),
            nodes: Table::new(NODE_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.groups.clear();
        self.restricted.clear();
        self.nodes.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &HyperPodClusterDetail) {
        self.groups.rows.items = d.groups.clone().into();
        self.restricted.rows.items = d.restricted_groups.clone().into();
        self.nodes.rows.items = page::lazy_rows(&d.nodes).into();
        let tags = &page::lazy_rows(&d.tags);
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Groups => groups,
        Tab::Restricted => restricted,
        Tab::Nodes => nodes,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a HyperPodClusterDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Nodes => page::lazy_error(&d.nodes),
            Tab::Tags => page::lazy_error(&d.tags),
            Tab::Groups | Tab::Restricted => None,
        };
        error.map(String::as_str)
    }

    /// Nodes and Tags each read the first time they are shown; the instance groups come with the cluster.
    fn read_tab(
        config: &AwsConfig,
        row: &HyperPodCluster,
        d: &HyperPodClusterDetail,
        tab: usize,
    ) -> Option<page::TabRead<HyperPodClusterDetail>> {
        let c = SageMakerClient::new(config.clone());
        let id = row.name.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Nodes if d.nodes.is_none() => {
                page::tab_read(async move { c.cluster_nodes(&id).await }, |d, rows| {
                    d.nodes = Some(rows)
                })
            }
            Tab::Tags if d.tags.is_none() => {
                let arn = d.cluster.arn.clone();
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
        source: &HyperPodCluster,
        detail: Option<&HyperPodClusterDetail>,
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
            Tab::Groups => {
                let texts = Texts {
                    title: "Instance groups",
                    placeholder: "Filter instance groups",
                    no_items: "This cluster has no instance group.",
                };
                let table = &self.groups;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Restricted => {
                let texts = Texts {
                    title: "Restricted instance groups",
                    placeholder: "Filter restricted instance groups",
                    no_items: "This cluster has no restricted instance group.",
                };
                let table = &self.restricted;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Nodes => {
                let texts = Texts {
                    title: "Nodes",
                    placeholder: "Filter nodes",
                    no_items: "This cluster has no nodes.",
                };
                let table = &self.nodes;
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

/// `Enabled (In service)`; empty when the API left the auto scaling out.
fn auto_scaling(d: &HyperPodClusterDetail) -> String {
    let mode = match d.auto_scaling.as_str() {
        "Enable" => "Enabled".to_string(),
        "Disable" => "Disabled".to_string(),
        other => words::camel(other),
    };
    match d.auto_scaling_status.as_str() {
        "" => mode,
        status => format!("{mode} ({})", words::camel(status)),
    }
}

/// The Details pane. The name comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &HyperPodCluster,
    detail: Option<&HyperPodClusterDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&HyperPodClusterDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Name", value(&source.name)),
        ("Status", f(|d| words::camel(&d.cluster.status))),
        ("ARN", f(|d| d.cluster.arn.clone())),
        ("Creation time", f(|d| d.cluster.created.clone())),
        ("Failure", f(|d| d.failure.clone())),
        ("Orchestrator", f(|d| d.orchestrator.clone())),
        ("EKS cluster", f(|d| d.eks_cluster.clone())),
        ("Node recovery", f(|d| d.node_recovery.clone())),
        (
            "Node provisioning mode",
            f(|d| words::camel(&d.node_provisioning)),
        ),
        ("Autoscaling", f(auto_scaling)),
        ("Cluster role", f(|d| d.cluster_role.clone())),
        ("Subnets", f(|d| crate::ui::network::join(&d.subnets))),
        (
            "Security groups",
            f(|d| crate::ui::network::join(&d.security_groups)),
        ),
        (
            "Instances",
            f(|d| {
                let current: i32 = d.groups.iter().filter_map(|g| g.current).sum();
                number::count(Some(current))
            }),
        ),
    ]
}

#[cfg(test)]
mod tests;
