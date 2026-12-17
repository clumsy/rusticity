//! ElastiCache › Caches: the node-based caches of the Region on the shared
//! spec table (Valkey and Redis OSS replication groups, and Memcached
//! clusters), then one cache with its Details and its Nodes and Tags tabs.
//! Enter opens a cache; one read fills the page, the tags failing on their
//! own, see `rusticity_core::elasticache::CacheDetail`. No data is ever read
//! from a cache. The list and page behavior is shared, see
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
    ui::settings::{section, Setting},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    elasticache::{Backup, CacheDetail, CacheNode, LogDelivery, ServiceUpdate, Shard},
    AwsConfig, Cache, ElastiCacheClient,
};

/// The console columns: those it shows first, then more from the cache.
pub(crate) const COLUMNS: Spec<Cache> = &[
    ("Name", |c| c.name.clone()),
    ("Status", |c| crate::ui::words::spaced(&c.status)),
    ("Engine", |c| engine(&c.engine).into()),
    ("Engine version", |c| c.engine_version.clone()),
    ("Node type", |c| c.node_type.clone()),
    ("Shards", |c| crate::ui::number::count(c.shards)),
    ("Nodes", |c| nodes(c)),
    ("Cluster mode", |c| {
        crate::ui::words::capitalize(&c.cluster_mode)
    }),
    ("Multi-AZ", |c| crate::ui::words::capitalize(&c.multi_az)),
    ("Automatic failover", |c| {
        crate::ui::words::capitalize(&c.automatic_failover)
    }),
    ("Data tiering", |c| {
        crate::ui::words::capitalize(&c.data_tiering)
    }),
    ("Global datastore", |c| c.global_datastore.clone()),
    ("Global datastore role", |c| {
        crate::ui::words::capitalize(&c.global_datastore_role)
    }),
    ("Description", |c| c.description.clone()),
    ("ARN", |c| c.arn.clone()),
    ("Endpoint", |c| c.endpoint.clone()),
    ("Encryption in transit", |c| {
        crate::ui::flag::yes_no(c.transit_encryption)
    }),
    ("Encryption at rest", |c| {
        crate::ui::flag::yes_no(c.at_rest_encryption)
    }),
    ("Date created", |c| c.created.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Name",
    "Status",
    "Engine",
    "Engine version",
    "Node type",
    "Shards",
    "Nodes",
    "Cluster mode",
    "Multi-AZ",
];

/// The Nodes columns.
pub(crate) const NODE_COLUMNS: Spec<CacheNode> = &[
    ("Node name", |n| n.name.clone()),
    ("Shard", |n| n.shard.clone()),
    ("Role", |n| crate::ui::words::capitalize(&n.role)),
    ("Status", |n| crate::ui::words::spaced(&n.status)),
    ("Availability Zone", |n| n.zone.clone()),
    ("Endpoint", |n| n.endpoint.clone()),
    ("Node type", |n| n.node_type.clone()),
    ("Created on", |n| n.created.clone()),
];

pub(crate) const LOG_COLUMNS: Spec<LogDelivery> = &[
    ("Log type", |l| log_type(&l.log_type)),
    ("Log format", |l| crate::ui::words::capitalize(&l.format)),
    ("Destination type", |l| {
        destination_type(&l.destination_type)
    }),
    ("Destination", |l| l.destination.clone()),
    ("Status", |l| crate::ui::words::capitalize(&l.status)),
];

pub(crate) const BACKUP_COLUMNS: Spec<Backup> = &[
    ("Name", |b| b.name.clone()),
    ("Status", |b| crate::ui::words::capitalize(&b.status)),
    ("Source", |b| crate::ui::words::capitalize(&b.source)),
    ("Creation time", |b| b.created.clone()),
    ("Shards", |b| crate::ui::number::count(b.shards)),
];

pub(crate) const UPDATE_COLUMNS: Spec<ServiceUpdate> = &[
    ("Service update name", |u| u.name.clone()),
    ("Status", |u| crate::ui::words::spaced(&u.status)),
    ("Type", |u| crate::ui::words::spaced(&u.kind)),
    ("Severity", |u| crate::ui::words::capitalize(&u.severity)),
    ("Release date", |u| u.released.clone()),
    ("Recommended apply by date", |u| u.apply_by.clone()),
    ("Nodes updated", |u| u.nodes_updated.clone()),
];

pub(crate) const SHARD_COLUMNS: Spec<Shard> = &[
    ("Shard name", |s| s.name.clone()),
    ("Status", |s| crate::ui::words::spaced(&s.status)),
    ("Slots/keyspaces", |s| s.slots.clone()),
    ("Nodes", |s| s.nodes.to_string()),
];

/// The Network and security tab: from the cache, its subnet group read
/// failing on its own, blank until it is read.
fn network_settings(d: &CacheDetail) -> Vec<Setting> {
    let c = &d.cache;
    let group =
        |read: fn(&rusticity_core::elasticache::SubnetGroup) -> String| match &d.subnet_group {
            Some(Ok(g)) => read(g),
            Some(Err(_)) => "Unavailable".into(),
            None => String::new(),
        };
    section(
        "Network and security",
        vec![
            ("Network type", ip_version(&c.network_type)),
            ("IP discovery", ip_version(&c.ip_discovery)),
            ("VPC ID", group(|g| g.vpc_id.clone())),
            ("Subnet group", c.subnet_group.clone()),
            (
                "Subnets",
                group(|g| crate::ui::network::join(&g.subnet_ids)),
            ),
            (
                "Security groups",
                crate::ui::network::join(&c.security_groups),
            ),
            (
                "Transit encryption mode",
                crate::ui::words::capitalize(&c.transit_encryption_mode),
            ),
            ("User group IDs", c.user_groups.join(", ")),
        ],
    )
}

/// The Maintenance and backups tab.
fn maintenance_settings(c: &Cache) -> Vec<Setting> {
    section(
        "Maintenance and backups",
        vec![
            ("Maintenance window", c.maintenance_window.clone()),
            (
                "Auto upgrade minor versions",
                crate::ui::flag::enabled(c.auto_minor_version_upgrade),
            ),
            ("Topic for SNS notification", c.sns_topic.clone()),
            (
                "Backup retention period",
                match c.backup_retention {
                    Some(0) => "Disabled".into(),
                    Some(days) => format!("{days} day(s)"),
                    None => String::new(),
                },
            ),
            ("Backup window", c.backup_window.clone()),
        ],
    )
}

/// `slow-log` -> `Slow log`.
fn log_type(raw: &str) -> String {
    crate::ui::words::spaced(raw)
}

/// `cloudwatch-logs` -> `CloudWatch Logs`.
fn destination_type(raw: &str) -> String {
    match raw {
        "cloudwatch-logs" => "CloudWatch Logs".into(),
        "kinesis-firehose" => "Kinesis Data Firehose".into(),
        other => crate::ui::words::spaced(other),
    }
}

/// `ipv4` -> `IPv4`, `dual_stack` -> `Dual stack`.
fn ip_version(raw: &str) -> String {
    match raw {
        "ipv4" => "IPv4".into(),
        "ipv6" => "IPv6".into(),
        other => crate::ui::words::spaced(other),
    }
}

/// The console name of an engine.
fn engine(raw: &str) -> &str {
    match raw {
        "valkey" => "Valkey",
        "redis" => "Redis OSS",
        "memcached" => "Memcached",
        _ => raw,
    }
}

fn nodes(cache: &Cache) -> String {
    if cache.name.is_empty() {
        String::new()
    } else {
        cache.nodes.len().to_string()
    }
}

/// Available green; changing yellow; failed red.
pub(crate) const STATES: crate::ui::palette::Palette = crate::ui::palette::Palette {
    good: &["Available"],
    busy: &[
        "Creating",
        "Modifying",
        "Snapshotting",
        "Rebooting cluster nodes",
    ],
    bad: &[
        "Deleting",
        "Create failed",
        "Incompatible network",
        "Restore failed",
    ],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Nodes,
    Shards,
    NetworkAndSecurity,
    Logs,
    MaintenanceAndBackups,
    Backups,
    ServiceUpdates,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Nodes,
        Self::Shards,
        Self::NetworkAndSecurity,
        Self::Logs,
        Self::MaintenanceAndBackups,
        Self::Backups,
        Self::ServiceUpdates,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Nodes",
        "Shards",
        "Network and security",
        "Logs",
        "Maintenance and backups",
        "Backups",
        "Service updates",
        "Tags",
    ];
}

/// The tables of an entered cache.
pub struct Tables {
    pub tab: Tab,
    pub(crate) nodes: Table<CacheNode>,
    pub(crate) shards: Table<Shard>,
    pub(crate) network: Table<Setting>,
    pub(crate) logs: Table<LogDelivery>,
    pub(crate) maintenance: Table<Setting>,
    pub(crate) backups: Table<Backup>,
    pub(crate) updates: Table<ServiceUpdate>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered cache.
pub type View = page::View<Tables>;
/// Embedded at `app.elasticache_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Cache;
    type Detail = CacheDetail;

    const SERVICE: Service = Service::ElastiCacheCaches;
    const ROOT: &'static str = "ElastiCache";
    const LIST_KEY: &'static str = "inventory:elasticache-caches";
    const READ_PREFIX: &'static str = "elasticache";
    const KIND: &'static str = "cache";
    const TITLE: &'static str = "Caches";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Caches",
        placeholder: "Search caches",
        no_items: "No node-based caches in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::Cache);
    const LIST_READ: &'static str = "ElastiCache caches read";
    const PAGE_READ: &'static str = "ElastiCache cache read failed";

    /// The console, or the page of `entered` under its engine.
    fn console(region: &str, entered: Option<&Cache>) -> String {
        let url = ConsoleUrl::regional(region, "/elasticache/home").query("region", region);
        match entered {
            Some(c) => {
                let engine = if c.engine.is_empty() {
                    "redis"
                } else {
                    &c.engine
                };
                url.fragment(format!("/{engine}/{}", component(&c.name)))
                    .finish()
            }
            None => url.finish(),
        }
    }

    fn state(app: &App) -> &State {
        &app.elasticache_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.elasticache_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, elasticache_state, selected)
    }

    fn list_table() -> Table<Cache> {
        list::table(COLUMNS, SHOWN, "Name")
            // 10 nodes come after 9.
            .sorting("Nodes", |c| {
                crate::ui::number::sort_key(Some(c.nodes.len() as i64))
            })
            .sorting("Shards", |c| {
                crate::ui::number::sort_key(c.shards.map(|n| n as i64))
            })
    }

    fn id(row: &Cache) -> &str {
        &row.name
    }

    fn arn(row: &Cache) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Cache>> {
        ElastiCacheClient::new(config).list_caches().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Cache,
    ) -> impl std::future::Future<Output = anyhow::Result<CacheDetail>> + Send + 'static {
        let (name, group) = (row.name.clone(), row.group);
        async move {
            let client = ElastiCacheClient::new(config);
            client.cache_details(&name, group).await
        }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            nodes: Table::new(NODE_COLUMNS),
            shards: Table::new(SHARD_COLUMNS),
            network: crate::ui::settings::table(),
            logs: Table::new(LOG_COLUMNS),
            maintenance: crate::ui::settings::table(),
            backups: Table::new(BACKUP_COLUMNS),
            updates: Table::new(UPDATE_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.nodes.clear();
        self.shards.clear();
        self.network.clear();
        self.logs.clear();
        self.maintenance.clear();
        self.backups.clear();
        self.updates.clear();
        self.tags.clear();
    }

    /// A failed read fills no rows: its error shows instead.
    fn fill(&mut self, d: &CacheDetail) {
        self.nodes.rows.items = d.cache.nodes.clone().into();
        self.shards.rows.items = d.cache.shard_list.clone().into();
        crate::ui::settings::fill(&mut self.network, network_settings(d));
        self.logs.rows.items = d.cache.logs.clone().into();
        crate::ui::settings::fill(&mut self.maintenance, maintenance_settings(&d.cache));
        self.backups.rows.items = page::lazy_rows(&d.backups).into();
        self.updates.rows.items = page::lazy_rows(&d.service_updates).into();
        let tags = &page::lazy_rows(&d.tags);
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Nodes => nodes,
        Tab::Shards => shards,
        Tab::NetworkAndSecurity => network,
        Tab::Logs => logs,
        Tab::MaintenanceAndBackups => maintenance,
        Tab::Backups => backups,
        Tab::ServiceUpdates => updates,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a CacheDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Tags => page::lazy_error(&d.tags).map(String::as_str),
            Tab::Backups => page::lazy_error(&d.backups).map(String::as_str),
            Tab::ServiceUpdates => page::lazy_error(&d.service_updates).map(String::as_str),
            Tab::Nodes
            | Tab::Shards
            | Tab::NetworkAndSecurity
            | Tab::Logs
            | Tab::MaintenanceAndBackups => None,
        }
    }

    /// Network and security, Backups, Service updates and Tags each read the first time they are shown; the other tabs come with the cache.
    fn read_tab(
        config: &AwsConfig,
        _row: &Cache,
        d: &CacheDetail,
        tab: usize,
    ) -> Option<page::TabRead<CacheDetail>> {
        let c = ElastiCacheClient::new(config.clone());
        let cache = d.cache.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::NetworkAndSecurity if d.subnet_group.is_none() => page::tab_read(
                async move { c.subnet_group(&cache.subnet_group).await },
                |d, rows| d.subnet_group = Some(rows),
            ),
            Tab::Backups if d.backups.is_none() => {
                page::tab_read(async move { c.backups(&cache).await }, |d, rows| {
                    d.backups = Some(rows)
                })
            }
            Tab::ServiceUpdates if d.service_updates.is_none() => {
                page::tab_read(async move { c.service_updates(&cache).await }, |d, rows| {
                    d.service_updates = Some(rows)
                })
            }
            Tab::Tags if d.tags.is_none() => {
                page::tab_read(async move { c.tags(&cache.arn).await }, |d, rows| {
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
        source: &Cache,
        detail: Option<&CacheDetail>,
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
                    no_items: "This cache has no nodes.",
                };
                let table = &self.nodes;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Shards => {
                let texts = Texts {
                    title: "Shards",
                    placeholder: "Filter shards",
                    no_items: "This cache has no shards.",
                };
                tab_table(
                    frame,
                    app,
                    &self.shards,
                    texts,
                    status,
                    error,
                    section,
                    area,
                )
            }
            Tab::NetworkAndSecurity => {
                let texts = Texts {
                    title: "Network and security",
                    placeholder: "Filter settings",
                    no_items: "No settings.",
                };
                tab_table(
                    frame,
                    app,
                    &self.network,
                    texts,
                    status,
                    error,
                    section,
                    area,
                )
            }
            Tab::MaintenanceAndBackups => {
                let texts = Texts {
                    title: "Maintenance and backups",
                    placeholder: "Filter settings",
                    no_items: "No settings.",
                };
                let table = &self.maintenance;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Logs => {
                let texts = Texts {
                    title: "Logs",
                    placeholder: "Filter logs",
                    no_items: "No log delivery is configured for this cache.",
                };
                tab_table(frame, app, &self.logs, texts, status, error, section, area)
            }
            Tab::Backups => {
                let texts = Texts {
                    title: "Backups",
                    placeholder: "Filter backups",
                    no_items: "This cache has no backups.",
                };
                tab_table(
                    frame,
                    app,
                    &self.backups,
                    texts,
                    status,
                    error,
                    section,
                    area,
                )
            }
            Tab::ServiceUpdates => {
                let texts = Texts {
                    title: "Service updates",
                    placeholder: "Filter service updates",
                    no_items: "No service updates apply to this cache.",
                };
                tab_table(
                    frame,
                    app,
                    &self.updates,
                    texts,
                    status,
                    error,
                    section,
                    area,
                )
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this cache.",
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
    source: &Cache,
    detail: Option<&CacheDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&Cache) -> String| fresh(status, detail, |d| value(&read(&d.cache)));
    vec![
        ("Name", value(&source.name)),
        ("ARN", f(|c| c.arn.clone())),
        ("Status", f(|c| crate::ui::words::spaced(&c.status))),
        ("Description", f(|c| c.description.clone())),
        ("Engine", f(|c| engine(&c.engine).into())),
        ("Engine version", f(|c| c.engine_version.clone())),
        ("Node type", f(|c| c.node_type.clone())),
        ("Shards", f(|c| crate::ui::number::count(c.shards))),
        ("Nodes", f(nodes)),
        (
            "Cluster mode",
            f(|c| crate::ui::words::capitalize(&c.cluster_mode)),
        ),
        ("Multi-AZ", f(|c| crate::ui::words::capitalize(&c.multi_az))),
        (
            "Automatic failover",
            f(|c| crate::ui::words::capitalize(&c.automatic_failover)),
        ),
        (
            "Data tiering",
            f(|c| crate::ui::words::capitalize(&c.data_tiering)),
        ),
        ("Endpoint", f(|c| c.endpoint.clone())),
        ("Reader endpoint", f(|c| c.reader_endpoint.clone())),
        (
            "Global datastore",
            f(
                |c| match (&*c.global_datastore, &*c.global_datastore_role) {
                    (id, "") => id.to_string(),
                    (id, role) => format!("{id} ({})", crate::ui::words::capitalize(role)),
                },
            ),
        ),
        ("Outpost ARN", f(|c| c.outpost_arns.join(", "))),
        (
            "Encryption in transit",
            f(|c| crate::ui::flag::yes_no(c.transit_encryption)),
        ),
        (
            "Encryption at rest",
            f(|c| crate::ui::flag::yes_no(c.at_rest_encryption)),
        ),
        ("KMS key", f(|c| c.kms_key.clone())),
        ("Date created", f(|c| c.created.clone())),
    ]
}

#[cfg(test)]
mod tests;
