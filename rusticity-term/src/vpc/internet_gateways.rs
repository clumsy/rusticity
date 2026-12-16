//! VPC › Internet gateways: the read-only list with the attachment of each
//! gateway, then one gateway with its Details and its Tags. Enter opens a
//! gateway; one detail read fills the page, see
//! `rusticity_core::vpc::InternetGatewayDetail`. The list and page behavior
//! is shared, see `super::page`.
use super::{list, page};
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    spec_table::{Keys, Spec, Table, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{
    vpc::{InternetGateway, InternetGatewayDetail},
    AwsConfig, VpcClient,
};

/// The console columns, in console order.
pub(crate) const COLUMNS: Spec<InternetGateway> = &[
    ("Name", |g| g.name.clone()),
    ("Internet gateway ID", |g| g.internet_gateway_id.clone()),
    ("State", |g| super::attachment_label(&g.state)),
    ("VPC ID", |g| g.vpc_id.clone()),
    ("Owner", |g| g.owner_id.clone()),
];

/// The one table of an entered gateway, below its Details: no ribbon.
const TABS: &[&str] = &["Tags"];

/// The table of an entered internet gateway.
pub struct Tables {
    pub(crate) tags: Table<TagRow>,
}

/// The entered internet gateway.
pub type View = page::View<Tables>;
/// Embedded at `app.internet_gateways_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = InternetGateway;
    type Detail = InternetGatewayDetail;

    const SERVICE: Service = Service::VpcInternetGateways;
    const LIST_KEY: &'static str = "inventory:vpc-internet-gateways";
    const KIND: &'static str = "internet-gateway";
    const TITLE: &'static str = "Internet gateways";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Internet gateways",
        placeholder: "Filter internet gateways",
        no_items: "No internet gateways in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::InternetGateway);
    const LIST_READ: &'static str = "Internet gateways read";
    const PAGE_READ: &'static str = "Internet gateway read failed";
    const CONSOLE_LIST: &'static str = "igws:";
    const CONSOLE_PAGE: &'static str = "InternetGateway:internetGatewayId=";

    fn state(app: &App) -> &State {
        &app.internet_gateways_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.internet_gateways_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, internet_gateways_state, selected)
    }

    fn list_table() -> Table<InternetGateway> {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::table(COLUMNS, &all, "Internet gateway ID")
            .marked()
            .searching(|g| g.name.clone())
    }

    fn identity(row: &InternetGateway) -> (&str, String, &str) {
        (&row.internet_gateway_id, row.name.clone(), &row.arn)
    }

    fn id(row: &InternetGateway) -> &str {
        &row.internet_gateway_id
    }

    fn arn(row: &InternetGateway) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<InternetGateway>> {
        VpcClient::new(config).list_internet_gateways().await
    }

    fn read_page(
        config: AwsConfig,
        row: &InternetGateway,
    ) -> impl std::future::Future<Output = anyhow::Result<InternetGatewayDetail>> + Send + 'static
    {
        let id = row.internet_gateway_id.clone();
        async move { VpcClient::new(config).internet_gateway_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.tags.clear();
    }

    fn fill(&mut self, d: &InternetGatewayDetail) {
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(TABS => tags);

    fn move_tab(&mut self, _forward: bool) {}

    fn fields(
        source: &InternetGateway,
        detail: Option<&InternetGatewayDetail>,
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
        tab_table(
            frame,
            app,
            &self.tags,
            Texts {
                title: "Tags",
                placeholder: "Filter tags",
                no_items: "No tags are associated with this internet gateway.",
            },
            status,
            error,
            section,
            area,
        )
    }
}

crate::vpc::page::surface!(Tables, handle_action);

/// The Details pane: the list columns in console order but Name, the
/// gateway ID from the entered row and every other field only from the
/// fresh read.
pub(crate) fn fields(
    source: &InternetGateway,
    detail: Option<&InternetGatewayDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    COLUMNS
        .iter()
        .filter(|(name, _)| *name != "Name")
        .map(|(name, cell)| {
            let text = if *name == "Internet gateway ID" {
                value(&cell(source))
            } else {
                fresh(status, detail, |d| value(&cell(&d.gateway)))
            };
            (*name, text)
        })
        .collect()
}
