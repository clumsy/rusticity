//! VPC › Elastic IPs: the read-only list of Elastic IP addresses with the
//! association and reverse DNS record of each, then one address with its
//! Summary and its Tags. Enter opens an address; one detail read fills the
//! page, see `rusticity_core::vpc::ElasticIpDetail`. The list and page
//! behavior is shared, see `super::page`.
use super::{list, page};
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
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
    vpc::{ElasticIp, ElasticIpDetail},
    AwsConfig, VpcClient,
};

/// The console columns, in console order. Name is not one; the filter
/// matches it, as in the VPC list.
pub(crate) const COLUMNS: Spec<ElasticIp> = &[
    ("Allocated IPv4 address", |a| a.public_ip.clone()),
    ("Allocation ID", |a| a.allocation_id.clone()),
    ("Reverse DNS record", |a| a.reverse_dns.clone()),
    ("Associated instance ID", |a| a.instance_id.clone()),
    ("Private IP address", |a| a.private_ip.clone()),
    ("Association ID", |a| a.association_id.clone()),
    ("Network interface owner account ID", |a| {
        a.network_interface_owner_id.clone()
    }),
    ("Network border group", |a| a.network_border_group.clone()),
];

/// The one table of an entered address, below its Summary: no ribbon.
const TABS: &[&str] = &["Tags"];

/// The table of an entered Elastic IP address.
pub struct Tables {
    pub(crate) tags: Table<TagRow>,
}

/// The entered Elastic IP address.
pub type View = page::View<Tables>;
/// Embedded at `app.elastic_ips_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = ElasticIp;
    type Detail = ElasticIpDetail;

    const SERVICE: Service = Service::VpcElasticIps;
    const LIST_KEY: &'static str = "inventory:vpc-elastic-ips";
    const KIND: &'static str = "elastic-ip";
    const TITLE: &'static str = "Elastic IPs";
    const SUMMARY: &'static str = "Summary";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Elastic IP addresses",
        placeholder: "Filter Elastic IP addresses",
        no_items: "No Elastic IP addresses in this Region.",
    };
    const LIST_READ: &'static str = "Elastic IP addresses read";
    const PAGE_READ: &'static str = "Elastic IP address read failed";
    const CONSOLE_LIST: &'static str = "Addresses:";
    const CONSOLE_PAGE: &'static str = "ElasticIpDetails:AllocationId=";

    fn state(app: &App) -> &State {
        &app.elastic_ips_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.elastic_ips_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, elastic_ips_state, selected)
    }

    fn list_table() -> Table<ElasticIp> {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::table(COLUMNS, &all, "Allocated IPv4 address").searching(|a| a.name.clone())
    }

    fn id(row: &ElasticIp) -> &str {
        &row.allocation_id
    }

    fn arn(row: &ElasticIp) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<ElasticIp>> {
        VpcClient::new(config).list_elastic_ips().await
    }

    fn read_page(
        config: AwsConfig,
        row: &ElasticIp,
    ) -> impl std::future::Future<Output = anyhow::Result<ElasticIpDetail>> + Send + 'static {
        let id = row.allocation_id.clone();
        async move { VpcClient::new(config).elastic_ip_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.tags.clear();
    }

    fn fill(&mut self, d: &ElasticIpDetail) {
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        &self.tags
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        &mut self.tags
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        crate::spec_table::input(&mut self.tags, keys, action)
    }

    fn move_tab(&mut self, _forward: bool) {}

    fn tabs(&self) -> (&'static [&'static str], usize) {
        (TABS, 0)
    }

    fn fields(
        source: &ElasticIp,
        detail: Option<&ElasticIpDetail>,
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
                no_items: "No tags are associated with this Elastic IP address.",
            },
            status,
            error,
            section,
            area,
        )
    }
}

pub fn active(app: &App) -> bool {
    page::active::<Tables>(app)
}

/// True on an entered address.
pub(crate) fn detail_active(app: &App) -> bool {
    page::detail_active::<Tables>(app)
}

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

/// Tests: the ARN `y` copies, the entered address, else the selected row.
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

/// `vpc` -> `VPC`, as the console names the scope.
fn scope_label(scope: &str) -> String {
    if scope == "vpc" {
        "VPC".into()
    } else {
        crate::ui::words::spaced(scope)
    }
}

/// `amazon` -> `Amazon`; a BYOIP pool keeps its ID.
fn pool_label(pool: &str) -> String {
    if pool == "amazon" {
        "Amazon".into()
    } else {
        pool.into()
    }
}

/// The Summary pane, in console order. The allocation ID comes from the
/// entered row; every other field only from the fresh read. Type, Public DNS
/// and NAT gateway ID are not read, so they are not shown.
pub(crate) fn fields(
    source: &ElasticIp,
    detail: Option<&ElasticIpDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&ElasticIp) -> String| fresh(status, detail, |d| read(&d.address));
    vec![
        ("Allocated IPv4 address", f(|a| value(&a.public_ip))),
        ("Allocation ID", value(&source.allocation_id)),
        ("Reverse DNS record", f(|a| value(&a.reverse_dns))),
        ("Association ID", f(|a| value(&a.association_id))),
        ("Scope", f(|a| value(&scope_label(&a.scope)))),
        ("Associated instance ID", f(|a| value(&a.instance_id))),
        ("Private IP address", f(|a| value(&a.private_ip))),
        (
            "Network interface ID",
            f(|a| value(&a.network_interface_id)),
        ),
        (
            "Network interface owner account ID",
            f(|a| value(&a.network_interface_owner_id)),
        ),
        ("Address pool", f(|a| value(&pool_label(&a.address_pool)))),
        (
            "Network border group",
            f(|a| value(&a.network_border_group)),
        ),
    ]
}
