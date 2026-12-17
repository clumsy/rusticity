//! CodeDeploy › Applications: the applications of the Region on the shared
//! spec table, then one application with its Details and its Deployment
//! groups, Deployments and Tags tabs. Enter opens an application; one read
//! fills the page, its groups, latest deployments and tags failing on their
//! own, see `rusticity_core::codedeploy::ApplicationDetail`. Nothing is ever
//! deployed, stopped, rolled back or deleted. The list and page behavior is
//! shared, see `crate::vpc::page`.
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
    spec_table::{Keys, Spec, Table, Texts},
    ui::{flag, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    codedeploy::{Application, ApplicationDetail, Deployment, DeploymentGroup, Revision},
    AwsConfig, CodeDeployClient,
};

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Application> = &[
    ("Name", |a| a.name.clone()),
    ("Compute platform", |a| platform(&a.compute_platform)),
    ("Created", |a| a.created.clone()),
    ("Application ID", |a| a.id.clone()),
    ("ARN", |a| a.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &["Name", "Compute platform", "Created"];

/// `EC2/On-premises` for `Server`, as the console names it.
fn platform(api: &str) -> String {
    match api {
        "Server" => "EC2/On-premises".into(),
        other => other.to_string(),
    }
}

/// The Deployment groups columns.
pub(crate) const GROUP_COLUMNS: Spec<DeploymentGroup> = &[
    ("Name", |g| g.name.clone()),
    ("Deployment configuration", |g| g.deployment_config.clone()),
    ("Service role ARN", |g| g.service_role.clone()),
    ("Last deployment status", |g| {
        words::sentence(&g.last_status)
    }),
    ("Last attempted deployment", |g| g.last_attempted.clone()),
    ("Last successful deployment", |g| g.last_succeeded.clone()),
    ("Auto Scaling groups", |g| g.auto_scaling_groups.join(", ")),
    ("Load balancers", |g| g.load_balancers.join(", ")),
    ("ECS services", |g| g.ecs_services.join(", ")),
    ("Trigger targets", |g| g.trigger_targets.join(", ")),
];

/// The Deployments columns.
pub(crate) const DEPLOYMENT_COLUMNS: Spec<Deployment> = &[
    ("Deployment ID", |d| d.id.clone()),
    ("Status", |d| words::sentence(&d.status)),
    ("Deployment group", |d| d.group.clone()),
    ("Deployment configuration", |d| d.config.clone()),
    ("Created", |d| d.created.clone()),
    ("Completed", |d| d.completed.clone()),
];

/// The Revisions columns.
pub(crate) const REVISION_COLUMNS: Spec<Revision> = &[
    ("Revision location", |r| r.location.clone()),
    ("Revision type", |r| revision_type(&r.kind)),
    ("Description", |r| r.description.clone()),
    ("Deployment groups", |r| r.groups.join(", ")),
    ("Registered", |r| r.registered.clone()),
    ("First used", |r| r.first_used.clone()),
    ("Last used", |r| r.last_used.clone()),
];

/// `Amazon S3` for `S3`, as the console names it.
fn revision_type(api: &str) -> String {
    match api {
        "S3" => "Amazon S3".into(),
        "AppSpecContent" | "String" => "Inline AppSpec".into(),
        other => other.to_string(),
    }
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    DeploymentGroups,
    Deployments,
    Revisions,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::DeploymentGroups,
        Self::Deployments,
        Self::Revisions,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] =
        &["Deployment groups", "Deployments", "Revisions", "Tags"];
}

/// The tables of an entered application.
pub struct Tables {
    pub tab: Tab,
    pub(crate) groups: Table<DeploymentGroup>,
    pub(crate) deployments: Table<Deployment>,
    pub(crate) revisions: Table<Revision>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered application.
pub type View = page::View<Tables>;
/// Embedded at `app.codedeploy_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Application;
    type Detail = ApplicationDetail;

    const SERVICE: Service = Service::CodeDeployApplications;
    const ROOT: &'static str = "CodeDeploy";
    const LIST_KEY: &'static str = "inventory:codedeploy-applications";
    const READ_PREFIX: &'static str = "codedeploy";
    const KIND: &'static str = "application";
    const TITLE: &'static str = "Applications";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Applications",
        placeholder: "Search applications",
        no_items: "No applications in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::CodeDeployApplication);
    const LIST_READ: &'static str = "CodeDeploy applications read";
    const PAGE_READ: &'static str = "CodeDeploy application read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Application>) -> String {
        let path = match entered {
            Some(a) => format!("/codesuite/codedeploy/applications/{}", component(&a.name)),
            None => "/codesuite/codedeploy/applications".into(),
        };
        ConsoleUrl::regional(region, &path)
            .query("region", region)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.codedeploy_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.codedeploy_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, codedeploy_state, selected)
    }

    fn list_table() -> Table<Application> {
        list::table(COLUMNS, SHOWN, "Name")
    }

    /// An application is named by its name in every call and ARN.
    fn id(row: &Application) -> &str {
        &row.name
    }

    fn arn(row: &Application) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Application>> {
        CodeDeployClient::new(config).list_applications().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Application,
    ) -> impl std::future::Future<Output = anyhow::Result<ApplicationDetail>> + Send + 'static {
        let name = row.name.clone();
        async move {
            CodeDeployClient::new(config)
                .application_details(&name)
                .await
        }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            groups: Table::new(GROUP_COLUMNS),
            deployments: Table::new(DEPLOYMENT_COLUMNS),
            revisions: Table::new(REVISION_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.groups.clear();
        self.deployments.clear();
        self.revisions.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &ApplicationDetail) {
        self.groups.rows.items = page::lazy_rows(&d.groups).into();
        self.deployments.show_capped(&d.deployments);
        self.revisions.show_capped(&d.revisions);
        let tags = &page::lazy_rows(&d.tags);
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::DeploymentGroups => groups,
        Tab::Deployments => deployments,
        Tab::Revisions => revisions,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a ApplicationDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::DeploymentGroups => page::lazy_error(&d.groups),
            Tab::Deployments => page::lazy_error(&d.deployments),
            Tab::Revisions => page::lazy_error(&d.revisions),
            Tab::Tags => page::lazy_error(&d.tags),
        };
        error.map(String::as_str)
    }

    /// Each tab reads the first time it is shown.
    fn read_tab(
        config: &AwsConfig,
        row: &Application,
        d: &ApplicationDetail,
        tab: usize,
    ) -> Option<page::TabRead<ApplicationDetail>> {
        let c = CodeDeployClient::new(config.clone());
        let id = row.name.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::DeploymentGroups if d.groups.is_none() => {
                page::tab_read(async move { c.groups(&id).await }, |d, rows| {
                    d.groups = Some(rows)
                })
            }
            Tab::Deployments if d.deployments.is_none() => {
                page::tab_read(async move { c.deployments(&id).await }, |d, rows| {
                    d.deployments = Some(rows)
                })
            }
            Tab::Revisions if d.revisions.is_none() => {
                page::tab_read(async move { c.revisions(&id).await }, |d, rows| {
                    d.revisions = Some(rows)
                })
            }
            Tab::Tags if d.tags.is_none() => {
                let arn = c.arn(&id);
                page::tab_read(async move { c.tags(&arn).await }, |d, rows| {
                    d.tags = Some(rows)
                })
            }
            _ => return None,
        })
    }

    fn fields(
        source: &Application,
        detail: Option<&ApplicationDetail>,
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
            Tab::DeploymentGroups => {
                let texts = Texts {
                    title: "Deployment groups",
                    placeholder: "Filter deployment groups",
                    no_items: "No deployment groups in this application.",
                };
                let table = &self.groups;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Deployments => {
                let texts = Texts {
                    title: "Deployments",
                    placeholder: "Filter deployments",
                    no_items: "No deployments of this application.",
                };
                let table = &self.deployments;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Revisions => {
                let texts = Texts {
                    title: "Revisions",
                    placeholder: "Filter revisions",
                    no_items: "No revisions are registered for this application.",
                };
                let table = &self.revisions;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this application.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane. The name comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &Application,
    detail: Option<&ApplicationDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&ApplicationDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Application name", value(&source.name)),
        (
            "Compute platform",
            f(|d| platform(&d.application.compute_platform)),
        ),
        ("Application ID", f(|d| d.application.id.clone())),
        ("ARN", f(|d| d.application.arn.clone())),
        ("Created", f(|d| d.application.created.clone())),
        (
            "Linked to GitHub",
            f(|d| flag::yes_no(Some(d.application.linked_to_github))),
        ),
    ]
}

#[cfg(test)]
mod tests;
