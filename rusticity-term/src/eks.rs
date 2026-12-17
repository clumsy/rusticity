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
    spec_table::{Keys, Spec, Table, Texts},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    eks::{
        AccessEntry, Addon, ClusterUpdate, EksCluster, EksClusterDetail, FargateProfile, Insight,
        NodeGroup, PodIdentity,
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
    ("Kubernetes control plane location", control_plane_location),
];

/// A connected cluster runs outside AWS: nothing to say.
fn control_plane_location(c: &EksCluster) -> String {
    if c.on_outposts {
        "AWS Outposts".into()
    } else if c.connector_provider.is_empty() {
        "AWS Cloud".into()
    } else {
        String::new()
    }
}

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
    ("Desired size", |g| crate::ui::number::count(g.desired_size)),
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
    ("EKS Pod Identity", |a| a.pod_identities.join(", ")),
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

pub(crate) const POD_IDENTITY_COLUMNS: Spec<PodIdentity> = &[
    ("Association ID", |p| p.id.clone()),
    ("Namespace", |p| p.namespace.clone()),
    ("Service account", |p| p.service_account.clone()),
    ("IAM role ARN", |p| p.role_arn.clone()),
];

pub(crate) const INSIGHT_COLUMNS: Spec<Insight> = &[
    ("Name", |i| i.name.clone()),
    ("Insight status", |i| insight_status(&i.status)),
    ("Category", |i| crate::ui::words::sentence(&i.category)),
    ("Version", |i| i.kubernetes_version.clone()),
    ("Description", |i| i.description.clone()),
    ("Last refresh time", |i| {
        if i.last_refresh.is_empty() {
            String::new()
        } else {
            format_iso_timestamp(&i.last_refresh)
        }
    }),
];

/// `PASSING` -> `✅ Passing`; the others say so.
fn insight_status(raw: &str) -> String {
    match raw {
        "" => String::new(),
        "PASSING" => "✅ Passing".into(),
        other => crate::ui::words::sentence(other),
    }
}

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
/// console Overview, Networking and Observability (logging) fields are in
/// that pane; Resources and the metrics need Kubernetes and CloudWatch
/// reads, so they are not shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Compute,
    AddOns,
    Access,
    UpgradeInsights,
    UpdateHistory,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Compute,
        Self::AddOns,
        Self::Access,
        Self::UpgradeInsights,
        Self::UpdateHistory,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Compute",
        "Add-ons",
        "Access",
        "Upgrade insights",
        "Update history",
        "Tags",
    ];
}

/// The second ribbon of the Compute and Access tabs, in console order.
/// `Compute` leads: the other tabs have no second ribbon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Compute {
    #[default]
    NodeGroups,
    FargateProfiles,
    IamAccessEntries,
    PodIdentityAssociations,
}

impl Compute {
    const COMPUTE: &'static [&'static str] = &["Node groups", "Fargate profiles"];
    const ACCESS: &'static [&'static str] = &["IAM access entries", "Pod Identity associations"];

    /// The first table of `tab`, when `self` belongs to another tab.
    fn of_tab(self, tab: Tab) -> Self {
        match (tab, self) {
            (Tab::Compute, Self::NodeGroups | Self::FargateProfiles)
            | (Tab::Access, Self::IamAccessEntries | Self::PodIdentityAssociations) => self,
            (Tab::Access, _) => Self::IamAccessEntries,
            _ => Self::NodeGroups,
        }
    }

    /// The other table of the tab: each ribbon holds two, so forward and
    /// backward are the same move.
    fn toggle(self, tab: Tab) -> Self {
        match (tab, self) {
            (Tab::Compute, Self::NodeGroups) => Self::FargateProfiles,
            (Tab::Compute, _) => Self::NodeGroups,
            (_, Self::IamAccessEntries) => Self::PodIdentityAssociations,
            _ => Self::IamAccessEntries,
        }
    }
}

/// The tables of an entered cluster.
pub struct Tables {
    pub tab: Tab,
    pub compute: Compute,
    pub(crate) node_groups: Table<NodeGroup>,
    pub(crate) fargate: Table<FargateProfile>,
    pub(crate) addons: Table<Addon>,
    pub(crate) access: Table<AccessEntry>,
    pub(crate) pod_identities: Table<PodIdentity>,
    pub(crate) insights: Table<Insight>,
    pub(crate) updates: Table<ClusterUpdate>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered cluster.
pub type View = page::View<Tables>;
/// Embedded at `app.eks_state`.
pub type State = page::State<Tables>;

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
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::EksCluster);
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
        list::table(COLUMNS, &all, "Cluster name").marked()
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
            node_groups: Table::new(NODE_GROUP_COLUMNS).marked(),
            fargate: Table::new(FARGATE_COLUMNS).marked(),
            addons: Table::new(ADDON_COLUMNS).marked(),
            access: Table::new(ACCESS_COLUMNS),
            pod_identities: Table::new(POD_IDENTITY_COLUMNS),
            insights: Table::new(INSIGHT_COLUMNS).marked(),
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
        self.pod_identities.clear();
        self.insights.clear();
        self.updates.clear();
        self.tags.clear();
    }

    fn fill(&mut self, d: &EksClusterDetail) {
        self.node_groups.rows.items = rows(&d.node_groups).into();
        self.fargate.rows.items = rows(&d.fargate_profiles).into();
        self.addons.rows.items = rows(&d.addons).into();
        self.access.rows.items = rows(&d.access_entries).into();
        self.pod_identities.rows.items = rows(&d.pod_identities).into();
        self.insights.rows.items = rows(&d.insights).into();
        self.updates.rows.items = rows(&d.updates).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, (tab, compute) {
        (Tab::Compute, Compute::FargateProfiles) => fargate,
        (Tab::Compute, _) => node_groups,
        (Tab::AddOns, _) => addons,
        (Tab::Access, Compute::PodIdentityAssociations) => pod_identities,
        (Tab::Access, _) => access,
        (Tab::UpgradeInsights, _) => insights,
        (Tab::UpdateHistory, _) => updates,
        (Tab::Tags, _) => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
        self.compute = self.compute.of_tab(self.tab);
    }

    fn tables(&self) -> Option<(&'static [&'static str], usize)> {
        let (names, first) = match self.tab {
            Tab::Compute => (Compute::COMPUTE, Compute::NodeGroups),
            Tab::Access => (Compute::ACCESS, Compute::IamAccessEntries),
            _ => return None,
        };
        Some((names, self.compute as usize - first as usize))
    }

    fn move_table(&mut self, _forward: bool) -> bool {
        if !matches!(self.tab, Tab::Compute | Tab::Access) {
            return false;
        }
        self.compute = self.compute.toggle(self.tab);
        true
    }

    fn section_error<'a>(&self, d: &'a EksClusterDetail) -> Option<&'a str> {
        match (self.tab, self.compute) {
            (Tab::Compute, Compute::FargateProfiles) => error(&d.fargate_profiles),
            (Tab::Compute, _) => error(&d.node_groups),
            (Tab::AddOns, _) => error(&d.addons),
            (Tab::Access, Compute::PodIdentityAssociations) => error(&d.pod_identities),
            (Tab::Access, _) => error(&d.access_entries),
            (Tab::UpgradeInsights, _) => error(&d.insights),
            (Tab::UpdateHistory, _) => error(&d.updates),
            (Tab::Tags, _) => None,
        }
    }

    /// Each tab reads the first time it is shown, Compute and Access both
    /// of their tables; Tags come with the cluster.
    fn read_tab(
        config: &AwsConfig,
        row: &EksCluster,
        d: &EksClusterDetail,
        tab: usize,
    ) -> Option<page::TabRead<EksClusterDetail>> {
        let c = EksClient::new(config.clone());
        let name = row.name.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Compute if d.node_groups.is_none() => page::tab_read(
                async move { c.compute(&name).await },
                |d, (groups, profiles)| {
                    d.node_groups = groups;
                    d.fargate_profiles = profiles;
                },
            ),
            Tab::AddOns if d.addons.is_none() => {
                page::tab_read(async move { c.addons(&name).await }, |d, rows| {
                    d.addons = Some(rows)
                })
            }
            Tab::Access if d.access_entries.is_none() => page::tab_read(
                async move { c.access(&name).await },
                |d, (entries, identities)| {
                    d.access_entries = entries;
                    d.pod_identities = identities;
                },
            ),
            Tab::UpgradeInsights if d.insights.is_none() => {
                page::tab_read(async move { c.insights(&name).await }, |d, rows| {
                    d.insights = Some(rows)
                })
            }
            Tab::UpdateHistory if d.updates.is_none() => {
                page::tab_read(async move { c.updates(&name).await }, |d, rows| {
                    d.updates = Some(rows)
                })
            }
            _ => return None,
        })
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
            (Tab::Compute, Compute::FargateProfiles) => draw!(
                &self.fargate,
                texts(
                    "Fargate profiles",
                    "Filter Fargate profiles",
                    "No Fargate profiles in this cluster."
                )
            ),
            (Tab::Compute, _) => draw!(
                &self.node_groups,
                texts(
                    "Node groups",
                    "Filter node groups",
                    "No node groups in this cluster."
                )
            ),
            (Tab::AddOns, _) => draw!(
                &self.addons,
                texts("Add-ons", "Filter add-ons", "No add-ons in this cluster.")
            ),
            (Tab::Access, Compute::PodIdentityAssociations) => draw!(
                &self.pod_identities,
                texts(
                    "Pod Identity associations",
                    "Filter Pod Identity associations",
                    "No Pod Identity associations in this cluster."
                )
            ),
            (Tab::Access, _) => draw!(
                &self.access,
                texts(
                    "IAM access entries",
                    "Filter access entries",
                    "No access entries in this cluster."
                )
            ),
            (Tab::UpgradeInsights, _) => draw!(
                &self.insights,
                texts(
                    "Upgrade insights",
                    "Filter insights",
                    "No upgrade insights for this cluster."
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
fn rows<T: Clone>(read: &rusticity_core::call::Lazy<Vec<T>>) -> Vec<T> {
    page::lazy_rows(read)
}

/// Why a tab read failed.
fn error<T>(read: &rusticity_core::call::Lazy<Vec<T>>) -> Option<&str> {
    page::lazy_error(read).map(String::as_str)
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
        ("Cluster health issues", f(|d| d.health_issues.join("; "))),
        ("API server endpoint", c(|c| c.endpoint.clone())),
        ("OpenID Connect provider URL", f(|d| d.oidc_issuer.clone())),
        (
            "Certificate authority",
            c(|c| c.certificate_authority.clone()),
        ),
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
        ("Upgrade policy", c(|c| upgrade_policy(&c.support_type))),
        ("Secrets encryption", f(|d| d.secrets_key_arns.join(", "))),
        ("Deletion protection", f(|d| flag(d.deletion_protection))),
        ("ARC zonal shift", f(|d| flag(d.zonal_shift))),
        (
            "Control plane scaling tier",
            c(|c| scaling_tier(&c.scaling_tier)),
        ),
        ("VPC", c(|c| c.vpc_id.clone())),
        ("Subnets", f(|d| crate::ui::network::join(&d.subnet_ids))),
        (
            "Cluster security group",
            f(|d| d.cluster_security_group_id.clone()),
        ),
        (
            "Additional security groups",
            f(|d| crate::ui::network::join(&d.security_group_ids)),
        ),
        ("API server endpoint access", f(endpoint_access)),
        (
            "Cluster IP address family",
            f(|d| d.ip_family.replace("ip", "IP")),
        ),
        ("Service IPv4 range", f(|d| d.service_ipv4_cidr.clone())),
        ("Service IPv6 range", f(|d| d.service_ipv6_cidr.clone())),
        (
            "Public access source allowlist",
            f(|d| d.public_access_cidrs.join(", ")),
        ),
        (
            "Remote node networks",
            f(|d| d.remote_node_cidrs.join(", ")),
        ),
        ("Remote pod networks", f(|d| d.remote_pod_cidrs.join(", "))),
        (
            "Cluster authentication mode",
            c(|c| authentication_mode(&c.authentication_mode)),
        ),
        ("Control plane logging", f(control_plane_logging)),
        (
            "Kubernetes control plane location",
            c(control_plane_location),
        ),
    ]
}

fn flag(value: Option<bool>) -> String {
    crate::ui::flag::enabled(value)
}

/// The enabled control plane log types, by their console names.
fn control_plane_logging(d: &EksClusterDetail) -> String {
    const TYPES: [(&str, &str); 5] = [
        ("api", "API server"),
        ("audit", "Audit"),
        ("authenticator", "Authenticator"),
        ("controllerManager", "Controller manager"),
        ("scheduler", "Scheduler"),
    ];
    TYPES
        .iter()
        .filter(|(raw, _)| d.enabled_logs.iter().any(|t| t == raw))
        .map(|(_, name)| *name)
        .collect::<Vec<_>>()
        .join(", ")
}

crate::vpc::page::surface!(Tables, scope, handle_action, table_focus_hint);

#[cfg(test)]
mod tests;
