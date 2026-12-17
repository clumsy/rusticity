//! Amazon MQ › Brokers: the brokers of the Region on the shared spec table,
//! then one broker with its Details and its Users, Configurations and Tags
//! tabs. Enter opens a broker; one read fills the page, its users and
//! configuration revisions failing on their own, see
//! `rusticity_core::mq::BrokerDetail`. A broker goes by its broker ID, as
//! one opened from its ARN does. No password, message or queue is read and
//! nothing is changed. The list and page behavior is shared, see
//! `crate::vpc::page`.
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
use rusticity_core::finder::ResourceKind;
use rusticity_core::{
    mq::{Broker, BrokerDetail, Revision, User},
    AwsConfig, MqClient,
};

/// The console columns the list reads. ListBrokers returns no engine
/// version: the page shows it.
pub(crate) const COLUMNS: Spec<Broker> = &[
    ("Broker name", |b| b.name.clone()),
    ("Status", |b| words::sentence(&b.state)),
    ("Engine type", |b| engine(&b.engine_type)),
    ("Deployment mode", |b| words::sentence(&b.deployment_mode)),
    ("Instance type", |b| b.instance_type.clone()),
    ("Created", |b| b.created.clone()),
    ("ARN", |b| b.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Broker name",
    "Status",
    "Engine type",
    "Deployment mode",
    "Instance type",
    "Created",
];

/// The engine as the console names it.
fn engine(raw: &str) -> String {
    match raw {
        "ACTIVEMQ" => "ActiveMQ".into(),
        "RABBITMQ" => "RabbitMQ".into(),
        other => words::sentence(other),
    }
}

/// The Users columns: never a password.
pub(crate) const USER_COLUMNS: Spec<User> = &[
    ("Username", |u| u.username.clone()),
    ("Pending change", |u| words::sentence(&u.pending_change)),
];

/// The Configurations columns: the revisions of the current configuration.
pub(crate) const REVISION_COLUMNS: Spec<Revision> = &[
    ("Revision", |r| number::count(r.revision)),
    ("Created", |r| r.created.clone()),
    ("Description", |r| r.description.clone()),
];

/// Running green; changing yellow; failed and going away red.
pub(crate) const STATES: Palette = Palette {
    good: &["Running"],
    busy: &["Creation in progress", "Reboot in progress"],
    bad: &[
        "Creation failed",
        "Deletion in progress",
        "Critical action required",
    ],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Users,
    Configurations,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Users, Self::Configurations, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Users", "Configurations", "Tags"];
}

/// The tables of an entered broker.
pub struct Tables {
    pub tab: Tab,
    pub(crate) users: Table<User>,
    pub(crate) revisions: Table<Revision>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered broker.
pub type View = page::View<Tables>;
/// Embedded at `app.mq_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Broker;
    type Detail = BrokerDetail;

    const SERVICE: Service = Service::MqBrokers;
    const ROOT: &'static str = "Amazon MQ";
    const LIST_KEY: &'static str = "inventory:mq-brokers";
    const READ_PREFIX: &'static str = "mq";
    const KIND: &'static str = "broker";
    const TITLE: &'static str = "Brokers";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Brokers",
        placeholder: "Search brokers",
        no_items: "No Amazon MQ brokers in this Region.",
    };
    const LIST_READ: &'static str = "Amazon MQ brokers read";
    const PAGE_READ: &'static str = "Amazon MQ broker read failed";
    const FINDER: Option<ResourceKind> = Some(ResourceKind::MqBroker);

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Broker>) -> String {
        let route = match entered {
            Some(b) => format!("/brokers/{}", b.id),
            None => "/brokers".into(),
        };
        ConsoleUrl::regional(region, "/amazon-mq/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.mq_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.mq_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, mq_state, selected)
    }

    fn list_table() -> Table<Broker> {
        list::table(COLUMNS, SHOWN, "Broker name")
    }

    /// The broker ID, as every call and a broker opened from its ARN name
    /// it: two brokers may share a name across their lifetimes.
    fn id(row: &Broker) -> &str {
        &row.id
    }

    /// The console names a broker by its name.
    fn label(row: &Broker) -> String {
        row.name.clone()
    }

    fn arn(row: &Broker) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Broker>> {
        MqClient::new(config).list_brokers().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Broker,
    ) -> impl std::future::Future<Output = anyhow::Result<BrokerDetail>> + Send + 'static {
        let id = row.id.clone();
        async move { MqClient::new(config).broker_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            users: Table::new(USER_COLUMNS),
            revisions: Table::new(REVISION_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.users.clear();
        self.revisions.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &BrokerDetail) {
        self.users.rows.items = page::lazy_rows(&d.users).into();
        self.revisions.rows.items = page::lazy_rows(&d.revisions).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Users => users,
        Tab::Configurations => revisions,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a BrokerDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Users => page::lazy_error(&d.users),
            Tab::Configurations => page::lazy_error(&d.revisions),
            Tab::Tags => None,
        };
        error.map(String::as_str)
    }

    /// Users and Configurations each read the first time they are shown; Tags come with the broker.
    fn read_tab(
        config: &AwsConfig,
        row: &Broker,
        d: &BrokerDetail,
        tab: usize,
    ) -> Option<page::TabRead<BrokerDetail>> {
        let c = MqClient::new(config.clone());
        let id = row.id.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Users if d.users.is_none() => {
                page::tab_read(async move { c.users(&id).await }, |d, rows| {
                    d.users = Some(rows)
                })
            }
            Tab::Configurations if d.revisions.is_none() => {
                let configuration = d.configuration_id.clone();
                page::tab_read(
                    async move { c.revisions(&configuration).await },
                    |d, rows| d.revisions = Some(rows),
                )
            }
            _ => return None,
        })
    }

    fn list_style(text: &str) -> Style {
        STATES.style(text)
    }

    fn fields(
        source: &Broker,
        detail: Option<&BrokerDetail>,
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
            Tab::Users => {
                let texts = Texts {
                    title: "Users",
                    placeholder: "Filter users",
                    no_items: "This broker has no users to show.",
                };
                let table = &self.users;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Configurations => {
                let texts = Texts {
                    title: "Configurations",
                    placeholder: "Filter configuration revisions",
                    no_items: "This broker has no configuration revisions.",
                };
                let table = &self.revisions;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this broker.",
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
    source: &Broker,
    detail: Option<&BrokerDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&BrokerDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Broker name", value(&source.name)),
        ("Status", f(|d| words::sentence(&d.broker.state))),
        ("Broker ID", f(|d| d.broker.id.clone())),
        ("ARN", f(|d| d.broker.arn.clone())),
        ("Created", f(|d| d.broker.created.clone())),
        ("Engine type", f(|d| engine(&d.broker.engine_type))),
        ("Engine version", f(|d| d.engine_version.clone())),
        (
            "Pending engine version",
            f(|d| d.pending_engine_version.clone()),
        ),
        (
            "Deployment mode",
            f(|d| words::sentence(&d.broker.deployment_mode)),
        ),
        ("Instance type", f(|d| d.broker.instance_type.clone())),
        ("Storage type", f(|d| d.storage_type.clone())),
        ("Console URL", f(|d| d.console_urls.join(", "))),
        ("Endpoints", f(|d| d.endpoints.join(", "))),
        (
            "Authentication strategy",
            f(|d| words::sentence(&d.authentication_strategy)),
        ),
        (
            "Publicly accessible",
            f(|d| flag::yes_no(d.publicly_accessible)),
        ),
        ("Use AWS owned key", f(|d| flag::yes_no(d.aws_owned_key))),
        ("KMS key", f(|d| d.kms_key.clone())),
        (
            "Maintenance window start time",
            f(|d| d.maintenance_window.clone()),
        ),
        (
            "Auto minor version upgrade",
            f(|d| flag::enabled(d.auto_minor_version_upgrade)),
        ),
        ("General logs", f(|d| flag::enabled(d.general_logs))),
        ("General log group", f(|d| d.general_log_group.clone())),
        ("Audit logs", f(|d| flag::enabled(d.audit_logs))),
        ("Audit log group", f(|d| d.audit_log_group.clone())),
        ("Subnets", f(|d| crate::ui::network::join(&d.subnets))),
        (
            "Security groups",
            f(|d| crate::ui::network::join(&d.security_groups)),
        ),
        ("Configuration ID", f(|d| d.configuration_id.clone())),
        (
            "Configuration revision",
            f(|d| number::count(d.configuration_revision)),
        ),
    ]
}

#[cfg(test)]
mod tests;
