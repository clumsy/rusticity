//! EC2 › Auto Scaling groups: the groups of the Region on the shared spec
//! table, then one group with its Details and its console tabs: Instance
//! management and Tags. Enter opens a group; one DescribeAutoScalingGroups
//! by name fills the page. Read-only: no capacity is ever set. The list and
//! page behavior is shared, see `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::CyclicEnum,
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    keymap::Action,
    spec_table::{AnyTable, Keys, Spec, Table, Texts},
    vpc::{
        list::{self, yes_no},
        page,
    },
};
use ratatui::prelude::*;
use rusticity_core::{autoscaling::GroupInstance, AutoScalingClient, AutoScalingGroup, AwsConfig};

/// The console columns: those it shows first, then more from the group.
pub(crate) const COLUMNS: Spec<AutoScalingGroup> = &[
    ("Name", |g| g.name.clone()),
    ("Launch template/configuration", |g| g.launch.clone()),
    ("Instances", |g| g.instances.len().to_string()),
    ("Status", |g| g.status.clone()),
    ("Desired capacity", |g| count(g.desired)),
    ("Min", |g| count(g.min)),
    ("Max", |g| count(g.max)),
    ("Availability Zones", |g| g.zones.join(", ")),
    ("ARN", |g| g.arn.clone()),
    ("Health check type", |g| g.health_check_type.clone()),
    ("Subnets", |g| g.subnets.join(", ")),
    ("Date created", |g| g.created.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Name",
    "Launch template/configuration",
    "Instances",
    "Status",
    "Desired capacity",
    "Min",
    "Max",
    "Availability Zones",
];

/// The Instance management columns, in console order.
pub(crate) const INSTANCE_COLUMNS: Spec<GroupInstance> = &[
    ("Instance ID", |i| i.id.clone()),
    ("Lifecycle", |i| i.lifecycle.clone()),
    ("Instance type", |i| i.instance_type.clone()),
    ("Launch template/configuration", |i| i.launch.clone()),
    ("Availability Zone", |i| i.zone.clone()),
    ("Health status", |i| i.health.clone()),
    ("Protected from scale in", |i| yes_no(i.protected)),
];

fn count(n: Option<i32>) -> String {
    n.map(|n| n.to_string()).unwrap_or_default()
}

fn seconds(n: Option<i32>) -> String {
    n.map(|n| format!("{n} seconds")).unwrap_or_default()
}

/// A group being deleted shows yellow.
fn style(text: &str) -> Style {
    if text.ends_with("in progress") {
        Style::default().fg(Color::Yellow)
    } else {
        Style::default()
    }
}

/// Console tabs, in console order, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Instances,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Instances, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Instance management", "Tags"];
}

/// The tables of an entered group.
pub struct Tables {
    pub tab: Tab,
    pub(crate) instances: Table<GroupInstance>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered group.
pub type View = page::View<Tables>;
/// Embedded at `app.autoscaling_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = AutoScalingGroup;
    type Detail = AutoScalingGroup;

    const SERVICE: Service = Service::Ec2AutoScalingGroups;
    const ROOT: &'static str = "EC2";
    const LIST_KEY: &'static str = "inventory:autoscaling-groups";
    const READ_PREFIX: &'static str = "autoscaling";
    const KIND: &'static str = "group";
    const TITLE: &'static str = "Auto Scaling groups";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Auto Scaling groups",
        placeholder: "Search your Auto Scaling groups",
        no_items: "No Auto Scaling groups in this Region.",
    };
    const LIST_READ: &'static str = "Auto Scaling groups read";
    const PAGE_READ: &'static str = "Auto Scaling group read failed";

    /// The EC2 console Auto Scaling groups list, or the page of `entered`.
    fn console(region: &str, entered: Option<&AutoScalingGroup>) -> String {
        let url = ConsoleUrl::regional(region, "/ec2/home").query("region", region);
        match entered {
            Some(g) => url
                .fragment(format!(
                    "AutoScalingGroupDetails:id={};view=details",
                    component(&g.name)
                ))
                .finish(),
            None => url.fragment("AutoScalingGroups:").finish(),
        }
    }

    fn state(app: &App) -> &State {
        &app.autoscaling_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.autoscaling_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, autoscaling_state, selected)
    }

    fn list_table() -> Table<AutoScalingGroup> {
        list::table(COLUMNS, SHOWN, "Name")
            // 10 instances come after 9.
            .sorting("Instances", |g| format!("{:020}", g.instances.len()))
    }

    fn id(row: &AutoScalingGroup) -> &str {
        &row.name
    }

    fn arn(row: &AutoScalingGroup) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<AutoScalingGroup>> {
        AutoScalingClient::new(config).list_groups().await
    }

    fn read_page(
        config: AwsConfig,
        row: &AutoScalingGroup,
    ) -> impl std::future::Future<Output = anyhow::Result<AutoScalingGroup>> + Send + 'static {
        let name = row.name.clone();
        async move { AutoScalingClient::new(config).group(&name).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            instances: Table::new(INSTANCE_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.instances.clear();
        self.tags.clear();
    }

    fn fill(&mut self, g: &AutoScalingGroup) {
        self.instances.rows.items = g.instances.clone().into();
        self.tags.rows.items = crate::elb::tag_rows(&g.tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match self.tab {
            Tab::Instances => &self.instances,
            Tab::Tags => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match self.tab {
            Tab::Instances => &mut self.instances,
            Tab::Tags => &mut self.tags,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            Tab::Instances => crate::spec_table::input(&mut self.instances, keys, action),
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

    fn list_style(text: &str) -> Style {
        style(text)
    }

    fn fields(
        source: &AutoScalingGroup,
        detail: Option<&AutoScalingGroup>,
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
        match self.tab {
            Tab::Instances => {
                let texts = Texts {
                    title: "Instances",
                    placeholder: "Filter instances",
                    no_items: "This group has no instances.",
                };
                let table = &self.instances;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this group.",
                };
                tab_table(frame, app, &self.tags, texts, status, error, section, area)
            }
        }
    }
}

pub fn active(app: &App) -> bool {
    page::active::<Tables>(app)
}

/// True on an entered group.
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

/// The Details pane, in console order. The name comes from the entered row;
/// every other field only from the fresh read.
pub(crate) fn fields(
    source: &AutoScalingGroup,
    detail: Option<&AutoScalingGroup>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&AutoScalingGroup) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Name", value(&source.name)),
        ("ARN", f(|d| d.arn.clone())),
        ("Date created", f(|d| d.created.clone())),
        ("Desired capacity", f(|d| count(d.desired))),
        ("Minimum capacity", f(|d| count(d.min))),
        ("Maximum capacity", f(|d| count(d.max))),
        ("Status", f(|d| d.status.clone())),
        ("Launch template/configuration", f(|d| d.launch.clone())),
        ("Availability Zones", f(|d| d.zones.join(", "))),
        ("Subnets", f(|d| d.subnets.join(", "))),
        (
            "Load balancer target groups",
            f(|d| target_groups(&d.target_groups)),
        ),
        ("Classic Load Balancers", f(|d| d.load_balancers.join(", "))),
        ("Health check type", f(|d| d.health_check_type.clone())),
        (
            "Health check grace period",
            f(|d| seconds(d.health_check_grace)),
        ),
        ("Default cooldown", f(|d| seconds(d.default_cooldown))),
        (
            "Termination policies",
            f(|d| d.termination_policies.join(", ")),
        ),
        ("Capacity rebalance", f(|d| enabled(d.capacity_rebalance))),
        (
            "Maximum instance lifetime",
            f(|d| seconds(d.max_instance_lifetime)),
        ),
        (
            "Service-linked role",
            f(|d| last_segment(&d.service_linked_role)),
        ),
    ]
}

/// The target groups by name, as the console names them.
fn target_groups(arns: &[String]) -> String {
    let names: Vec<&str> = arns
        .iter()
        .map(|arn| arn.split('/').nth(1).unwrap_or(arn))
        .collect();
    names.join(", ")
}

/// A role by its name, the last segment of its ARN.
fn last_segment(arn: &str) -> String {
    arn.rsplit('/').next().unwrap_or_default().to_string()
}

fn enabled(on: Option<bool>) -> String {
    match on {
        Some(true) => "Enabled".into(),
        Some(false) => "Disabled".into(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests;
