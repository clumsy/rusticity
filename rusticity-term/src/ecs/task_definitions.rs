//! ECS › Task definitions: every active task definition of the Region
//! grouped by family on the shared spec table, then one family with its
//! latest revision's Details and its Containers, Revisions and Tags tabs.
//! Enter opens a family; one read fills the page, see
//! `rusticity_core::ecs::task_definitions::TaskDefinitionDetail`. A
//! container shows the NAMES of its environment variables and the ARN each
//! secret reads from, never a value. Nothing is registered, deregistered
//! or run. The list and page behavior is shared, see `crate::vpc::page`.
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
    ui::{flag, number},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::finder::ResourceKind;
use rusticity_core::{
    ecs::task_definitions::{Container, Revision, TaskDefinitionDetail, TaskDefinitionFamily},
    AwsConfig, EcsClient,
};

/// The console columns, in console order; the ARN of the latest revision
/// only in Preferences.
pub(crate) const COLUMNS: Spec<TaskDefinitionFamily> = &[
    ("Task definition", |t| t.family.clone()),
    ("Latest revision", |t| t.latest_revision.to_string()),
    ("Revisions", |t| t.revisions.len().to_string()),
    ("ARN", |t| t.latest_arn.clone()),
];

const SHOWN: &[&str] = &["Task definition", "Latest revision", "Revisions"];

/// `LINUX` -> `Linux`, `X86_64` stays as the API names it.
fn os(raw: &str) -> String {
    crate::ui::words::sentence(raw)
}

fn memory(c: &Container) -> String {
    match (c.memory, c.memory_reservation) {
        (Some(hard), Some(soft)) => format!("{hard} / {soft}"),
        (Some(hard), None) => hard.to_string(),
        (None, Some(soft)) => format!("- / {soft}"),
        (None, None) => String::new(),
    }
}

pub(crate) const CONTAINER_COLUMNS: Spec<Container> = &[
    ("Name", |c| c.name.clone()),
    ("Image URI", |c| c.image.clone()),
    ("Essential", |c| flag::yes_no(c.essential)),
    ("CPU", |c| {
        if c.cpu == 0 {
            String::new()
        } else {
            c.cpu.to_string()
        }
    }),
    ("Memory hard/soft limit", memory),
    ("Port mappings", |c| c.ports.join(", ")),
    ("Log driver", |c| c.log_driver.clone()),
    ("Log group", |c| c.log_group.clone()),
    ("Environment variables", |c| c.environment.join(", ")),
    ("Secrets", |c| c.secrets.join(", ")),
];

pub(crate) const REVISION_COLUMNS: Spec<Revision> = &[
    ("Revision", |r| r.revision.to_string()),
    ("ARN", |r| r.arn.clone()),
];

/// Console tabs, in console order, below the fixed Details pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Containers,
    Revisions,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Containers, Self::Revisions, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Containers", "Revisions", "Tags"];
}

/// The tables of an entered family.
pub struct Tables {
    pub tab: Tab,
    pub(crate) containers: Table<Container>,
    pub(crate) revisions: Table<Revision>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered family.
pub type View = page::View<Tables>;
/// Embedded at `app.ecs_task_definitions_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = TaskDefinitionFamily;
    type Detail = TaskDefinitionDetail;

    const SERVICE: Service = Service::EcsTaskDefinitions;
    const ROOT: &'static str = "ECS";
    const LIST_KEY: &'static str = "inventory:ecs-task-definitions";
    const READ_PREFIX: &'static str = "ecs";
    const KIND: &'static str = "task-definition";
    const TITLE: &'static str = "Task definitions";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Task definitions",
        placeholder: "Filter task definitions",
        no_items: "No task definitions in this Region.",
    };
    const LIST_READ: &'static str = "ECS task definitions read";
    const PAGE_READ: &'static str = "ECS task definition read failed";
    const FINDER: Option<ResourceKind> = Some(ResourceKind::EcsTaskDefinition);

    /// The console Task definitions page, or the family of `entered`.
    fn console(region: &str, entered: Option<&TaskDefinitionFamily>) -> String {
        let path = match entered {
            Some(t) => format!("/ecs/v2/task-definitions/{}", component(&t.family)),
            None => "/ecs/v2/task-definitions".into(),
        };
        ConsoleUrl::regional(region, &path)
            .query("region", region)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.ecs_task_definitions_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.ecs_task_definitions_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, ecs_task_definitions_state, selected)
    }

    fn list_table() -> Table<TaskDefinitionFamily> {
        list::table(COLUMNS, SHOWN, "Task definition")
            .sorting("Latest revision", |t| {
                number::sort_key(Some(t.latest_revision))
            })
            .sorting("Revisions", |t| {
                number::sort_key(Some(t.revisions.len() as i64))
            })
    }

    /// The family is the identity of the page.
    fn id(row: &TaskDefinitionFamily) -> &str {
        &row.family
    }

    fn arn(row: &TaskDefinitionFamily) -> &str {
        &row.latest_arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<TaskDefinitionFamily>> {
        EcsClient::new(config).list_task_definitions().await
    }

    fn read_page(
        config: AwsConfig,
        row: &TaskDefinitionFamily,
    ) -> impl std::future::Future<Output = anyhow::Result<TaskDefinitionDetail>> + Send + 'static
    {
        let family = row.clone();
        async move {
            EcsClient::new(config)
                .task_definition_details(&family)
                .await
        }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            containers: Table::new(CONTAINER_COLUMNS),
            revisions: Table::new(REVISION_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.containers.clear();
        self.revisions.clear();
        self.tags.clear();
    }

    fn fill(&mut self, d: &TaskDefinitionDetail) {
        self.containers.rows.items = d.containers.clone().into();
        self.revisions.rows.items = d.family.revisions.clone().into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Containers => containers,
        Tab::Revisions => revisions,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    /// No list cell has a color: a revision or family is no state.
    fn list_style(_text: &str) -> Style {
        Style::default()
    }

    fn fields(
        source: &TaskDefinitionFamily,
        detail: Option<&TaskDefinitionDetail>,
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
        let (table, texts) = match self.tab {
            Tab::Containers => {
                let texts = Texts {
                    title: "Containers",
                    placeholder: "Filter containers",
                    no_items: "This task definition has no containers.",
                };
                return tab_table(
                    frame,
                    app,
                    &self.containers,
                    texts,
                    status,
                    error,
                    section,
                    area,
                );
            }
            Tab::Revisions => (
                &self.revisions,
                Texts {
                    title: "Revisions",
                    placeholder: "Filter revisions",
                    no_items: "This family has no active revisions.",
                },
            ),
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this task definition.",
                };
                return tab_table(frame, app, &self.tags, texts, status, error, section, area);
            }
        };
        tab_table(frame, app, table, texts, status, error, section, area)
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane of the latest revision, in console order. The family
/// comes from the entered row; every other field only from the fresh read.
pub(crate) fn fields(
    source: &TaskDefinitionFamily,
    detail: Option<&TaskDefinitionDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&TaskDefinitionDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Task definition family", value(&source.family)),
        (
            "Latest revision",
            value(&source.latest_revision.to_string()),
        ),
        ("ARN", f(|d| d.arn.clone())),
        ("Status", f(|d| crate::ui::words::sentence(&d.status))),
        ("Compatibilities", f(|d| d.compatibilities.join(", "))),
        ("Launch types", f(|d| d.launch_types.join(", "))),
        ("Network mode", f(|d| d.network_mode.clone())),
        ("Task CPU", f(|d| d.cpu.clone())),
        ("Task memory", f(|d| d.memory.clone())),
        (
            "Operating system/Architecture",
            f(
                |d| match (d.operating_system.as_str(), d.architecture.as_str()) {
                    ("", "") => String::new(),
                    (o, "") => os(o),
                    ("", a) => a.to_string(),
                    (o, a) => format!("{}/{a}", os(o)),
                },
            ),
        ),
        ("Task role", f(|d| d.task_role.clone())),
        ("Task execution role", f(|d| d.execution_role.clone())),
        (
            "Time created",
            f(|d| {
                if d.created.is_empty() {
                    String::new()
                } else {
                    format_iso_timestamp(&d.created)
                }
            }),
        ),
    ]
}

#[cfg(test)]
mod tests;
