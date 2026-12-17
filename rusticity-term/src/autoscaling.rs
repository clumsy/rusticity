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
    },
    spec_table::{Keys, Spec, Table, Texts},
    ui::tags,
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    autoscaling::{Activity, GroupInstance, GroupTag, InstanceRefresh, LifecycleHook},
    AutoScalingClient, AutoScalingGroup, AwsConfig,
};

/// The console columns: those it shows first, then more from the group.
pub(crate) const COLUMNS: Spec<AutoScalingGroup> = &[
    ("Name", |g| g.name.clone()),
    ("Launch template/configuration", |g| g.launch.clone()),
    ("Instances", |g| g.instances.len().to_string()),
    ("Status", |g| g.status.clone()),
    ("Desired capacity", |g| crate::ui::number::count(g.desired)),
    ("Min", |g| crate::ui::number::count(g.min)),
    ("Max", |g| crate::ui::number::count(g.max)),
    ("Availability Zones", |g| g.zones.join(", ")),
    ("ARN", |g| g.arn.clone()),
    ("Health check type", |g| g.health_check_type.clone()),
    ("Subnets", |g| crate::ui::network::join(&g.subnets)),
    ("Date created", |g| g.created.clone()),
    ("Default cooldown", |g| {
        crate::ui::number::unit(g.default_cooldown, "seconds")
    }),
    ("Health check grace period", |g| {
        crate::ui::number::unit(g.health_check_grace, "seconds")
    }),
    ("Target groups", |g| target_groups(&g.target_groups)),
    ("Load balancers", |g| g.load_balancers.join(", ")),
    ("Termination policies", |g| {
        g.termination_policies.join(", ")
    }),
    ("Capacity rebalance", |g| {
        crate::ui::flag::enabled(g.capacity_rebalance)
    }),
    ("Max instance lifetime", |g| {
        crate::ui::number::unit(g.max_instance_lifetime, "seconds")
    }),
    ("Service-linked role", |g| {
        last_segment(&g.service_linked_role)
    }),
    ("Warm pool size", |g| {
        crate::ui::number::count(g.warm_pool_size)
    }),
    ("Default instance warmup", |g| {
        crate::ui::number::unit(g.default_warmup, "seconds")
    }),
    ("Deletion protection", |g| {
        words(&g.deletion_protection, crate::ui::words::spaced)
    }),
    ("Desired capacity type", |g| g.desired_capacity_type.clone()),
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
    ("Weighted capacity", |i| i.weighted_capacity.clone()),
    ("Launch template/configuration", |i| i.launch.clone()),
    ("Availability Zone", |i| i.zone.clone()),
    ("Availability Zone ID", |i| i.zone_id.clone()),
    ("Health status", |i| i.health.clone()),
    ("Protected from scale in", |i| {
        crate::ui::flag::yes_no(i.protected)
    }),
];

/// The Lifecycle hooks columns.
pub(crate) const HOOK_COLUMNS: Spec<LifecycleHook> = &[
    ("Name", |h| h.name.clone()),
    ("Lifecycle transition", |h| {
        match h.transition.strip_prefix("autoscaling:") {
            Some("EC2_INSTANCE_LAUNCHING") => "Instance launch".to_string(),
            Some("EC2_INSTANCE_TERMINATING") => "Instance terminate".to_string(),
            _ => h.transition.clone(),
        }
    }),
    ("Heartbeat timeout", |h| {
        crate::ui::number::unit(h.heartbeat_timeout, "seconds")
    }),
    ("Default result", |h| {
        words(&h.default_result, crate::ui::words::sentence)
    }),
];

/// The Activity columns: the newest scaling activities.
pub(crate) const ACTIVITY_COLUMNS: Spec<Activity> = &[
    ("Status", |a| crate::ui::words::camel(&a.status)),
    ("Description", |a| a.description.clone()),
    ("Cause", |a| a.cause.clone()),
    ("Start time", |a| a.start.clone()),
    ("End time", |a| a.end.clone()),
];

/// The Instance refresh columns: the newest refreshes.
pub(crate) const REFRESH_COLUMNS: Spec<InstanceRefresh> = &[
    ("Instance refresh ID", |r| r.id.clone()),
    ("Status", |r| crate::ui::words::camel(&r.status)),
    ("Status reason", |r| r.status_reason.clone()),
    ("Start time", |r| r.start.clone()),
    ("End time", |r| r.end.clone()),
    ("Percent complete", |r| {
        r.percentage_complete
            .map(|p| format!("{p}%"))
            .unwrap_or_default()
    }),
    ("Instances to update", |r| {
        crate::ui::number::count(r.instances_to_update)
    }),
];

/// The Tags columns: the shared Key and Value, then whether new instances
/// get the tag.
pub(crate) const TAG_COLUMNS: Spec<GroupTag> = &[
    ("Key", tags::key),
    ("Value", tags::value),
    ("Tag new instances", |t| {
        crate::ui::flag::yes_no(t.propagate)
    }),
];

impl crate::tags::Tag for GroupTag {
    fn key(&self) -> &str {
        &self.key
    }

    fn value(&self) -> &str {
        &self.value
    }
}

/// `value` as words, empty when the API returned none.
fn words(value: &str, as_words: fn(&str) -> String) -> String {
    if value.is_empty() {
        String::new()
    } else {
        as_words(value)
    }
}

/// The rows of a section; none when it was not read or failed.
fn rows<T: Clone>(section: &Option<Result<Vec<T>, String>>) -> Vec<T> {
    section.clone().and_then(Result::ok).unwrap_or_default()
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
    Hooks,
    WarmPool,
    Activity,
    Refreshes,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Instances,
        Self::Hooks,
        Self::WarmPool,
        Self::Activity,
        Self::Refreshes,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Instance management",
        "Lifecycle hooks",
        "Warm pool",
        "Activity",
        "Instance refresh",
        "Tags",
    ];
}

/// The tables of an entered group.
pub struct Tables {
    pub tab: Tab,
    pub(crate) instances: Table<GroupInstance>,
    pub(crate) hooks: Table<LifecycleHook>,
    pub(crate) warm_pool: Table<GroupInstance>,
    pub(crate) activities: Table<Activity>,
    pub(crate) refreshes: Table<InstanceRefresh>,
    pub(crate) tags: Table<GroupTag>,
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
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::AutoScalingGroup);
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
            .sorting("Instances", |g| {
                crate::ui::number::sort_key(Some(g.instances.len() as i64))
            })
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
            hooks: Table::new(HOOK_COLUMNS),
            warm_pool: Table::new(INSTANCE_COLUMNS),
            activities: Table::new(ACTIVITY_COLUMNS),
            refreshes: Table::new(REFRESH_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.instances.clear();
        self.hooks.clear();
        self.warm_pool.clear();
        self.activities.clear();
        self.refreshes.clear();
        self.tags.clear();
    }

    fn fill(&mut self, g: &AutoScalingGroup) {
        self.instances.rows.items = g.instances.clone().into();
        let hooks = g.hooks.clone().and_then(Result::ok).unwrap_or_default();
        self.hooks.rows.items = hooks.into();
        self.warm_pool.rows.items = rows(&g.warm_pool).into();
        self.activities.rows.items = rows(&g.activities).into();
        self.refreshes.rows.items = rows(&g.refreshes).into();
        self.tags.rows.items = g.tags.clone().into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Instances => instances,
        Tab::Hooks => hooks,
        Tab::WarmPool => warm_pool,
        Tab::Activity => activities,
        Tab::Refreshes => refreshes,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    /// A failed section read fills no rows: its error shows instead.
    fn section_error<'a>(&self, d: &'a AutoScalingGroup) -> Option<&'a str> {
        let section = match self.tab {
            Tab::Hooks => d.hooks.as_ref().and_then(|r| r.as_ref().err()),
            Tab::WarmPool => d.warm_pool.as_ref().and_then(|r| r.as_ref().err()),
            Tab::Activity => d.activities.as_ref().and_then(|r| r.as_ref().err()),
            Tab::Refreshes => d.refreshes.as_ref().and_then(|r| r.as_ref().err()),
            Tab::Instances | Tab::Tags => None,
        };
        section.map(String::as_str)
    }

    /// Hooks, Warm pool, Activity and Refreshes each read the first time they are shown; Instances and Tags come with the group.
    fn read_tab(
        config: &AwsConfig,
        row: &AutoScalingGroup,
        d: &AutoScalingGroup,
        tab: usize,
    ) -> Option<page::TabRead<AutoScalingGroup>> {
        let c = AutoScalingClient::new(config.clone());
        let id = row.name.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Hooks if d.hooks.is_none() => {
                page::tab_read(async move { c.hooks(&id).await }, |d, rows| {
                    d.hooks = Some(rows)
                })
            }
            Tab::WarmPool if d.warm_pool.is_none() => {
                let has = d.has_warm_pool;
                page::tab_read(async move { c.warm_pool(&id, has).await }, |d, rows| {
                    d.warm_pool = Some(rows)
                })
            }
            Tab::Activity if d.activities.is_none() => {
                page::tab_read(async move { c.activities(&id).await }, |d, rows| {
                    d.activities = Some(rows)
                })
            }
            Tab::Refreshes if d.refreshes.is_none() => {
                page::tab_read(async move { c.refreshes(&id).await }, |d, rows| {
                    d.refreshes = Some(rows)
                })
            }
            _ => return None,
        })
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
            Tab::Hooks => {
                let texts = Texts {
                    title: "Lifecycle hooks",
                    placeholder: "Filter lifecycle hooks",
                    no_items: "This group has no lifecycle hooks.",
                };
                let table = &self.hooks;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::WarmPool => {
                let texts = Texts {
                    title: "Warm pool instances",
                    placeholder: "Filter instances",
                    no_items: "This group has no warm pool instances.",
                };
                tab_table(
                    frame,
                    app,
                    &self.warm_pool,
                    texts,
                    status,
                    error,
                    section,
                    area,
                )
            }
            Tab::Activity => {
                let texts = Texts {
                    title: "Activity history",
                    placeholder: "Filter activities",
                    no_items: "This group has no scaling activity.",
                };
                tab_table(
                    frame,
                    app,
                    &self.activities,
                    texts,
                    status,
                    error,
                    section,
                    area,
                )
            }
            Tab::Refreshes => {
                let texts = Texts {
                    title: "Instance refresh history",
                    placeholder: "Filter instance refreshes",
                    no_items: "This group has no instance refreshes.",
                };
                tab_table(
                    frame,
                    app,
                    &self.refreshes,
                    texts,
                    status,
                    error,
                    section,
                    area,
                )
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

crate::vpc::page::surface!(Tables, scope, handle_action);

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
        (
            "Desired capacity",
            f(|d| crate::ui::number::count(d.desired)),
        ),
        (
            "Desired capacity type",
            f(|d| d.desired_capacity_type.clone()),
        ),
        ("Minimum capacity", f(|d| crate::ui::number::count(d.min))),
        ("Maximum capacity", f(|d| crate::ui::number::count(d.max))),
        (
            "Predicted capacity",
            f(|d| crate::ui::number::count(d.predicted)),
        ),
        ("Status", f(|d| d.status.clone())),
        ("Launch template/configuration", f(|d| d.launch.clone())),
        ("Instance types", f(|d| d.override_types.join(", "))),
        (
            "On-Demand base capacity",
            f(|d| crate::ui::number::count(d.on_demand_base)),
        ),
        (
            "On-Demand percentage above base",
            f(|d| crate::ui::number::count(d.on_demand_percentage)),
        ),
        (
            "On-Demand allocation strategy",
            f(|d| words(&d.on_demand_strategy, crate::ui::words::spaced)),
        ),
        (
            "Spot allocation strategy",
            f(|d| words(&d.spot_strategy, crate::ui::words::spaced)),
        ),
        ("Availability Zones", f(|d| d.zones.join(", "))),
        ("Availability Zone IDs", f(|d| d.zone_ids.join(", "))),
        (
            "Availability Zone distribution",
            f(|d| words(&d.zone_distribution, crate::ui::words::spaced)),
        ),
        (
            "Availability Zone impairment policy",
            f(|d| crate::ui::flag::enabled(d.zonal_shift)),
        ),
        (
            "Impaired zone health check behavior",
            f(|d| words(&d.impaired_zone_health_check, crate::ui::words::camel)),
        ),
        ("Subnets", f(|d| crate::ui::network::join(&d.subnets))),
        (
            "Load balancer target groups",
            f(|d| target_groups(&d.target_groups)),
        ),
        ("Classic Load Balancers", f(|d| d.load_balancers.join(", "))),
        ("Traffic sources", f(|d| d.traffic_sources.join(", "))),
        ("Health check type", f(|d| d.health_check_type.clone())),
        (
            "Health check grace period",
            f(|d| crate::ui::number::unit(d.health_check_grace, "seconds")),
        ),
        (
            "Default cooldown",
            f(|d| crate::ui::number::unit(d.default_cooldown, "seconds")),
        ),
        (
            "Default instance warmup",
            f(|d| crate::ui::number::unit(d.default_warmup, "seconds")),
        ),
        (
            "Termination policies",
            f(|d| d.termination_policies.join(", ")),
        ),
        ("Minimum healthy percentage", f(|d| percent(d.min_healthy))),
        ("Maximum healthy percentage", f(|d| percent(d.max_healthy))),
        (
            "Instance lifecycle policy",
            f(|d| words(&d.lifecycle_policy, crate::ui::words::spaced)),
        ),
        (
            "Capacity rebalance",
            f(|d| crate::ui::flag::enabled(d.capacity_rebalance)),
        ),
        (
            "Capacity reservation preference",
            f(|d| words(&d.capacity_reservation, crate::ui::words::spaced)),
        ),
        (
            "Maximum instance lifetime",
            f(|d| crate::ui::number::unit(d.max_instance_lifetime, "seconds")),
        ),
        (
            "Instance scale-in protection",
            f(|d| crate::ui::flag::enabled(d.scale_in_protected)),
        ),
        ("Suspended processes", f(|d| d.suspended.join(", "))),
        ("Enabled group metrics", f(|d| d.metrics.join(", "))),
        ("Placement group", f(|d| d.placement_group.clone())),
        (
            "Service-linked role",
            f(|d| last_segment(&d.service_linked_role)),
        ),
        (
            "Deletion protection",
            f(|d| words(&d.deletion_protection, crate::ui::words::spaced)),
        ),
        (
            "Warm pool size",
            f(|d| crate::ui::number::count(d.warm_pool_size)),
        ),
        ("Operator", f(|d| d.operator.clone())),
    ]
}

/// `90%`, or empty when not returned.
fn percent(n: Option<i32>) -> String {
    n.map(|n| format!("{n}%")).unwrap_or_default()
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

#[cfg(test)]
mod tests;
