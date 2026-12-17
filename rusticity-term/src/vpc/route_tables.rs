//! VPC › Route tables: the read-only list with each table's explicit subnet
//! and edge associations, then one route table with its console tabs:
//! Routes, Subnet associations, Edge associations, Route propagation and
//! Tags. Enter opens a
//! table; one detail read fills every tab, see
//! `rusticity_core::vpc::RouteTableDetail`. Subnet associations holds two
//! tables, one shown at a time: `f`/`F` move along its second ribbon. The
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
    spec_table::{Keys, Spec, Table, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{
    vpc::{AssociatedSubnet, EdgeAssociation, Propagation, Route, RouteTable, RouteTableDetail},
    AwsConfig, VpcClient,
};

/// The subnet of one explicit association, else how many there are.
fn subnets(ids: &[String]) -> String {
    match ids {
        [] => String::new(),
        [one] => one.clone(),
        many => format!("{} subnets", many.len()),
    }
}

/// The console columns, in console order.
pub(crate) const COLUMNS: Spec<RouteTable> = &[
    ("Name", |r| r.name.clone()),
    ("Route table ID", |r| r.route_table_id.clone()),
    ("Explicit subnet associations", |r| {
        subnets(&r.explicit_subnets)
    }),
    ("Edge associations", |r| r.edge_gateways.join(", ")),
    ("Main", |r| crate::ui::flag::yes_no(Some(r.main))),
    ("VPC", |r| r.vpc_id.clone()),
    ("Owner ID", |r| r.owner_id.clone()),
];

/// `active` -> `Active`; a blackhole route goes nowhere.
fn route_status(raw: &str) -> String {
    match raw {
        "active" => "Active".into(),
        "blackhole" => "Blackhole".into(),
        other => crate::ui::words::spaced(other),
    }
}

/// The Routes tab, in console order.
pub(crate) const ROUTE_COLUMNS: Spec<Route> = &[
    ("Destination", |r| r.destination.clone()),
    ("Target", |r| r.target.clone()),
    ("Status", |r| route_status(&r.status)),
    ("Propagated", |r| {
        crate::ui::flag::yes_no(Some(r.propagated))
    }),
];

/// Both tables of the Subnet associations tab.
pub(crate) const SUBNET_COLUMNS: Spec<AssociatedSubnet> = &[
    ("Name", |s| s.name.clone()),
    ("Subnet ID", |s| s.subnet_id.clone()),
    ("IPv4 CIDR", |s| s.ipv4_cidr.clone()),
    ("IPv6 CIDR", |s| s.ipv6_cidr.clone()),
];

/// The Edge associations tab.
pub(crate) const EDGE_COLUMNS: Spec<EdgeAssociation> = &[
    ("Gateway ID", |e| e.gateway_id.clone()),
    ("Association ID", |e| e.association_id.clone()),
    ("State", |e| crate::ui::words::spaced(&e.state)),
];

/// The Route propagation tab.
pub(crate) const PROPAGATION_COLUMNS: Spec<Propagation> = &[
    ("Virtual private gateway", |p| p.gateway_id.clone()),
    ("Propagation", |p| {
        crate::ui::flag::yes_no(Some(p.propagating))
    }),
];

/// Console tabs, in console order, below the fixed Details pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Routes,
    SubnetAssociations,
    EdgeAssociations,
    RoutePropagation,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Routes,
        Self::SubnetAssociations,
        Self::EdgeAssociations,
        Self::RoutePropagation,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Routes",
        "Subnet associations",
        "Edge associations",
        "Route propagation",
        "Tags",
    ];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

/// The second ribbon of the Subnet associations tab, in console order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Subnets {
    #[default]
    Explicit,
    WithoutExplicit,
}

impl CyclicEnum for Subnets {
    const ALL: &'static [Self] = &[Self::Explicit, Self::WithoutExplicit];
}

impl Subnets {
    const NAMES: &'static [&'static str] = &[
        "Explicit subnet associations",
        "Subnets without explicit associations",
    ];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

/// A subnets table, ordered by subnet ID until a column is chosen.
pub(super) fn subnet_table() -> Table<AssociatedSubnet> {
    Table::new(SUBNET_COLUMNS).sorted_by(crate::sort::SortOrder::new(
        "Subnet ID",
        crate::common::SortDirection::Asc,
    ))
}

/// The tables of an entered route table.
pub struct Tables {
    pub tab: Tab,
    /// The table the Subnet associations tab shows.
    pub subnets: Subnets,
    pub(crate) routes: Table<Route>,
    pub(crate) explicit: Table<AssociatedSubnet>,
    pub(crate) implicit: Table<AssociatedSubnet>,
    pub(crate) edges: Table<EdgeAssociation>,
    pub(crate) propagation: Table<Propagation>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered route table.
pub type View = page::View<Tables>;
/// Embedded at `app.route_tables_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = RouteTable;
    type Detail = RouteTableDetail;

    const SERVICE: Service = Service::VpcRouteTables;
    const LIST_KEY: &'static str = "inventory:vpc-route-tables";
    const KIND: &'static str = "route-table";
    const TITLE: &'static str = "Route tables";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Route tables",
        placeholder: "Filter route tables",
        no_items: "No route tables in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::RouteTable);
    const LIST_READ: &'static str = "Route tables read";
    const PAGE_READ: &'static str = "Route table read failed";
    const CONSOLE_LIST: &'static str = "RouteTables:";
    const CONSOLE_PAGE: &'static str = "RouteTableDetails:RouteTableId=";

    fn state(app: &App) -> &State {
        &app.route_tables_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.route_tables_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, route_tables_state, selected)
    }

    fn list_table() -> Table<RouteTable> {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::table(COLUMNS, &all, "Route table ID").searching(|r| r.name.clone())
    }

    fn identity(row: &RouteTable) -> (&str, String, &str) {
        (&row.route_table_id, row.name.clone(), &row.arn)
    }

    fn id(row: &RouteTable) -> &str {
        &row.route_table_id
    }

    fn arn(row: &RouteTable) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<RouteTable>> {
        VpcClient::new(config).list_route_tables().await
    }

    fn read_page(
        config: AwsConfig,
        row: &RouteTable,
    ) -> impl std::future::Future<Output = anyhow::Result<RouteTableDetail>> + Send + 'static {
        let (id, vpc) = (row.route_table_id.clone(), row.vpc_id.clone());
        async move { VpcClient::new(config).route_table_details(&id, &vpc).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            subnets: Subnets::default(),
            routes: Table::new(ROUTE_COLUMNS),
            explicit: subnet_table(),
            implicit: subnet_table(),
            edges: Table::new(EDGE_COLUMNS),
            propagation: Table::new(PROPAGATION_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.routes.clear();
        self.explicit.clear();
        self.implicit.clear();
        self.edges.clear();
        self.propagation.clear();
        self.tags.clear();
    }

    fn fill(&mut self, d: &RouteTableDetail) {
        self.routes.rows.items = d.routes.clone().into();
        self.explicit.rows.items = page::lazy_rows(&d.explicit_subnets).into();
        self.implicit.rows.items = page::lazy_rows(&d.implicit_subnets).into();
        self.edges.rows.items = d.edges.clone().into();
        self.propagation.rows.items = page::lazy_rows(&d.propagation).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, (tab, subnets) {
        (Tab::Routes, _) => routes,
        (Tab::SubnetAssociations, Subnets::Explicit) => explicit,
        (Tab::SubnetAssociations, Subnets::WithoutExplicit) => implicit,
        (Tab::EdgeAssociations, _) => edges,
        (Tab::RoutePropagation, _) => propagation,
        (Tab::Tags, _) => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn tables(&self) -> Option<(&'static [&'static str], usize)> {
        (self.tab == Tab::SubnetAssociations).then_some((Subnets::NAMES, self.subnets as usize))
    }

    fn move_table(&mut self, forward: bool) -> bool {
        if self.tab != Tab::SubnetAssociations {
            return false;
        }
        self.subnets = self.subnets.step(forward);
        true
    }

    fn section_error<'a>(&self, d: &'a RouteTableDetail) -> Option<&'a str> {
        match (self.tab, self.subnets) {
            (Tab::SubnetAssociations, Subnets::Explicit) => page::lazy_error(&d.explicit_subnets),
            (Tab::SubnetAssociations, Subnets::WithoutExplicit) => {
                page::lazy_error(&d.implicit_subnets)
            }
            (Tab::RoutePropagation, _) => page::lazy_error(&d.propagation),
            _ => None,
        }
        .map(String::as_str)
    }

    /// Subnet associations and Route propagation each read the first time
    /// they are shown; the other tabs come with the table.
    fn read_tab(
        config: &AwsConfig,
        _row: &RouteTable,
        d: &RouteTableDetail,
        tab: usize,
    ) -> Option<page::TabRead<RouteTableDetail>> {
        let c = VpcClient::new(config.clone());
        Some(match Tab::ALL.get(tab)? {
            Tab::SubnetAssociations if d.explicit_subnets.is_none() => {
                let table = d.clone();
                page::tab_read(
                    async move { c.route_table_subnets(&table).await },
                    |d, (explicit, implicit)| {
                        d.explicit_subnets = explicit;
                        d.implicit_subnets = implicit;
                    },
                )
            }
            Tab::RoutePropagation if d.propagation.is_none() => {
                let table = d.clone();
                page::tab_read(
                    async move { c.route_propagation(&table).await },
                    |d, rows| d.propagation = Some(rows),
                )
            }
            _ => return None,
        })
    }

    fn fields(
        source: &RouteTable,
        detail: Option<&RouteTableDetail>,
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
        let (table, texts) =
            match (self.tab, self.subnets) {
                (Tab::Routes, _) => {
                    return tab_table(
                        frame,
                        app,
                        &self.routes,
                        texts("Routes", "Filter routes", "No routes in this route table."),
                        status,
                        error,
                        section,
                        area,
                    )
                }
                (Tab::SubnetAssociations, Subnets::Explicit) => (
                    &self.explicit,
                    texts(
                        "Explicit subnet associations",
                        "Filter subnets",
                        "No subnets are explicitly associated with this route table.",
                    ),
                ),
                (Tab::SubnetAssociations, Subnets::WithoutExplicit) => (
                    &self.implicit,
                    texts(
                        "Subnets without explicit associations",
                        "Filter subnets",
                        "Every subnet of this VPC is explicitly associated with a route table.",
                    ),
                ),
                (Tab::EdgeAssociations, _) => {
                    return tab_table(
                        frame,
                        app,
                        &self.edges,
                        texts(
                            "Edge associations",
                            "Filter edge associations",
                            "No gateways are associated with this route table.",
                        ),
                        status,
                        error,
                        section,
                        area,
                    )
                }
                (Tab::RoutePropagation, _) => return tab_table(
                    frame,
                    app,
                    &self.propagation,
                    texts(
                        "Route propagation",
                        "Filter virtual private gateways",
                        "No virtual private gateway is attached to the VPC of this route table.",
                    ),
                    status,
                    error,
                    section,
                    area,
                ),
                (Tab::Tags, _) => {
                    return tab_table(
                        frame,
                        app,
                        &self.tags,
                        texts(
                            "Tags",
                            "Filter tags",
                            "No tags are associated with this route table.",
                        ),
                        status,
                        error,
                        section,
                        area,
                    )
                }
            };
        tab_table(frame, app, table, texts, status, error, section, area)
    }
}

crate::vpc::page::surface!(Tables, handle_action, table_focus_hint);

/// The Details pane, in console order. The route table ID comes from the
/// entered row; every other field only from the fresh read.
pub(crate) fn fields(
    source: &RouteTable,
    detail: Option<&RouteTableDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&RouteTable) -> String| fresh(status, detail, |d| read(&d.table));
    vec![
        ("Route table ID", value(&source.route_table_id)),
        ("Main", f(|t| crate::ui::flag::yes_no(Some(t.main)))),
        (
            "Explicit subnet associations",
            f(|t| value(&subnets(&t.explicit_subnets))),
        ),
        (
            "Edge associations",
            f(|t| value(&t.edge_gateways.join(", "))),
        ),
        ("VPC", f(|t| value(&t.vpc_id))),
        ("Owner ID", f(|t| value(&t.owner_id))),
    ]
}
