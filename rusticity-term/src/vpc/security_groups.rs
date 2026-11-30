//! VPC › Security groups: the read-only list with inbound and outbound rule
//! counts, then one security group with its console tabs: Inbound rules,
//! Outbound rules and Tags. Enter opens a group; one detail read fills every
//! tab, see `rusticity_core::vpc::SecurityGroupDetail`.
//!
//! Each level owns one cancelable read scoped to the tab, the AWS context and
//! the group. Entering, refreshing or leaving a level clears it at once;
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
        DetailRead, TagRow, TAG_COLUMNS,
    },
    keymap::{Action, Mode},
    list_read::ListRead,
    spec_table::{AnyTable, Spec, Table, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{
    ec2::detail::Ec2SecurityGroupRule,
    vpc::{SecurityGroup, SecurityGroupDetail},
    VpcClient,
};

/// `1 Permission entry`, `3 Permission entries`.
fn entries(count: usize) -> String {
    if count == 1 {
        "1 Permission entry".into()
    } else {
        format!("{count} Permission entries")
    }
}

/// The console columns, in console order. Name is not one; the filter
/// matches it, as in the VPC list.
pub(crate) const COLUMNS: Spec<SecurityGroup> = &[
    ("Security group ID", |g| g.group_id.clone()),
    ("Security group name", |g| g.group_name.clone()),
    ("VPC ID", |g| g.vpc_id.clone()),
    ("Description", |g| g.description.clone()),
    ("Owner", |g| g.owner_id.clone()),
    ("Inbound rules count", |g| entries(g.inbound_rules)),
    ("Outbound rules count", |g| entries(g.outbound_rules)),
];

/// The Inbound rules tab, in console order.
pub(crate) const INBOUND_COLUMNS: Spec<Ec2SecurityGroupRule> = &[
    ("Name", |r| r.name.clone()),
    ("Security group rule ID", |r| r.rule_id.clone()),
    ("IP version", |r| r.ip_version.clone()),
    ("Type", |r| r.rule_type.clone()),
    ("Protocol", |r| r.protocol.clone()),
    ("Port range", |r| r.port_range.clone()),
    ("Source", |r| r.peer.clone()),
    ("Description", |r| r.description.clone()),
];

/// The Outbound rules tab, in console order.
pub(crate) const OUTBOUND_COLUMNS: Spec<Ec2SecurityGroupRule> = &[
    ("Name", |r| r.name.clone()),
    ("Security group rule ID", |r| r.rule_id.clone()),
    ("IP version", |r| r.ip_version.clone()),
    ("Type", |r| r.rule_type.clone()),
    ("Protocol", |r| r.protocol.clone()),
    ("Port range", |r| r.port_range.clone()),
    ("Destination", |r| r.peer.clone()),
    ("Description", |r| r.description.clone()),
];

/// Console tabs, in console order, below the fixed Details pane. Sharing and
/// VPC associations are not read, so they are not shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    InboundRules,
    OutboundRules,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::InboundRules, Self::OutboundRules, Self::Tags];
}

impl Tab {
    pub fn name(self) -> &'static str {
        match self {
            Self::InboundRules => "Inbound rules",
            Self::OutboundRules => "Outbound rules",
            Self::Tags => "Tags",
        }
    }
}

/// A rules table, ordered by rule ID until a column is chosen.
fn rules(spec: Spec<Ec2SecurityGroupRule>) -> Table<Ec2SecurityGroupRule> {
    Table::new(spec).sorted_by(crate::sort::SortOrder::new(
        "Security group rule ID",
        crate::common::SortDirection::Asc,
    ))
}

/// The entered security group.
pub struct View {
    /// Identity snapshot of the entered row.
    pub source: SecurityGroup,
    pub tab: Tab,
    pub(crate) read: DetailRead<SecurityGroupDetail>,
    pub(crate) inbound: Table<Ec2SecurityGroupRule>,
    pub(crate) outbound: Table<Ec2SecurityGroupRule>,
    pub(crate) tags: Table<TagRow>,
}

impl View {
    fn new(source: SecurityGroup, scope: ReadScope) -> Self {
        Self {
            source,
            tab: Tab::default(),
            read: DetailRead::requested(scope),
            inbound: rules(INBOUND_COLUMNS),
            outbound: rules(OUTBOUND_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.inbound.clear();
        self.outbound.clear();
        self.tags.clear();
    }

    fn fill(&mut self) {
        let Some(d) = self.read.detail() else {
            return;
        };
        self.inbound.rows.items = d.inbound.clone().unwrap_or_default();
        self.outbound.rows.items = d.outbound.clone().unwrap_or_default();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags);
    }

    /// The table that takes input on the current tab.
    pub(crate) fn table(&self) -> &dyn AnyTable {
        match self.tab {
            Tab::InboundRules => &self.inbound,
            Tab::OutboundRules => &self.outbound,
            Tab::Tags => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match self.tab {
            Tab::InboundRules => &mut self.inbound,
            Tab::OutboundRules => &mut self.outbound,
            Tab::Tags => &mut self.tags,
        }
    }

    /// Why the current table is unavailable, after a successful read.
    pub(crate) fn section_error(&self) -> Option<&str> {
        let d = self.read.detail()?;
        match self.tab {
            Tab::InboundRules => d.inbound.as_ref().err(),
            Tab::OutboundRules => d.outbound.as_ref().err(),
            Tab::Tags => None,
        }
        .map(String::as_str)
    }
}

/// Embedded at `app.security_groups_state`.
pub struct State {
    pub(crate) list: Table<SecurityGroup>,
    pub(crate) inventory: ListRead<SecurityGroup>,
    pub view: Option<View>,
}

impl Default for State {
    fn default() -> Self {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        Self {
            list: list::table(COLUMNS, &all, "Security group ID").searching(|g| g.name.clone()),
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
    app.service_selected && app.current_service == Service::VpcSecurityGroups
}

/// True on an entered security group.
pub(crate) fn detail_active(app: &App) -> bool {
    active(app) && app.security_groups_state.view.is_some()
}

pub(crate) fn scope(app: &App) -> ReadScope {
    ReadScope::from_app(app, "inventory:vpc-security-groups")
}

fn view_scope(app: &App) -> Option<ReadScope> {
    let view = app.security_groups_state.view.as_ref()?;
    Some(ReadScope::from_app(
        app,
        format!("vpc:security-group:{}", view.source.group_id),
    ))
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    let scope = scope(app);
    let state = &mut app.security_groups_state;
    state.view = None;
    state.inventory.request(&mut state.list.rows, scope);
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    let scope = scope(app);
    app.security_groups_state.inventory.mark_loaded(scope);
}

fn open(app: &mut App) {
    let state = &app.security_groups_state;
    let rows = state.list.filtered();
    let Some(group) = state.list.rows.get_selected(&rows).map(|g| (*g).clone()) else {
        return;
    };
    if group.group_id.is_empty() {
        return;
    }
    let scope = ReadScope::from_app(app, format!("vpc:security-group:{}", group.group_id));
    app.security_groups_state.view = Some(View::new(group, scope));
    app.update_current_tab_breadcrumb();
}

fn close(app: &mut App) {
    app.security_groups_state.view = None;
    app.update_current_tab_breadcrumb();
}

/// The ARN `y` copies: the entered group, else the selected row.
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    let state = &app.security_groups_state;
    match &state.view {
        Some(view) => Some(view.source.arn.clone()),
        None => state
            .list
            .filtered()
            .get(state.list.rows.selected)
            .map(|g| g.arn.clone()),
    }
    .filter(|arn| !arn.is_empty())
}

fn refresh(app: &mut App) {
    match view_scope(app) {
        None => request(app),
        Some(scope) => {
            let view = app.security_groups_state.view.as_mut().unwrap();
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
    let state = &mut app.security_groups_state;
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
    let (state, keys) = keys!(app, security_groups_state, selected);
    crate::spec_table::input(&mut state.list, keys, action)
}

fn view_input(app: &mut App, action: &Action) -> bool {
    let selected = selected_arn(app);
    let (state, keys) = keys!(app, security_groups_state, selected);
    let view = state.view.as_mut().unwrap();
    match view.tab {
        Tab::InboundRules => crate::spec_table::input(&mut view.inbound, keys, action),
        Tab::OutboundRules => crate::spec_table::input(&mut view.outbound, keys, action),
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
    let Some(view) = app.security_groups_state.view.as_mut() else {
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
    let state = &mut app.security_groups_state;
    let changed = list::drive(
        &mut state.inventory,
        &mut state.list,
        &scope,
        "Security groups read",
        async move { read.list_security_groups().await },
    )
    .await;
    let Some(scope) = view_scope(app) else {
        return changed;
    };
    let config = app.aws.config.clone();
    let view = app.security_groups_state.view.as_mut().unwrap();
    if !view.read.matches_scope(&scope) {
        // AWS context or owner moved: drop the page with no late repaint.
        close(app);
        return true;
    }
    let id = view.source.group_id.clone();
    let (moved, arrived) = view
        .read
        .drive(&scope, "Security group read failed", || async move {
            VpcClient::new(config)
                .security_group_details(&id)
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
    let mut parts = vec!["VPC".to_string(), "Security groups".to_string()];
    if let Some(view) = &app.security_groups_state.view {
        parts.push(view.source.group_id.clone());
    }
    parts
}

/// The console page of the level on screen.
pub fn console_url(app: &App) -> String {
    let region = &app.aws.config.region;
    match &app.security_groups_state.view {
        Some(view) => ConsoleUrl::regional(region, "/vpcconsole/home")
            .query("region", region)
            .fragment(format!(
                "SecurityGroup:groupId={}",
                component(&view.source.group_id)
            ))
            .finish(),
        None => super::console_url_list(region, "SecurityGroups:"),
    }
}

/// The table on screen, for preferences and sort.
pub(crate) fn table(app: &App) -> &dyn AnyTable {
    let state = &app.security_groups_state;
    match &state.view {
        Some(view) => view.table(),
        None => &state.list,
    }
}

pub(crate) fn table_mut(app: &mut App) -> &mut dyn AnyTable {
    let state = &mut app.security_groups_state;
    match &mut state.view {
        Some(view) => view.table_mut(),
        None => &mut state.list,
    }
}

/// The Details pane, in console order. The group ID and name come from the
/// entered row; every other field only from the fresh read.
pub(crate) fn fields(
    source: &SecurityGroup,
    detail: Option<&SecurityGroupDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&SecurityGroup) -> String| fresh(status, detail, |d| read(&d.group));
    vec![
        ("Security group name", value(&source.group_name)),
        ("Security group ID", value(&source.group_id)),
        ("Description", f(|g| value(&g.description))),
        ("VPC ID", f(|g| value(&g.vpc_id))),
        ("Owner", f(|g| value(&g.owner_id))),
        ("Inbound rules count", f(|g| entries(g.inbound_rules))),
        ("Outbound rules count", f(|g| entries(g.outbound_rules))),
    ]
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    let state = &app.security_groups_state;
    let Some(view) = &state.view else {
        crate::spec_table::render(
            frame,
            app,
            &state.list,
            Texts {
                title: "Security groups",
                placeholder: "Filter security groups",
                no_items: "No security groups in this Region.",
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
    let (error, section) = (view.read.error(), view.section_error());
    let texts = |title, placeholder, no_items| Texts {
        title,
        placeholder,
        no_items,
    };
    match view.tab {
        Tab::InboundRules => tab_table(
            frame,
            app,
            &view.inbound,
            texts(
                "Inbound rules",
                "Filter inbound rules",
                "No inbound rules. This security group allows no incoming traffic.",
            ),
            status,
            error,
            section,
            body,
        ),
        Tab::OutboundRules => tab_table(
            frame,
            app,
            &view.outbound,
            texts(
                "Outbound rules",
                "Filter outbound rules",
                "No outbound rules. This security group allows no outgoing traffic.",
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
                "No tags are associated with this security group.",
            ),
            status,
            error,
            section,
            body,
        ),
    }
}
