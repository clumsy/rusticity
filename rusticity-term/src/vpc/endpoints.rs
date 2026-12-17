//! VPC › Endpoints: the read-only list of VPC endpoints with the service,
//! type and state of each, then one endpoint with its console tabs:
//! Subnets, Security groups, Route tables, Notifications, Policy and Tags. Enter opens an
//! endpoint; one detail read fills every tab, see
//! `rusticity_core::vpc::VpcEndpointDetail`. The list and page behavior is
//! shared, see `super::page`.
use super::{list, page};
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::CyclicEnum,
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    spec_table::{Keys, Spec, Table, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{
    vpc::{EndpointInterface, EndpointNotification, VpcEndpoint, VpcEndpointDetail},
    AwsConfig, VpcClient,
};

/// The console columns, in console order.
pub(crate) const COLUMNS: Spec<VpcEndpoint> = &[
    ("Name", |e| e.name.clone()),
    ("VPC endpoint ID", |e| e.vpc_endpoint_id.clone()),
    ("VPC ID", |e| e.vpc_id.clone()),
    ("Service name", |e| e.service_name.clone()),
    ("Endpoint type", |e| e.endpoint_type.clone()),
    ("Status", |e| super::state_label(&e.state).0),
    ("Creation time", |e| e.created.clone()),
];

/// `dualstack` as `Dualstack`, `ipv4` as `IPv4`, as the console writes them.
fn ip_type(raw: &str) -> String {
    match raw {
        "ipv4" => "IPv4".into(),
        "ipv6" => "IPv6".into(),
        other => crate::ui::words::spaced(other),
    }
}

/// The Details pane fields, in console order.
const DETAILS: Spec<VpcEndpoint> = &[
    ("Endpoint ID", |e| e.vpc_endpoint_id.clone()),
    ("Status", |e| super::state_label(&e.state).0),
    ("Status message", |e| e.state_message.clone()),
    ("Creation time", |e| e.created.clone()),
    ("VPC ID", |e| e.vpc_id.clone()),
    ("Service name", |e| e.service_name.clone()),
    ("Endpoint type", |e| e.endpoint_type.clone()),
    ("Private DNS names enabled", |e| {
        crate::ui::flag::yes_no(e.private_dns_enabled)
    }),
    ("DNS record IP type", |e| ip_type(&e.dns_record_ip_type)),
    ("Private DNS only for inbound Resolver endpoint", |e| {
        crate::ui::flag::yes_no(e.private_dns_only_for_inbound_resolver_endpoint)
    }),
    ("IP address type", |e| ip_type(&e.ip_address_type)),
    ("DNS names", |e| e.dns_names.join(", ")),
    ("Service network ARN", |e| e.service_network_arn.clone()),
    ("Resource configuration ARN", |e| {
        e.resource_configuration_arn.clone()
    }),
];

/// The Subnets tab: one network interface of the endpoint per row.
pub(crate) const SUBNET_COLUMNS: Spec<EndpointInterface> = &[
    ("Subnet ID", |i| i.subnet_id.clone()),
    ("Availability Zone", |i| i.availability_zone.clone()),
    ("Network interface ID", |i| i.network_interface_id.clone()),
    ("IPv4 address", |i| i.ipv4_address.clone()),
    ("IPv6 address", |i| i.ipv6_address.clone()),
];

/// The Security groups tab: (group ID, group name).
pub(crate) const GROUP_COLUMNS: Spec<(String, String)> = &[
    ("Group ID", |g| g.0.clone()),
    ("Group name", |g| g.1.clone()),
];

/// The Route tables tab of a gateway endpoint.
pub(crate) const ROUTE_TABLE_COLUMNS: Spec<String> = &[("Route table ID", |id| id.clone())];

/// The Notifications tab, in console order.
pub(crate) const NOTIFICATION_COLUMNS: Spec<EndpointNotification> = &[
    ("Notification ID", |n| n.notification_id.clone()),
    ("SNS topic", |n| n.topic_arn.clone()),
    ("Type", |n| n.notification_type.clone()),
    ("Events", |n| n.events.clone()),
    ("State", |n| n.state.clone()),
];

/// The Policy tab: the policy document, one numbered line per row.
pub(crate) const POLICY_COLUMNS: Spec<(usize, String)> = &[("Policy", |line| line.1.clone())];

/// The policy document as the shared document view shows it, one numbered
/// line each: the Policy tab scrolls by moving through these rows.
fn policy_lines(policy: &str) -> Vec<(usize, String)> {
    crate::ui::document::text(policy)
        .lines()
        .map(String::from)
        .enumerate()
        .collect()
}

/// Console tabs, in console order, below the fixed Details pane.
/// Monitoring needs CloudWatch, so it is not shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Subnets,
    SecurityGroups,
    RouteTables,
    Notifications,
    Policy,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Subnets,
        Self::SecurityGroups,
        Self::RouteTables,
        Self::Notifications,
        Self::Policy,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Subnets",
        "Security groups",
        "Route tables",
        "Notifications",
        "Policy",
        "Tags",
    ];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

/// The tables of an entered endpoint.
pub struct Tables {
    pub tab: Tab,
    pub(crate) subnets: Table<EndpointInterface>,
    pub(crate) groups: Table<(String, String)>,
    pub(crate) route_tables: Table<String>,
    pub(crate) notifications: Table<EndpointNotification>,
    /// Lines in document order, by line number; the selected one is the
    /// first on screen.
    pub(crate) policy: Table<(usize, String)>,
    /// The policy document as shown.
    policy_document: Vec<Line<'static>>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered endpoint.
pub type View = page::View<Tables>;
/// Embedded at `app.vpc_endpoints_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = VpcEndpoint;
    type Detail = VpcEndpointDetail;

    const SERVICE: Service = Service::VpcEndpoints;
    const LIST_KEY: &'static str = "inventory:vpc-endpoints";
    const KIND: &'static str = "endpoint";
    const TITLE: &'static str = "Endpoints";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Endpoints",
        placeholder: "Filter endpoints",
        no_items: "No VPC endpoints in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::VpcEndpoint);
    const LIST_READ: &'static str = "VPC endpoints read";
    const PAGE_READ: &'static str = "VPC endpoint read failed";
    const CONSOLE_LIST: &'static str = "Endpoints:";
    const CONSOLE_PAGE: &'static str = "EndpointDetails:vpcEndpointId=";

    fn state(app: &App) -> &State {
        &app.vpc_endpoints_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.vpc_endpoints_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, vpc_endpoints_state, selected)
    }

    fn list_table() -> Table<VpcEndpoint> {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::table(COLUMNS, &all, "VPC endpoint ID")
            .marked()
            .searching(|e| e.name.clone())
    }

    fn identity(row: &VpcEndpoint) -> (&str, String, &str) {
        (&row.vpc_endpoint_id, row.name.clone(), &row.arn)
    }

    fn id(row: &VpcEndpoint) -> &str {
        &row.vpc_endpoint_id
    }

    fn arn(row: &VpcEndpoint) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<VpcEndpoint>> {
        VpcClient::new(config).list_vpc_endpoints().await
    }

    fn read_page(
        config: AwsConfig,
        row: &VpcEndpoint,
    ) -> impl std::future::Future<Output = anyhow::Result<VpcEndpointDetail>> + Send + 'static {
        let id = row.vpc_endpoint_id.clone();
        async move { VpcClient::new(config).vpc_endpoint_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            subnets: Table::new(SUBNET_COLUMNS),
            groups: Table::new(GROUP_COLUMNS),
            route_tables: Table::new(ROUTE_TABLE_COLUMNS),
            notifications: Table::new(NOTIFICATION_COLUMNS),
            policy: Table::new(POLICY_COLUMNS).sorting("Policy", |l| format!("{:08}", l.0)),
            policy_document: Vec::new(),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.subnets.clear();
        self.groups.clear();
        self.route_tables.clear();
        self.notifications.clear();
        self.policy.clear();
        self.policy_document.clear();
        self.tags.clear();
    }

    fn fill(&mut self, d: &VpcEndpointDetail) {
        self.subnets.rows.items = d.interfaces.clone().unwrap_or_default().into();
        self.groups.rows.items = d.endpoint.groups.clone().into();
        self.route_tables.rows.items = d.endpoint.route_table_ids.clone().into();
        self.notifications.rows.items = page::lazy_rows(&d.notifications).into();
        self.policy.rows.items = policy_lines(&d.endpoint.policy).into();
        self.policy_document = crate::ui::document::lines(&d.endpoint.policy);
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Subnets => subnets,
        Tab::SecurityGroups => groups,
        Tab::RouteTables => route_tables,
        Tab::Notifications => notifications,
        Tab::Policy => policy,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a VpcEndpointDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Subnets => d.interfaces.as_ref().err().map(String::as_str),
            Tab::Notifications => page::lazy_error(&d.notifications).map(String::as_str),
            _ => None,
        }
    }

    /// Notifications read the first time they are shown; the other tabs come with the endpoint.
    fn read_tab(
        config: &AwsConfig,
        row: &VpcEndpoint,
        d: &VpcEndpointDetail,
        tab: usize,
    ) -> Option<page::TabRead<VpcEndpointDetail>> {
        let c = VpcClient::new(config.clone());
        let id = row.vpc_endpoint_id.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Notifications if d.notifications.is_none() => page::tab_read(
                async move { c.endpoint_notifications(&id).await },
                |d, rows| d.notifications = Some(rows),
            ),
            _ => return None,
        })
    }

    fn fields(
        source: &VpcEndpoint,
        detail: Option<&VpcEndpointDetail>,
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
        match self.tab {
            Tab::Subnets => tab_table(
                frame,
                app,
                &self.subnets,
                texts(
                    "Subnets",
                    "Filter subnets",
                    "This endpoint has no network interfaces.",
                ),
                status,
                error,
                section,
                area,
            ),
            Tab::SecurityGroups => tab_table(
                frame,
                app,
                &self.groups,
                texts(
                    "Security groups",
                    "Filter security groups",
                    "No security groups are associated with this endpoint.",
                ),
                status,
                error,
                section,
                area,
            ),
            Tab::RouteTables => tab_table(
                frame,
                app,
                &self.route_tables,
                texts(
                    "Route tables",
                    "Filter route tables",
                    "No route tables are associated with this endpoint.",
                ),
                status,
                error,
                section,
                area,
            ),
            Tab::Notifications => tab_table(
                frame,
                app,
                &self.notifications,
                texts(
                    "Notifications",
                    "Filter notifications",
                    "No notifications are set up for this endpoint.",
                ),
                status,
                error,
                section,
                area,
            ),
            Tab::Policy if status.is_ready() && !self.policy_document.is_empty() => {
                crate::ui::document::render(
                    frame,
                    area,
                    "Policy",
                    &self.policy_document,
                    self.policy.rows.selected,
                )
            }
            Tab::Policy => tab_table(
                frame,
                app,
                &self.policy,
                texts("Policy", "Filter policy", "This endpoint has no policy."),
                status,
                error,
                section,
                area,
            ),
            Tab::Tags => tab_table(
                frame,
                app,
                &self.tags,
                texts(
                    "Tags",
                    "Filter tags",
                    "No tags are associated with this endpoint.",
                ),
                status,
                error,
                section,
                area,
            ),
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane, in console order: the endpoint ID from the entered
/// row, every other field only from the fresh read.
pub(crate) fn fields(
    source: &VpcEndpoint,
    detail: Option<&VpcEndpointDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    DETAILS
        .iter()
        .map(|(name, cell)| {
            let text = if *name == "Endpoint ID" {
                value(&cell(source))
            } else {
                fresh(status, detail, |d| value(&cell(&d.endpoint)))
            };
            (*name, text)
        })
        .collect()
}
