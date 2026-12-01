//! VPC › NAT gateways: the read-only list, zonal and regional, with the
//! primary address of each gateway, then one NAT gateway with its console
//! tabs: Secondary IPv4 addresses and Tags. Enter opens a gateway; one detail
//! read fills every tab, see `rusticity_core::vpc::NatGatewayDetail`.
//!
//! Each level owns one cancelable read scoped to the tab, the AWS context and
//! the gateway. Entering, refreshing or leaving a level clears it at once;
//! nothing older is shown during a reload or after a failed one.
use super::list;
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    common::CyclicEnum,
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{frame_detail, fresh, summary, tab_table},
        words, DetailRead, TagRow, TAG_COLUMNS,
    },
    keymap::{Action, Mode},
    list_read::ListRead,
    spec_table::{AnyTable, Spec, Table, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{
    vpc::{NatAddress, NatGateway, NatGatewayDetail},
    VpcClient,
};

/// The console columns, in console order. Name is not one; the filter
/// matches it, as in the VPC list.
pub(crate) const COLUMNS: Spec<NatGateway> = &[
    ("NAT gateway ID", |n| n.nat_gateway_id.clone()),
    ("Connectivity type", |n| words(&n.connectivity_type)),
    ("Availability mode", |n| words(&n.availability_mode)),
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
        (status, _) => words(status),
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
    pub fn name(self) -> &'static str {
        match self {
            Self::SecondaryAddresses => "Secondary IPv4 addresses",
            Self::Tags => "Tags",
        }
    }
}

/// The entered NAT gateway.
pub struct View {
    /// Identity snapshot of the entered row.
    pub source: NatGateway,
    pub tab: Tab,
    pub(crate) read: DetailRead<NatGatewayDetail>,
    pub(crate) addresses: Table<NatAddress>,
    pub(crate) tags: Table<TagRow>,
}

impl View {
    fn new(source: NatGateway, scope: ReadScope) -> Self {
        Self {
            source,
            tab: Tab::default(),
            read: DetailRead::requested(scope),
            addresses: Table::new(ADDRESS_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.addresses.clear();
        self.tags.clear();
    }

    fn fill(&mut self) {
        let Some(d) = self.read.detail() else {
            return;
        };
        self.addresses.rows.items = d.secondary.clone();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags);
    }

    /// The table that takes input on the current tab.
    pub(crate) fn table(&self) -> &dyn AnyTable {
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
}

/// Embedded at `app.nat_gateways_state`.
pub struct State {
    pub(crate) list: Table<NatGateway>,
    pub(crate) inventory: ListRead<NatGateway>,
    pub view: Option<View>,
}

impl Default for State {
    fn default() -> Self {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        Self {
            list: list::table(COLUMNS, &all, "NAT gateway ID").searching(|n| n.name.clone()),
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
    app.service_selected && app.current_service == Service::VpcNatGateways
}

/// True on an entered NAT gateway.
pub(crate) fn detail_active(app: &App) -> bool {
    active(app) && app.nat_gateways_state.view.is_some()
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:vpc-nat-gateways")
}

fn view_scope(app: &App) -> Option<ReadScope> {
    let view = app.nat_gateways_state.view.as_ref()?;
    Some(ReadScope::from_app(
        app,
        format!("vpc:nat-gateway:{}", view.source.nat_gateway_id),
    ))
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    let state = &mut app.nat_gateways_state;
    state.view = None;
    state.inventory.request(&mut state.list.rows, scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.nat_gateways_state.inventory.mark_loaded(scope);
}

fn open(app: &mut App) {
    let state = &app.nat_gateways_state;
    let rows = state.list.filtered();
    let Some(gateway) = state.list.rows.get_selected(&rows).map(|n| (*n).clone()) else {
        return;
    };
    if gateway.nat_gateway_id.is_empty() {
        return;
    }
    let scope = ReadScope::from_app(app, format!("vpc:nat-gateway:{}", gateway.nat_gateway_id));
    app.nat_gateways_state.view = Some(View::new(gateway, scope));
    app.update_current_tab_breadcrumb();
}

fn close(app: &mut App) {
    app.nat_gateways_state.view = None;
    app.update_current_tab_breadcrumb();
}

/// The ARN `y` copies: the entered gateway, else the selected row.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    let state = &app.nat_gateways_state;
    match &state.view {
        Some(view) => Some(view.source.arn.clone()),
        None => state
            .list
            .filtered()
            .get(state.list.rows.selected)
            .map(|n| n.arn.clone()),
    }
    .filter(|arn| !arn.is_empty())
}

fn refresh(app: &mut App) {
    match view_scope(app) {
        None => request(app),
        Some(scope) => {
            let view = app.nat_gateways_state.view.as_mut().unwrap();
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
    let state = &mut app.nat_gateways_state;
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
    let (state, keys) = keys!(app, nat_gateways_state, selected);
    crate::spec_table::input(&mut state.list, keys, action)
}

fn view_input(app: &mut App, action: &Action) -> bool {
    let selected = selected_arn(app);
    let (state, keys) = keys!(app, nat_gateways_state, selected);
    let view = state.view.as_mut().unwrap();
    match view.tab {
        Tab::SecondaryAddresses => crate::spec_table::input(&mut view.addresses, keys, action),
        Tab::Tags => crate::spec_table::input(&mut view.tags, keys, action),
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
    let Some(view) = app.nat_gateways_state.view.as_mut() else {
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
    let state = &mut app.nat_gateways_state;
    let changed = list::drive(
        &mut state.inventory,
        &mut state.list,
        &scope,
        "NAT gateways read",
        async move { read.list_nat_gateways().await },
    )
    .await;
    let Some(scope) = view_scope(app) else {
        return changed;
    };
    let config = app.aws.config.clone();
    let view = app.nat_gateways_state.view.as_mut().unwrap();
    if !view.read.matches_scope(&scope) {
        // AWS context or owner moved: drop the page with no late repaint.
        close(app);
        return true;
    }
    let id = view.source.nat_gateway_id.clone();
    let (moved, arrived) = view
        .read
        .drive(&scope, "NAT gateway read failed", || async move {
            VpcClient::new(config)
                .nat_gateway_details(&id)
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
    let mut parts = vec!["VPC".to_string(), "NAT gateways".to_string()];
    if let Some(view) = &app.nat_gateways_state.view {
        parts.push(view.source.nat_gateway_id.clone());
    }
    parts
}

/// The console page of the level on screen.
pub fn console_url(app: &App) -> String {
    let region = &app.aws.config.region;
    match &app.nat_gateways_state.view {
        Some(view) => ConsoleUrl::regional(region, "/vpcconsole/home")
            .query("region", region)
            .fragment(format!(
                "NatGatewayDetails:natGatewayId={}",
                component(&view.source.nat_gateway_id)
            ))
            .finish(),
        None => super::console_url_list(region, "NatGateways:"),
    }
}

/// The table on screen, for preferences and sort.
pub(crate) fn table(app: &App) -> &dyn AnyTable {
    let state = &app.nat_gateways_state;
    match &state.view {
        Some(view) => view.table(),
        None => &state.list,
    }
}

pub(crate) fn table_mut(app: &mut App) -> &mut dyn AnyTable {
    let state = &mut app.nat_gateways_state;
    match &mut state.view {
        Some(view) => view.table_mut(),
        None => &mut state.list,
    }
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
            f(|n| value(&words(&n.connectivity_type))),
        ),
        (
            "Availability mode",
            f(|n| value(&words(&n.availability_mode))),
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

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.nat_gateways_state;
    let Some(view) = &state.view else {
        crate::spec_table::render(
            frame,
            app,
            &state.list,
            Texts {
                title: "NAT gateways",
                placeholder: "Filter NAT gateways",
                no_items: "No NAT gateways in this Region.",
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
    let body = frame_detail(frame, header, &tabs, selected, area);
    let error = view.read.error();
    let texts = |title, placeholder, no_items| Texts {
        title,
        placeholder,
        no_items,
    };
    match view.tab {
        Tab::SecondaryAddresses => tab_table(
            frame,
            app,
            &view.addresses,
            texts(
                "Secondary IPv4 addresses",
                "Filter addresses",
                "This NAT gateway has no secondary IPv4 addresses.",
            ),
            status,
            error,
            None,
            body,
        ),
        Tab::Tags => tab_table(
            frame,
            app,
            &view.tags,
            texts(
                "Tags",
                "Filter tags",
                "No tags are associated with this NAT gateway.",
            ),
            status,
            error,
            None,
            body,
        ),
    }
}
