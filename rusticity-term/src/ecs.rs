//! ECS › Clusters: the read-only cluster list on the shared spec table, then
//! one cluster with its Cluster overview and its console tabs: Services,
//! Tasks, Infrastructure (capacity providers and container instances) and
//! Tags. Enter opens a cluster; one read fills the page, each tab table
//! failing on its own, see `rusticity_core::ecs::EcsClusterDetail`. The
//! list and page behavior is shared, see `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::{format_iso_timestamp, CyclicEnum},
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    keymap::Action,
    spec_table::{AnyTable, Keys, Spec, Table, Texts},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    ecs::{CapacityProvider, ContainerInstance, EcsCluster, EcsClusterDetail, EcsService, EcsTask},
    AwsConfig, EcsClient,
};

/// The console columns, in console order.
pub(crate) const COLUMNS: Spec<EcsCluster> = &[
    ("Cluster", |c| c.name.clone()),
    ("Services", |c| c.active_services.to_string()),
    ("Tasks", tasks),
    ("Container instances", |c| c.container_instances.to_string()),
    ("CloudWatch monitoring", |c| {
        monitoring(&c.container_insights)
    }),
    ("Capacity provider strategy", |c| {
        if c.capacity_providers.is_empty() {
            "No default found".into()
        } else {
            c.capacity_providers.join(", ")
        }
    }),
];

fn tasks(c: &EcsCluster) -> String {
    format!("{} Pending | {} Running", c.pending_tasks, c.running_tasks)
}

/// The `containerInsights` setting as the console names it; a cluster with
/// no setting says nothing.
fn monitoring(setting: &str) -> String {
    match setting {
        "" => String::new(),
        "enabled" => "Container Insights".into(),
        "enhanced" => "Container Insights with enhanced observability".into(),
        "disabled" => "Default".into(),
        other => other.into(),
    }
}

/// `IN_PROGRESS` -> `In progress`.
fn named(raw: &str) -> String {
    crate::ui::words::sentence(raw)
}

/// The last part of an ARN, such as the ID of a task.
fn id(arn: &str) -> String {
    arn.rsplit('/').next().unwrap_or(arn).to_string()
}

/// `family:revision` of a task definition ARN.
fn task_definition(arn: &str) -> String {
    arn.split_once("task-definition/")
        .map_or(arn, |(_, name)| name)
        .to_string()
}

fn timestamp(rfc3339: &str) -> String {
    if rfc3339.is_empty() {
        String::new()
    } else {
        format_iso_timestamp(rfc3339)
    }
}

/// `EC2_AUTOSCALING` -> `EC2 Auto Scaling`.
fn provider_type(kind: &str) -> String {
    match kind {
        "FARGATE" => "Fargate".into(),
        "FARGATE_SPOT" => "Fargate Spot".into(),
        "EC2_AUTOSCALING" => "EC2 Auto Scaling".into(),
        "MANAGED_INSTANCES" => "Managed instances".into(),
        other => named(other),
    }
}

pub(crate) const SERVICE_COLUMNS: Spec<EcsService> = &[
    ("Service name", |s| s.name.clone()),
    ("Status", |s| named(&s.status)),
    ("ARN", |s| s.arn.clone()),
    ("Service type", |s| s.scheduling_strategy.clone()),
    ("Deployments and tasks", |s| {
        format!("{}/{} Tasks running", s.running, s.desired)
    }),
    ("Last deployment", |s| named(&s.last_deployment)),
    ("Task definition", |s| task_definition(&s.task_definition)),
    ("Launch type", |s| s.launch_type.clone()),
    ("Capacity provider strategy", |s| {
        s.capacity_providers.join(", ")
    }),
];

pub(crate) const TASK_COLUMNS: Spec<EcsTask> = &[
    ("Task", |t| id(&t.arn)),
    ("Last status", |t| named(&t.last_status)),
    ("Desired status", |t| named(&t.desired_status)),
    ("Task definition", |t| task_definition(&t.task_definition)),
    ("Health status", |t| named(&t.health_status)),
    ("Created at", |t| timestamp(&t.created)),
    ("Started by", |t| t.started_by.clone()),
    ("Group", |t| t.group.clone()),
    ("Launch type", |t| t.launch_type.clone()),
    ("Capacity provider", |t| t.capacity_provider.clone()),
    ("Container instance", |t| {
        if t.container_instance.is_empty() {
            String::new()
        } else {
            id(&t.container_instance)
        }
    }),
];

pub(crate) const PROVIDER_COLUMNS: Spec<CapacityProvider> = &[
    ("Capacity provider", |p| p.name.clone()),
    ("Type", |p| provider_type(&p.kind)),
    ("Auto Scaling group", |p| {
        p.auto_scaling_group
            .split_once("autoScalingGroupName/")
            .map_or(p.auto_scaling_group.as_str(), |(_, name)| name)
            .to_string()
    }),
    ("Managed scaling", |p| named(&p.managed_scaling)),
    ("Managed termination protection", |p| {
        named(&p.managed_termination_protection)
    }),
    ("Base", |p| crate::ui::number::count(p.base)),
    ("Weight", |p| crate::ui::number::count(p.weight)),
];

pub(crate) const INSTANCE_COLUMNS: Spec<ContainerInstance> = &[
    ("Container instance", |c| id(&c.arn)),
    ("EC2 instance", |c| c.ec2_instance.clone()),
    ("Status", |c| named(&c.status)),
    ("Running tasks count", |c| c.running_tasks.to_string()),
    ("CPU available", |c| {
        crate::ui::number::count(c.cpu_available)
    }),
    ("Memory available", |c| {
        crate::ui::number::count(c.memory_available)
    }),
    ("Agent version", |c| c.agent_version.clone()),
    ("Capacity provider", |c| c.capacity_provider.clone()),
];

/// Console tabs, in console order, below the fixed Cluster overview pane.
/// Metrics and Scheduled tasks need CloudWatch and EventBridge reads, so
/// they are not shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Services,
    Tasks,
    Infrastructure,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Services,
        Self::Tasks,
        Self::Infrastructure,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Services", "Tasks", "Infrastructure", "Tags"];
}

/// The second ribbon of the Infrastructure tab, in console order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Infrastructure {
    #[default]
    CapacityProviders,
    ContainerInstances,
}

impl CyclicEnum for Infrastructure {
    const ALL: &'static [Self] = &[Self::CapacityProviders, Self::ContainerInstances];
}

impl Infrastructure {
    const NAMES: &'static [&'static str] = &["Capacity providers", "Container instances"];
}

/// The tables of an entered cluster.
pub struct Tables {
    pub tab: Tab,
    pub infrastructure: Infrastructure,
    pub(crate) services: Table<EcsService>,
    pub(crate) tasks: Table<EcsTask>,
    pub(crate) providers: Table<CapacityProvider>,
    pub(crate) instances: Table<ContainerInstance>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered cluster.
pub type View = page::View<Tables>;
/// Embedded at `app.ecs_state`.
pub type State = page::State<Tables>;

/// The table on screen, as one of its kind.
macro_rules! on_screen {
    ($tables:expr, $table:ident => $body:expr) => {
        match ($tables.tab, $tables.infrastructure) {
            (Tab::Services, _) => {
                let $table = &mut $tables.services;
                $body
            }
            (Tab::Tasks, _) => {
                let $table = &mut $tables.tasks;
                $body
            }
            (Tab::Infrastructure, Infrastructure::CapacityProviders) => {
                let $table = &mut $tables.providers;
                $body
            }
            (Tab::Infrastructure, Infrastructure::ContainerInstances) => {
                let $table = &mut $tables.instances;
                $body
            }
            (Tab::Tags, _) => {
                let $table = &mut $tables.tags;
                $body
            }
        }
    };
}

impl page::Page for Tables {
    type Row = EcsCluster;
    type Detail = EcsClusterDetail;

    const SERVICE: Service = Service::EcsClusters;
    const ROOT: &'static str = "ECS";
    const LIST_KEY: &'static str = "inventory:ecs-clusters";
    const READ_PREFIX: &'static str = "ecs";
    const KIND: &'static str = "cluster";
    const TITLE: &'static str = "Clusters";
    const SUMMARY: &'static str = "Cluster overview";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Clusters",
        placeholder: "Filter clusters",
        no_items: "No clusters in this Region.",
    };
    const LIST_READ: &'static str = "ECS clusters read";
    const PAGE_READ: &'static str = "ECS cluster read failed";

    /// The console Clusters page, or the Services tab of `entered`.
    fn console(region: &str, entered: Option<&EcsCluster>) -> String {
        let path = match entered {
            Some(cluster) => format!("/ecs/v2/clusters/{}/services", component(&cluster.name)),
            None => "/ecs/v2/clusters".into(),
        };
        ConsoleUrl::regional(region, &path)
            .query("region", region)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.ecs_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.ecs_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, ecs_state, selected)
    }

    fn list_table() -> Table<EcsCluster> {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::table(COLUMNS, &all, "Cluster")
    }

    fn id(row: &EcsCluster) -> &str {
        &row.name
    }

    fn arn(row: &EcsCluster) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<EcsCluster>> {
        EcsClient::new(config).list_clusters().await
    }

    fn read_page(
        config: AwsConfig,
        row: &EcsCluster,
    ) -> impl std::future::Future<Output = anyhow::Result<EcsClusterDetail>> + Send + 'static {
        // The ARN names the cluster exactly, in its own account.
        let cluster = if row.arn.is_empty() {
            row.name.clone()
        } else {
            row.arn.clone()
        };
        async move { EcsClient::new(config).cluster_details(&cluster).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            infrastructure: Infrastructure::default(),
            services: Table::new(SERVICE_COLUMNS),
            tasks: Table::new(TASK_COLUMNS),
            providers: Table::new(PROVIDER_COLUMNS),
            instances: Table::new(INSTANCE_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.services.clear();
        self.tasks.clear();
        self.providers.clear();
        self.instances.clear();
        self.tags.clear();
    }

    fn fill(&mut self, d: &EcsClusterDetail) {
        self.services.rows.items = rows(&d.services).into();
        self.tasks.rows.items = rows(&d.tasks).into();
        self.providers.rows.items = rows(&d.capacity_providers).into();
        self.instances.rows.items = rows(&d.container_instances).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match (self.tab, self.infrastructure) {
            (Tab::Services, _) => &self.services,
            (Tab::Tasks, _) => &self.tasks,
            (Tab::Infrastructure, Infrastructure::CapacityProviders) => &self.providers,
            (Tab::Infrastructure, Infrastructure::ContainerInstances) => &self.instances,
            (Tab::Tags, _) => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        on_screen!(self, table => table as &mut dyn AnyTable)
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        on_screen!(self, table => crate::spec_table::input(table, keys, action))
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

    fn tables(&self) -> Option<(&'static [&'static str], usize)> {
        (self.tab == Tab::Infrastructure)
            .then_some((Infrastructure::NAMES, self.infrastructure as usize))
    }

    fn move_table(&mut self, forward: bool) -> bool {
        if self.tab != Tab::Infrastructure {
            return false;
        }
        self.infrastructure = if forward {
            self.infrastructure.next()
        } else {
            self.infrastructure.prev()
        };
        true
    }

    fn section_error<'a>(&self, d: &'a EcsClusterDetail) -> Option<&'a str> {
        match (self.tab, self.infrastructure) {
            (Tab::Services, _) => error(&d.services),
            (Tab::Tasks, _) => error(&d.tasks),
            (Tab::Infrastructure, Infrastructure::CapacityProviders) => {
                error(&d.capacity_providers)
            }
            (Tab::Infrastructure, Infrastructure::ContainerInstances) => {
                error(&d.container_instances)
            }
            (Tab::Tags, _) => None,
        }
    }

    fn fields(
        source: &EcsCluster,
        detail: Option<&EcsClusterDetail>,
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
        macro_rules! draw {
            ($table:expr, $texts:expr) => {
                tab_table(frame, app, $table, $texts, status, error, section, area)
            };
        }
        match (self.tab, self.infrastructure) {
            (Tab::Services, _) => draw!(
                &self.services,
                texts(
                    "Services",
                    "Filter services",
                    "No services in this cluster."
                )
            ),
            (Tab::Tasks, _) => draw!(
                &self.tasks,
                texts("Tasks", "Filter tasks", "No running tasks in this cluster.")
            ),
            (Tab::Infrastructure, Infrastructure::CapacityProviders) => draw!(
                &self.providers,
                texts(
                    "Capacity providers",
                    "Filter capacity providers",
                    "No capacity providers in this cluster."
                )
            ),
            (Tab::Infrastructure, Infrastructure::ContainerInstances) => draw!(
                &self.instances,
                texts(
                    "Container instances",
                    "Filter container instances",
                    "No container instances in this cluster."
                )
            ),
            (Tab::Tags, _) => draw!(
                &self.tags,
                texts(
                    "Tags",
                    "Filter tags",
                    "No tags are associated with this cluster."
                )
            ),
        }
    }
}

/// The rows of a tab read; none when it failed (its error shows instead).
fn rows<T: Clone>(read: &Result<Vec<T>, String>) -> Vec<T> {
    read.clone().unwrap_or_default()
}

/// Why a tab read failed.
fn error<T>(read: &Result<Vec<T>, String>) -> Option<&str> {
    read.as_ref().err().map(String::as_str)
}

/// The Cluster overview pane, in console order. The name comes from the
/// entered row; every other field only from the fresh read.
pub(crate) fn fields(
    source: &EcsCluster,
    detail: Option<&EcsClusterDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&EcsClusterDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    let c = |read: fn(&EcsCluster) -> String| fresh(status, detail, |d| value(&read(&d.cluster)));
    vec![
        ("Cluster name", value(&source.name)),
        ("ARN", c(|c| c.arn.clone())),
        ("Status", c(|c| named(&c.status))),
        (
            "CloudWatch monitoring",
            c(|c| monitoring(&c.container_insights)),
        ),
        (
            "Registered container instances",
            c(|c| c.container_instances.to_string()),
        ),
        (
            "Services",
            f(|d| match d.draining_services {
                Some(draining) => {
                    format!("{draining} Draining | {} Active", d.cluster.active_services)
                }
                None => format!("{} Active", d.cluster.active_services),
            }),
        ),
        ("Tasks", c(tasks)),
    ]
}

pub fn active(app: &App) -> bool {
    page::active::<Tables>(app)
}

/// True on an entered cluster.
pub(crate) fn detail_active(app: &App) -> bool {
    page::detail_active::<Tables>(app)
}

/// Status bar label for `f`/`F` on the Infrastructure tab.
pub(crate) fn table_focus_hint(app: &App) -> Option<&'static str> {
    page::table_focus_hint::<Tables>(app)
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

/// The ARN `y` copies: the entered cluster, else the selected row.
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

#[cfg(test)]
mod tests;
