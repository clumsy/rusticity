//! VPC › Network ACLs: the read-only list with the subnets and rule counts
//! of each ACL, then one network ACL with its console tabs: Inbound rules,
//! Outbound rules, Subnet associations and Tags. Enter opens an ACL; one
//! detail read fills every tab, see `rusticity_core::vpc::NetworkAclDetail`.
//! The list and page behavior is shared, see `super::page`.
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
    vpc::{AssociatedSubnet, NetworkAcl, NetworkAclDetail, NetworkAclRule},
    AwsConfig, VpcClient,
};

/// `subnet-1`, or `3 Subnets` as the console counts several.
fn associated(ids: &[String]) -> String {
    match ids {
        [] => String::new(),
        [one] => one.clone(),
        many => format!("{} Subnets", many.len()),
    }
}

fn rules(count: usize, direction: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {direction} rule{plural}")
}

/// The console columns, in console order. Name is not one; the filter
/// matches it, as in the VPC list.
pub(crate) const COLUMNS: Spec<NetworkAcl> = &[
    ("Network ACL ID", |a| a.network_acl_id.clone()),
    ("Associated with", |a| associated(&a.subnets)),
    ("Default", |a| crate::ui::flag::yes_no(a.is_default)),
    ("VPC ID", |a| a.vpc_id.clone()),
    ("Inbound rules count", |a| rules(a.inbound_rules, "Inbound")),
    ("Outbound rules count", |a| {
        rules(a.outbound_rules, "Outbound")
    }),
    ("Owner", |a| a.owner_id.clone()),
];

/// Console tabs, in console order, below the fixed Details pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    InboundRules,
    OutboundRules,
    SubnetAssociations,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::InboundRules,
        Self::OutboundRules,
        Self::SubnetAssociations,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Inbound rules",
        "Outbound rules",
        "Subnet associations",
        "Tags",
    ];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

/// The tables of an entered network ACL.
pub struct Tables {
    pub tab: Tab,
    pub(crate) inbound: Table<NetworkAclRule>,
    pub(crate) outbound: Table<NetworkAclRule>,
    pub(crate) subnets: Table<AssociatedSubnet>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered network ACL.
pub type View = page::View<Tables>;
/// Embedded at `app.network_acls_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = NetworkAcl;
    type Detail = NetworkAclDetail;

    const SERVICE: Service = Service::VpcNetworkAcls;
    const LIST_KEY: &'static str = "inventory:vpc-network-acls";
    const KIND: &'static str = "network-acl";
    const TITLE: &'static str = "Network ACLs";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Network ACLs",
        placeholder: "Filter network ACLs",
        no_items: "No network ACLs in this Region.",
    };
    const LIST_READ: &'static str = "Network ACLs read";
    const PAGE_READ: &'static str = "Network ACL read failed";
    const CONSOLE_LIST: &'static str = "acls:";
    const CONSOLE_PAGE: &'static str = "NetworkAclDetails:networkAclId=";

    fn state(app: &App) -> &State {
        &app.network_acls_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.network_acls_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, network_acls_state, selected)
    }

    fn list_table() -> Table<NetworkAcl> {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::table(COLUMNS, &all, "Network ACL ID").searching(|a| a.name.clone())
    }

    fn id(row: &NetworkAcl) -> &str {
        &row.network_acl_id
    }

    fn arn(row: &NetworkAcl) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<NetworkAcl>> {
        VpcClient::new(config).list_network_acls().await
    }

    fn read_page(
        config: AwsConfig,
        row: &NetworkAcl,
    ) -> impl std::future::Future<Output = anyhow::Result<NetworkAclDetail>> + Send + 'static {
        let (id, vpc) = (row.network_acl_id.clone(), row.vpc_id.clone());
        async move { VpcClient::new(config).network_acl_details(&id, &vpc).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            inbound: super::subnets::rules(super::subnets::INBOUND_COLUMNS),
            outbound: super::subnets::rules(super::subnets::OUTBOUND_COLUMNS),
            subnets: super::route_tables::subnet_table(),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.inbound.clear();
        self.outbound.clear();
        self.subnets.clear();
        self.tags.clear();
    }

    fn fill(&mut self, d: &NetworkAclDetail) {
        self.inbound.rows.items = d.inbound.clone().into();
        self.outbound.rows.items = d.outbound.clone().into();
        self.subnets.rows.items = d.subnets.clone().unwrap_or_default().into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match self.tab {
            Tab::InboundRules => &self.inbound,
            Tab::OutboundRules => &self.outbound,
            Tab::SubnetAssociations => &self.subnets,
            Tab::Tags => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match self.tab {
            Tab::InboundRules => &mut self.inbound,
            Tab::OutboundRules => &mut self.outbound,
            Tab::SubnetAssociations => &mut self.subnets,
            Tab::Tags => &mut self.tags,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            Tab::InboundRules => crate::spec_table::input(&mut self.inbound, keys, action),
            Tab::OutboundRules => crate::spec_table::input(&mut self.outbound, keys, action),
            Tab::SubnetAssociations => crate::spec_table::input(&mut self.subnets, keys, action),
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

    fn section_error<'a>(&self, d: &'a NetworkAclDetail) -> Option<&'a str> {
        match self.tab {
            Tab::SubnetAssociations => d.subnets.as_ref().err().map(String::as_str),
            _ => None,
        }
    }

    fn fields(
        source: &NetworkAcl,
        detail: Option<&NetworkAclDetail>,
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
            Tab::InboundRules => tab_table(
                frame,
                app,
                &self.inbound,
                texts(
                    "Inbound rules",
                    "Filter inbound rules",
                    "No inbound rules in this network ACL.",
                ),
                status,
                error,
                section,
                area,
            ),
            Tab::OutboundRules => tab_table(
                frame,
                app,
                &self.outbound,
                texts(
                    "Outbound rules",
                    "Filter outbound rules",
                    "No outbound rules in this network ACL.",
                ),
                status,
                error,
                section,
                area,
            ),
            Tab::SubnetAssociations => tab_table(
                frame,
                app,
                &self.subnets,
                texts(
                    "Subnet associations",
                    "Filter subnets",
                    "No subnets are associated with this network ACL.",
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
                    "No tags are associated with this network ACL.",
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

/// True on an entered network ACL.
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

/// Tests: the ARN `y` copies, the entered ACL, else the selected row.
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

/// The Details pane, in console order. The ACL ID comes from the entered
/// row; every other field only from the fresh read.
pub(crate) fn fields(
    source: &NetworkAcl,
    detail: Option<&NetworkAclDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&NetworkAcl) -> String| fresh(status, detail, |d| read(&d.acl));
    vec![
        ("Network ACL ID", value(&source.network_acl_id)),
        ("Associated with", f(|a| value(&associated(&a.subnets)))),
        (
            "Default",
            f(|a| value(&crate::ui::flag::yes_no(a.is_default))),
        ),
        ("VPC ID", f(|a| value(&a.vpc_id))),
        ("Owner", f(|a| value(&a.owner_id))),
    ]
}
