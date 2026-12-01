//! VPC › Route tables: the read-only list with each table's explicit subnet
//! and edge associations, then one route table with its console tabs:
//! Routes, Subnet associations, Edge associations and Tags. Enter opens a
//! table; one detail read fills every tab, see
//! `rusticity_core::vpc::RouteTableDetail`. Subnet associations holds two
//! tables, one shown at a time: `f`/`F` move along its second ribbon.
//!
//! Each level owns one cancelable read scoped to the tab, the AWS context and
//! the route table. Entering, refreshing or leaving a level clears it at
//! once; nothing older is shown during a reload or after a failed one.
use super::list;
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
    vpc::{AssociatedSubnet, EdgeAssociation, Route, RouteTable, RouteTableDetail},
    VpcClient,
};

/// The subnet of one explicit association, else how many there are.
fn subnets(ids: &[String]) -> String {
    match ids {
        [] => String::new(),
        [one] => one.clone(),
        many => format!("{} subnets", many.len()),
    }
}

/// The console columns, in console order. Name is not one; the filter
/// matches it, as in the VPC list.
pub(crate) const COLUMNS: Spec<RouteTable> = &[
    ("Route table ID", |r| r.route_table_id.clone()),
    ("Explicit subnet associations", |r| {
        subnets(&r.explicit_subnets)
    }),
    ("Edge associations", |r| r.edge_gateways.join(", ")),
    ("Main", |r| list::yes_no(Some(r.main))),
    ("VPC", |r| r.vpc_id.clone()),
    ("Owner ID", |r| r.owner_id.clone()),
];

/// `active` -> `Active`; a blackhole route goes nowhere.
fn route_status(raw: &str) -> String {
    match raw {
        "active" => "Active".into(),
        "blackhole" => "Blackhole".into(),
        other => crate::elb::words(other),
    }
}

/// The Routes tab, in console order.
pub(crate) const ROUTE_COLUMNS: Spec<Route> = &[
    ("Destination", |r| r.destination.clone()),
    ("Target", |r| r.target.clone()),
    ("Status", |r| route_status(&r.status)),
    ("Propagated", |r| list::yes_no(Some(r.propagated))),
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
    ("State", |e| crate::elb::words(&e.state)),
];

/// Console tabs, in console order, below the fixed Details pane. Route
/// propagation is not read, so it is not shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Routes,
    SubnetAssociations,
    EdgeAssociations,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Routes,
        Self::SubnetAssociations,
        Self::EdgeAssociations,
        Self::Tags,
    ];
}

impl Tab {
    pub fn name(self) -> &'static str {
        match self {
            Self::Routes => "Routes",
            Self::SubnetAssociations => "Subnet associations",
            Self::EdgeAssociations => "Edge associations",
            Self::Tags => "Tags",
        }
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
    pub fn name(self) -> &'static str {
        match self {
            Self::Explicit => "Explicit subnet associations",
            Self::WithoutExplicit => "Subnets without explicit associations",
        }
    }
}

/// A subnets table, ordered by subnet ID until a column is chosen.
fn subnet_table() -> Table<AssociatedSubnet> {
    Table::new(SUBNET_COLUMNS).sorted_by(crate::sort::SortOrder::new(
        "Subnet ID",
        crate::common::SortDirection::Asc,
    ))
}

/// The entered route table.
pub struct View {
    /// Identity snapshot of the entered row.
    pub source: RouteTable,
    pub tab: Tab,
    /// The table the Subnet associations tab shows.
    pub subnets: Subnets,
    pub(crate) read: DetailRead<RouteTableDetail>,
    pub(crate) routes: Table<Route>,
    pub(crate) explicit: Table<AssociatedSubnet>,
    pub(crate) implicit: Table<AssociatedSubnet>,
    pub(crate) edges: Table<EdgeAssociation>,
    pub(crate) tags: Table<TagRow>,
}

impl View {
    fn new(source: RouteTable, scope: ReadScope) -> Self {
        Self {
            source,
            tab: Tab::default(),
            subnets: Subnets::default(),
            read: DetailRead::requested(scope),
            routes: Table::new(ROUTE_COLUMNS),
            explicit: subnet_table(),
            implicit: subnet_table(),
            edges: Table::new(EDGE_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.routes.clear();
        self.explicit.clear();
        self.implicit.clear();
        self.edges.clear();
        self.tags.clear();
    }

    fn fill(&mut self) {
        let Some(d) = self.read.detail() else {
            return;
        };
        self.routes.rows.items = d.routes.clone();
        self.explicit.rows.items = d.explicit_subnets.clone().unwrap_or_default();
        self.implicit.rows.items = d.implicit_subnets.clone().unwrap_or_default();
        self.edges.rows.items = d.edges.clone();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags);
    }

    /// The table that takes input on the current tab.
    pub(crate) fn table(&self) -> &dyn AnyTable {
        match (self.tab, self.subnets) {
            (Tab::Routes, _) => &self.routes,
            (Tab::SubnetAssociations, Subnets::Explicit) => &self.explicit,
            (Tab::SubnetAssociations, Subnets::WithoutExplicit) => &self.implicit,
            (Tab::EdgeAssociations, _) => &self.edges,
            (Tab::Tags, _) => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match (self.tab, self.subnets) {
            (Tab::Routes, _) => &mut self.routes,
            (Tab::SubnetAssociations, Subnets::Explicit) => &mut self.explicit,
            (Tab::SubnetAssociations, Subnets::WithoutExplicit) => &mut self.implicit,
            (Tab::EdgeAssociations, _) => &mut self.edges,
            (Tab::Tags, _) => &mut self.tags,
        }
    }

    /// Why the current table is unavailable, after a successful read.
    pub(crate) fn section_error(&self) -> Option<&str> {
        let d = self.read.detail()?;
        match (self.tab, self.subnets) {
            (Tab::SubnetAssociations, Subnets::Explicit) => d.explicit_subnets.as_ref().err(),
            (Tab::SubnetAssociations, Subnets::WithoutExplicit) => {
                d.implicit_subnets.as_ref().err()
            }
            _ => None,
        }
        .map(String::as_str)
    }
}

/// Embedded at `app.route_tables_state`.
pub struct State {
    pub(crate) list: Table<RouteTable>,
    pub(crate) inventory: ListRead<RouteTable>,
    pub view: Option<View>,
}

impl Default for State {
    fn default() -> Self {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        Self {
            list: list::table(COLUMNS, &all, "Route table ID").searching(|r| r.name.clone()),
            inventory: ListRead::default(),
            view: None,
        }
    }
}

impl State {
    /// The status of the level on screen.
    pub(crate) fn load_status(&self) -> ReadStatus {
        match &self.view {
            Some(view) => view.read.status(),
            None => self.inventory.status(),
        }
    }
}

pub fn active(app: &App) -> bool {
    app.service_selected && app.current_service == Service::VpcRouteTables
}

/// True on an entered route table.
pub(crate) fn detail_active(app: &App) -> bool {
    active(app) && app.route_tables_state.view.is_some()
}

/// Status bar label for `f`/`F` while the tab holds two tables.
pub(crate) fn table_focus_hint(app: &App) -> Option<&'static str> {
    let view = app.route_tables_state.view.as_ref()?;
    (active(app) && view.tab == Tab::SubnetAssociations).then_some("next / previous table")
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:vpc-route-tables")
}

fn view_scope(app: &App) -> Option<ReadScope> {
    let view = app.route_tables_state.view.as_ref()?;
    Some(ReadScope::from_app(
        app,
        format!("vpc:route-table:{}", view.source.route_table_id),
    ))
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    let state = &mut app.route_tables_state;
    state.view = None;
    state.inventory.request(&mut state.list.rows, scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.route_tables_state.inventory.mark_loaded(scope);
}

fn open(app: &mut App) {
    let state = &app.route_tables_state;
    let rows = state.list.filtered();
    let Some(table) = state.list.rows.get_selected(&rows).map(|r| (*r).clone()) else {
        return;
    };
    if table.route_table_id.is_empty() {
        return;
    }
    let scope = ReadScope::from_app(app, format!("vpc:route-table:{}", table.route_table_id));
    app.route_tables_state.view = Some(View::new(table, scope));
    app.update_current_tab_breadcrumb();
}

fn close(app: &mut App) {
    app.route_tables_state.view = None;
    app.update_current_tab_breadcrumb();
}

/// The ARN `y` copies: the entered table, else the selected row.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    let state = &app.route_tables_state;
    match &state.view {
        Some(view) => Some(view.source.arn.clone()),
        None => state
            .list
            .filtered()
            .get(state.list.rows.selected)
            .map(|r| r.arn.clone()),
    }
    .filter(|arn| !arn.is_empty())
}

fn refresh(app: &mut App) {
    match view_scope(app) {
        None => request(app),
        Some(scope) => {
            let view = app.route_tables_state.view.as_mut().unwrap();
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
    let state = &mut app.route_tables_state;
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
    let (state, keys) = keys!(app, route_tables_state, selected);
    crate::spec_table::input(&mut state.list, keys, action)
}

fn view_input(app: &mut App, action: &Action) -> bool {
    let selected = selected_arn(app);
    let (state, keys) = keys!(app, route_tables_state, selected);
    let view = state.view.as_mut().unwrap();
    match (view.tab, view.subnets) {
        (Tab::Routes, _) => crate::spec_table::input(&mut view.routes, keys, action),
        (Tab::SubnetAssociations, Subnets::Explicit) => {
            crate::spec_table::input(&mut view.explicit, keys, action)
        }
        (Tab::SubnetAssociations, Subnets::WithoutExplicit) => {
            crate::spec_table::input(&mut view.implicit, keys, action)
        }
        (Tab::EdgeAssociations, _) => crate::spec_table::input(&mut view.edges, keys, action),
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
    let Some(view) = app.route_tables_state.view.as_mut() else {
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
            Action::NextTableFocus | Action::PrevTableFocus
                if view.tab == Tab::SubnetAssociations =>
            {
                view.subnets = if *action == Action::NextTableFocus {
                    view.subnets.next()
                } else {
                    view.subnets.prev()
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
    let state = &mut app.route_tables_state;
    let changed = list::drive(
        &mut state.inventory,
        &mut state.list,
        &scope,
        "Route tables read",
        async move { read.list_route_tables().await },
    )
    .await;
    let Some(scope) = view_scope(app) else {
        return changed;
    };
    let config = app.aws.config.clone();
    let view = app.route_tables_state.view.as_mut().unwrap();
    if !view.read.matches_scope(&scope) {
        // AWS context or owner moved: drop the page with no late repaint.
        close(app);
        return true;
    }
    let (id, vpc) = (
        view.source.route_table_id.clone(),
        view.source.vpc_id.clone(),
    );
    let (moved, arrived) = view
        .read
        .drive(&scope, "Route table read failed", || async move {
            VpcClient::new(config)
                .route_table_details(&id, &vpc)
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
    let mut parts = vec!["VPC".to_string(), "Route tables".to_string()];
    if let Some(view) = &app.route_tables_state.view {
        parts.push(view.source.route_table_id.clone());
    }
    parts
}

/// The console page of the level on screen.
pub fn console_url(app: &App) -> String {
    let region = &app.aws.config.region;
    match &app.route_tables_state.view {
        Some(view) => ConsoleUrl::regional(region, "/vpcconsole/home")
            .query("region", region)
            .fragment(format!(
                "RouteTableDetails:RouteTableId={}",
                component(&view.source.route_table_id)
            ))
            .finish(),
        None => super::console_url_list(region, "RouteTables:"),
    }
}

/// The table on screen, for preferences and sort.
pub(crate) fn table(app: &App) -> &dyn AnyTable {
    let state = &app.route_tables_state;
    match &state.view {
        Some(view) => view.table(),
        None => &state.list,
    }
}

pub(crate) fn table_mut(app: &mut App) -> &mut dyn AnyTable {
    let state = &mut app.route_tables_state;
    match &mut state.view {
        Some(view) => view.table_mut(),
        None => &mut state.list,
    }
}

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
        ("Main", f(|t| list::yes_no(Some(t.main)))),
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

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.route_tables_state;
    let Some(view) = &state.view else {
        crate::spec_table::render(
            frame,
            app,
            &state.list,
            Texts {
                title: "Route tables",
                placeholder: "Filter route tables",
                no_items: "No route tables in this Region.",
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
        Tab::Routes => tab_table(
            frame,
            app,
            &view.routes,
            texts("Routes", "Filter routes", "No routes in this route table."),
            status,
            error,
            section,
            body,
        ),
        Tab::SubnetAssociations => {
            let parts = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).split(body);
            let ribbon: Vec<(&str, Subnets)> =
                Subnets::ALL.iter().map(|s| (s.name(), *s)).collect();
            crate::ui::render_tabs(frame, parts[0], &ribbon, &view.subnets);
            body = parts[1];
            let (table, title, no_items) = match view.subnets {
                Subnets::Explicit => (
                    &view.explicit,
                    "Explicit subnet associations",
                    "No subnets are explicitly associated with this route table.",
                ),
                Subnets::WithoutExplicit => (
                    &view.implicit,
                    "Subnets without explicit associations",
                    "Every subnet of this VPC is explicitly associated with a route table.",
                ),
            };
            tab_table(
                frame,
                app,
                table,
                texts(title, "Filter subnets", no_items),
                status,
                error,
                section,
                body,
            )
        }
        Tab::EdgeAssociations => tab_table(
            frame,
            app,
            &view.edges,
            texts(
                "Edge associations",
                "Filter edge associations",
                "No gateways are associated with this route table.",
            ),
            status,
            error,
            section,
            body,
        ),
        Tab::Tags => tab_table(
            frame,
            app,
            &view.tags,
            texts(
                "Tags",
                "Filter tags",
                "No tags are associated with this route table.",
            ),
            status,
            error,
            section,
            body,
        ),
    }
}
