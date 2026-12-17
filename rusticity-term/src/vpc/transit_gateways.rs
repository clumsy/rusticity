//! VPC › Transit gateways: the read-only list of transit gateways with the
//! owner, state and ASN of each, then one gateway with its Details and its
//! Attachments, Route tables and Tags tabs. Enter opens a gateway; one read
//! fills the page, its attachments and route tables failing on their own,
//! see `rusticity_core::vpc::TransitGatewayDetail`. The list and page
//! behavior is shared, see `super::page`.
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
    ui::{flag, words},
};
use ratatui::prelude::*;
use rusticity_core::finder::ResourceKind;
use rusticity_core::{
    vpc::{
        TransitGateway, TransitGatewayAttachment, TransitGatewayDetail, TransitGatewayRouteTable,
    },
    AwsConfig, VpcClient,
};

/// `enable` as `Enable`, as the console writes the on/off options.
fn option(raw: &str) -> String {
    words::capitalize(raw)
}

/// The console columns; the ARN only in Preferences.
pub(crate) const COLUMNS: Spec<TransitGateway> = &[
    ("Name", |g| g.name.clone()),
    ("Transit gateway ID", |g| g.transit_gateway_id.clone()),
    ("Owner ID", |g| g.owner_id.clone()),
    ("State", |g| super::state_label(&g.state).0),
    ("Amazon side ASN", |g| g.amazon_side_asn.clone()),
    ("Description", |g| g.description.clone()),
    ("ARN", |g| g.arn.clone()),
];

/// The columns shown until Preferences changes them.
const SHOWN: &[&str] = &[
    "Name",
    "Transit gateway ID",
    "Owner ID",
    "State",
    "Amazon side ASN",
    "Description",
];

/// The Details pane fields, in console order.
const DETAILS: Spec<TransitGateway> = &[
    ("Transit gateway ID", |g| g.transit_gateway_id.clone()),
    ("Owner ID", |g| g.owner_id.clone()),
    ("State", |g| super::state_label(&g.state).0),
    ("Amazon side ASN", |g| g.amazon_side_asn.clone()),
    ("DNS support", |g| option(&g.dns_support)),
    ("VPN ECMP support", |g| option(&g.vpn_ecmp_support)),
    ("Default route table association", |g| {
        option(&g.default_route_table_association)
    }),
    ("Association route table ID", |g| {
        g.association_route_table_id.clone()
    }),
    ("Default route table propagation", |g| {
        option(&g.default_route_table_propagation)
    }),
    ("Propagation route table ID", |g| {
        g.propagation_route_table_id.clone()
    }),
    ("Auto accept shared attachments", |g| {
        option(&g.auto_accept_shared_attachments)
    }),
    ("Multicast support", |g| option(&g.multicast_support)),
    ("Security group referencing support", |g| {
        option(&g.security_group_referencing_support)
    }),
    ("CIDR blocks", |g| g.cidr_blocks.join(", ")),
    ("Description", |g| g.description.clone()),
];

/// `vpc` as `VPC`, `direct-connect-gateway` as `Direct Connect Gateway`, as
/// the console names what an attachment is to.
fn resource_type(raw: &str) -> String {
    match raw {
        "vpc" => "VPC".into(),
        "vpn" => "VPN".into(),
        "direct-connect-gateway" => "Direct Connect Gateway".into(),
        "peering" | "tgw-peering" => "Peering".into(),
        other => words::spaced(other),
    }
}

/// The Attachments tab, in console order.
pub(crate) const ATTACHMENT_COLUMNS: Spec<TransitGatewayAttachment> = &[
    ("Transit gateway attachment ID", |a| a.attachment_id.clone()),
    ("Resource type", |a| resource_type(&a.resource_type)),
    ("Resource ID", |a| a.resource_id.clone()),
    ("Resource owner ID", |a| a.resource_owner_id.clone()),
    ("State", |a| super::state_label(&a.state).0),
    ("Association route table ID", |a| {
        a.association_route_table_id.clone()
    }),
];

/// The Route tables tab, in console order.
pub(crate) const ROUTE_TABLE_COLUMNS: Spec<TransitGatewayRouteTable> = &[
    ("Transit gateway route table ID", |t| {
        t.route_table_id.clone()
    }),
    ("Name", |t| t.name.clone()),
    ("State", |t| super::state_label(&t.state).0),
    ("Default association route table", |t| {
        flag::yes_no(t.default_association)
    }),
    ("Default propagation route table", |t| {
        flag::yes_no(t.default_propagation)
    }),
];

/// Console tabs, in console order, below the fixed Details pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Attachments,
    RouteTables,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Attachments, Self::RouteTables, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Attachments", "Route tables", "Tags"];
}

/// The tables of an entered transit gateway.
pub struct Tables {
    pub tab: Tab,
    pub(crate) attachments: Table<TransitGatewayAttachment>,
    pub(crate) route_tables: Table<TransitGatewayRouteTable>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered transit gateway.
pub type View = page::View<Tables>;
/// Embedded at `app.transit_gateways_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = TransitGateway;
    type Detail = TransitGatewayDetail;

    const SERVICE: Service = Service::VpcTransitGateways;
    const LIST_KEY: &'static str = "inventory:vpc-transit-gateways";
    const KIND: &'static str = "transit-gateway";
    const TITLE: &'static str = "Transit gateways";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Transit gateways",
        placeholder: "Filter transit gateways",
        no_items: "No transit gateways in this Region.",
    };
    const LIST_READ: &'static str = "Transit gateways read";
    const PAGE_READ: &'static str = "Transit gateway read failed";
    const FINDER: Option<ResourceKind> = Some(ResourceKind::TransitGateway);

    fn identity(row: &TransitGateway) -> (&str, String, &str) {
        (&row.transit_gateway_id, row.name.clone(), &row.arn)
    }
    const CONSOLE_LIST: &'static str = "TransitGateways:";
    const CONSOLE_PAGE: &'static str = "TransitGatewayDetails:transitGatewayId=";

    fn state(app: &App) -> &State {
        &app.transit_gateways_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.transit_gateways_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, transit_gateways_state, selected)
    }

    fn list_table() -> Table<TransitGateway> {
        list::table(COLUMNS, SHOWN, "Transit gateway ID")
            .marked()
            .searching(|g| g.name.clone())
    }

    fn id(row: &TransitGateway) -> &str {
        &row.transit_gateway_id
    }

    fn arn(row: &TransitGateway) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<TransitGateway>> {
        VpcClient::new(config).list_transit_gateways().await
    }

    fn read_page(
        config: AwsConfig,
        row: &TransitGateway,
    ) -> impl std::future::Future<Output = anyhow::Result<TransitGatewayDetail>> + Send + 'static
    {
        let id = row.transit_gateway_id.clone();
        async move { VpcClient::new(config).transit_gateway_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            attachments: Table::new(ATTACHMENT_COLUMNS).marked(),
            route_tables: Table::new(ROUTE_TABLE_COLUMNS).marked(),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.attachments.clear();
        self.route_tables.clear();
        self.tags.clear();
    }

    fn fill(&mut self, d: &TransitGatewayDetail) {
        self.attachments.rows.items = d.attachments.clone().unwrap_or_default().into();
        self.route_tables.rows.items = page::lazy_rows(&d.route_tables).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Attachments => attachments,
        Tab::RouteTables => route_tables,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a TransitGatewayDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Attachments => d.attachments.as_ref().err().map(String::as_str),
            Tab::RouteTables => page::lazy_error(&d.route_tables).map(String::as_str),
            Tab::Tags => None,
        }
    }

    /// Route tables read the first time they are shown; Attachments and Tags come with the gateway.
    fn read_tab(
        config: &AwsConfig,
        row: &TransitGateway,
        d: &TransitGatewayDetail,
        tab: usize,
    ) -> Option<page::TabRead<TransitGatewayDetail>> {
        let c = VpcClient::new(config.clone());
        let id = row.transit_gateway_id.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::RouteTables if d.route_tables.is_none() => page::tab_read(
                async move { c.transit_gateway_route_tables(&id).await },
                |d, rows| d.route_tables = Some(rows),
            ),
            _ => return None,
        })
    }

    fn fields(
        source: &TransitGateway,
        detail: Option<&TransitGatewayDetail>,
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
            Tab::Attachments => tab_table(
                frame,
                app,
                &self.attachments,
                texts(
                    "Attachments",
                    "Filter attachments",
                    "This transit gateway has no attachments.",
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
                    "This transit gateway has no route tables.",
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
                    "No tags are associated with this transit gateway.",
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

/// The Details pane, in console order: the gateway ID from the entered row,
/// every other field only from the fresh read.
pub(crate) fn fields(
    source: &TransitGateway,
    detail: Option<&TransitGatewayDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    DETAILS
        .iter()
        .map(|(name, cell)| {
            let text = if *name == "Transit gateway ID" {
                value(&cell(source))
            } else {
                fresh(status, detail, |d| value(&cell(&d.gateway)))
            };
            (*name, text)
        })
        .collect()
}
