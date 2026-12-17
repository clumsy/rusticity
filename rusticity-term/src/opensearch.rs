//! OpenSearch › Domains: the Amazon OpenSearch Service domains of the
//! Region on the shared spec table, then one domain with its Details and its
//! Cluster configuration, Logs, Packages, VPC endpoints and Tags tabs. Enter
//! opens a domain; one read fills the page, its packages, VPC endpoints and
//! tags failing on their own, see
//! `rusticity_core::opensearch::DomainDetail`. No index, document or access
//! policy is ever read. The list and page behavior is shared, see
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
    ui::{flag, number, palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    opensearch::{Domain, DomainDetail, DomainLog, DomainPackage, DomainVpcEndpoint, Nodes},
    AwsConfig, OpenSearchClient,
};

/// The console columns the list reads, then more from the domain.
pub(crate) const COLUMNS: Spec<Domain> = &[
    ("Name", |d| d.name.clone()),
    ("Domain status", |d| status(&d.status)),
    ("Version", |d| version(&d.version)),
    ("Instance type", |d| d.instance_type.clone()),
    ("Data nodes", |d| number::count(d.instance_count)),
    ("Storage", storage),
    ("Endpoint", |d| d.endpoint.clone()),
    ("VPC", |d| d.vpc_id.clone()),
    ("Domain ID", |d| d.id.clone()),
    ("ARN", |d| d.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Name",
    "Domain status",
    "Version",
    "Instance type",
    "Data nodes",
    "Storage",
];

/// The Cluster configuration columns: one row per kind of node.
pub(crate) const NODE_COLUMNS: Spec<Nodes> = &[
    ("Node type", |n| n.role.clone()),
    ("Instance type", |n| n.instance_type.clone()),
    ("Number of nodes", |n| number::count(n.count)),
];

/// The Logs columns: each log the domain can publish.
pub(crate) const LOG_COLUMNS: Spec<DomainLog> = &[
    ("Log type", |l| l.kind.clone()),
    ("Status", |l| flag::enabled(l.enabled)),
    ("CloudWatch Logs log group", |l| l.log_group_arn.clone()),
];

/// The Packages columns.
pub(crate) const PACKAGE_COLUMNS: Spec<DomainPackage> = &[
    ("Package name", |p| p.name.clone()),
    ("Package ID", |p| p.id.clone()),
    ("Package type", |p| words::sentence(&p.kind)),
    ("Association status", |p| words::sentence(&p.status)),
    ("Package version", |p| p.version.clone()),
    ("Reference path", |p| p.reference_path.clone()),
    ("Last updated", |p| p.updated.clone()),
];

/// The VPC endpoints columns.
pub(crate) const ENDPOINT_COLUMNS: Spec<DomainVpcEndpoint> = &[
    ("Endpoint ID", |e| e.id.clone()),
    ("Status", |e| words::sentence(&e.status)),
    ("Owner", |e| e.owner.clone()),
];

/// Active green; changing yellow; isolated red.
pub(crate) const STATES: Palette = Palette {
    good: &["Active"],
    busy: &[
        "Creating",
        "Modifying",
        "Deleting",
        "Updating service software",
        "Upgrading engine version",
    ],
    bad: &["Isolated"],
};

/// The console words of a processing status.
fn status(raw: &str) -> String {
    match raw {
        "UpdatingServiceSoftware" => "Updating service software".into(),
        "UpgradingEngineVersion" => "Upgrading engine version".into(),
        other => other.into(),
    }
}

/// `OpenSearch 2.11` of `OpenSearch_2.11`.
fn version(raw: &str) -> String {
    raw.replacen('_', " ", 1)
}

/// `gp3, 100 GiB` per data node; empty without EBS.
fn storage(d: &Domain) -> String {
    match (d.volume_type.as_str(), d.volume_size) {
        ("", _) => String::new(),
        (kind, size) => match number::unit(size, "GiB") {
            size if size.is_empty() => kind.into(),
            size => format!("{kind}, {size}"),
        },
    }
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Cluster,
    Logs,
    Packages,
    Endpoints,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Cluster,
        Self::Logs,
        Self::Packages,
        Self::Endpoints,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Cluster configuration",
        "Logs",
        "Packages",
        "VPC endpoints",
        "Tags",
    ];
}

/// The tables of an entered domain.
pub struct Tables {
    pub tab: Tab,
    pub(crate) nodes: Table<Nodes>,
    pub(crate) logs: Table<DomainLog>,
    pub(crate) packages: Table<DomainPackage>,
    pub(crate) endpoints: Table<DomainVpcEndpoint>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered domain.
pub type View = page::View<Tables>;
/// Embedded at `app.opensearch_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Domain;
    type Detail = DomainDetail;

    const SERVICE: Service = Service::OpenSearchDomains;
    const ROOT: &'static str = "OpenSearch";
    const LIST_KEY: &'static str = "inventory:opensearch-domains";
    const READ_PREFIX: &'static str = "opensearch";
    const KIND: &'static str = "domain";
    const TITLE: &'static str = "Domains";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Domains",
        placeholder: "Search domains",
        no_items: "No OpenSearch domains in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::OpenSearchDomain);
    const LIST_READ: &'static str = "OpenSearch domains read";
    const PAGE_READ: &'static str = "OpenSearch domain read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Domain>) -> String {
        let route = match entered {
            Some(d) => format!("opensearch/domains/{}", component(&d.name)),
            None => "opensearch/domains".into(),
        };
        ConsoleUrl::regional(region, "/aos/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.opensearch_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.opensearch_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, opensearch_state, selected)
    }

    fn list_table() -> Table<Domain> {
        list::table(COLUMNS, SHOWN, "Name")
    }

    fn id(row: &Domain) -> &str {
        &row.name
    }

    fn arn(row: &Domain) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Domain>> {
        OpenSearchClient::new(config).list_domains().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Domain,
    ) -> impl std::future::Future<Output = anyhow::Result<DomainDetail>> + Send + 'static {
        let name = row.name.clone();
        async move { OpenSearchClient::new(config).domain_details(&name).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            nodes: Table::new(NODE_COLUMNS),
            logs: Table::new(LOG_COLUMNS),
            packages: Table::new(PACKAGE_COLUMNS),
            endpoints: Table::new(ENDPOINT_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.nodes.clear();
        self.logs.clear();
        self.packages.clear();
        self.endpoints.clear();
        self.tags.clear();
    }

    /// A failed tags read fills no rows: its error shows instead.
    fn fill(&mut self, d: &DomainDetail) {
        self.nodes.rows.items = d.domain.nodes.clone().into();
        self.logs.rows.items = d.domain.logs.clone().into();
        self.packages.rows.items = page::lazy_rows(&d.packages).into();
        self.endpoints.rows.items = page::lazy_rows(&d.vpc_endpoints).into();
        let tags = &page::lazy_rows(&d.tags);
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Cluster => nodes,
        Tab::Logs => logs,
        Tab::Packages => packages,
        Tab::Endpoints => endpoints,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a DomainDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Packages => page::lazy_error(&d.packages).map(String::as_str),
            Tab::Endpoints => page::lazy_error(&d.vpc_endpoints).map(String::as_str),
            Tab::Tags => page::lazy_error(&d.tags).map(String::as_str),
            Tab::Cluster | Tab::Logs => None,
        }
    }

    /// Packages, Endpoints and Tags each read the first time they are shown; Cluster and Logs come with the domain.
    fn read_tab(
        config: &AwsConfig,
        row: &Domain,
        d: &DomainDetail,
        tab: usize,
    ) -> Option<page::TabRead<DomainDetail>> {
        let c = OpenSearchClient::new(config.clone());
        let id = row.name.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Packages if d.packages.is_none() => {
                page::tab_read(async move { c.packages(&id).await }, |d, rows| {
                    d.packages = Some(rows)
                })
            }
            Tab::Endpoints if d.vpc_endpoints.is_none() => {
                page::tab_read(async move { c.vpc_endpoints(&id).await }, |d, rows| {
                    d.vpc_endpoints = Some(rows)
                })
            }
            Tab::Tags if d.tags.is_none() => {
                let arn = row.arn.clone();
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
        source: &Domain,
        detail: Option<&DomainDetail>,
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
            Tab::Cluster => {
                let texts = Texts {
                    title: "Cluster configuration",
                    placeholder: "Filter nodes",
                    no_items: "This domain has no nodes.",
                };
                let table = &self.nodes;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Logs => {
                let texts = Texts {
                    title: "Logs",
                    placeholder: "Filter logs",
                    no_items: "This domain publishes no logs.",
                };
                let table = &self.logs;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Packages => {
                let texts = Texts {
                    title: "Packages",
                    placeholder: "Filter packages",
                    no_items: "No packages are associated with this domain.",
                };
                let table = &self.packages;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Endpoints => {
                let texts = Texts {
                    title: "VPC endpoints",
                    placeholder: "Filter VPC endpoints",
                    no_items: "This domain has no VPC endpoints.",
                };
                let table = &self.endpoints;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this domain.",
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
    source: &Domain,
    detail: Option<&DomainDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&Domain) -> String| fresh(status, detail, |d| value(&read(&d.domain)));
    vec![
        ("Name", value(&source.name)),
        ("Domain status", f(|d| self::status(&d.status))),
        ("Version", f(|d| version(&d.version))),
        ("ARN", f(|d| d.arn.clone())),
        ("Domain ID", f(|d| d.id.clone())),
        ("Endpoint", f(|d| d.endpoint.clone())),
        ("Custom endpoint", f(|d| d.custom_endpoint.clone())),
        (
            "Custom endpoint certificate",
            f(|d| d.certificate_arn.clone()),
        ),
        (
            "IP address type",
            f(|d| words::sentence(&d.ip_address_type)),
        ),
        ("VPC", f(|d| d.vpc_id.clone())),
        ("Subnets", f(|d| crate::ui::network::join(&d.subnets))),
        (
            "Security groups",
            f(|d| crate::ui::network::join(&d.security_groups)),
        ),
        ("Instance type", f(|d| d.instance_type.clone())),
        ("Data nodes", f(|d| number::count(d.instance_count))),
        ("Storage", f(storage)),
        ("IOPS", f(|d| number::count(d.iops))),
        ("Throughput", f(|d| number::unit(d.throughput, "MiB/s"))),
        ("Zone awareness", f(|d| flag::enabled(d.zone_awareness))),
        (
            "Availability Zones",
            f(|d| number::count(d.availability_zones)),
        ),
        ("Cold storage", f(|d| flag::enabled(d.cold_storage))),
        ("Multi-AZ with standby", f(|d| flag::enabled(d.standby))),
        (
            "Encryption at rest",
            f(|d| flag::enabled(d.encryption_at_rest)),
        ),
        ("KMS key", f(|d| d.kms_key.clone())),
        (
            "Node-to-node encryption",
            f(|d| flag::enabled(d.node_to_node)),
        ),
        ("Require HTTPS", f(|d| flag::yes_no(d.enforce_https))),
        ("TLS security policy", f(|d| d.tls_policy.clone())),
        (
            "Fine-grained access control",
            f(|d| flag::enabled(d.fine_grained)),
        ),
        (
            "Internal user database",
            f(|d| flag::enabled(d.internal_user_database)),
        ),
        ("SAML authentication", f(|d| flag::enabled(d.saml))),
        ("JWT authentication", f(|d| flag::enabled(d.jwt))),
        ("Cognito user pool", f(|d| d.user_pool_id.clone())),
        (
            "IAM Identity Center",
            f(|d| flag::enabled(d.identity_center)),
        ),
        (
            "Service software version",
            f(|d| d.software_version.clone()),
        ),
        (
            "Service software update available",
            f(|d| flag::yes_no(d.software_update_available)),
        ),
        (
            "Service software update status",
            f(|d| words::sentence(&d.software_update_status)),
        ),
        (
            "Auto software update",
            f(|d| flag::enabled(d.auto_software_update)),
        ),
        ("Auto-Tune", f(|d| words::sentence(&d.auto_tune))),
        ("Off-peak window", f(|d| d.off_peak_window.clone())),
    ]
}

#[cfg(test)]
mod tests;
