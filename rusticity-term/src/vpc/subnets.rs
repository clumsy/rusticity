//! VPC › Subnets: the read-only list, with the route table, network ACL and
//! network border group of each subnet, then one subnet with its console
//! tabs: Route table, Network ACL and Tags. Enter opens a subnet; one detail
//! read fills every tab, see `rusticity_core::vpc::SubnetDetail`. Network
//! ACL holds the inbound and the outbound rules, one table at a time:
//! `f`/`F` move along its second ribbon.
//!
//! Each level owns one cancelable read scoped to the tab, the AWS context and
//! the subnet. Entering, refreshing or leaving a level clears it at once;
//! nothing older is shown during a reload or after a failed one.
use super::list::{self, yes_no};
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    common::CyclicEnum,
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{frame_detail, fresh, summary, tab_table},
        DetailRead, TagRow, TAG_COLUMNS,
    },
    keymap::{Action, Mode},
    list_read::ListRead,
    spec_table::{AnyTable, Spec, Table, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{
    vpc::{NetworkAclRule, Route, Subnet, SubnetDetail},
    VpcClient,
};

/// `Yes` for a public subnet, `No` for a private one, as the console shows
/// it; unknown while its route table is.
fn internet_access(s: &Subnet) -> String {
    if s.route_table == "Unavailable" {
        "Unavailable".into()
    } else {
        yes_no(s.internet_access)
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
    ("Default subnet", |s| yes_no(s.default_for_az)),
    ("Auto-assign public IPv4 address", |s| {
        yes_no(s.map_public_ip)
    }),
    ("Auto-assign customer-owned IPv4 address", |s| {
        yes_no(s.map_customer_owned_ip)
    }),
    ("Customer-owned IPv4 pool", |s| {
        s.customer_owned_ipv4_pool.clone()
    }),
    ("Auto-assign IPv6 address", |s| yes_no(s.assign_ipv6)),
    ("Owner ID", |s| s.owner_id.clone()),
    ("Subnet ARN", |s| s.arn.clone()),
    ("Enable DNS64", |s| yes_no(s.dns64)),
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
fn rules(spec: Spec<NetworkAclRule>) -> Table<NetworkAclRule> {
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
    pub fn name(self) -> &'static str {
        match self {
            Self::RouteTable => "Route table",
            Self::NetworkAcl => "Network ACL",
            Self::Tags => "Tags",
        }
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
    pub fn name(self) -> &'static str {
        match self {
            Self::Inbound => "Inbound rules",
            Self::Outbound => "Outbound rules",
        }
    }
}

/// The entered subnet.
pub struct View {
    /// Identity snapshot of the entered row.
    pub source: Subnet,
    pub tab: Tab,
    /// The table the Network ACL tab shows.
    pub rules: Rules,
    pub(crate) read: DetailRead<SubnetDetail>,
    pub(crate) routes: Table<Route>,
    pub(crate) inbound: Table<NetworkAclRule>,
    pub(crate) outbound: Table<NetworkAclRule>,
    pub(crate) tags: Table<TagRow>,
}

impl View {
    fn new(source: Subnet, scope: ReadScope) -> Self {
        Self {
            source,
            tab: Tab::default(),
            rules: Rules::default(),
            read: DetailRead::requested(scope),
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

    fn fill(&mut self) {
        let Some(d) = self.read.detail() else {
            return;
        };
        self.routes.rows.items = d.routes.clone().unwrap_or_default();
        self.inbound.rows.items = d.inbound.clone().unwrap_or_default();
        self.outbound.rows.items = d.outbound.clone().unwrap_or_default();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags);
    }

    /// The table that takes input on the current tab.
    pub(crate) fn table(&self) -> &dyn AnyTable {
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

    /// Why the current table is unavailable, after a successful read.
    pub(crate) fn section_error(&self) -> Option<&str> {
        let d = self.read.detail()?;
        match (self.tab, self.rules) {
            (Tab::RouteTable, _) => d.routes.as_ref().err(),
            (Tab::NetworkAcl, Rules::Inbound) => d.inbound.as_ref().err(),
            (Tab::NetworkAcl, Rules::Outbound) => d.outbound.as_ref().err(),
            (Tab::Tags, _) => None,
        }
        .map(String::as_str)
    }
}

/// Embedded at `app.subnets_state`.
pub struct State {
    pub(crate) list: Table<Subnet>,
    pub(crate) inventory: ListRead<Subnet>,
    pub view: Option<View>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            list: list::table(COLUMNS, VISIBLE, "Subnet ID").searching(|s| s.name.clone()),
            inventory: ListRead::default(),
            view: None,
        }
    }
}

impl State {
    /// Tests: drive the list read as the poll does.
    #[cfg(test)]
    pub(crate) async fn drive<F>(&mut self, scope: &ReadScope, what: &str, read: F) -> bool
    where
        F: std::future::Future<Output = anyhow::Result<Vec<Subnet>>> + Send + 'static,
    {
        list::drive(&mut self.inventory, &mut self.list, scope, what, read).await
    }

    /// The status of the level on screen.
    pub(crate) fn load_status(&self) -> ReadStatus {
        match &self.view {
            Some(view) => view.read.status(),
            None => self.inventory.status(),
        }
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::VpcSubnets
}

/// True on an entered subnet.
pub(crate) fn detail_active(app: &App) -> bool {
    active(app) && app.subnets_state.view.is_some()
}

/// Status bar label for `f`/`F` while the tab holds two tables.
pub(crate) fn table_focus_hint(app: &App) -> Option<&'static str> {
    let view = app.subnets_state.view.as_ref()?;
    (active(app) && view.tab == Tab::NetworkAcl).then_some("next / previous table")
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:vpc-subnets")
}

fn view_scope(app: &App) -> Option<ReadScope> {
    let view = app.subnets_state.view.as_ref()?;
    Some(ReadScope::from_app(
        app,
        format!("vpc:subnet:{}", view.source.subnet_id),
    ))
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    let state = &mut app.subnets_state;
    state.view = None;
    state.inventory.request(&mut state.list.rows, scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.subnets_state.inventory.mark_loaded(scope);
}

fn open(app: &mut App) {
    let state = &app.subnets_state;
    let rows = state.list.filtered();
    let Some(subnet) = state.list.rows.get_selected(&rows).map(|s| (*s).clone()) else {
        return;
    };
    if subnet.subnet_id.is_empty() {
        return;
    }
    let scope = ReadScope::from_app(app, format!("vpc:subnet:{}", subnet.subnet_id));
    app.subnets_state.view = Some(View::new(subnet, scope));
    app.update_current_tab_breadcrumb();
}

fn close(app: &mut App) {
    app.subnets_state.view = None;
    app.update_current_tab_breadcrumb();
}

/// The ARN `y` copies: the entered subnet, else the selected row.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    let state = &app.subnets_state;
    match &state.view {
        Some(view) => Some(view.source.arn.clone()),
        None => state
            .list
            .filtered()
            .get(state.list.rows.selected)
            .map(|s| s.arn.clone()),
    }
    .filter(|arn| !arn.is_empty())
}

fn refresh(app: &mut App) {
    match view_scope(app) {
        None => request(app),
        Some(scope) => {
            let view = app.subnets_state.view.as_mut().unwrap();
            if view.read.matches_scope(&scope) {
                view.clear();
                view.read.request(scope);
            } else {
                close(app);
            }
        }
    }
}

/// Esc: cancel a running read, else go up one level.
fn back(app: &mut App) -> bool {
    let state = &mut app.subnets_state;
    if let Some(view) = &mut state.view {
        if view.read.is_busy() {
            view.read.cancel();
            view.clear();
        } else {
            close(app);
        }
        return true;
    }
    if state.inventory.is_busy() {
        state.inventory.cancel(&mut state.list.rows);
        return true;
    }
    false
}

fn list_input(app: &mut App, action: &Action) -> bool {
    let selected = selected_arn(app);
    let (state, keys) = keys!(app, subnets_state, selected);
    crate::spec_table::input(&mut state.list, keys, action)
}

fn view_input(app: &mut App, action: &Action) -> bool {
    let selected = selected_arn(app);
    let (state, keys) = keys!(app, subnets_state, selected);
    let view = state.view.as_mut().unwrap();
    match (view.tab, view.rules) {
        (Tab::RouteTable, _) => crate::spec_table::input(&mut view.routes, keys, action),
        (Tab::NetworkAcl, Rules::Inbound) => {
            crate::spec_table::input(&mut view.inbound, keys, action)
        }
        (Tab::NetworkAcl, Rules::Outbound) => {
            crate::spec_table::input(&mut view.outbound, keys, action)
        }
        (Tab::Tags, _) => crate::spec_table::input(&mut view.tags, keys, action),
    }
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app)
        || !matches!(
            app.mode,
            Mode::Normal | Mode::FilterInput | Mode::ErrorModal
        )
    {
        return false;
    }
    if app.mode == Mode::ErrorModal {
        if crate::elb::retry_from_error(app, action) {
            refresh(app);
            return true;
        }
        return false;
    }
    if app.mode == Mode::Normal {
        match action {
            Action::Refresh => {
                refresh(app);
                return true;
            }
            Action::GoBack => return back(app),
            _ if crate::elb::global(action) => return false,
            _ => {}
        }
    }
    let Some(view) = app.subnets_state.view.as_mut() else {
        if app.mode == Mode::Normal && *action == Action::Select {
            open(app);
            return true;
        }
        if *action == Action::OpenColumnSelector {
            return false;
        }
        return list_input(app, action);
    };
    if app.mode == Mode::Normal {
        match action {
            Action::NextDetailTab => {
                view.tab = view.tab.next();
                return true;
            }
            Action::PrevDetailTab => {
                view.tab = view.tab.prev();
                return true;
            }
            Action::NextTableFocus | Action::PrevTableFocus if view.tab == Tab::NetworkAcl => {
                view.rules = if *action == Action::NextTableFocus {
                    view.rules.next()
                } else {
                    view.rules.prev()
                };
                return true;
            }
            Action::Yank => {
                let arn = view.source.arn.clone();
                app.clipboard.request_text(&arn);
                return true;
            }
            Action::OpenColumnSelector => return false,
            _ => {}
        }
    }
    view_input(app, action)
}

/// Drive the read of the level on screen; called for the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    let scope = scope(app);
    let read = VpcClient::new(app.aws.config.clone());
    let state = &mut app.subnets_state;
    let changed = list::drive(
        &mut state.inventory,
        &mut state.list,
        &scope,
        "Subnets read",
        async move { read.list_subnets().await },
    )
    .await;
    let Some(scope) = view_scope(app) else {
        return changed;
    };
    let config = app.aws.config.clone();
    let view = app.subnets_state.view.as_mut().unwrap();
    if !view.read.matches_scope(&scope) {
        // AWS context or owner moved: drop the page with no late repaint.
        close(app);
        return true;
    }
    let (id, vpc) = (view.source.subnet_id.clone(), view.source.vpc_id.clone());
    let (moved, arrived) = view
        .read
        .drive(&scope, "Subnet read failed", || async move {
            VpcClient::new(config)
                .subnet_details(&id, &vpc)
                .await
                .map(Box::new)
                .map_err(|e| format!("{e:#}"))
        })
        .await;
    if arrived {
        view.clear();
        view.fill();
    }
    changed | moved
}

pub fn breadcrumb(app: &App) -> Vec<String> {
    let mut parts = vec!["VPC".to_string(), "Subnets".to_string()];
    if let Some(view) = &app.subnets_state.view {
        parts.push(view.source.subnet_id.clone());
    }
    parts
}

/// The console page of the level on screen.
pub fn console_url(app: &App) -> String {
    let region = &app.aws.config.region;
    match &app.subnets_state.view {
        Some(view) => ConsoleUrl::regional(region, "/vpcconsole/home")
            .query("region", region)
            .fragment(format!(
                "SubnetDetails:subnetId={}",
                component(&view.source.subnet_id)
            ))
            .finish(),
        None => super::console_url_list(region, "subnets:"),
    }
}

/// The table on screen, for preferences and sort.
pub(crate) fn table(app: &App) -> &dyn AnyTable {
    let state = &app.subnets_state;
    match &state.view {
        Some(view) => view.table(),
        None => &state.list,
    }
}

pub(crate) fn table_mut(app: &mut App) -> &mut dyn AnyTable {
    let state = &mut app.subnets_state;
    match &mut state.view {
        Some(view) => view.table_mut(),
        None => &mut state.list,
    }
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

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.subnets_state;
    let Some(view) = &state.view else {
        crate::spec_table::render(
            frame,
            app,
            &state.list,
            Texts {
                title: "Subnets",
                placeholder: "Filter subnets",
                no_items: "No subnets in this Region.",
            },
            state.inventory.status(),
            state.inventory.error(),
            list::style,
            area,
        );
        return;
    };
    let status = view.read.status();
    let header = summary("Details", fields(&view.source, view.read.detail(), status));
    let tabs: Vec<(&str, usize)> = Tab::ALL
        .iter()
        .enumerate()
        .map(|(i, t)| (t.name(), i))
        .collect();
    let selected = Tab::ALL.iter().position(|t| *t == view.tab).unwrap_or(0);
    let mut body = frame_detail(frame, header, &tabs, selected, area);
    let (error, section) = (view.read.error(), view.section_error());
    let texts = |title, placeholder, no_items| Texts {
        title,
        placeholder,
        no_items,
    };
    match view.tab {
        Tab::RouteTable => tab_table(
            frame,
            app,
            &view.routes,
            texts(
                "Routes",
                "Filter routes",
                "No routes in the route table of this subnet.",
            ),
            status,
            error,
            section,
            body,
        ),
        Tab::NetworkAcl => {
            let parts = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).split(body);
            let ribbon: Vec<(&str, Rules)> = Rules::ALL.iter().map(|r| (r.name(), *r)).collect();
            crate::ui::render_tabs(frame, parts[0], &ribbon, &view.rules);
            body = parts[1];
            let (table, title, placeholder) = match view.rules {
                Rules::Inbound => (&view.inbound, "Inbound rules", "Filter inbound rules"),
                Rules::Outbound => (&view.outbound, "Outbound rules", "Filter outbound rules"),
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
                body,
            )
        }
        Tab::Tags => tab_table(
            frame,
            app,
            &view.tags,
            texts(
                "Tags",
                "Filter tags",
                "No tags are associated with this subnet.",
            ),
            status,
            error,
            section,
            body,
        ),
    }
}
