//! CodeBuild › Build projects: the build projects of the Region on the
//! shared spec table, then one project with its Details and its Build
//! history and Tags tabs. Enter opens a project; one read fills the page,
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
    keymap::Action,
    spec_table::{AnyTable, Keys, Spec, Table, Texts},
    ui::{number, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    codebuild::{ProjectBuild, ProjectDetail},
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

/// The Build history columns.
pub(crate) const BUILD_COLUMNS: Spec<ProjectBuild> = &[
    ("Build number", |b| number::count(b.number)),
    ("Status", |b| words::sentence(&b.status)),
    ("Source version", |b| b.source_version.clone()),
    ("Submitter", |b| b.initiator.clone()),
    ("Started", |b| b.started.clone()),
    ("Duration", |b| b.duration.map(duration).unwrap_or_default()),
    ("Build ID", |b| b.id.clone()),
];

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

/// `125` as `2 minutes 5 seconds`, an hour or more as
/// [`crate::ui::format_duration`] writes it.
fn duration(seconds: i64) -> String {
    let seconds = seconds.max(0) as u64;
    if !(60..3600).contains(&seconds) || seconds.is_multiple_of(60) {
        return crate::ui::format_duration(seconds);
    }
    let (minutes, rest) = (seconds / 60, seconds % 60);
    let plural = |n: u64| if n == 1 { "" } else { "s" };
    format!(
        "{minutes} minute{} {rest} second{}",
        plural(minutes),
        plural(rest)
    )
}

/// Succeeded green; running yellow; failed red.
fn style(text: &str) -> Style {
    let color = match text {
        "Succeeded" => Some(Color::Green),
        "In progress" => Some(Color::Yellow),
        "Failed" | "Fault" | "Timed out" => Some(Color::Red),
        _ => None,
    };
    color.map_or_else(Style::default, |c| Style::default().fg(c))
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Builds,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Builds, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Build history", "Tags"];
}

/// The tables of an entered project.
pub struct Tables {
    pub tab: Tab,
    pub(crate) builds: Table<ProjectBuild>,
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
                .sorted_by(crate::sort::SortOrder::new(
                    "Build number",
                    crate::common::SortDirection::Desc,
                )),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.builds.clear();
        self.tags.clear();
    }

    /// A failed builds read fills no rows: its error shows instead.
    fn fill(&mut self, d: &ProjectDetail) {
        self.builds.rows.items = d.builds.clone().unwrap_or_default().into();
        self.tags.rows.items = crate::elb::tag_rows(&d.project.tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match self.tab {
            Tab::Builds => &self.builds,
            Tab::Tags => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match self.tab {
            Tab::Builds => &mut self.builds,
            Tab::Tags => &mut self.tags,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            Tab::Builds => crate::spec_table::input(&mut self.builds, keys, action),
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

    fn section_error<'a>(&self, d: &'a ProjectDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Builds => d.builds.as_ref().err().map(String::as_str),
            Tab::Tags => None,
        }
    }

    fn list_style(text: &str) -> Style {
        style(text)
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

pub fn active(app: &App) -> bool {
    page::active::<Tables>(app)
}

/// True on an entered project.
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

/// Tests: the ARN `y` copies, the entered project, else the selected row.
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
