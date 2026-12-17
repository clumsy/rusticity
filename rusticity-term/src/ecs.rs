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
    spec_table::{Keys, Spec, Table, Texts},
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
        if c.strategy.is_empty() {
            "No default found".into()
        } else {
            strategy(&c.strategy)
        }
    }),
    ("Status", |c| named(&c.status)),
    ("ARN", |c| c.arn.clone()),
];

/// The columns the console shows, before Preferences changes them.
const SHOWN: &[&str] = &[
    "Cluster",
    "Services",
    "Tasks",
    "Container instances",
    "CloudWatch monitoring",
    "Capacity provider strategy",
];

/// `FARGATE (base 1, weight 4)`, one per provider.
fn strategy(items: &[(String, i32, i32)]) -> String {
    let each = |(name, base, weight): &(String, i32, i32)| {
        format!("{name} (base {base}, weight {weight})")
    };
    items.iter().map(each).collect::<Vec<_>>().join(", ")
}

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
    ("Platform version", |s| s.platform_version.clone()),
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

/// The Stopped tasks columns: why and when each task stopped.
pub(crate) const STOPPED_COLUMNS: Spec<EcsTask> = &[
    ("Task", |t| id(&t.arn)),
    ("Last status", |t| named(&t.last_status)),
    ("Stopped reason", |t| t.stopped_reason.clone()),
    ("Stopped at", |t| timestamp(&t.stopped_at)),
    ("Task definition", |t| task_definition(&t.task_definition)),
    ("Created at", |t| timestamp(&t.created)),
    ("Started by", |t| t.started_by.clone()),
    ("Group", |t| t.group.clone()),
    ("Launch type", |t| t.launch_type.clone()),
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
    ("Managed draining", |p| named(&p.managed_draining)),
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
    StoppedTasks,
    Infrastructure,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Services,
        Self::Tasks,
        Self::StoppedTasks,
        Self::Infrastructure,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Services",
        "Tasks",
        "Stopped tasks",
        "Infrastructure",
        "Tags",
    ];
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
    pub(crate) stopped: Table<EcsTask>,
    pub(crate) providers: Table<CapacityProvider>,
    pub(crate) instances: Table<ContainerInstance>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered cluster.
pub type View = page::View<Tables>;
/// Embedded at `app.ecs_state`.
pub type State = page::State<Tables>;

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
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::EcsCluster);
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
        list::table(COLUMNS, SHOWN, "Cluster")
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
        let cluster = cluster_id(row);
        async move { EcsClient::new(config).cluster_details(&cluster).await }
    }

    /// Each tab reads the first time it is shown; Infrastructure reads its
    /// capacity providers and container instances together. Tags come with
    /// the cluster.
    fn read_tab(
        config: &AwsConfig,
        row: &EcsCluster,
        d: &EcsClusterDetail,
        tab: usize,
    ) -> Option<page::TabRead<EcsClusterDetail>> {
        let c = EcsClient::new(config.clone());
        let id = cluster_id(row);
        Some(match Tab::ALL.get(tab)? {
            Tab::Services if d.services.is_none() => {
                page::tab_read(async move { c.services(&id).await }, |d, rows| {
                    d.services = Some(rows)
                })
            }
            Tab::Tasks if d.tasks.is_none() => {
                page::tab_read(async move { c.tasks(&id, false).await }, |d, rows| {
                    d.tasks = Some(rows)
                })
            }
            Tab::StoppedTasks if d.stopped_tasks.is_none() => {
                page::tab_read(async move { c.tasks(&id, true).await }, |d, rows| {
                    d.stopped_tasks = Some(rows)
                })
            }
            Tab::Infrastructure if d.capacity_providers.is_none() => {
                let providers = d.providers.clone();
                let strategy = d.cluster.strategy.clone();
                page::tab_read(
                    async move { c.infrastructure(&id, providers, &strategy).await },
                    |d, (providers, instances)| {
                        d.capacity_providers = Some(providers);
                        d.container_instances = Some(instances);
                    },
                )
            }
            _ => return None,
        })
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            infrastructure: Infrastructure::default(),
            services: Table::new(SERVICE_COLUMNS),
            tasks: Table::new(TASK_COLUMNS),
            stopped: Table::new(STOPPED_COLUMNS),
            providers: Table::new(PROVIDER_COLUMNS),
            instances: Table::new(INSTANCE_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.services.clear();
        self.tasks.clear();
        self.stopped.clear();
        self.providers.clear();
        self.instances.clear();
        self.tags.clear();
    }

    fn fill(&mut self, d: &EcsClusterDetail) {
        self.services.rows.items = rows(&d.services).into();
        self.tasks.rows.items = rows(&d.tasks).into();
        self.stopped.rows.items = rows(&d.stopped_tasks).into();
        self.providers.rows.items = rows(&d.capacity_providers).into();
        self.instances.rows.items = rows(&d.container_instances).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, (tab, infrastructure) {
        (Tab::Services, _) => services,
        (Tab::Tasks, _) => tasks,
        (Tab::StoppedTasks, _) => stopped,
        (Tab::Infrastructure, Infrastructure::CapacityProviders) => providers,
        (Tab::Infrastructure, Infrastructure::ContainerInstances) => instances,
        (Tab::Tags, _) => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn tables(&self) -> Option<(&'static [&'static str], usize)> {
        (self.tab == Tab::Infrastructure)
            .then_some((Infrastructure::NAMES, self.infrastructure as usize))
    }

    fn move_table(&mut self, forward: bool) -> bool {
        if self.tab != Tab::Infrastructure {
            return false;
        }
        self.infrastructure = self.infrastructure.step(forward);
        true
    }

    fn section_error<'a>(&self, d: &'a EcsClusterDetail) -> Option<&'a str> {
        match (self.tab, self.infrastructure) {
            (Tab::Services, _) => error(&d.services),
            (Tab::Tasks, _) => error(&d.tasks),
            (Tab::StoppedTasks, _) => error(&d.stopped_tasks),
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
            (Tab::StoppedTasks, _) => draw!(
                &self.stopped,
                texts(
                    "Stopped tasks",
                    "Filter stopped tasks",
                    "No stopped tasks in this cluster. ECS keeps a stopped task for about an hour."
                )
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
/// How the page names the cluster `row`: the ARN names it exactly, in its
/// own account.
fn cluster_id(row: &EcsCluster) -> String {
    if row.arn.is_empty() {
        row.name.clone()
    } else {
        row.arn.clone()
    }
}

fn rows<T: Clone>(read: &rusticity_core::call::Lazy<Vec<T>>) -> Vec<T> {
    page::lazy_rows(read)
}

/// Why a tab read failed.
fn error<T>(read: &rusticity_core::call::Lazy<Vec<T>>) -> Option<&str> {
    page::lazy_error(read).map(String::as_str)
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
        ("Default namespace", c(|c| c.default_namespace.clone())),
        (
            "Default capacity provider strategy",
            c(|c| strategy(&c.strategy)),
        ),
    ]
}

crate::vpc::page::surface!(Tables, scope, handle_action, table_focus_hint);

pub mod task_definitions;

#[cfg(test)]
mod tests;
