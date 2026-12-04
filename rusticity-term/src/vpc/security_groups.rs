//! VPC › Security groups: the read-only list with inbound and outbound rule
//! counts, then one security group with its console tabs: Inbound rules,
//! Outbound rules and Tags. Enter opens a group; one detail read fills every
//! tab, see `rusticity_core::vpc::SecurityGroupDetail`. The list and page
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
    keymap::Action,
    spec_table::{AnyTable, Keys, Spec, Table, Texts},
};
use ratatui::prelude::*;
use rusticity_core::{
    ec2::detail::Ec2SecurityGroupRule,
    vpc::{SecurityGroup, SecurityGroupDetail},
    AwsConfig, VpcClient,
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
    const NAMES: &'static [&'static str] = &["Inbound rules", "Outbound rules", "Tags"];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

/// A rules table, ordered by rule ID until a column is chosen.
fn rules(spec: Spec<Ec2SecurityGroupRule>) -> Table<Ec2SecurityGroupRule> {
    Table::new(spec).sorted_by(crate::sort::SortOrder::new(
        "Security group rule ID",
        crate::common::SortDirection::Asc,
    ))
}

/// The tables of an entered security group.
pub struct Tables {
    pub tab: Tab,
    pub(crate) inbound: Table<Ec2SecurityGroupRule>,
    pub(crate) outbound: Table<Ec2SecurityGroupRule>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered security group.
pub type View = page::View<Tables>;
/// Embedded at `app.security_groups_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = SecurityGroup;
    type Detail = SecurityGroupDetail;

    const SERVICE: Service = Service::VpcSecurityGroups;
    const LIST_KEY: &'static str = "inventory:vpc-security-groups";
    const KIND: &'static str = "security-group";
    const TITLE: &'static str = "Security groups";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Security groups",
        placeholder: "Filter security groups",
        no_items: "No security groups in this Region.",
    };
    const LIST_READ: &'static str = "Security groups read";
    const PAGE_READ: &'static str = "Security group read failed";
    const CONSOLE_LIST: &'static str = "SecurityGroups:";
    const CONSOLE_PAGE: &'static str = "SecurityGroup:groupId=";

    fn state(app: &App) -> &State {
        &app.security_groups_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.security_groups_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, security_groups_state, selected)
    }

    fn list_table() -> Table<SecurityGroup> {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::table(COLUMNS, &all, "Security group ID").searching(|g| g.name.clone())
    }

    fn id(row: &SecurityGroup) -> &str {
        &row.group_id
    }

    fn arn(row: &SecurityGroup) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<SecurityGroup>> {
        VpcClient::new(config).list_security_groups().await
    }

    fn read_page(
        config: AwsConfig,
        row: &SecurityGroup,
    ) -> impl std::future::Future<Output = anyhow::Result<SecurityGroupDetail>> + Send + 'static
    {
        let id = row.group_id.clone();
        async move { VpcClient::new(config).security_group_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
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

    fn fill(&mut self, d: &SecurityGroupDetail) {
        self.inbound.rows.items = d.inbound.clone().unwrap_or_default().into();
        self.outbound.rows.items = d.outbound.clone().unwrap_or_default().into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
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

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            Tab::InboundRules => crate::spec_table::input(&mut self.inbound, keys, action),
            Tab::OutboundRules => crate::spec_table::input(&mut self.outbound, keys, action),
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

    fn section_error<'a>(&self, d: &'a SecurityGroupDetail) -> Option<&'a str> {
        match self.tab {
            Tab::InboundRules => d.inbound.as_ref().err(),
            Tab::OutboundRules => d.outbound.as_ref().err(),
            Tab::Tags => None,
        }
        .map(String::as_str)
    }

    fn fields(
        source: &SecurityGroup,
        detail: Option<&SecurityGroupDetail>,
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
                    "No inbound rules. This security group allows no incoming traffic.",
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
                    "No outbound rules. This security group allows no outgoing traffic.",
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
                    "No tags are associated with this security group.",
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

/// True on an entered security group.
pub(crate) fn detail_active(app: &App) -> bool {
    page::detail_active::<Tables>(app)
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

/// Tests: the ARN `y` copies, the entered group, else the selected row.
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
