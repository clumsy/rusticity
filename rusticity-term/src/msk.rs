//! MSK › Clusters: the Amazon MSK clusters of the Region, provisioned and
//! serverless, on the shared spec table, then one cluster with its Details
//! and its Brokers, Bootstrap servers, Operations and Tags tabs. Enter opens
//! a cluster; one read fills the page, its brokers, bootstrap servers and
//! operations failing on their own, see `rusticity_core::msk::ClusterDetail`.
//! A cluster goes by its ARN, as one opened from its ARN does. No topic,
//! message or secret value is read and nothing is changed. The list and page
//! behavior is shared, see `crate::vpc::page`.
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
    finder::ResourceKind,
    msk::{BootstrapServers, Broker, Cluster, ClusterDetail, Operation},
    AwsConfig, MskClient,
};

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Cluster> = &[
    ("Cluster name", |c| c.name.clone()),
    ("Status", |c| words::sentence(&c.state)),
    ("Cluster type", |c| words::sentence(&c.cluster_type)),
    ("Apache Kafka version", |c| c.kafka_version.clone()),
    ("Broker type", |c| c.broker_type.clone()),
    ("Number of brokers", |c| number::count(c.brokers)),
    ("Creation time", |c| c.created.clone()),
    ("ARN", |c| c.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Cluster name",
    "Status",
    "Cluster type",
    "Apache Kafka version",
    "Broker type",
    "Number of brokers",
    "Creation time",
];

/// `2` for broker ID `2.0`, as the console numbers brokers.
fn broker_id(b: &Broker) -> String {
    number::count(b.id.map(|id| id as i64))
}

/// The Brokers columns.
pub(crate) const BROKER_COLUMNS: Spec<Broker> = &[
    ("Broker ID", broker_id),
    ("Client subnet", |b| b.client_subnet.clone()),
    ("Client VPC IP address", |b| b.client_ip.clone()),
    ("Instance type", |b| b.instance_type.clone()),
    ("Endpoints", |b| b.endpoints.join(", ")),
    ("Network interface", |b| b.eni.clone()),
];

/// The Bootstrap servers columns.
pub(crate) const BOOTSTRAP_COLUMNS: Spec<BootstrapServers> = &[
    ("Authentication type", |b| b.authentication.to_string()),
    ("Network", |b| b.network.to_string()),
    ("Bootstrap servers", |b| b.servers.clone()),
];

/// The Operations columns.
pub(crate) const OPERATION_COLUMNS: Spec<Operation> = &[
    ("Operation type", |o| words::sentence(&o.operation_type)),
    ("Status", |o| words::sentence(&o.state)),
    ("Start time", |o| o.start.clone()),
    ("End time", |o| o.end.clone()),
    ("Operation ARN", |o| o.arn.clone()),
];

/// Active green; changing yellow; failed and going away red.
pub(crate) const STATES: Palette = Palette {
    good: &["Active", "Update complete", "Create complete"],
    busy: &[
        "Creating",
        "Updating",
        "Maintenance",
        "Rebooting broker",
        "Healing",
        "Pending",
        "Update in progress",
    ],
    bad: &["Failed", "Deleting", "Update failed"],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Brokers,
    Bootstrap,
    Operations,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Brokers, Self::Bootstrap, Self::Operations, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Brokers", "Bootstrap servers", "Operations", "Tags"];
}

/// The tables of an entered cluster.
pub struct Tables {
    pub tab: Tab,
    pub(crate) brokers: Table<Broker>,
    pub(crate) bootstrap: Table<BootstrapServers>,
    pub(crate) operations: Table<Operation>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered cluster.
pub type View = page::View<Tables>;
/// Embedded at `app.msk_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Cluster;
    type Detail = ClusterDetail;

    const SERVICE: Service = Service::MskClusters;
    const ROOT: &'static str = "MSK";
    const LIST_KEY: &'static str = "inventory:msk-clusters";
    const READ_PREFIX: &'static str = "msk";
    const KIND: &'static str = "cluster";
    const TITLE: &'static str = "Clusters";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Clusters",
        placeholder: "Search clusters",
        no_items: "No MSK clusters in this Region.",
    };
    const FINDER: Option<ResourceKind> = Some(ResourceKind::MskCluster);
    const LIST_READ: &'static str = "MSK clusters read";
    const PAGE_READ: &'static str = "MSK cluster read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Cluster>) -> String {
        let route = match entered {
            Some(c) => format!("/cluster/{}/view", component(&c.arn)),
            None => "/clusters".into(),
        };
        ConsoleUrl::regional(region, "/msk/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.msk_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.msk_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, msk_state, selected)
    }

    fn list_table() -> Table<Cluster> {
        list::table(COLUMNS, SHOWN, "Cluster name")
    }

    /// The ARN, as every call and a cluster opened from its ARN name it:
    /// two clusters may share a name across their lifetimes.
    fn id(row: &Cluster) -> &str {
        &row.arn
    }

    /// The console names a cluster by its name.
    fn label(row: &Cluster) -> String {
        row.name.clone()
    }

    fn arn(row: &Cluster) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Cluster>> {
        MskClient::new(config).list_clusters().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Cluster,
    ) -> impl std::future::Future<Output = anyhow::Result<ClusterDetail>> + Send + 'static {
        let arn = row.arn.clone();
        async move { MskClient::new(config).cluster_details(&arn).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            brokers: Table::new(BROKER_COLUMNS),
            bootstrap: Table::new(BOOTSTRAP_COLUMNS),
            operations: Table::new(OPERATION_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.brokers.clear();
        self.bootstrap.clear();
        self.operations.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &ClusterDetail) {
        self.brokers.rows.items = page::lazy_rows(&d.brokers).into();
        self.bootstrap.rows.items = page::lazy_rows(&d.bootstrap).into();
        self.operations.rows.items = page::lazy_rows(&d.operations).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Brokers => brokers,
        Tab::Bootstrap => bootstrap,
        Tab::Operations => operations,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a ClusterDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Brokers => page::lazy_error(&d.brokers),
            Tab::Bootstrap => page::lazy_error(&d.bootstrap),
            Tab::Operations => page::lazy_error(&d.operations),
            Tab::Tags => None,
        };
        error.map(String::as_str)
    }

    /// Brokers, Bootstrap and Operations each read the first time they are
    /// shown; Tags come with the cluster.
    fn read_tab(
        config: &AwsConfig,
        row: &Cluster,
        d: &ClusterDetail,
        tab: usize,
    ) -> Option<page::TabRead<ClusterDetail>> {
        let msk = MskClient::new(config.clone());
        let arn = row.arn.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Brokers if d.brokers.is_none() => {
                let provisioned = MskClient::provisioned(d);
                page::tab_read(
                    async move { msk.brokers(&arn, provisioned).await },
                    |d, rows| d.brokers = Some(rows),
                )
            }
            Tab::Bootstrap if d.bootstrap.is_none() => {
                page::tab_read(async move { msk.bootstrap(&arn).await }, |d, rows| {
                    d.bootstrap = Some(rows)
                })
            }
            Tab::Operations if d.operations.is_none() => {
                page::tab_read(async move { msk.operations(&arn).await }, |d, rows| {
                    d.operations = Some(rows)
                })
            }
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
            Tab::Brokers => {
                let texts = Texts {
                    title: "Brokers",
                    placeholder: "Filter brokers",
                    no_items: "This cluster has no brokers to show.",
                };
                let table = &self.brokers;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Bootstrap => {
                let texts = Texts {
                    title: "Bootstrap servers",
                    placeholder: "Filter bootstrap servers",
                    no_items: "This cluster has no bootstrap servers.",
                };
                let table = &self.bootstrap;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Operations => {
                let texts = Texts {
                    title: "Operations",
                    placeholder: "Filter operations",
                    no_items: "No operations on this cluster.",
                };
                let table = &self.operations;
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

/// The monitoring level as the console names it.
fn monitoring(level: &str) -> String {
    match level {
        "DEFAULT" => "Basic monitoring".into(),
        "PER_BROKER" => "Enhanced broker-level monitoring".into(),
        "PER_TOPIC_PER_BROKER" => "Enhanced topic-level monitoring".into(),
        "PER_TOPIC_PER_PARTITION" => "Enhanced partition-level monitoring".into(),
        other => words::sentence(other),
    }
}

/// The encryption between clients and brokers as the console names it.
fn client_broker(mode: &str) -> String {
    match mode {
        "TLS" => "TLS encryption".into(),
        "TLS_PLAINTEXT" => "TLS and plaintext".into(),
        "PLAINTEXT" => "Plaintext".into(),
        other => words::sentence(other),
    }
}

/// The storage mode as the console names it.
fn storage_mode(mode: &str) -> String {
    match mode {
        "LOCAL" => "EBS storage only".into(),
        "TIERED" => "Tiered storage and EBS storage".into(),
        other => words::sentence(other),
    }
}

/// The Prometheus exporters turned on: `JMX Exporter, Node Exporter`;
/// `Disabled` when the API says both are off.
fn open_monitoring(d: &ClusterDetail) -> String {
    let on: Vec<&str> = [
        ("JMX Exporter", d.jmx_exporter),
        ("Node Exporter", d.node_exporter),
    ]
    .into_iter()
    .filter(|(_, on)| *on == Some(true))
    .map(|(name, _)| name)
    .collect();
    match (on.is_empty(), d.jmx_exporter.or(d.node_exporter)) {
        (false, _) => on.join(", "),
        (true, Some(_)) => flag::enabled(Some(false)),
        (true, None) => String::new(),
    }
}

/// `s3://bucket/prefix` of the broker logs.
fn log_bucket(d: &ClusterDetail) -> String {
    match (d.log_bucket.as_str(), d.log_prefix.as_str()) {
        ("", _) => String::new(),
        (bucket, "") => format!("s3://{bucket}"),
        (bucket, prefix) => format!("s3://{bucket}/{prefix}"),
    }
}

/// The Details pane. The name comes from the entered row; every other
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
        ("Status", f(|d| words::sentence(&d.cluster.state))),
        ("Status message", f(|d| d.state_message.clone())),
        (
            "Cluster type",
            f(|d| words::sentence(&d.cluster.cluster_type)),
        ),
        ("ARN", f(|d| d.cluster.arn.clone())),
        ("Creation time", f(|d| d.cluster.created.clone())),
        (
            "Apache Kafka version",
            f(|d| d.cluster.kafka_version.clone()),
        ),
        ("Metadata mode", f(|d| d.metadata_mode.to_string())),
        ("Broker type", f(|d| d.cluster.broker_type.clone())),
        (
            "Total number of brokers",
            f(|d| number::count(d.cluster.brokers)),
        ),
        (
            "EBS storage volume per broker",
            f(|d| number::unit(d.storage_per_broker, "GiB")),
        ),
        ("Storage mode", f(|d| storage_mode(&d.storage_mode))),
        (
            "Encryption between clients and brokers",
            f(|d| client_broker(&d.client_broker_encryption)),
        ),
        (
            "Encryption within the cluster",
            f(|d| flag::enabled(d.in_cluster_encryption)),
        ),
        ("Encryption at rest KMS key", f(|d| d.kms_key.clone())),
        ("Authentication", f(|d| d.authentication.join(", "))),
        (
            "Private certificate authorities",
            f(|d| d.certificate_authorities.join(", ")),
        ),
        ("Monitoring level", f(|d| monitoring(&d.monitoring))),
        ("Open monitoring with Prometheus", f(open_monitoring)),
        ("CloudWatch Logs log group", f(|d| d.log_group.clone())),
        ("S3 bucket", f(log_bucket)),
        ("Firehose stream", f(|d| d.firehose_stream.clone())),
        ("Configuration ARN", f(|d| d.configuration_arn.clone())),
        (
            "Configuration revision",
            f(|d| number::count(d.configuration_revision)),
        ),
        ("Subnets", f(|d| crate::ui::network::join(&d.subnets))),
        (
            "Security groups",
            f(|d| crate::ui::network::join(&d.security_groups)),
        ),
        ("Active operation", f(|d| d.active_operation.clone())),
    ]
}

#[cfg(test)]
mod tests;
