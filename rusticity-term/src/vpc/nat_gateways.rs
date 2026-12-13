//! VPC › NAT gateways: the read-only list, zonal and regional, with the
//! primary address of each gateway, then one NAT gateway with its console
//! tabs: Secondary IPv4 addresses and Tags. Enter opens a gateway; one detail
//! read fills every tab, see `rusticity_core::vpc::NatGatewayDetail`. The
//! list and page behavior is shared, see `super::page`.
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
    vpc::{NatAddress, NatGateway, NatGatewayDetail},
    AwsConfig, VpcClient,
};

/// The console columns, in console order. Name is not one; the filter
/// matches it, as in the VPC list.
pub(crate) const COLUMNS: Spec<NatGateway> = &[
    ("NAT gateway ID", |n| n.nat_gateway_id.clone()),
    ("Connectivity type", |n| {
        crate::ui::words::spaced(&n.connectivity_type)
    }),
    ("Availability mode", |n| {
        crate::ui::words::spaced(&n.availability_mode)
    }),
    ("State", |n| super::state_label(&n.state).0),
    ("State message", |n| n.state_message.clone()),
    ("Primary public IPv4 address", |n| {
        n.primary_public_ip.clone()
    }),
    ("Primary private IPv4 address", |n| {
        n.primary_private_ip.clone()
    }),
    ("Primary network interface ID", |n| {
        n.primary_network_interface.clone()
    }),
    ("VPC", |n| n.vpc_id.clone()),
    ("Subnet", |n| n.subnet_id.clone()),
    ("Created", |n| n.created.clone()),
    ("Deleted", |n| n.deleted.clone()),
];

/// `succeeded` -> `Succeeded`; a failed address says why.
fn address_status(a: &NatAddress) -> String {
    match (a.status.as_str(), a.failure_message.as_str()) {
        ("failed", "") => "Failed".into(),
        ("failed", why) => format!("Failed: {why}"),
        (status, _) => crate::ui::words::spaced(status),
    }
}

/// The Secondary IPv4 addresses tab, in console order.
pub(crate) const ADDRESS_COLUMNS: Spec<NatAddress> = &[
    ("Private IPv4 address", |a| a.private_ip.clone()),
    ("Public IPv4 address", |a| a.public_ip.clone()),
    ("Allocation ID", |a| a.allocation_id.clone()),
    ("Association ID", |a| a.association_id.clone()),
    ("Network interface ID", |a| a.network_interface_id.clone()),
    ("Availability Zone", |a| a.availability_zone.clone()),
    ("Status", address_status),
];

/// Console tabs, in console order, below the fixed Details pane.
/// Monitoring is not read, so it is not shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    SecondaryAddresses,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::SecondaryAddresses, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Secondary IPv4 addresses", "Tags"];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

/// The tables of an entered NAT gateway.
pub struct Tables {
    pub tab: Tab,
    pub(crate) addresses: Table<NatAddress>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered NAT gateway.
pub type View = page::View<Tables>;
/// Embedded at `app.nat_gateways_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = NatGateway;
    type Detail = NatGatewayDetail;

    const SERVICE: Service = Service::VpcNatGateways;
    const LIST_KEY: &'static str = "inventory:vpc-nat-gateways";
    const KIND: &'static str = "nat-gateway";
    const TITLE: &'static str = "NAT gateways";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "NAT gateways",
        placeholder: "Filter NAT gateways",
        no_items: "No NAT gateways in this Region.",
    };
    const LIST_READ: &'static str = "NAT gateways read";
    const PAGE_READ: &'static str = "NAT gateway read failed";
    const CONSOLE_LIST: &'static str = "NatGateways:";
    const CONSOLE_PAGE: &'static str = "NatGatewayDetails:natGatewayId=";

    fn state(app: &App) -> &State {
        &app.nat_gateways_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.nat_gateways_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, nat_gateways_state, selected)
    }

    fn list_table() -> Table<NatGateway> {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::table(COLUMNS, &all, "NAT gateway ID").searching(|n| n.name.clone())
    }

    fn id(row: &NatGateway) -> &str {
        &row.nat_gateway_id
    }

    fn arn(row: &NatGateway) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<NatGateway>> {
        VpcClient::new(config).list_nat_gateways().await
    }

    fn read_page(
        config: AwsConfig,
        row: &NatGateway,
    ) -> impl std::future::Future<Output = anyhow::Result<NatGatewayDetail>> + Send + 'static {
        let id = row.nat_gateway_id.clone();
        async move { VpcClient::new(config).nat_gateway_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            addresses: Table::new(ADDRESS_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.addresses.clear();
        self.tags.clear();
    }

    fn fill(&mut self, d: &NatGatewayDetail) {
        self.addresses.rows.items = d.secondary.clone().into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match self.tab {
            Tab::SecondaryAddresses => &self.addresses,
            Tab::Tags => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match self.tab {
            Tab::SecondaryAddresses => &mut self.addresses,
            Tab::Tags => &mut self.tags,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            Tab::SecondaryAddresses => crate::spec_table::input(&mut self.addresses, keys, action),
            Tab::Tags => crate::spec_table::input(&mut self.tags, keys, action),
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

    fn fields(
        source: &NatGateway,
        detail: Option<&NatGatewayDetail>,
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
            Tab::SecondaryAddresses => tab_table(
                frame,
                app,
                &self.addresses,
                texts(
                    "Secondary IPv4 addresses",
                    "Filter addresses",
                    "This NAT gateway has no secondary IPv4 addresses.",
                ),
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
                    "No tags are associated with this NAT gateway.",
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

/// True on an entered NAT gateway.
pub(crate) fn detail_active(app: &App) -> bool {
    page::detail_active::<Tables>(app)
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

/// Tests: the ARN `y` copies, the entered gateway, else the selected row.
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

/// The Details pane, in console order. The gateway ID comes from the
/// entered row; every other field only from the fresh read.
pub(crate) fn fields(
    source: &NatGateway,
    detail: Option<&NatGatewayDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&NatGateway) -> String| fresh(status, detail, |d| read(&d.gateway));
    vec![
        ("NAT gateway ID", value(&source.nat_gateway_id)),
        (
            "Connectivity type",
            f(|n| value(&crate::ui::words::spaced(&n.connectivity_type))),
        ),
        (
            "Availability mode",
            f(|n| value(&crate::ui::words::spaced(&n.availability_mode))),
        ),
        ("State", f(|n| value(&super::state_label(&n.state).0))),
        ("State message", f(|n| value(&n.state_message))),
        ("NAT gateway ARN", f(|n| value(&n.arn))),
        (
            "Primary public IPv4 address",
            f(|n| value(&n.primary_public_ip)),
        ),
        (
            "Primary private IPv4 address",
            f(|n| value(&n.primary_private_ip)),
        ),
        (
            "Primary network interface ID",
            f(|n| value(&n.primary_network_interface)),
        ),
        ("VPC", f(|n| value(&n.vpc_id))),
        ("Subnet", f(|n| value(&n.subnet_id))),
        ("Created", f(|n| value(&n.created))),
        ("Deleted", f(|n| value(&n.deleted))),
    ]
}
