//! Redshift › Clusters: the Amazon Redshift provisioned clusters of the
//! Region on the shared spec table, then one cluster with its Details and
//! its Nodes, Audit logging, IAM roles, Snapshots, Datashares and Tags tabs. Enter opens a cluster;
//! one read fills the page, its audit logging failing on its own, see
//! `rusticity_core::redshift::RedshiftClusterDetail`. No password, query or
//! data is ever read, and nothing changes. The list and page behavior is
//! shared, see `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::CyclicEnum,
    console::ConsoleUrl,
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    spec_table::{Keys, Spec, Table, Texts},
    ui::{flag, number, palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    redshift::{
        AuditLogging, RedshiftCluster, RedshiftClusterDetail, RedshiftDatashare, RedshiftNode,
        RedshiftRole, RedshiftSnapshot, LOG_TYPES,
    },
    AwsConfig, RedshiftClient,
};

/// The console columns the list reads, then more from the cluster.
pub(crate) const COLUMNS: Spec<RedshiftCluster> = &[
    ("Cluster", |c| c.id.clone()),
    ("Status", |c| words::sentence(&c.status)),
    ("Availability", |c| c.availability.clone()),
    ("Node type", |c| c.node_type.clone()),
    ("Nodes", |c| number::count(c.nodes)),
    ("Total storage", storage),
    ("Endpoint", |c| c.endpoint.clone()),
    ("Version", |c| c.version.clone()),
    ("Created", |c| c.created.clone()),
    ("VPC", |c| c.vpc_id.clone()),
    ("ARN", |c| c.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Cluster",
    "Status",
    "Node type",
    "Nodes",
    "Total storage",
    "Created",
];

/// The Nodes columns.
pub(crate) const NODE_COLUMNS: Spec<RedshiftNode> = &[
    ("Node role", |n| n.role.clone()),
    ("Private IP address", |n| n.private_ip.clone()),
    ("Public IP address", |n| n.public_ip.clone()),
];

/// One audit log of a cluster, as the Audit logging tab lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LogRow {
    pub kind: &'static str,
    pub enabled: bool,
    pub destination: String,
}

/// The Audit logging columns.
pub(crate) const LOG_COLUMNS: Spec<LogRow> = &[
    ("Log type", |l| l.kind.into()),
    ("Status", |l| flag::enabled(Some(l.enabled))),
    ("Destination", |l| l.destination.clone()),
];

/// The IAM roles columns.
pub(crate) const ROLE_COLUMNS: Spec<RedshiftRole> = &[
    ("Role ARN", |r| r.arn.clone()),
    ("Status", |r| words::sentence(&r.status)),
    ("Default", |r| flag::yes_no(Some(r.default))),
];

/// The Snapshots columns.
pub(crate) const SNAPSHOT_COLUMNS: Spec<RedshiftSnapshot> = &[
    ("Snapshot identifier", |s| s.id.clone()),
    ("Status", |s| words::sentence(&s.status)),
    ("Snapshot type", |s| words::sentence(&s.kind)),
    ("Snapshot created time", |s| s.created.clone()),
    ("Total backup size", |s| {
        number::unit(s.size_mb.map(|mb| mb / 1024), "GiB")
    }),
    ("Node type", |s| s.node_type.clone()),
    ("Nodes", |s| number::count(s.nodes)),
    ("Encrypted", |s| flag::yes_no(s.encrypted)),
    ("Remaining retention", |s| {
        number::unit(s.remaining_days, "days")
    }),
];

/// The Datashares columns.
pub(crate) const DATASHARE_COLUMNS: Spec<RedshiftDatashare> = &[
    ("Datashare name", |d| d.name.clone()),
    ("Status", |d| words::sentence(&d.status)),
    ("Consumers", |d| d.consumers.join(", ")),
    ("Publicly accessible", |d| {
        flag::yes_no(d.publicly_accessible)
    }),
    ("Created", |d| d.created.clone()),
    ("Datashare ARN", |d| d.arn.clone()),
];

/// Available green; changing yellow; broken red.
pub(crate) const STATES: Palette = Palette {
    good: &["Available"],
    busy: &[
        "Creating",
        "Modifying",
        "Resizing",
        "Rebooting",
        "Pausing",
        "Resuming",
        "Deleting",
        "Maintenance",
    ],
    bad: &[
        "Hardware failure",
        "Storage full",
        "Incompatible network",
        "Incompatible parameters",
        "Incompatible restore",
        "Unavailable",
        "Failed",
    ],
};

/// `4096 GiB` of 4194304 MiB.
fn storage(c: &RedshiftCluster) -> String {
    number::unit(c.storage_mb.map(|mb| mb / 1024), "GiB")
}

/// The console name of a log type.
fn log_name(kind: &str) -> &'static str {
    match kind {
        "connectionlog" => "Connection log",
        "userlog" => "User log",
        "useractivitylog" => "User activity log",
        _ => "",
    }
}

/// Each audit log and where it goes: to S3, every log; to CloudWatch Logs,
/// the ones exported.
pub(crate) fn log_rows(logging: &AuditLogging) -> Vec<LogRow> {
    LOG_TYPES
        .iter()
        .map(|kind| {
            let enabled = logging.enabled
                && (logging.destination != "cloudwatch"
                    || logging.exports.iter().any(|e| e == kind));
            let destination = match logging.destination.as_str() {
                _ if !enabled => String::new(),
                "cloudwatch" => "CloudWatch Logs".into(),
                _ => format!("s3://{}/{}", logging.bucket, logging.prefix),
            };
            LogRow {
                kind: log_name(kind),
                enabled,
                destination,
            }
        })
        .collect()
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Nodes,
    Logging,
    Roles,
    Snapshots,
    Datashares,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Nodes,
        Self::Logging,
        Self::Roles,
        Self::Snapshots,
        Self::Datashares,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Nodes",
        "Audit logging",
        "IAM roles",
        "Snapshots",
        "Datashares",
        "Tags",
    ];
}

/// The tables of an entered cluster.
pub struct Tables {
    pub tab: Tab,
    pub(crate) nodes: Table<RedshiftNode>,
    pub(crate) logs: Table<LogRow>,
    pub(crate) roles: Table<RedshiftRole>,
    pub(crate) snapshots: Table<RedshiftSnapshot>,
    pub(crate) datashares: Table<RedshiftDatashare>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered cluster.
pub type View = page::View<Tables>;
/// Embedded at `app.redshift_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = RedshiftCluster;
    type Detail = RedshiftClusterDetail;

    const SERVICE: Service = Service::RedshiftClusters;
    const ROOT: &'static str = "Redshift";
    const LIST_KEY: &'static str = "inventory:redshift-clusters";
    const READ_PREFIX: &'static str = "redshift";
    const KIND: &'static str = "cluster";
    const TITLE: &'static str = "Clusters";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Clusters",
        placeholder: "Search clusters",
        no_items: "No Redshift clusters in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::RedshiftCluster);
    const LIST_READ: &'static str = "Redshift clusters read";
    const PAGE_READ: &'static str = "Redshift cluster read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&RedshiftCluster>) -> String {
        let route = match entered {
            Some(c) => format!("cluster-details?cluster={}", c.id),
            None => "clusters".into(),
        };
        ConsoleUrl::regional(region, "/redshiftv2/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.redshift_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.redshift_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, redshift_state, selected)
    }

    fn list_table() -> Table<RedshiftCluster> {
        list::table(COLUMNS, SHOWN, "Cluster")
            .sorting("Total storage", |c| number::sort_key(c.storage_mb))
    }

    fn id(row: &RedshiftCluster) -> &str {
        &row.id
    }

    fn arn(row: &RedshiftCluster) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<RedshiftCluster>> {
        RedshiftClient::new(config).list_clusters().await
    }

    fn read_page(
        config: AwsConfig,
        row: &RedshiftCluster,
    ) -> impl std::future::Future<Output = anyhow::Result<RedshiftClusterDetail>> + Send + 'static
    {
        let id = row.id.clone();
        async move { RedshiftClient::new(config).cluster_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            nodes: Table::new(NODE_COLUMNS),
            // In the order the cluster writes them.
            logs: Table::new(LOG_COLUMNS).sorting("Log type", |l| {
                let at = LOG_TYPES.iter().position(|k| log_name(k) == l.kind);
                number::sort_key(at.map(|at| at as i64))
            }),
            roles: Table::new(ROLE_COLUMNS),
            snapshots: Table::new(SNAPSHOT_COLUMNS),
            datashares: Table::new(DATASHARE_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.nodes.clear();
        self.logs.clear();
        self.roles.clear();
        self.snapshots.clear();
        self.datashares.clear();
        self.tags.clear();
    }

    /// A failed logging read fills no rows: its error shows instead.
    fn fill(&mut self, d: &RedshiftClusterDetail) {
        self.nodes.rows.items = d.cluster.cluster_nodes.clone().into();
        let logs = d.logging.as_ref().map(log_rows).unwrap_or_default();
        self.logs.rows.items = logs.into();
        self.roles.rows.items = d.cluster.roles.clone().into();
        self.snapshots.rows.items = page::lazy_rows(&d.snapshots).into();
        self.datashares.rows.items = page::lazy_rows(&d.datashares).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.cluster.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Nodes => nodes,
        Tab::Logging => logs,
        Tab::Roles => roles,
        Tab::Snapshots => snapshots,
        Tab::Datashares => datashares,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a RedshiftClusterDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Logging => d.logging.as_ref().err().map(String::as_str),
            Tab::Snapshots => page::lazy_error(&d.snapshots).map(String::as_str),
            Tab::Datashares => page::lazy_error(&d.datashares).map(String::as_str),
            Tab::Nodes | Tab::Roles | Tab::Tags => None,
        }
    }

    /// Snapshots and Datashares each read the first time they are shown; the other tabs come with the cluster.
    fn read_tab(
        config: &AwsConfig,
        row: &RedshiftCluster,
        d: &RedshiftClusterDetail,
        tab: usize,
    ) -> Option<page::TabRead<RedshiftClusterDetail>> {
        let c = RedshiftClient::new(config.clone());
        let id = row.id.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Snapshots if d.snapshots.is_none() => {
                page::tab_read(async move { c.snapshots(&id).await }, |d, rows| {
                    d.snapshots = Some(rows)
                })
            }
            Tab::Datashares if d.datashares.is_none() => {
                let namespace = d.cluster.namespace_arn.clone();
                page::tab_read(async move { c.datashares(&namespace).await }, |d, rows| {
                    d.datashares = Some(rows)
                })
            }
            _ => return None,
        })
    }

    fn list_style(text: &str) -> Style {
        STATES.style(text)
    }

    fn fields(
        source: &RedshiftCluster,
        detail: Option<&RedshiftClusterDetail>,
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
            Tab::Nodes => {
                let texts = Texts {
                    title: "Nodes",
                    placeholder: "Filter nodes",
                    no_items: "This cluster lists no nodes.",
                };
                let table = &self.nodes;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Logging => {
                let texts = Texts {
                    title: "Audit logging",
                    placeholder: "Filter logs",
                    no_items: "This cluster writes no audit logs.",
                };
                let table = &self.logs;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Roles => {
                let texts = Texts {
                    title: "IAM roles",
                    placeholder: "Filter roles",
                    no_items: "This cluster can assume no IAM role.",
                };
                let table = &self.roles;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Snapshots => {
                let texts = Texts {
                    title: "Snapshots",
                    placeholder: "Filter snapshots",
                    no_items: "This cluster has no snapshots.",
                };
                let table = &self.snapshots;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Datashares => {
                let texts = Texts {
                    title: "Datashares",
                    placeholder: "Filter datashares",
                    no_items: "This cluster shares no datashares.",
                };
                let table = &self.datashares;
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

/// The Details pane. The identifier comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &RedshiftCluster,
    detail: Option<&RedshiftClusterDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f =
        |read: fn(&RedshiftCluster) -> String| fresh(status, detail, |d| value(&read(&d.cluster)));
    vec![
        ("Cluster identifier", value(&source.id)),
        ("Status", f(|c| words::sentence(&c.status))),
        ("Availability", f(|c| c.availability.clone())),
        ("ARN", f(|c| c.arn.clone())),
        ("Node type", f(|c| c.node_type.clone())),
        ("Number of nodes", f(|c| number::count(c.nodes))),
        ("Total storage", f(storage)),
        ("Cluster version", f(|c| c.version.clone())),
        ("Database name", f(|c| c.database.clone())),
        ("Endpoint", f(|c| c.endpoint.clone())),
        ("VPC", f(|c| c.vpc_id.clone())),
        ("Subnet group", f(|c| c.subnet_group.clone())),
        ("Availability Zone", f(|c| c.zone.clone())),
        (
            "Security groups",
            f(|c| crate::ui::network::join(&c.security_groups)),
        ),
        ("Publicly accessible", f(|c| flag::yes_no(c.public))),
        ("Encrypted", f(|c| flag::yes_no(c.encrypted))),
        ("KMS key", f(|c| c.kms_key.clone())),
        (
            "Enhanced VPC routing",
            f(|c| flag::enabled(c.enhanced_vpc_routing)),
        ),
        ("Multi-AZ", f(|c| c.multi_az.clone())),
        (
            "Snapshot retention",
            f(|c| number::unit(c.snapshot_retention, "days")),
        ),
        ("Maintenance window", f(|c| c.maintenance_window.clone())),
        ("Admin password secret", f(|c| c.password_secret.clone())),
        ("Created", f(|c| c.created.clone())),
        ("Cluster namespace", f(|c| c.namespace.clone())),
        ("Modify status", f(|c| words::sentence(&c.modify_status))),
        ("Pending modified values", f(|c| c.pending_values.clone())),
        ("Pending actions", f(|c| c.pending_actions.join(", "))),
        ("Cluster revision number", f(|c| c.revision.clone())),
        (
            "Allow version upgrade",
            f(|c| flag::yes_no(c.allow_version_upgrade)),
        ),
        ("Maintenance track", f(|c| c.maintenance_track.clone())),
        ("Next maintenance window", f(|c| c.next_maintenance.clone())),
        (
            "Secondary Availability Zone",
            f(|c| c.secondary_zone.clone()),
        ),
        ("Elastic IP", f(|c| c.elastic_ip.clone())),
        (
            "IP address type",
            f(|c| words::sentence(&c.ip_address_type)),
        ),
        (
            "Availability Zone relocation",
            f(|c| words::sentence(&c.zone_relocation)),
        ),
        ("Parameter group", f(|c| c.parameter_groups.join(", "))),
        (
            "Manual snapshot retention",
            f(|c| number::unit(c.manual_snapshot_retention, "days")),
        ),
        ("Snapshot schedule", f(|c| c.snapshot_schedule.clone())),
        ("Next snapshot", f(|c| c.next_snapshot.clone())),
        (
            "Cross-Region snapshot copy",
            f(|c| c.snapshot_copy_region.clone()),
        ),
        ("Default IAM role", f(|c| c.default_role.clone())),
        (
            "Lakehouse registration",
            f(|c| words::sentence(&c.lakehouse)),
        ),
        ("Catalog ARN", f(|c| c.catalog_arn.clone())),
        (
            "Extra compute for automatic optimization",
            f(|c| words::sentence(&c.extra_compute)),
        ),
        ("Custom domain name", f(|c| c.custom_domain.clone())),
        (
            "Custom domain certificate",
            f(|c| c.custom_domain_certificate.clone()),
        ),
        (
            "Custom domain certificate expiry",
            f(|c| c.custom_domain_expiry.clone()),
        ),
        (
            "Admin password secret KMS key",
            f(|c| c.password_secret_kms_key.clone()),
        ),
        ("Restore status", f(|c| words::sentence(&c.restore_status))),
        (
            "Last audit log delivery",
            fresh(status, detail, |d| {
                value(d.logging.as_ref().map_or("", |l| &l.last_delivery))
            }),
        ),
        (
            "Last audit log failure",
            fresh(status, detail, |d| {
                let failure = d
                    .logging
                    .as_ref()
                    .ok()
                    .map(|l| match l.last_failure.as_str() {
                        "" => String::new(),
                        when => format!("{when} {}", l.last_failure_message)
                            .trim()
                            .to_string(),
                    });
                value(&failure.unwrap_or_default())
            }),
        ),
    ]
}

#[cfg(test)]
mod tests;
