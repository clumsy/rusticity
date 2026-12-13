//! EKS › Clusters: the read-only cluster list on the shared spec table,
//! then one cluster with its Cluster info and its console tabs: Compute
//! (node groups and Fargate profiles), Add-ons, Access, Update history and
//! Tags. Enter opens a cluster; one read fills the page, each tab table
//! failing on its own, see `rusticity_core::eks::EksClusterDetail`. The
//! list and page behavior is shared, see `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::{format_iso_timestamp, CyclicEnum},
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    keymap::Action,
    spec_table::{AnyTable, Keys, Spec, Table, Texts},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    eks::{
        AccessEntry, Addon, ClusterUpdate, EksCluster, EksClusterDetail, FargateProfile, NodeGroup,
    },
    AwsConfig, EksClient,
};

/// The console columns, in console order. Its Actions column is a menu of
/// changes, not data, so it is not one.
pub(crate) const COLUMNS: Spec<EksCluster> = &[
    ("Cluster name", |c| c.name.clone()),
    ("Cluster ARN", |c| c.arn.clone()),
    ("API server endpoint", |c| c.endpoint.clone()),
    ("Status", |c| status_label(&c.status)),
    ("Kubernetes version", |c| c.version.clone()),
    ("Support period", support_period),
    ("Upgrade policy", |c| upgrade_policy(&c.support_type)),
    ("Created", |c| {
        if c.created.is_empty() {
            String::new()
        } else {
            format_iso_timestamp(&c.created)
        }
    }),
    ("Certificate authority", |c| c.certificate_authority.clone()),
    ("Provider", |c| provider(&c.connector_provider)),
    ("EKS Auto Mode", |c| match c.auto_mode {
        Some(true) => "Enabled".into(),
        Some(false) => "Disabled".into(),
        None => String::new(),
    }),
    ("VPC ID", |c| c.vpc_id.clone()),
    ("Cluster authentication mode", |c| {
        authentication_mode(&c.authentication_mode)
    }),
    ("Control plane scaling tier", |c| {
        scaling_tier(&c.scaling_tier)
    }),
    // A connected cluster runs outside AWS: nothing to say.
    ("Kubernetes control plane location", |c| {
        if c.on_outposts {
            "AWS Outposts".into()
        } else if c.connector_provider.is_empty() {
            "AWS Cloud".into()
        } else {
            String::new()
        }
    }),
];

/// `API_AND_CONFIG_MAP` -> `EKS API and ConfigMap`.
fn authentication_mode(mode: &str) -> String {
    match mode {
        "API" => "EKS API".into(),
        "API_AND_CONFIG_MAP" => "EKS API and ConfigMap".into(),
        "CONFIG_MAP" => "ConfigMap".into(),
        other => crate::ui::words::sentence(other),
    }
}

/// `standard` -> `Standard`, `tier-xl` -> `XL`.
fn scaling_tier(tier: &str) -> String {
    match tier.strip_prefix("tier-") {
        Some(size) => size.to_uppercase(),
        None => crate::ui::words::spaced(tier),
    }
}

/// `ACTIVE` -> `✅ Active`; the states in between wait.
fn status_label(status: &str) -> String {
    match status {
        "" => String::new(),
        "ACTIVE" => "✅ Active".into(),
        "FAILED" => "Failed".into(),
        other => format!("⏳ {}", crate::ui::words::sentence(other)),
    }
}

/// From the support dates of the cluster version; `Unavailable` when they
/// were not read.
fn support_period(cluster: &EksCluster) -> String {
    let Some(support) = &cluster.support else {
        return "Unavailable".into();
    };
    match support.status.as_str() {
        "STANDARD_SUPPORT" => until("Standard support", &support.end_of_standard),
        "EXTENDED_SUPPORT" => until("Extended support", &support.end_of_extended),
        "UNSUPPORTED" => "Unsupported".into(),
        _ => String::new(),
    }
}

fn until(period: &str, date: &str) -> String {
    if date.is_empty() {
        period.into()
    } else {
        format!("{period} until {date}")
    }
}

/// `STANDARD` -> `Standard Support`, as the console column says.
fn upgrade_policy(support_type: &str) -> String {
    match support_type {
        "STANDARD" => "Standard Support".into(),
        "EXTENDED" => "Extended Support".into(),
        other => crate::ui::words::sentence(other),
    }
}

/// An EKS cluster has no connector; a connected one names its provider.
fn provider(connector: &str) -> String {
    match connector {
        "" => "EKS".into(),
        "EKS_ANYWHERE" => "EKS Anywhere".into(),
        "OPENSHIFT" => "OpenShift".into(),
        "GKE" | "AKS" | "EC2" => connector.into(),
        other => crate::ui::words::sentence(other),
    }
}

/// `ACTIVE` -> `✅ Active`; a failed or degraded state says so, the states
/// in between wait. For node groups, profiles and add-ons.
fn state(raw: &str) -> String {
    match raw {
        "" => String::new(),
        "ACTIVE" => "✅ Active".into(),
        failed if failed.contains("FAILED") || failed == "DEGRADED" => {
            crate::ui::words::sentence(failed)
        }
        other => format!("⏳ {}", crate::ui::words::sentence(other)),
    }
}

/// `InProgress` -> `In progress`, `VersionUpdate` -> `Version update`.
fn camel_words(raw: &str) -> String {
    let mut text = String::new();
    for (i, c) in raw.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            text.push(' ');
            text.extend(c.to_lowercase());
        } else {
            text.push(c);
        }
    }
    text
}

/// `EC2_LINUX` -> `EC2 Linux`.
fn entry_type(raw: &str) -> String {
    match raw {
        "STANDARD" => "Standard".into(),
        "EC2_LINUX" => "EC2 Linux".into(),
        "EC2_WINDOWS" => "EC2 Windows".into(),
        "FARGATE_LINUX" => "Fargate Linux".into(),
        "HYBRID_LINUX" => "Hybrid Linux".into(),
        "HYPERPOD_LINUX" => "HyperPod Linux".into(),
        "EC2" => "EC2".into(),
        other => crate::ui::words::sentence(other),
    }
}

/// The name of each policy ARN, such as `AmazonEKSClusterAdminPolicy`.
fn policy_names(arns: &[String]) -> String {
    arns.iter()
        .map(|arn| arn.rsplit('/').next().unwrap_or(arn))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) const NODE_GROUP_COLUMNS: Spec<NodeGroup> = &[
    ("Group name", |g| g.name.clone()),
    ("Desired size", |g| {
        g.desired_size.map(|n| n.to_string()).unwrap_or_default()
    }),
    ("AMI release version", |g| g.release_version.clone()),
    ("Launch template", |g| g.launch_template.clone()),
    ("Status", |g| state(&g.status)),
];

pub(crate) const FARGATE_COLUMNS: Spec<FargateProfile> = &[
    ("Profile name", |p| p.name.clone()),
    ("Namespaces", |p| p.namespaces.join(", ")),
    ("Status", |p| state(&p.status)),
];

pub(crate) const ADDON_COLUMNS: Spec<Addon> = &[
    ("Name", |a| a.name.clone()),
    ("Version", |a| a.version.clone()),
    ("Status", |a| state(&a.status)),
    ("IAM role for service account (IRSA)", |a| {
        a.role_arn.clone()
    }),
];

pub(crate) const ACCESS_COLUMNS: Spec<AccessEntry> = &[
    ("IAM principal ARN", |e| e.principal_arn.clone()),
    ("Type", |e| entry_type(&e.kind)),
    ("Username", |e| e.username.clone()),
    ("Group names", |e| e.groups.join(", ")),
    ("Access policies", |e| policy_names(&e.policies)),
];

pub(crate) const UPDATE_COLUMNS: Spec<ClusterUpdate> = &[
    ("Update ID", |u| u.id.clone()),
    ("Status", |u| camel_words(&u.status)),
    ("Type", |u| camel_words(&u.kind)),
    ("Created", |u| {
        if u.created.is_empty() {
            String::new()
        } else {
            format_iso_timestamp(&u.created)
        }
    }),
];

/// Console tabs, in console order, below the fixed Cluster info pane. The
/// console Overview and Networking fields are in that pane; Resources and
/// Observability need Kubernetes and metrics reads, so they are not shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Compute,
    AddOns,
    Access,
    UpdateHistory,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Compute,
        Self::AddOns,
        Self::Access,
        Self::UpdateHistory,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] =
        &["Compute", "Add-ons", "Access", "Update history", "Tags"];
}

/// The second ribbon of the Compute tab, in console order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Compute {
    #[default]
    NodeGroups,
    FargateProfiles,
}

impl CyclicEnum for Compute {
    const ALL: &'static [Self] = &[Self::NodeGroups, Self::FargateProfiles];
}

impl Compute {
    const NAMES: &'static [&'static str] = &["Node groups", "Fargate profiles"];
}

/// The tables of an entered cluster.
pub struct Tables {
    pub tab: Tab,
    pub compute: Compute,
    pub(crate) node_groups: Table<NodeGroup>,
    pub(crate) fargate: Table<FargateProfile>,
    pub(crate) addons: Table<Addon>,
    pub(crate) access: Table<AccessEntry>,
    pub(crate) updates: Table<ClusterUpdate>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered cluster.
pub type View = page::View<Tables>;
/// Embedded at `app.eks_state`.
pub type State = page::State<Tables>;

/// The table on screen, as one of its kind.
macro_rules! on_screen {
    ($tables:expr, $table:ident => $body:expr) => {
        match ($tables.tab, $tables.compute) {
            (Tab::Compute, Compute::NodeGroups) => {
                let $table = &mut $tables.node_groups;
                $body
            }
            (Tab::Compute, Compute::FargateProfiles) => {
                let $table = &mut $tables.fargate;
                $body
            }
            (Tab::AddOns, _) => {
                let $table = &mut $tables.addons;
                $body
            }
            (Tab::Access, _) => {
                let $table = &mut $tables.access;
                $body
            }
            (Tab::UpdateHistory, _) => {
                let $table = &mut $tables.updates;
                $body
            }
            (Tab::Tags, _) => {
                let $table = &mut $tables.tags;
                $body
            }
        }
    };
}

impl page::Page for Tables {
    type Row = EksCluster;
    type Detail = EksClusterDetail;

    const SERVICE: Service = Service::EksClusters;
    const ROOT: &'static str = "EKS";
    const LIST_KEY: &'static str = "inventory:eks-clusters";
    const READ_PREFIX: &'static str = "eks";
    const KIND: &'static str = "cluster";
    const TITLE: &'static str = "Clusters";
    const SUMMARY: &'static str = "Cluster info";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Clusters",
        placeholder: "Filter clusters",
        no_items: "No clusters in this Region.",
    };
    const LIST_READ: &'static str = "EKS clusters read";
    const PAGE_READ: &'static str = "EKS cluster read failed";

    /// The console Clusters page, or the page of `entered`.
    fn console(region: &str, entered: Option<&EksCluster>) -> String {
        let route = match entered {
            Some(cluster) => format!("/clusters/{}", component(&cluster.name)),
            None => "/clusters".into(),
        };
        ConsoleUrl::regional(region, "/eks/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.eks_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.eks_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, eks_state, selected)
    }

    fn list_table() -> Table<EksCluster> {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::table(COLUMNS, &all, "Cluster name")
    }

    fn id(row: &EksCluster) -> &str {
        &row.name
    }

    fn arn(row: &EksCluster) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<EksCluster>> {
        EksClient::new(config).list_clusters().await
    }

    fn read_page(
        config: AwsConfig,
        row: &EksCluster,
    ) -> impl std::future::Future<Output = anyhow::Result<EksClusterDetail>> + Send + 'static {
        let name = row.name.clone();
        async move { EksClient::new(config).cluster_details(&name).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            compute: Compute::default(),
            node_groups: Table::new(NODE_GROUP_COLUMNS),
            fargate: Table::new(FARGATE_COLUMNS),
            addons: Table::new(ADDON_COLUMNS),
            access: Table::new(ACCESS_COLUMNS),
            updates: Table::new(UPDATE_COLUMNS).sorted_by(crate::sort::SortOrder::new(
                "Created",
                crate::common::SortDirection::Desc,
            )),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.node_groups.clear();
        self.fargate.clear();
        self.addons.clear();
        self.access.clear();
        self.updates.clear();
        self.tags.clear();
    }

    fn fill(&mut self, d: &EksClusterDetail) {
        self.node_groups.rows.items = rows(&d.node_groups).into();
        self.fargate.rows.items = rows(&d.fargate_profiles).into();
        self.addons.rows.items = rows(&d.addons).into();
        self.access.rows.items = rows(&d.access_entries).into();
        self.updates.rows.items = rows(&d.updates).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match (self.tab, self.compute) {
            (Tab::Compute, Compute::NodeGroups) => &self.node_groups,
            (Tab::Compute, Compute::FargateProfiles) => &self.fargate,
            (Tab::AddOns, _) => &self.addons,
            (Tab::Access, _) => &self.access,
            (Tab::UpdateHistory, _) => &self.updates,
            (Tab::Tags, _) => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        on_screen!(self, table => table as &mut dyn AnyTable)
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        on_screen!(self, table => crate::spec_table::input(table, keys, action))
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

    fn tables(&self) -> Option<(&'static [&'static str], usize)> {
        (self.tab == Tab::Compute).then_some((Compute::NAMES, self.compute as usize))
    }

    fn move_table(&mut self, forward: bool) -> bool {
        if self.tab != Tab::Compute {
            return false;
        }
        self.compute = if forward {
            self.compute.next()
        } else {
            self.compute.prev()
        };
        true
    }

    fn section_error<'a>(&self, d: &'a EksClusterDetail) -> Option<&'a str> {
        match (self.tab, self.compute) {
            (Tab::Compute, Compute::NodeGroups) => error(&d.node_groups),
            (Tab::Compute, Compute::FargateProfiles) => error(&d.fargate_profiles),
            (Tab::AddOns, _) => error(&d.addons),
            (Tab::Access, _) => error(&d.access_entries),
            (Tab::UpdateHistory, _) => error(&d.updates),
            (Tab::Tags, _) => None,
        }
    }

    fn fields(
        source: &EksCluster,
        detail: Option<&EksClusterDetail>,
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
        let texts = |title, placeholder, no_items| Texts {
            title,
            placeholder,
            no_items,
        };
        macro_rules! draw {
            ($table:expr, $texts:expr) => {
                tab_table(frame, app, $table, $texts, status, error, section, area)
            };
        }
        match (self.tab, self.compute) {
            (Tab::Compute, Compute::NodeGroups) => draw!(
                &self.node_groups,
                texts(
                    "Node groups",
                    "Filter node groups",
                    "No node groups in this cluster."
                )
            ),
            (Tab::Compute, Compute::FargateProfiles) => draw!(
                &self.fargate,
                texts(
                    "Fargate profiles",
                    "Filter Fargate profiles",
                    "No Fargate profiles in this cluster."
                )
            ),
            (Tab::AddOns, _) => draw!(
                &self.addons,
                texts("Add-ons", "Filter add-ons", "No add-ons in this cluster.")
            ),
            (Tab::Access, _) => draw!(
                &self.access,
                texts(
                    "IAM access entries",
                    "Filter access entries",
                    "No access entries in this cluster."
                )
            ),
            (Tab::UpdateHistory, _) => draw!(
                &self.updates,
                texts(
                    "Update history",
                    "Filter updates",
                    "No updates to this cluster."
                )
            ),
            (Tab::Tags, _) => draw!(
                &self.tags,
                texts(
                    "Tags",
                    "Filter tags",
                    "No tags are associated with this cluster."
                )
            ),
        }
    }
}

/// The rows of a tab read; none when it failed (its error shows instead).
fn rows<T: Clone>(read: &Result<Vec<T>, String>) -> Vec<T> {
    read.clone().unwrap_or_default()
}

/// Why a tab read failed.
fn error<T>(read: &Result<Vec<T>, String>) -> Option<&str> {
    read.as_ref().err().map(String::as_str)
}

/// `Public and private`, as the console names the endpoint access.
fn endpoint_access(d: &EksClusterDetail) -> String {
    match (d.endpoint_public_access, d.endpoint_private_access) {
        (true, true) => "Public and private".into(),
        (true, false) => "Public".into(),
        (false, true) => "Private".into(),
        (false, false) => String::new(),
    }
}

/// The Cluster info pane: the console header fields, then those of its
/// Overview and Networking tabs. The name comes from the entered row; every
/// other field only from the fresh read.
pub(crate) fn fields(
    source: &EksCluster,
    detail: Option<&EksClusterDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&EksClusterDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    let c = |read: fn(&EksCluster) -> String| fresh(status, detail, |d| value(&read(&d.cluster)));
    vec![
        ("Cluster name", value(&source.name)),
        ("Status", c(|c| status_label(&c.status))),
        ("Kubernetes version", c(|c| c.version.clone())),
        ("Support period", c(support_period)),
        ("Provider", c(|c| provider(&c.connector_provider))),
        ("API server endpoint", c(|c| c.endpoint.clone())),
        ("OpenID Connect provider URL", f(|d| d.oidc_issuer.clone())),
        ("Cluster IAM role ARN", f(|d| d.role_arn.clone())),
        ("Cluster ARN", c(|c| c.arn.clone())),
        ("Platform version", f(|d| d.platform_version.clone())),
        (
            "Created",
            c(|c| {
                if c.created.is_empty() {
                    String::new()
                } else {
                    format_iso_timestamp(&c.created)
                }
            }),
        ),
        (
            "EKS Auto Mode",
            c(|c| match c.auto_mode {
                Some(true) => "Enabled".into(),
                Some(false) => "Disabled".into(),
                None => String::new(),
            }),
        ),
        ("VPC", c(|c| c.vpc_id.clone())),
        ("Subnets", f(|d| d.subnet_ids.join(", "))),
        (
            "Cluster security group",
            f(|d| d.cluster_security_group_id.clone()),
        ),
        (
            "Additional security groups",
            f(|d| d.security_group_ids.join(", ")),
        ),
        ("API server endpoint access", f(endpoint_access)),
        ("Service IPv4 range", f(|d| d.service_ipv4_cidr.clone())),
    ]
}

pub fn active(app: &App) -> bool {
    page::active::<Tables>(app)
}

/// True on an entered cluster.
pub(crate) fn detail_active(app: &App) -> bool {
    page::detail_active::<Tables>(app)
}

/// Status bar label for `f`/`F` on the Compute tab.
pub(crate) fn table_focus_hint(app: &App) -> Option<&'static str> {
    page::table_focus_hint::<Tables>(app)
}

#[cfg(test)]
pub(crate) fn scope(app: &App) -> crate::async_read::ReadScope {
    page::scope::<Tables>(app)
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

/// The ARN `y` copies: the entered cluster, else the selected row.
#[cfg(test)]
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    page::selected_arn::<Tables>(app)
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    page::handle_action::<Tables>(app, action)
}

/// Drive the read of the level on screen; called for the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    page::poll::<Tables>(app).await
}

pub fn breadcrumb(app: &App) -> Vec<String> {
    page::breadcrumb::<Tables>(app)
}

/// The console page of the level on screen.
pub fn console_url(app: &App) -> String {
    page::console_url::<Tables>(app)
}

/// The table on screen, for preferences and sort.
pub(crate) fn table(app: &App) -> &dyn AnyTable {
    page::table::<Tables>(app)
}

pub(crate) fn table_mut(app: &mut App) -> &mut dyn AnyTable {
    page::table_mut::<Tables>(app)
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    page::render::<Tables>(frame, app, area)
}

#[cfg(test)]
mod tests;
