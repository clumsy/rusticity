//! VPC › Subnets: the read-only list, with the route table, network ACL and
//! network border group of each subnet, then one subnet with its console
//! tabs: Flow logs, Route table, Network ACL, CIDR reservations and Tags.
//! Enter opens a subnet; one detail
//! read fills every tab, see `rusticity_core::vpc::SubnetDetail`. Network
//! ACL holds the inbound and the outbound rules, one table at a time:
//! `f`/`F` move along its second ribbon. The list and page behavior is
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
    vpc::{CidrReservation, FlowLog, NetworkAclRule, Route, Subnet, SubnetDetail},
    AwsConfig, VpcClient,
};

/// `Yes` for a public subnet, `No` for a private one, as the console shows
/// it; unknown while its route table is.
fn internet_access(s: &Subnet) -> String {
    if s.route_table == "Unavailable" {
        "Unavailable".into()
    } else {
        crate::ui::flag::yes_no(s.internet_access)
    }
}

/// The console columns, in console order.
pub(crate) const COLUMNS: Spec<Subnet> = &[
    ("Name", |s| s.name.clone()),
    ("Subnet ID", |s| s.subnet_id.clone()),
    ("State", |s| super::state_label(&s.state).0),
    ("VPC", |s| s.vpc_id.clone()),
    ("Block Public Access", |s| {
        super::block_public_access_label(&s.block_public_access).0
    }),
    ("Automated internet firewall connectivity type", |s| {
        s.firewall_connectivity.clone()
    }),
    ("Outpost ID", |s| s.outpost_id.clone()),
    ("IPv4 CIDR", |s| s.ipv4_cidr.clone()),
    ("IPv6 CIDR", |s| s.ipv6_cidrs.clone()),
    ("IPv6 CIDR association ID", |s| {
        s.ipv6_association_ids.clone()
    }),
    ("Available IPv4 addresses", |s| {
        crate::ui::number::count(s.available_ipv4)
    }),
    ("Availability Zone", |s| s.availability_zone.clone()),
    ("Availability Zone ID", |s| s.availability_zone_id.clone()),
    ("Network border group", |s| s.network_border_group.clone()),
    ("Route table", |s| s.route_table.clone()),
    ("Internet access", internet_access),
    ("Network ACL", |s| s.network_acl.clone()),
    ("Default subnet", |s| {
        crate::ui::flag::yes_no(s.default_for_az)
    }),
    ("Auto-assign public IPv4 address", |s| {
        crate::ui::flag::yes_no(s.map_public_ip)
    }),
    ("Auto-assign customer-owned IPv4 address", |s| {
        crate::ui::flag::yes_no(s.map_customer_owned_ip)
    }),
    ("Customer-owned IPv4 pool", |s| {
        s.customer_owned_ipv4_pool.clone()
    }),
    ("Auto-assign IPv6 address", |s| {
        crate::ui::flag::yes_no(s.assign_ipv6)
    }),
    ("Owner ID", |s| s.owner_id.clone()),
    ("Subnet ARN", |s| s.arn.clone()),
    ("Enable DNS64", |s| crate::ui::flag::yes_no(s.dns64)),
];

/// Shown at first; the other columns are in preferences.
const VISIBLE: &[&str] = &[
    "Name",
    "Subnet ID",
    "State",
    "VPC",
    "IPv4 CIDR",
    "IPv6 CIDR",
    "Available IPv4 addresses",
    "Availability Zone",
    "Route table",
    "Internet access",
    "Network ACL",
    "Default subnet",
];

/// `ip-name` as `IP name`, `resource-name` as `Resource name`.
fn hostname_type(raw: &str) -> String {
    match raw {
        "ip-name" => "IP name".into(),
        other => crate::ui::words::spaced(other),
    }
}

/// The Details fields the list does not show, after the list columns.
const DETAILS: Spec<Subnet> = &[
    ("IPv6-only", |s| crate::ui::flag::yes_no(s.ipv6_native)),
    ("Hostname type", |s| hostname_type(&s.hostname_type)),
    ("Resource name DNS A record", |s| {
        crate::ui::flag::enabled(s.resource_name_a_record)
    }),
    ("Resource name DNS AAAA record", |s| {
        crate::ui::flag::enabled(s.resource_name_aaaa_record)
    }),
];

/// `cloud-watch-logs` as `CloudWatch Logs`, `s3` as `S3`.
fn destination_type(raw: &str) -> String {
    match raw {
        "cloud-watch-logs" => "CloudWatch Logs".into(),
        "s3" => "S3".into(),
        "kinesis-data-firehose" => "Kinesis Data Firehose".into(),
        other => crate::ui::words::spaced(other),
    }
}

/// The Flow logs table of a VPC or subnet page, in console order.
pub(crate) const FLOW_LOG_COLUMNS: Spec<FlowLog> = &[
    ("Name", |l| l.name.clone()),
    ("Flow log ID", |l| l.flow_log_id.clone()),
    ("Filter", |l| crate::ui::words::sentence(&l.filter)),
    ("Destination type", |l| {
        destination_type(&l.destination_type)
    }),
    ("Destination name", |l| l.destination.clone()),
    ("IAM role ARN", |l| l.iam_role.clone()),
    ("Maximum aggregation interval", |l| {
        crate::ui::duration::seconds(l.max_aggregation_interval.map(i64::from))
    }),
    ("Log line format", |l| l.log_format.clone()),
];

/// The CIDR reservations table, in console order.
pub(crate) const RESERVATION_COLUMNS: Spec<CidrReservation> = &[
    ("CIDR", |r| r.cidr.clone()),
    ("Reservation type", |r| {
        crate::ui::words::capitalize(&r.reservation_type)
    }),
    ("Description", |r| r.description.clone()),
];

/// The Inbound rules table of the Network ACL tab, in console order.
pub(crate) const INBOUND_COLUMNS: Spec<NetworkAclRule> = &[
    ("Rule number", |r| r.rule_number.clone()),
    ("Type", |r| r.rule_type.clone()),
    ("Protocol", |r| r.protocol.clone()),
    ("Port range", |r| r.port_range.clone()),
    ("Source", |r| r.peer.clone()),
    ("Allow/Deny", |r| r.action.clone()),
];

/// The Outbound rules table of the Network ACL tab, in console order.
pub(crate) const OUTBOUND_COLUMNS: Spec<NetworkAclRule> = &[
    ("Rule number", |r| r.rule_number.clone()),
    ("Type", |r| r.rule_type.clone()),
    ("Protocol", |r| r.protocol.clone()),
    ("Port range", |r| r.port_range.clone()),
    ("Destination", |r| r.peer.clone()),
    ("Allow/Deny", |r| r.action.clone()),
];

/// The default rule `*` is evaluated after every numbered rule.
fn rule_order(r: &NetworkAclRule) -> String {
    if r.rule_number == "*" {
        "32767".into()
    } else {
        r.rule_number.clone()
    }
}

/// A rules table, in evaluation order until a column is chosen.
pub(super) fn rules(spec: Spec<NetworkAclRule>) -> Table<NetworkAclRule> {
    Table::new(spec)
        .sorting("Rule number", rule_order)
        .sorted_by(crate::sort::SortOrder::new(
            "Rule number",
            crate::common::SortDirection::Asc,
        ))
}

/// Console tabs, in console order, below the fixed Details pane. Sharing
/// needs another service, so it is not shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    FlowLogs,
    RouteTable,
    NetworkAcl,
    CidrReservations,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::FlowLogs,
        Self::RouteTable,
        Self::NetworkAcl,
        Self::CidrReservations,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Flow logs",
        "Route table",
        "Network ACL",
        "CIDR reservations",
        "Tags",
    ];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

/// The second ribbon of the Network ACL tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rules {
    #[default]
    Inbound,
    Outbound,
}

impl CyclicEnum for Rules {
    const ALL: &'static [Self] = &[Self::Inbound, Self::Outbound];
}

impl Rules {
    const NAMES: &'static [&'static str] = &["Inbound rules", "Outbound rules"];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

/// The tables of an entered subnet.
pub struct Tables {
    pub tab: Tab,
    /// The table the Network ACL tab shows.
    pub rules: Rules,
    pub(crate) flow_logs: Table<FlowLog>,
    pub(crate) routes: Table<Route>,
    pub(crate) inbound: Table<NetworkAclRule>,
    pub(crate) outbound: Table<NetworkAclRule>,
    pub(crate) reservations: Table<CidrReservation>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered subnet.
pub type View = page::View<Tables>;
/// Embedded at `app.subnets_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Subnet;
    type Detail = SubnetDetail;

    const SERVICE: Service = Service::VpcSubnets;
    const LIST_KEY: &'static str = "inventory:vpc-subnets";
    const KIND: &'static str = "subnet";
    const TITLE: &'static str = "Subnets";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Subnets",
        placeholder: "Filter subnets",
        no_items: "No subnets in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::Subnet);
    const LIST_READ: &'static str = "Subnets read";
    const PAGE_READ: &'static str = "Subnet read failed";
    const CONSOLE_LIST: &'static str = "subnets:";
    const CONSOLE_PAGE: &'static str = "SubnetDetails:subnetId=";

    fn state(app: &App) -> &State {
        &app.subnets_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.subnets_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, subnets_state, selected)
    }

    fn list_table() -> Table<Subnet> {
        list::table(COLUMNS, VISIBLE, "Subnet ID")
            .marked()
            .searching(|s| s.name.clone())
    }

    fn identity(row: &Subnet) -> (&str, String, &str) {
        (&row.subnet_id, row.name.clone(), &row.arn)
    }

    fn id(row: &Subnet) -> &str {
        &row.subnet_id
    }

    fn arn(row: &Subnet) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Subnet>> {
        VpcClient::new(config).list_subnets().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Subnet,
    ) -> impl std::future::Future<Output = anyhow::Result<SubnetDetail>> + Send + 'static {
        let (id, vpc) = (row.subnet_id.clone(), row.vpc_id.clone());
        async move { VpcClient::new(config).subnet_details(&id, &vpc).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            rules: Rules::default(),
            flow_logs: Table::new(FLOW_LOG_COLUMNS),
            routes: Table::new(super::route_tables::ROUTE_COLUMNS),
            inbound: rules(INBOUND_COLUMNS),
            outbound: rules(OUTBOUND_COLUMNS),
            reservations: Table::new(RESERVATION_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.flow_logs.clear();
        self.routes.clear();
        self.inbound.clear();
        self.outbound.clear();
        self.reservations.clear();
        self.tags.clear();
    }

    fn fill(&mut self, d: &SubnetDetail) {
        self.flow_logs.rows.items = d.flow_logs.clone().unwrap_or_default().into();
        self.routes.rows.items = d.routes.clone().unwrap_or_default().into();
        self.inbound.rows.items = d.inbound.clone().unwrap_or_default().into();
        self.outbound.rows.items = d.outbound.clone().unwrap_or_default().into();
        self.reservations.rows.items = d.reservations.clone().unwrap_or_default().into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, (tab, rules) {
        (Tab::FlowLogs, _) => flow_logs,
        (Tab::RouteTable, _) => routes,
        (Tab::NetworkAcl, Rules::Inbound) => inbound,
        (Tab::NetworkAcl, Rules::Outbound) => outbound,
        (Tab::CidrReservations, _) => reservations,
        (Tab::Tags, _) => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn tables(&self) -> Option<(&'static [&'static str], usize)> {
        (self.tab == Tab::NetworkAcl).then_some((Rules::NAMES, self.rules as usize))
    }

    fn move_table(&mut self, forward: bool) -> bool {
        if self.tab != Tab::NetworkAcl {
            return false;
        }
        self.rules = self.rules.step(forward);
        true
    }

    fn section_error<'a>(&self, d: &'a SubnetDetail) -> Option<&'a str> {
        match (self.tab, self.rules) {
            (Tab::FlowLogs, _) => d.flow_logs.as_ref().err(),
            (Tab::RouteTable, _) => d.routes.as_ref().err(),
            (Tab::NetworkAcl, Rules::Inbound) => d.inbound.as_ref().err(),
            (Tab::NetworkAcl, Rules::Outbound) => d.outbound.as_ref().err(),
            (Tab::CidrReservations, _) => d.reservations.as_ref().err(),
            (Tab::Tags, _) => None,
        }
        .map(String::as_str)
    }

    fn fields(
        source: &Subnet,
        detail: Option<&SubnetDetail>,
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
        match (self.tab, self.rules) {
            (Tab::FlowLogs, _) => tab_table(
                frame,
                app,
                &self.flow_logs,
                texts(
                    "Flow logs",
                    "Filter flow logs",
                    "No flow logs are published for this subnet.",
                ),
                status,
                error,
                section,
                area,
            ),
            (Tab::CidrReservations, _) => tab_table(
                frame,
                app,
                &self.reservations,
                texts(
                    "CIDR reservations",
                    "Filter CIDR reservations",
                    "No CIDR reservations in this subnet.",
                ),
                status,
                error,
                section,
                area,
            ),
            (Tab::RouteTable, _) => tab_table(
                frame,
                app,
                &self.routes,
                texts(
                    "Routes",
                    "Filter routes",
                    "No routes in the route table of this subnet.",
                ),
                status,
                error,
                section,
                area,
            ),
            (Tab::NetworkAcl, rules) => {
                let (table, title, placeholder) = match rules {
                    Rules::Inbound => (&self.inbound, "Inbound rules", "Filter inbound rules"),
                    Rules::Outbound => (&self.outbound, "Outbound rules", "Filter outbound rules"),
                };
                tab_table(
                    frame,
                    app,
                    table,
                    texts(
                        title,
                        placeholder,
                        "No rules in the network ACL of this subnet.",
                    ),
                    status,
                    error,
                    section,
                    area,
                )
            }
            (Tab::Tags, _) => tab_table(
                frame,
                app,
                &self.tags,
                texts(
                    "Tags",
                    "Filter tags",
                    "No tags are associated with this subnet.",
                ),
                status,
                error,
                section,
                area,
            ),
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action, table_focus_hint);

/// The Details pane: the list columns in console order but Name, then the
/// fields only the page shows and the CIDR reservations; the subnet ID from the entered row and every
/// other field only from the fresh read.
pub(crate) fn fields(
    source: &Subnet,
    detail: Option<&SubnetDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let mut fields: Vec<(&'static str, String)> = COLUMNS
        .iter()
        .chain(DETAILS)
        .filter(|(name, _)| *name != "Name")
        .map(|(name, cell)| {
            let text = if *name == "Subnet ID" {
                value(&cell(source))
            } else {
                fresh(status, detail, |d| value(&cell(&d.subnet)))
            };
            (*name, text)
        })
        .collect();
    for (name, ipv6) in [
        ("IPv4 CIDR reservations", false),
        ("IPv6 CIDR reservations", true),
    ] {
        let text = fresh(status, detail, |d| match &d.reservations {
            Ok(rows) => value(
                &rows
                    .iter()
                    .filter(|r| r.ipv6 == ipv6)
                    .map(|r| r.cidr.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            Err(_) => "unavailable".into(),
        });
        fields.push((name, text));
    }
    fields
}
