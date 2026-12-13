//! VPC › Subnets: the read-only list, with the route table, network ACL and
//! network border group of each subnet, then one subnet with its console
//! tabs: Route table, Network ACL and Tags. Enter opens a subnet; one detail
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
    keymap::Action,
    spec_table::{AnyTable, Keys, Spec, Table, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{
    vpc::{NetworkAclRule, Route, Subnet, SubnetDetail},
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

/// The console columns, in console order. Name is not one; the filter
/// matches it, as in the VPC list.
pub(crate) const COLUMNS: Spec<Subnet> = &[
    ("Subnet ID", |s| s.subnet_id.clone()),
    ("ARN", |s| s.arn.clone()),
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
        s.available_ipv4.map(|n| n.to_string()).unwrap_or_default()
    }),
    ("Availability Zone", |s| s.availability_zone.clone()),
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

/// Console tabs, in console order, below the fixed Details pane. Flow logs,
/// CIDR reservations and Sharing are not read, so they are not shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    RouteTable,
    NetworkAcl,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::RouteTable, Self::NetworkAcl, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Route table", "Network ACL", "Tags"];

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
    pub(crate) routes: Table<Route>,
    pub(crate) inbound: Table<NetworkAclRule>,
    pub(crate) outbound: Table<NetworkAclRule>,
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
        list::table(COLUMNS, VISIBLE, "Subnet ID").searching(|s| s.name.clone())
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
            routes: Table::new(super::route_tables::ROUTE_COLUMNS),
            inbound: rules(INBOUND_COLUMNS),
            outbound: rules(OUTBOUND_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.routes.clear();
        self.inbound.clear();
        self.outbound.clear();
        self.tags.clear();
    }

    fn fill(&mut self, d: &SubnetDetail) {
        self.routes.rows.items = d.routes.clone().unwrap_or_default().into();
        self.inbound.rows.items = d.inbound.clone().unwrap_or_default().into();
        self.outbound.rows.items = d.outbound.clone().unwrap_or_default().into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match (self.tab, self.rules) {
            (Tab::RouteTable, _) => &self.routes,
            (Tab::NetworkAcl, Rules::Inbound) => &self.inbound,
            (Tab::NetworkAcl, Rules::Outbound) => &self.outbound,
            (Tab::Tags, _) => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match (self.tab, self.rules) {
            (Tab::RouteTable, _) => &mut self.routes,
            (Tab::NetworkAcl, Rules::Inbound) => &mut self.inbound,
            (Tab::NetworkAcl, Rules::Outbound) => &mut self.outbound,
            (Tab::Tags, _) => &mut self.tags,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match (self.tab, self.rules) {
            (Tab::RouteTable, _) => crate::spec_table::input(&mut self.routes, keys, action),
            (Tab::NetworkAcl, Rules::Inbound) => {
                crate::spec_table::input(&mut self.inbound, keys, action)
            }
            (Tab::NetworkAcl, Rules::Outbound) => {
                crate::spec_table::input(&mut self.outbound, keys, action)
            }
            (Tab::Tags, _) => crate::spec_table::input(&mut self.tags, keys, action),
        }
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
        (self.tab == Tab::NetworkAcl).then_some((Rules::NAMES, self.rules as usize))
    }

    fn move_table(&mut self, forward: bool) -> bool {
        if self.tab != Tab::NetworkAcl {
            return false;
        }
        self.rules = if forward {
            self.rules.next()
        } else {
            self.rules.prev()
        };
        true
    }

    fn section_error<'a>(&self, d: &'a SubnetDetail) -> Option<&'a str> {
        match (self.tab, self.rules) {
            (Tab::RouteTable, _) => d.routes.as_ref().err(),
            (Tab::NetworkAcl, Rules::Inbound) => d.inbound.as_ref().err(),
            (Tab::NetworkAcl, Rules::Outbound) => d.outbound.as_ref().err(),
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

pub fn active(app: &App) -> bool {
    page::active::<Tables>(app)
}

/// True on an entered subnet.
pub(crate) fn detail_active(app: &App) -> bool {
    page::detail_active::<Tables>(app)
}

/// Status bar label for `f`/`F` while the tab holds two tables.
pub(crate) fn table_focus_hint(app: &App) -> Option<&'static str> {
    page::table_focus_hint::<Tables>(app)
}

/// Tests: the read key of the list.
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

/// Tests: the ARN `y` copies, the entered subnet, else the selected row.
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

/// The Details pane: the list columns in console order (the ARN once), the
/// subnet ID from the entered row and every other field only from the
/// fresh read.
pub(crate) fn fields(
    source: &Subnet,
    detail: Option<&SubnetDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    COLUMNS
        .iter()
        .filter(|(name, _)| *name != "ARN")
        .map(|(name, cell)| {
            let text = if *name == "Subnet ID" {
                value(&cell(source))
            } else {
                fresh(status, detail, |d| value(&cell(&d.subnet)))
            };
            (*name, text)
        })
        .collect()
}
