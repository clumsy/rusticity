//! CodeBuild › Build projects: the build projects of the Region on the
//! shared spec table, then one project with its Details and its Build
//! history, Batch history, Project details, Build triggers and Tags tabs.
//! Enter opens a project; one read fills the page, its builds and batch
//! builds failing on their own, see
//! `rusticity_core::codebuild::ProjectDetail`. Enter on a build opens the
//! build: its status, Phase details, Artifacts, Reports and Logs, from one
//! read, its reports failing on their own, see
//! `rusticity_core::codebuild::BuildPage`; Enter on its logs opens the
//! log group. No build is ever started, stopped or retried, and no
//! environment variable, buildspec or log is shown. The list and page
//! behavior is shared, see `crate::vpc::page`.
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
    more::{self, More},
    spec_table::{Keys, Spec, Table, Texts},
    ui::{
        number,
        settings::{section, Setting},
        words,
    },
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    codebuild::{
        BuildArtifact, BuildDetail, BuildPage, BuildPhase, BuildReport, ProjectBatch, ProjectBuild,
        ProjectDetail, Webhook, WebhookFilter,
    },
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

/// The Batch history columns, as the console orders them, then the ones
/// it keeps in Preferences.
pub(crate) const BATCH_COLUMNS: Spec<ProjectBatch> = &[
    ("Batch run", |b| b.id.clone()),
    ("Status", |b| words::sentence(&b.status)),
    ("Batch number", |b| number::count(b.number)),
    ("Source version", |b| b.source_version.clone()),
    ("Submitter", |b| b.initiator.clone()),
    ("Duration", |b| crate::ui::duration::seconds(b.duration)),
    ("Completed", |b| b.completed.clone()),
    ("Started", |b| b.started.clone()),
    ("Current phase", |b| words::sentence(&b.current_phase)),
    ("Batch ARN", |b| b.arn.clone()),
];

/// The Batch history columns shown until Preferences changes them.
const BATCHES_SHOWN: &[&str] = &[
    "Batch run",
    "Status",
    "Batch number",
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
        ]
        .into_iter()
        .chain(
            crate::ui::network::Network::new()
                .vpc(&c.vpc_id)
                .subnets(&c.subnets)
                .security_groups(&c.security_groups)
                .fields(),
        )
        .chain([("File systems", list(&c.file_systems))])
        .collect(),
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
    Batches,
    Settings,
    Triggers,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Builds,
        Self::Batches,
        Self::Settings,
        Self::Triggers,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Build history",
        "Batch history",
        "Project details",
        "Build triggers",
        "Tags",
    ];
}

/// The Phase details columns of a build, in the order the phases ran.
pub(crate) const PHASE_COLUMNS: Spec<BuildPhase> = &[
    ("Name", |p| p.name.clone()),
    ("Status", |p| words::sentence(&p.status)),
    ("Context", |p| p.context.clone()),
    ("Start time", |p| p.started.clone()),
    ("End time", |p| p.ended.clone()),
    ("Duration", |p| crate::ui::duration::seconds(p.duration)),
];

/// The Artifacts columns of a build: the primary artifact first.
pub(crate) const ARTIFACT_COLUMNS: Spec<BuildArtifact> = &[
    ("Artifact", |a| {
        if a.identifier.is_empty() {
            "Primary".into()
        } else {
            a.identifier.clone()
        }
    }),
    ("Artifacts upload location", |a| a.location.clone()),
    ("SHA-256 hash", |a| a.sha256.clone()),
    ("MD5 hash", |a| a.md5.clone()),
];

/// A percentage of coverage, one decimal: `85.3%`.
fn percent(n: Option<f64>) -> String {
    n.map(|p| format!("{p:.1}%")).unwrap_or_default()
}

/// The Reports columns of a build, in the order it lists them.
pub(crate) const REPORT_COLUMNS: Spec<BuildReport> = &[
    ("Report", |r| r.name.clone()),
    ("Type", |r| report_type(&r.kind)),
    ("Status", |r| words::sentence(&r.status)),
    ("Total", |r| number::count(r.total)),
    ("Passed", |r| number::count(r.passed)),
    ("Failed", |r| number::count(r.failed)),
    ("Duration", |r| crate::ui::duration::millis(r.duration_ms)),
    ("Line coverage", |r| percent(r.line_coverage)),
    ("Branch coverage", |r| percent(r.branch_coverage)),
    ("Created", |r| r.created.clone()),
    ("Report group", |r| r.report_group.clone()),
    ("Report ARN", |r| r.arn.clone()),
];

/// The Reports columns shown until Preferences changes them.
const REPORTS_SHOWN: &[&str] = &[
    "Report",
    "Type",
    "Status",
    "Total",
    "Passed",
    "Failed",
    "Duration",
    "Line coverage",
    "Branch coverage",
    "Created",
];

/// `CODE_COVERAGE` as the console names it.
fn report_type(raw: &str) -> String {
    match raw {
        "TEST" => "Test".into(),
        "CODE_COVERAGE" => "Code coverage".into(),
        other => words::sentence(other),
    }
}

/// Where a build logs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LogRow {
    pub group: String,
    pub stream: String,
    pub s3: String,
    pub link: String,
}

/// The Logs columns of a build.
pub(crate) const LOG_COLUMNS: Spec<LogRow> = &[
    ("CloudWatch log group", |l| l.group.clone()),
    ("CloudWatch log stream", |l| l.stream.clone()),
    ("S3 logs location", |l| l.s3.clone()),
    ("Link", |l| l.link.clone()),
];

/// The tabs of a build.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BuildTab {
    #[default]
    Phases,
    Artifacts,
    Reports,
    Logs,
}

impl CyclicEnum for BuildTab {
    const ALL: &'static [Self] = &[Self::Phases, Self::Artifacts, Self::Reports, Self::Logs];
}

impl BuildTab {
    const NAMES: &'static [&'static str] = &["Phase details", "Artifacts", "Reports", "Logs"];
}

/// The entered build of the entered project: its own read and tables.
pub struct BuildView {
    /// `{project}:{uuid}`.
    pub id: String,
    pub(crate) read: DetailRead<BuildPage>,
    pub tab: BuildTab,
    pub(crate) phases: Table<BuildPhase>,
    pub(crate) artifacts: Table<BuildArtifact>,
    pub(crate) reports: Table<BuildReport>,
    pub(crate) logs: Table<LogRow>,
}

impl BuildView {
    fn new(id: String, scope: ReadScope) -> Self {
        Self {
            id,
            read: DetailRead::requested(scope),
            tab: BuildTab::default(),
            // In the order they ran.
            phases: Table::new(PHASE_COLUMNS).sorting("Name", |_| String::new()),
            artifacts: Table::new(ARTIFACT_COLUMNS).sorting("Artifact", |_| String::new()),
            reports: Table::new(REPORT_COLUMNS)
                .sorting("Report", |_| String::new())
                .sorting("Duration", |r| crate::ui::duration::sort_key(r.duration_ms))
                .showing(REPORTS_SHOWN),
            logs: Table::new(LOG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.phases.clear();
        self.artifacts.clear();
        self.reports.clear();
        self.logs.clear();
    }

    /// The build, once read.
    fn detail(&self) -> Option<&BuildDetail> {
        self.read.detail().map(|page| &page.build)
    }

    fn fill(&mut self) {
        let Some(page) = self.read.detail() else {
            return;
        };
        self.reports.rows.items = page.reports.clone().unwrap_or_default().into();
        let d = &page.build;
        self.phases.rows.items = d.phases.clone().into();
        self.artifacts.rows.items = d.artifacts.clone().into();
        let logged = [&d.log_group, &d.log_stream, &d.s3_logs, &d.log_link];
        self.logs.rows.items = if logged.iter().all(|s| s.is_empty()) {
            Vec::new()
        } else {
            vec![LogRow {
                group: d.log_group.clone(),
                stream: d.log_stream.clone(),
                s3: d.s3_logs.clone(),
                link: d.log_link.clone(),
            }]
        }
        .into();
    }

    fn table(&self) -> &dyn crate::spec_table::AnyTable {
        match self.tab {
            BuildTab::Phases => &self.phases,
            BuildTab::Artifacts => &self.artifacts,
            BuildTab::Reports => &self.reports,
            BuildTab::Logs => &self.logs,
        }
    }

    fn table_mut(&mut self) -> &mut dyn crate::spec_table::AnyTable {
        match self.tab {
            BuildTab::Phases => &mut self.phases,
            BuildTab::Artifacts => &mut self.artifacts,
            BuildTab::Reports => &mut self.reports,
            BuildTab::Logs => &mut self.logs,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        use crate::spec_table::input;
        match self.tab {
            BuildTab::Phases => input(&mut self.phases, keys, action),
            BuildTab::Artifacts => input(&mut self.artifacts, keys, action),
            BuildTab::Reports => input(&mut self.reports, keys, action),
            BuildTab::Logs => input(&mut self.logs, keys, action),
        }
    }
}

/// The tables of an entered project.
pub struct Tables {
    pub tab: Tab,
    /// The build entered from Build history.
    pub build: Option<BuildView>,
    pub(crate) builds: Table<ProjectBuild>,
    builds_more: More<ProjectBuild>,
    pub(crate) batches: Table<ProjectBatch>,
    batches_more: More<ProjectBatch>,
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
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::BuildProject);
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
            build: None,
            // Newest first.
            builds: Table::new(BUILD_COLUMNS)
                .sorting("Build number", |b| number::sort_key(b.number))
                .sorting("Duration", |b| crate::ui::duration::sort_key(b.duration))
                .sorted_by(crate::sort::SortOrder::new(
                    "Build number",
                    crate::common::SortDirection::Desc,
                ))
                .showing(BUILDS_SHOWN),
            builds_more: More::default(),
            // Newest first.
            batches: Table::new(BATCH_COLUMNS)
                .sorting("Batch number", |b| number::sort_key(b.number))
                .sorting("Duration", |b| crate::ui::duration::sort_key(b.duration))
                .sorted_by(crate::sort::SortOrder::new(
                    "Batch number",
                    crate::common::SortDirection::Desc,
                ))
                .showing(BATCHES_SHOWN),
            batches_more: More::default(),
            // In console order.
            settings: crate::ui::settings::table(),
            // By group, in API order.
            triggers: Table::new(TRIGGER_COLUMNS)
                .sorting("Filter group", |t| format!("{:05}", t.group)),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.builds.clear();
        self.builds_more = More::default();
        self.batches.clear();
        self.batches_more = More::default();
        self.settings.clear();
        self.triggers.clear();
        self.tags.clear();
    }

    /// A failed builds read fills no rows: its error shows instead.
    fn fill(&mut self, d: &ProjectDetail) {
        for tab in 0..Tab::ALL.len() {
            self.fill_tab(d, tab);
        }
    }

    /// Only the tab that landed, so the builds loaded with more stay.
    fn fill_tab(&mut self, d: &ProjectDetail, tab: usize) {
        match Tab::ALL.get(tab) {
            Some(Tab::Builds) => {
                self.builds.rows.items = page::lazy_rows(&d.builds).into();
                self.builds.rows.next_token = d.builds_next.clone();
            }
            Some(Tab::Batches) => {
                self.batches.rows.items = page::lazy_rows(&d.batches).into();
                self.batches.rows.next_token = d.batches_next.clone();
            }
            Some(Tab::Settings) => {
                crate::ui::settings::fill(&mut self.settings, settings(&d.project))
            }
            Some(Tab::Triggers) => {
                self.triggers.rows.items = triggers(d.project.webhook.as_ref()).into()
            }
            Some(Tab::Tags) => self.tags.rows.items = crate::elb::tag_rows(&d.project.tags).into(),
            None => {}
        }
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Builds => builds,
        Tab::Batches => batches,
        Tab::Settings => settings,
        Tab::Triggers => triggers,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn more_key(&mut self, mode: Mode, action: &Action, scope: ReadScope) -> bool {
        match self.tab {
            Tab::Builds => more::key(mode, action, &mut self.builds_more, &self.builds, scope),
            Tab::Batches => more::key(mode, action, &mut self.batches_more, &self.batches, scope),
            _ => false,
        }
    }

    fn read_more<'a>(
        &'a mut self,
        config: AwsConfig,
        source: &'a Project,
        scope: &'a ReadScope,
    ) -> impl std::future::Future<Output = more::Polled> + Send + 'a {
        let name = source.name.clone();
        async move {
            let (builds, batches) = (name.clone(), name);
            let cloned = config.clone();
            let (changed, error) = self
                .builds_more
                .poll(
                    &mut self.builds,
                    scope,
                    "CodeBuild builds",
                    |token| async move {
                        let client = CodeBuildClient::new(cloned);
                        client.builds_page(&builds, Some(token)).await
                    },
                )
                .await;
            let (more_changed, more_error) = self
                .batches_more
                .poll(
                    &mut self.batches,
                    scope,
                    "CodeBuild batches",
                    |token| async move {
                        let client = CodeBuildClient::new(config);
                        client.batches_page(&batches, Some(token)).await
                    },
                )
                .await;
            (changed | more_changed, error.or(more_error))
        }
    }

    fn section_error<'a>(&self, d: &'a ProjectDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Builds => page::lazy_error(&d.builds).map(String::as_str),
            Tab::Batches => page::lazy_error(&d.batches).map(String::as_str),
            Tab::Settings | Tab::Triggers | Tab::Tags => None,
        }
    }

    /// Builds and Batch history each read the first time they are shown; Settings, Triggers and Tags come with the project.
    fn read_tab(
        config: &AwsConfig,
        row: &Project,
        d: &ProjectDetail,
        tab: usize,
    ) -> Option<page::TabRead<ProjectDetail>> {
        let c = CodeBuildClient::new(config.clone());
        let id = row.name.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Builds if d.builds.is_none() => page::tab_read(
                async move { c.builds_page(&id, None).await },
                ProjectDetail::set_builds,
            ),
            Tab::Batches if d.batches.is_none() => page::tab_read(
                async move { c.batches_page(&id, None).await },
                ProjectDetail::set_batches,
            ),
            _ => return None,
        })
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
            Tab::Batches => {
                let texts = Texts {
                    title: "Batch history",
                    placeholder: "Filter batch builds",
                    no_items: "This project has not run a batch build yet.",
                };
                let table = &self.batches;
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

/// Tests: the read scope of the list.
#[cfg(test)]
pub(crate) fn scope(app: &App) -> ReadScope {
    page::scope::<Tables>(app)
}

pub fn active(app: &App) -> bool {
    page::active::<Tables>(app)
}

/// True on an entered project or build.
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

/// Tests: the ARN `y` copies, the entered page, else the selected row.
#[cfg(test)]
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    page::selected_arn::<Tables>(app)
}

/// The entered build.
fn build_of(app: &App) -> Option<&BuildView> {
    app.codebuild_state.view.as_ref()?.build.as_ref()
}

fn build_of_mut(app: &mut App) -> Option<&mut BuildView> {
    app.codebuild_state.view.as_mut()?.build.as_mut()
}

fn build_scope(app: &App) -> Option<ReadScope> {
    let id = &build_of(app)?.id;
    Some(ReadScope::from_app(app, format!("codebuild:build:{id}")))
}

/// Enter on Build history: the highlighted build.
fn open_build(app: &mut App) -> bool {
    let Some(view) = app.codebuild_state.view.as_ref() else {
        return false;
    };
    let rows = view.builds.filtered();
    let Some(id) = rows.get(view.builds.rows.selected).map(|b| b.id.clone()) else {
        return true;
    };
    if id.is_empty() {
        return true;
    }
    let scope = ReadScope::from_app(app, format!("codebuild:build:{id}"));
    if let Some(view) = app.codebuild_state.view.as_mut() {
        view.build = Some(BuildView::new(id, scope));
    }
    app.update_current_tab_breadcrumb();
    true
}

fn close_build(app: &mut App) {
    if let Some(view) = app.codebuild_state.view.as_mut() {
        view.build = None;
    }
    app.update_current_tab_breadcrumb();
}

fn refresh_build(app: &mut App) {
    let Some(scope) = build_scope(app) else {
        return;
    };
    let build = build_of_mut(app).unwrap();
    if build.read.matches_scope(&scope) {
        build.clear();
        build.read.request(scope);
    } else {
        close_build(app);
    }
}

/// Enter on Logs: the log group of the build, in its own tab.
fn open_logs(app: &mut App) -> bool {
    let region = app.aws.config.region.clone();
    let Some(group) = build_of(app)
        .and_then(|b| b.detail())
        .map(|d| d.log_group.clone())
        .filter(|g| !g.is_empty())
    else {
        return true;
    };
    app.resource_finder.pending_open = Some(rusticity_core::finder::Resource {
        kind: rusticity_core::finder::ResourceKind::LogGroup,
        id: group.clone(),
        name: group,
        arn: String::new(),
        region,
    });
    true
}

/// The key opens the log group of the entered build, through the event
/// loop, as a finder result opens.
pub fn opens(app: &App, action: Option<Action>) -> bool {
    action.is_some_and(|action| {
        active(app)
            && app.mode == Mode::Normal
            && action == Action::Select
            && build_of(app).is_some_and(|b| b.tab == BuildTab::Logs)
    })
}

/// The keys of the entered build: Esc back to the project, `r` reads it
/// again, Tab moves between its tabs and Enter on Logs opens the log group.
fn build_action(app: &mut App, action: &Action) -> bool {
    if app.mode == Mode::ErrorModal {
        if crate::elb::retry_from_error(app, action) {
            refresh_build(app);
            return true;
        }
        return false;
    }
    if app.mode == Mode::Normal {
        match action {
            Action::Refresh => {
                refresh_build(app);
                return true;
            }
            Action::GoBack => {
                let build = build_of_mut(app).unwrap();
                if build.read.is_busy() {
                    build.read.cancel();
                    build.clear();
                } else {
                    close_build(app);
                }
                return true;
            }
            _ if crate::elb::global(action) => return false,
            Action::NextDetailTab | Action::PrevDetailTab => {
                let build = build_of_mut(app).unwrap();
                build.tab = build.tab.step(*action == Action::NextDetailTab);
                return true;
            }
            Action::Select if build_of(app).is_some_and(|b| b.tab == BuildTab::Logs) => {
                return open_logs(app);
            }
            Action::Yank => {
                let arn = build_of(app)
                    .and_then(|b| b.detail())
                    .map(|d| d.build.arn.clone())
                    .unwrap_or_default();
                if !arn.is_empty() {
                    app.clipboard.request_text(&arn);
                }
                return true;
            }
            Action::OpenColumnSelector => return false,
            _ => {}
        }
    }
    let (state, keys) = keys!(app, codebuild_state, None);
    let build = state.view.as_mut().and_then(|v| v.build.as_mut()).unwrap();
    build.input(keys, action)
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) {
        return false;
    }
    let keyed = matches!(
        app.mode,
        Mode::Normal | Mode::FilterInput | Mode::ErrorModal
    );
    if keyed && build_of(app).is_some() {
        return build_action(app, action);
    }
    let on_builds = app
        .codebuild_state
        .view
        .as_ref()
        .is_some_and(|v| v.tab == Tab::Builds);
    if app.mode == Mode::Normal && *action == Action::Select && on_builds {
        return open_build(app);
    }
    page::handle_action::<Tables>(app, action)
}

/// Drive the read of the level on screen; called for the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    let changed = Box::pin(page::poll::<Tables>(app)).await;
    let Some(scope) = build_scope(app) else {
        return changed;
    };
    let config = app.aws.config.clone();
    let build = build_of_mut(app).unwrap();
    if !build.read.matches_scope(&scope) {
        // AWS context or owner moved: drop the build with no late repaint.
        close_build(app);
        return true;
    }
    let id = build.id.clone();
    // Boxed: an SDK read future can take tens of KiB.
    let read = Box::pin(async move { CodeBuildClient::new(config).build_details(&id).await });
    let (moved, arrived) = build
        .read
        .drive(&scope, "CodeBuild build read failed", || async move {
            read.await.map(Box::new).map_err(|e| format!("{e:#}"))
        })
        .await;
    if arrived {
        build.clear();
        build.fill();
    }
    changed | moved
}

pub fn breadcrumb(app: &App) -> Vec<String> {
    let mut parts = page::breadcrumb::<Tables>(app);
    if let Some(build) = build_of(app) {
        parts.push(build.id.clone());
    }
    parts
}

/// The console page of the level on screen.
pub fn console_url(app: &App) -> String {
    let config = &app.aws.config;
    let (Some(view), Some(build)) = (app.codebuild_state.view.as_ref(), build_of(app)) else {
        return page::console_url::<Tables>(app);
    };
    let account = match config.account_id.as_str() {
        "" => String::new(),
        id => format!("/{id}"),
    };
    let path = format!(
        "/codesuite/codebuild{account}/projects/{}/build/{}/",
        component(&view.source.name),
        component(&build.id)
    );
    ConsoleUrl::regional(&config.region, &path)
        .query("region", &config.region)
        .finish()
}

/// The table on screen, for preferences and sort.
pub(crate) fn table(app: &App) -> &dyn crate::spec_table::AnyTable {
    match build_of(app) {
        Some(build) => build.table(),
        None => page::table::<Tables>(app),
    }
}

pub(crate) fn table_mut(app: &mut App) -> &mut dyn crate::spec_table::AnyTable {
    if build_of(app).is_some() {
        return build_of_mut(app).unwrap().table_mut();
    }
    page::table_mut::<Tables>(app)
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    match build_of(app) {
        Some(build) => render_build(frame, app, build, area),
        None => page::render::<Tables>(frame, app, area),
    }
}

/// The build: its status pane, the tab ribbon, then the table of its tab.
fn render_build(frame: &mut Frame, app: &App, build: &BuildView, area: Rect) {
    let status = build.read.status();
    let header = summary("Build status", build_fields(build, status));
    let tabs: Vec<(&str, usize)> = BuildTab::NAMES
        .iter()
        .enumerate()
        .map(|(i, n)| (*n, i))
        .collect();
    let body = frame_detail(frame, header, &tabs, build.tab as usize, area);
    let error = build.read.error();
    match build.tab {
        BuildTab::Phases => {
            let texts = Texts {
                title: "Phase details",
                placeholder: "Filter phases",
                no_items: "No phase has started yet.",
            };
            tab_table(frame, app, &build.phases, texts, status, error, None, body)
        }
        BuildTab::Artifacts => {
            let texts = Texts {
                title: "Artifacts",
                placeholder: "Filter artifacts",
                no_items: "This build uploads no artifacts.",
            };
            tab_table(
                frame,
                app,
                &build.artifacts,
                texts,
                status,
                error,
                None,
                body,
            )
        }
        BuildTab::Reports => {
            let texts = Texts {
                title: "Reports",
                placeholder: "Filter reports",
                no_items: "This build wrote no reports.",
            };
            let section = build
                .read
                .detail()
                .and_then(|p| p.reports.as_ref().err())
                .map(String::as_str);
            tab_table(
                frame,
                app,
                &build.reports,
                texts,
                status,
                error,
                section,
                body,
            )
        }
        BuildTab::Logs => {
            let texts = Texts {
                title: "Logs",
                placeholder: "Filter logs",
                no_items: "This build keeps no logs.",
            };
            tab_table(frame, app, &build.logs, texts, status, error, None, body)
        }
    }
}

/// The build status pane. The ID comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn build_fields(build: &BuildView, status: ReadStatus) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let detail = build.detail();
    let f = |read: fn(&BuildDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Build ID", value(&build.id)),
        ("Build number", f(|d| number::count(d.build.number))),
        ("Status", f(|d| words::sentence(&d.build.status))),
        ("Current phase", f(|d| d.build.current_phase.clone())),
        ("Initiator", f(|d| d.build.initiator.clone())),
        ("Source provider", f(|d| source(&d.source_type))),
        ("Primary repository", f(|d| d.location.clone())),
        ("Source version", f(|d| d.requested_version.clone())),
        (
            "Resolved source version",
            f(|d| d.build.source_version.clone()),
        ),
        (
            "Secondary source versions",
            f(|d| d.secondary_source_versions.join(", ")),
        ),
        ("Start time", f(|d| d.build.started.clone())),
        ("End time", f(|d| d.build.completed.clone())),
        (
            "Duration",
            f(|d| crate::ui::duration::seconds(d.build.duration)),
        ),
        ("Image", f(|d| d.image.clone())),
        ("Compute", f(|d| d.compute_type.clone())),
        (
            "Environment type",
            f(|d| words::sentence(&d.environment_type)),
        ),
        ("Service role", f(|d| d.service_role.clone())),
        ("Timeout", f(|d| number::unit(d.timeout_minutes, "minutes"))),
        (
            "Queued timeout",
            f(|d| number::unit(d.queued_timeout_minutes, "minutes")),
        ),
        ("Encryption key", f(|d| d.encryption_key.clone())),
        ("Build batch ARN", f(|d| d.batch_arn.clone())),
        ("Build ARN", f(|d| d.build.arn.clone())),
    ]
}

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
