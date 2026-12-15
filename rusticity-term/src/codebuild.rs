//! CodeBuild › Build projects: the build projects of the Region on the
//! shared spec table, then one project with its Details and its Build
//! history, Project details, Build triggers and Tags tabs. Enter opens a project; one read fills the page,
//! its builds failing on their own, see
//! `rusticity_core::codebuild::ProjectDetail`. No build is ever started, and
//! no environment variable, buildspec or log is shown. The list and page
//! behavior is shared, see `crate::vpc::page`.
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
    ui::{number, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    codebuild::{ProjectBuild, ProjectDetail, Webhook, WebhookFilter},
    AwsConfig, CodeBuildClient, Project,
};

/// The console columns the list reads, then more from the project.
pub(crate) const COLUMNS: Spec<Project> = &[
    ("Name", |p| p.name.clone()),
    ("Source provider", |p| source(&p.source_type)),
    ("Repository", |p| p.location.clone()),
    ("Description", |p| p.description.clone()),
    ("Last modified", |p| p.modified.clone()),
    ("Image", |p| p.image.clone()),
    ("Compute", |p| p.compute_type.clone()),
    ("Created", |p| p.created.clone()),
    ("ARN", |p| p.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Name",
    "Source provider",
    "Repository",
    "Description",
    "Last modified",
];

/// The Build history columns, as the console orders them, then the ones
/// it keeps in Preferences.
pub(crate) const BUILD_COLUMNS: Spec<ProjectBuild> = &[
    ("Build run", |b| b.id.clone()),
    ("Status", |b| words::sentence(&b.status)),
    ("Build number", |b| number::count(b.number)),
    ("Source version", |b| b.source_version.clone()),
    ("Submitter", |b| b.initiator.clone()),
    ("Duration", |b| crate::ui::duration::seconds(b.duration)),
    ("Completed", |b| b.completed.clone()),
    ("Started", |b| b.started.clone()),
    ("Current phase", |b| words::sentence(&b.current_phase)),
    ("Build ARN", |b| b.arn.clone()),
];

/// The Build history columns shown until Preferences changes them.
const BUILDS_SHOWN: &[&str] = &[
    "Build run",
    "Status",
    "Build number",
    "Source version",
    "Submitter",
    "Duration",
    "Completed",
];

/// One filter of a webhook filter group: the Build triggers tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TriggerRow {
    /// From 1, as the console numbers the groups.
    pub group: usize,
    pub filter: WebhookFilter,
}

/// The Build triggers columns: one row per filter, by group.
pub(crate) const TRIGGER_COLUMNS: Spec<TriggerRow> = &[
    ("Filter group", |t| t.group.to_string()),
    ("Type", |t| t.filter.filter_type.clone()),
    ("Pattern", |t| t.filter.pattern.clone()),
    ("Build", |t| {
        if t.filter.exclude {
            "Don't start a build under these conditions".into()
        } else {
            "Start a build under these conditions".into()
        }
    }),
];

/// Each filter of the webhook, by group then in API order.
fn triggers(webhook: Option<&Webhook>) -> Vec<TriggerRow> {
    let groups = webhook
        .map(|w| w.filter_groups.as_slice())
        .unwrap_or_default();
    groups
        .iter()
        .enumerate()
        .flat_map(|(i, group)| {
            group.iter().map(move |filter| TriggerRow {
                group: i + 1,
                filter: filter.clone(),
            })
        })
        .collect()
}

/// One line of a settings tab: the console section, its field and value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Setting {
    pub section: &'static str,
    pub field: &'static str,
    pub value: String,
}

/// The columns of a settings tab, here and on a pipeline.
pub(crate) const SETTING_COLUMNS: Spec<Setting> = &[
    ("Section", |s| s.section.to_string()),
    ("Field", |s| s.field.to_string()),
    ("Value", |s| s.value.clone()),
];

/// The rows of `section`, in the order given.
pub(crate) fn section(section: &'static str, fields: Vec<(&'static str, String)>) -> Vec<Setting> {
    fields
        .into_iter()
        .map(|(field, value)| Setting {
            section,
            field,
            value,
        })
        .collect()
}

/// A list field: its items, comma separated.
fn list(items: &[String]) -> String {
    items.join(", ")
}

/// A field the API words as `ENABLED` or `DISABLED`.
fn status(raw: &str) -> String {
    words::sentence(raw)
}

/// `BUILD` as the console names it: a single or a batch build.
fn build_type(raw: &str) -> String {
    match raw {
        "BUILD" => "Single build".into(),
        "BUILD_BATCH" => "Batch build".into(),
        other => words::sentence(other),
    }
}

/// The Project details tab: each console section, in console order. No
/// environment variable or inline buildspec is ever shown.
pub(crate) fn settings(p: &Project) -> Vec<Setting> {
    use crate::ui::flag::{enabled, yes_no};
    let c = &p.config;
    let buildspec = if c.buildspec_inline {
        "Use inline buildspec".to_string()
    } else if c.buildspec.is_empty() {
        "buildspec.yml".to_string()
    } else {
        c.buildspec.clone()
    };
    let badge = enabled(c.badge_enabled);
    let mut rows = section(
        "Project configuration",
        vec![
            ("Project name", p.name.clone()),
            ("Description", p.description.clone()),
            ("Build badge", badge),
            ("Badge URL", c.badge_url.clone()),
            ("Public build access", words::sentence(&c.visibility)),
            ("Public project alias", c.public_alias.clone()),
            ("Resource access role", c.resource_access_role.clone()),
            (
                "Concurrent build limit",
                number::count(c.concurrent_build_limit),
            ),
            ("Auto-retry limit", number::count(c.auto_retry_limit)),
        ],
    );
    rows.extend(section(
        "Source",
        vec![
            ("Source provider", source(&p.source_type)),
            ("Repository", p.location.clone()),
            ("Source version", p.source_version.clone()),
            ("Git clone depth", number::count(c.git_clone_depth)),
            ("Git submodules", yes_no(c.git_submodules)),
            ("Report build statuses", yes_no(c.report_build_status)),
            ("Insecure SSL", yes_no(c.insecure_ssl)),
            ("Secondary sources", list(&c.secondary_sources)),
            (
                "Secondary source versions",
                list(&c.secondary_source_versions),
            ),
        ],
    ));
    let webhook = p.webhook.as_ref();
    let hook = |read: fn(&Webhook) -> String| webhook.map(read).unwrap_or_default();
    rows.extend(section(
        "Primary source webhook events",
        vec![
            (
                "Webhook",
                if webhook.is_some() {
                    "Enabled"
                } else {
                    "Disabled"
                }
                .into(),
            ),
            ("Build type", hook(|w| build_type(&w.build_type))),
            ("Webhook status", hook(|w| words::sentence(&w.status))),
            ("Status message", hook(|w| w.status_message.clone())),
            ("Payload URL", hook(|w| w.payload_url.clone())),
            ("Scope", hook(|w| w.scope.clone())),
            ("Manual creation", hook(|w| yes_no(w.manual_creation))),
            (
                "Pull request comment approval",
                hook(|w| words::sentence(&w.comment_approval)),
            ),
        ],
    ));
    let compute = match (c.vcpu, c.memory, c.disk) {
        (None, None, None) => String::new(),
        (vcpu, memory, disk) => [
            number::unit(vcpu, "vCPUs"),
            number::unit(memory, "GiB memory"),
            number::unit(disk, "GiB disk"),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", "),
    };
    rows.extend(section(
        "Environment",
        vec![
            ("Environment type", words::sentence(&p.environment_type)),
            ("Image", p.image.clone()),
            ("Compute", p.compute_type.clone()),
            ("Compute configuration", compute),
            ("Machine type", words::sentence(&c.machine_type)),
            ("Instance type", c.instance_type.clone()),
            ("Fleet", c.fleet.clone()),
            ("Privileged", yes_no(c.privileged)),
            (
                "Image pull credentials",
                words::sentence(&c.image_pull_credentials),
            ),
            ("Registry credential", c.registry_credential.clone()),
            ("Certificate", c.certificate.clone()),
            ("Service role", p.service_role.clone()),
            ("Timeout", number::unit(p.timeout_minutes, "minutes")),
            (
                "Queued timeout",
                number::unit(p.queued_timeout_minutes, "minutes"),
            ),
            ("VPC", c.vpc_id.clone()),
            ("Subnets", list(&c.subnets)),
            ("Security groups", list(&c.security_groups)),
            ("File systems", list(&c.file_systems)),
        ],
    ));
    rows.extend(section("Buildspec", vec![("Buildspec", buildspec)]));
    if c.batch {
        rows.extend(section(
            "Batch configuration",
            vec![
                ("Batch service role", c.batch_service_role.clone()),
                ("Combine artifacts", yes_no(c.batch_combine_artifacts)),
                (
                    "Batch timeout",
                    number::unit(c.batch_timeout_minutes, "minutes"),
                ),
                ("Maximum builds allowed", number::count(c.batch_max_builds)),
                ("Allowed compute types", list(&c.batch_compute_types)),
                ("Report mode", words::sentence(&c.batch_report_mode)),
            ],
        ));
    }
    rows.extend(section(
        "Artifacts",
        vec![
            ("Type", words::sentence(&p.artifacts_type)),
            ("Bucket name", c.artifacts_location.clone()),
            ("Path", c.artifacts_path.clone()),
            ("Name", c.artifacts_name.clone()),
            ("Namespace type", words::sentence(&c.artifacts_namespace)),
            (
                "Artifacts packaging",
                words::sentence(&c.artifacts_packaging),
            ),
            (
                "Encryption disabled",
                yes_no(c.artifacts_encryption_disabled),
            ),
            ("Encryption key", p.encryption_key.clone()),
            ("Secondary artifacts", list(&c.secondary_artifacts)),
            ("Cache type", words::sentence(&c.cache_type)),
            ("Cache location", c.cache_location.clone()),
            (
                "Cache modes",
                c.cache_modes
                    .iter()
                    .map(|m| words::sentence(m))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        ],
    ));
    rows.extend(section(
        "Logs",
        vec![
            ("CloudWatch logs", status(&c.cloudwatch_logs)),
            ("Group name", c.log_group.clone()),
            ("Stream name prefix", c.log_stream_prefix.clone()),
            ("S3 logs", status(&c.s3_logs)),
            ("S3 logs location", c.s3_logs_location.clone()),
            (
                "S3 logs encryption disabled",
                yes_no(c.s3_logs_encryption_disabled),
            ),
        ],
    ));
    rows
}

/// The console name of a source provider.
fn source(raw: &str) -> String {
    match raw {
        "GITHUB" => "GitHub".into(),
        "GITHUB_ENTERPRISE" => "GitHub Enterprise".into(),
        "BITBUCKET" => "Bitbucket".into(),
        "GITLAB" => "GitLab".into(),
        "GITLAB_SELF_MANAGED" => "GitLab Self Managed".into(),
        "CODECOMMIT" => "AWS CodeCommit".into(),
        "CODEPIPELINE" => "AWS CodePipeline".into(),
        "S3" => "Amazon S3".into(),
        "NO_SOURCE" => "No source".into(),
        other => words::sentence(other),
    }
}

/// Succeeded green; running yellow; failed red.
pub(crate) const STATES: crate::ui::palette::Palette = crate::ui::palette::Palette {
    good: &["Succeeded"],
    busy: &["In progress"],
    bad: &["Failed", "Fault", "Timed out"],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Builds,
    Settings,
    Triggers,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Builds, Self::Settings, Self::Triggers, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] =
        &["Build history", "Project details", "Build triggers", "Tags"];
}

/// The tables of an entered project.
pub struct Tables {
    pub tab: Tab,
    pub(crate) builds: Table<ProjectBuild>,
    pub(crate) settings: Table<Setting>,
    pub(crate) triggers: Table<TriggerRow>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered project.
pub type View = page::View<Tables>;
/// Embedded at `app.codebuild_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Project;
    type Detail = ProjectDetail;

    const SERVICE: Service = Service::CodeBuildProjects;
    const ROOT: &'static str = "CodeBuild";
    const LIST_KEY: &'static str = "inventory:codebuild-projects";
    const READ_PREFIX: &'static str = "codebuild";
    const KIND: &'static str = "project";
    const TITLE: &'static str = "Build projects";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Build projects",
        placeholder: "Search build projects",
        no_items: "No build projects in this Region.",
    };
    const LIST_READ: &'static str = "CodeBuild projects read";
    const PAGE_READ: &'static str = "CodeBuild project read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Project>) -> String {
        let path = match entered {
            Some(p) => format!(
                "/codesuite/codebuild/projects/{}/history",
                component(&p.name)
            ),
            None => "/codesuite/codebuild/projects".into(),
        };
        ConsoleUrl::regional(region, &path)
            .query("region", region)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.codebuild_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.codebuild_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, codebuild_state, selected)
    }

    fn list_table() -> Table<Project> {
        list::table(COLUMNS, SHOWN, "Name")
    }

    fn id(row: &Project) -> &str {
        &row.name
    }

    fn arn(row: &Project) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Project>> {
        CodeBuildClient::new(config).list_projects().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Project,
    ) -> impl std::future::Future<Output = anyhow::Result<ProjectDetail>> + Send + 'static {
        let name = row.name.clone();
        async move { CodeBuildClient::new(config).project_details(&name).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            // Newest first.
            builds: Table::new(BUILD_COLUMNS)
                .sorting("Build number", |b| number::sort_key(b.number))
                .sorting("Duration", |b| crate::ui::duration::sort_key(b.duration))
                .sorted_by(crate::sort::SortOrder::new(
                    "Build number",
                    crate::common::SortDirection::Desc,
                ))
                .showing(BUILDS_SHOWN),
            // In console order.
            settings: Table::new(SETTING_COLUMNS).sorting("Section", |_| String::new()),
            // By group, in API order.
            triggers: Table::new(TRIGGER_COLUMNS)
                .sorting("Filter group", |t| format!("{:05}", t.group)),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.builds.clear();
        self.settings.clear();
        self.triggers.clear();
        self.tags.clear();
    }

    /// A failed builds read fills no rows: its error shows instead.
    fn fill(&mut self, d: &ProjectDetail) {
        self.builds.rows.items = d.builds.clone().unwrap_or_default().into();
        self.settings.rows.items = settings(&d.project).into();
        self.triggers.rows.items = triggers(d.project.webhook.as_ref()).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.project.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Builds => builds,
        Tab::Settings => settings,
        Tab::Triggers => triggers,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a ProjectDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Builds => d.builds.as_ref().err().map(String::as_str),
            Tab::Settings | Tab::Triggers | Tab::Tags => None,
        }
    }

    fn list_style(text: &str) -> Style {
        STATES.style(text)
    }

    fn fields(
        source: &Project,
        detail: Option<&ProjectDetail>,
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
            Tab::Builds => {
                let texts = Texts {
                    title: "Build history",
                    placeholder: "Filter builds",
                    no_items: "This project has not built yet.",
                };
                let table = &self.builds;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Settings => {
                let texts = Texts {
                    title: "Project details",
                    placeholder: "Filter project details",
                    no_items: "No project details.",
                };
                let table = &self.settings;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Triggers => {
                let texts = Texts {
                    title: "Build triggers",
                    placeholder: "Filter webhook filters",
                    no_items: "No webhook filter starts builds of this project.",
                };
                let table = &self.triggers;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this project.",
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
    source: &Project,
    detail: Option<&ProjectDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&Project) -> String| fresh(status, detail, |d| value(&read(&d.project)));
    vec![
        ("Name", value(&source.name)),
        ("ARN", f(|p| p.arn.clone())),
        ("Description", f(|p| p.description.clone())),
        ("Source provider", f(|p| self::source(&p.source_type))),
        ("Repository", f(|p| p.location.clone())),
        ("Source version", f(|p| p.source_version.clone())),
        ("Image", f(|p| p.image.clone())),
        ("Compute", f(|p| p.compute_type.clone())),
        ("Environment type", f(|p| p.environment_type.clone())),
        ("Service role", f(|p| p.service_role.clone())),
        ("Timeout", f(|p| number::unit(p.timeout_minutes, "minutes"))),
        (
            "Queued timeout",
            f(|p| number::unit(p.queued_timeout_minutes, "minutes")),
        ),
        ("Artifacts", f(|p| words::sentence(&p.artifacts_type))),
        ("Encryption key", f(|p| p.encryption_key.clone())),
        ("Created", f(|p| p.created.clone())),
        ("Last modified", f(|p| p.modified.clone())),
    ]
}

#[cfg(test)]
mod tests;
