//! Batch › Job queues: the job queues of the Region on the shared spec
//! table, then one queue with its Details and its Compute environments,
//! Jobs and Tags tabs. Enter opens a queue; one read fills the page, its
//! compute environments and jobs failing on their own, see
//! `rusticity_core::batch::JobQueueDetail`. Enter on a job opens the job:
//! its status, Attempts and Dependencies, from one read, see
//! `rusticity_core::batch::JobDetail`. No job is ever submitted, cancelled
//! or terminated and no queue or environment changed. The list and page
//! behavior is shared, see `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::{ReadScope, ReadStatus},
    common::CyclicEnum,
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{frame_detail, fresh, tab_table},
        DetailRead, TagRow, TAG_COLUMNS,
    },
    keymap::{Action, Mode},
    spec_table::{self, Keys, Spec, Table, Texts},
    ui::{duration, number, palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    batch::{
        resource_name, Attempt, ComputeEnvironment, Job, JobDetail, JobQueue, JobQueueDetail,
        TimeLimitAction,
    },
    AwsConfig, BatchClient,
};

/// Running, succeeded, valid and enabled green; waiting and changing
/// yellow; failed and invalid red.
pub(crate) const STATES: Palette = Palette {
    good: &["Running", "Succeeded", "Valid", "Enabled"],
    busy: &[
        "Submitted",
        "Pending",
        "Runnable",
        "Starting",
        "Creating",
        "Updating",
    ],
    bad: &["Failed", "Invalid", "Deleting"],
};

fn style(text: &str) -> Style {
    STATES.style(text)
}

/// The queue type as the console words it.
fn queue_type(raw: &str) -> String {
    match raw {
        "ECS" => "ECS".into(),
        "EKS" => "EKS".into(),
        "ECS_FARGATE" => "ECS Fargate".into(),
        "ECS_MANAGED_INSTANCES" => "ECS managed instances".into(),
        "SAGEMAKER_TRAINING" => "SageMaker training".into(),
        other => words::sentence(other),
    }
}

/// `fair` of a scheduling policy ARN; empty when there is none.
fn last_part(arn: &str) -> String {
    if arn.is_empty() {
        String::new()
    } else {
        resource_name(arn).to_string()
    }
}

/// The names of the compute environments, in the queue's order.
fn environments(q: &JobQueue) -> String {
    let names: Vec<&str> = q
        .compute_environments
        .iter()
        .map(|arn| resource_name(arn))
        .collect();
    names.join(", ")
}

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<JobQueue> = &[
    ("Name", |q| q.name.clone()),
    ("State", |q| words::sentence(&q.state)),
    ("Status", |q| words::sentence(&q.status)),
    ("Priority", |q| number::count(q.priority)),
    ("Scheduling policy", |q| last_part(&q.scheduling_policy_arn)),
    ("Compute environments", environments),
    ("ARN", |q| q.arn.clone()),
];

/// The columns shown until Preferences changes them.
const SHOWN: &[&str] = &[
    "Name",
    "State",
    "Status",
    "Priority",
    "Scheduling policy",
    "Compute environments",
];

/// `EC2`, `Spot`, `Fargate`: the provisioning model as words.
fn provisioning(raw: &str) -> String {
    match raw {
        "EC2" => "EC2".into(),
        other => words::sentence(other),
    }
}

/// The Compute environments columns, in the order of the queue.
pub(crate) const ENVIRONMENT_COLUMNS: Spec<ComputeEnvironment> = &[
    ("Name", |e| e.name.clone()),
    ("Order", |e| number::count(e.order)),
    ("State", |e| words::sentence(&e.state)),
    ("Status", |e| words::sentence(&e.status)),
    ("Type", |e| words::sentence(&e.kind)),
    ("Provisioning model", |e| provisioning(&e.provisioning)),
    ("Minimum vCPUs", |e| number::count(e.min_vcpus)),
    ("Desired vCPUs", |e| number::count(e.desired_vcpus)),
    ("Maximum vCPUs", |e| number::count(e.max_vcpus)),
    ("Instance types", |e| e.instance_types.join(", ")),
    ("Allocation strategy", |e| {
        words::sentence(&e.allocation_strategy)
    }),
];

/// The Jobs columns, newest first.
pub(crate) const JOB_COLUMNS: Spec<Job> = &[
    ("Job name", |j| j.name.clone()),
    ("Job ID", |j| j.id.clone()),
    ("Status", |j| words::sentence(&j.status)),
    ("Created", |j| j.created.clone()),
    ("Started", |j| j.started.clone()),
    ("Stopped", |j| j.stopped.clone()),
    ("Duration", |j| duration::seconds(j.duration)),
    ("Job ARN", |j| j.arn.clone()),
];

/// The Jobs columns shown until Preferences changes them.
const JOBS_SHOWN: &[&str] = &[
    "Job name", "Job ID", "Status", "Created", "Started", "Stopped", "Duration",
];

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    ComputeEnvironments,
    Jobs,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::ComputeEnvironments, Self::Jobs, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Compute environments", "Jobs", "Tags"];
}

/// One attempt of an entered job, numbered from 1.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AttemptRow {
    pub number: usize,
    pub attempt: Attempt,
}

/// The Attempts columns, in the order the attempts ran.
pub(crate) const ATTEMPT_COLUMNS: Spec<AttemptRow> = &[
    ("Attempt", |a| a.number.to_string()),
    ("Started", |a| a.attempt.started.clone()),
    ("Stopped", |a| a.attempt.stopped.clone()),
    ("Exit code", |a| number::count(a.attempt.exit_code)),
    ("Reason", |a| a.attempt.reason.clone()),
    ("Log stream", |a| a.attempt.log_stream.clone()),
];

/// The Dependencies columns: the jobs this job waits for.
pub(crate) const DEPENDENCY_COLUMNS: Spec<String> = &[("Job ID", |d| d.clone())];

/// The tabs of a job.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JobTab {
    #[default]
    Attempts,
    Dependencies,
}

impl CyclicEnum for JobTab {
    const ALL: &'static [Self] = &[Self::Attempts, Self::Dependencies];
}

impl JobTab {
    const NAMES: &'static [&'static str] = &["Attempts", "Dependencies"];
}

/// The entered job of the entered queue: its own read and tables.
pub struct JobView {
    pub id: String,
    pub(crate) read: DetailRead<JobDetail>,
    pub tab: JobTab,
    pub(crate) attempts: Table<AttemptRow>,
    pub(crate) dependencies: Table<String>,
}

impl JobView {
    fn new(id: String, scope: ReadScope) -> Self {
        Self {
            id,
            read: DetailRead::requested(scope),
            tab: JobTab::default(),
            // In the order they ran.
            attempts: Table::new(ATTEMPT_COLUMNS)
                .sorting("Attempt", |a| format!("{:05}", a.number)),
            dependencies: Table::new(DEPENDENCY_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.attempts.clear();
        self.dependencies.clear();
    }

    fn fill(&mut self) {
        let Some(d) = self.read.detail() else {
            return;
        };
        let attempts: Vec<AttemptRow> = d
            .attempts
            .iter()
            .enumerate()
            .map(|(at, attempt)| AttemptRow {
                number: at + 1,
                attempt: attempt.clone(),
            })
            .collect();
        let dependencies = d.dependencies.clone();
        self.attempts.rows.items = attempts.into();
        self.dependencies.rows.items = dependencies.into();
    }

    fn table(&self) -> &dyn spec_table::AnyTable {
        match self.tab {
            JobTab::Attempts => &self.attempts,
            JobTab::Dependencies => &self.dependencies,
        }
    }

    fn table_mut(&mut self) -> &mut dyn spec_table::AnyTable {
        match self.tab {
            JobTab::Attempts => &mut self.attempts,
            JobTab::Dependencies => &mut self.dependencies,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            JobTab::Attempts => spec_table::input(&mut self.attempts, keys, action),
            JobTab::Dependencies => spec_table::input(&mut self.dependencies, keys, action),
        }
    }
}

/// The tables of an entered queue.
pub struct Tables {
    pub tab: Tab,
    /// The job entered from Jobs.
    pub job: Option<JobView>,
    pub(crate) environments: Table<ComputeEnvironment>,
    pub(crate) jobs: Table<Job>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered queue.
pub type View = page::View<Tables>;
/// Embedded at `app.batch_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = JobQueue;
    type Detail = JobQueueDetail;

    const SERVICE: Service = Service::BatchJobQueues;
    const ROOT: &'static str = "Batch";
    const LIST_KEY: &'static str = "inventory:batch-job-queues";
    const READ_PREFIX: &'static str = "batch";
    const KIND: &'static str = "job-queue";
    const TITLE: &'static str = "Job queues";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Job queues",
        placeholder: "Search job queues",
        no_items: "No job queues in this Region.",
    };
    const LIST_READ: &'static str = "Batch job queues read";
    const PAGE_READ: &'static str = "Batch job queue read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&JobQueue>) -> String {
        let route = match entered {
            Some(q) => format!("queues/detail/{}", component(&q.arn)),
            None => "queues".into(),
        };
        ConsoleUrl::regional(region, "/batch/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.batch_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.batch_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, batch_state, selected)
    }

    fn list_table() -> Table<JobQueue> {
        list::table(COLUMNS, SHOWN, "Name")
    }

    /// A queue is named by its name in every call.
    fn id(row: &JobQueue) -> &str {
        &row.name
    }

    fn arn(row: &JobQueue) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<JobQueue>> {
        BatchClient::new(config).list_job_queues().await
    }

    fn read_page(
        config: AwsConfig,
        row: &JobQueue,
    ) -> impl std::future::Future<Output = anyhow::Result<JobQueueDetail>> + Send + 'static {
        let name = row.name.clone();
        async move { BatchClient::new(config).job_queue_details(&name).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            job: None,
            // In the order of the queue.
            environments: Table::new(ENVIRONMENT_COLUMNS)
                .sorting("Order", |e| number::sort_key(e.order))
                .sorted_by(crate::sort::SortOrder::new(
                    "Order",
                    crate::common::SortDirection::Asc,
                )),
            // Newest first.
            jobs: Table::new(JOB_COLUMNS)
                .sorting("Created", |j| j.created.clone())
                .sorting("Duration", |j| duration::sort_key(j.duration))
                .sorted_by(crate::sort::SortOrder::new(
                    "Created",
                    crate::common::SortDirection::Desc,
                ))
                .showing(JOBS_SHOWN),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.environments.clear();
        self.jobs.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &JobQueueDetail) {
        self.environments.rows.items = page::lazy_rows(&d.compute_environments).into();
        self.jobs.show_capped(&d.jobs);
        self.tags.rows.items = crate::elb::tag_rows(&d.queue.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::ComputeEnvironments => environments,
        Tab::Jobs => jobs,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a JobQueueDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::ComputeEnvironments => page::lazy_error(&d.compute_environments),
            Tab::Jobs => page::lazy_error(&d.jobs),
            Tab::Tags => None,
        };
        error.map(String::as_str)
    }

    /// Compute environments and Jobs each read the first time they are shown; Tags come with the queue.
    fn read_tab(
        config: &AwsConfig,
        row: &JobQueue,
        d: &JobQueueDetail,
        tab: usize,
    ) -> Option<page::TabRead<JobQueueDetail>> {
        let c = BatchClient::new(config.clone());
        let id = row.name.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::ComputeEnvironments if d.compute_environments.is_none() => {
                let arns = d.queue.compute_environments.clone();
                page::tab_read(
                    async move { c.compute_environments(&arns).await },
                    |d, rows| d.compute_environments = Some(rows),
                )
            }
            Tab::Jobs if d.jobs.is_none() => {
                page::tab_read(async move { c.jobs(&id).await }, |d, rows| {
                    d.jobs = Some(rows)
                })
            }
            _ => return None,
        })
    }

    fn list_style(text: &str) -> Style {
        style(text)
    }

    fn fields(
        source: &JobQueue,
        detail: Option<&JobQueueDetail>,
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
            Tab::ComputeEnvironments => {
                let texts = Texts {
                    title: "Compute environments",
                    placeholder: "Filter compute environments",
                    no_items: "No compute environments are attached to this job queue.",
                };
                let table = &self.environments;
                states_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Jobs => {
                let texts = Texts {
                    title: "Jobs",
                    placeholder: "Filter jobs",
                    no_items: "No jobs in this job queue.",
                };
                let table = &self.jobs;
                states_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this job queue.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

/// A table tab with the states in their Batch colors: the read status, or
/// a failed section after a good read.
#[allow(clippy::too_many_arguments)]
fn states_table<T: 'static>(
    frame: &mut Frame,
    app: &App,
    table: &Table<T>,
    texts: Texts<'_>,
    status: ReadStatus,
    read_error: Option<&str>,
    section_error: Option<&str>,
    area: Rect,
) {
    let (status, error) = match section_error {
        Some(error) if status.is_ready() => (ReadStatus::Failed, Some(error)),
        _ => (status, read_error),
    };
    spec_table::render(frame, app, table, texts, status, error, style, area);
}

/// Tests: the read scope of the list.
#[cfg(test)]
pub(crate) fn scope(app: &App) -> ReadScope {
    page::scope::<Tables>(app)
}

pub fn active(app: &App) -> bool {
    page::active::<Tables>(app)
}

/// True on an entered queue or job.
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

/// The entered job.
fn job_of(app: &App) -> Option<&JobView> {
    app.batch_state.view.as_ref()?.job.as_ref()
}

fn job_of_mut(app: &mut App) -> Option<&mut JobView> {
    app.batch_state.view.as_mut()?.job.as_mut()
}

fn job_scope(app: &App) -> Option<ReadScope> {
    let id = &job_of(app)?.id;
    Some(ReadScope::from_app(app, format!("batch:job:{id}")))
}

/// The job `id` of the entered queue.
fn open_job_by_id(app: &mut App, id: String) {
    let scope = ReadScope::from_app(app, format!("batch:job:{id}"));
    if let Some(view) = app.batch_state.view.as_mut() {
        view.job = Some(JobView::new(id, scope));
    }
    app.update_current_tab_breadcrumb();
}

/// The resource Related resources, bookmarks and history name: the entered
/// job, else the entered queue, else the selected row.
pub(crate) fn resource(app: &App, region: &str) -> Option<rusticity_core::finder::Resource> {
    use rusticity_core::finder::{Resource, ResourceKind};
    if let Some(job) = job_of(app) {
        let detail = job.read.detail();
        return Some(Resource {
            kind: ResourceKind::BatchJob,
            id: job.id.clone(),
            name: detail.map_or_else(|| job.id.clone(), |d| d.job.name.clone()),
            arn: detail.map(|d| d.job.arn.clone()).unwrap_or_default(),
            region: region.to_string(),
        });
    }
    let queue = page::selected::<Tables>(app)?;
    (!queue.name.is_empty()).then(|| Resource {
        kind: ResourceKind::BatchJobQueue,
        id: queue.name.clone(),
        name: queue.name.clone(),
        arn: queue.arn.clone(),
        region: region.to_string(),
    })
}

/// Enter on Jobs: the highlighted job.
fn open_job(app: &mut App) -> bool {
    let Some(view) = app.batch_state.view.as_ref() else {
        return false;
    };
    let rows = view.jobs.filtered();
    let Some(id) = rows.get(view.jobs.rows.selected).map(|j| j.id.clone()) else {
        return true;
    };
    if id.is_empty() {
        return true;
    }
    let scope = ReadScope::from_app(app, format!("batch:job:{id}"));
    if let Some(view) = app.batch_state.view.as_mut() {
        view.job = Some(JobView::new(id, scope));
    }
    app.update_current_tab_breadcrumb();
    true
}

fn close_job(app: &mut App) {
    if let Some(view) = app.batch_state.view.as_mut() {
        view.job = None;
    }
    app.update_current_tab_breadcrumb();
}

fn refresh_job(app: &mut App) {
    let Some(scope) = job_scope(app) else {
        return;
    };
    let job = job_of_mut(app).unwrap();
    if job.read.matches_scope(&scope) {
        job.clear();
        job.read.request(scope);
    } else {
        close_job(app);
    }
}

/// The keys of the entered job: Esc back to the queue, `r` reads it again
/// and Tab moves between its tabs.
fn job_action(app: &mut App, action: &Action) -> bool {
    if app.mode == Mode::ErrorModal {
        if crate::elb::retry_from_error(app, action) {
            refresh_job(app);
            return true;
        }
        return false;
    }
    if app.mode == Mode::Normal {
        match action {
            Action::Refresh => {
                refresh_job(app);
                return true;
            }
            Action::GoBack => {
                let job = job_of_mut(app).unwrap();
                if job.read.is_busy() {
                    job.read.cancel();
                    job.clear();
                } else {
                    close_job(app);
                }
                return true;
            }
            _ if crate::elb::global(action) => return false,
            Action::NextDetailTab | Action::PrevDetailTab => {
                let job = job_of_mut(app).unwrap();
                job.tab = job.tab.step(*action == Action::NextDetailTab);
                return true;
            }
            Action::Yank => {
                let arn = job_of(app)
                    .and_then(|j| j.read.detail())
                    .map(|d| d.job.arn.clone())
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
    let (state, keys) = keys!(app, batch_state, None);
    let job = state.view.as_mut().and_then(|v| v.job.as_mut()).unwrap();
    job.input(keys, action)
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if !active(app) {
        return false;
    }
    let keyed = matches!(
        app.mode,
        Mode::Normal | Mode::FilterInput | Mode::ErrorModal
    );
    if keyed && job_of(app).is_some() {
        return job_action(app, action);
    }
    let on_jobs = app
        .batch_state
        .view
        .as_ref()
        .is_some_and(|v| v.tab == Tab::Jobs);
    if app.mode == Mode::Normal && *action == Action::Select && on_jobs {
        return open_job(app);
    }
    page::handle_action::<Tables>(app, action)
}

/// Drive the read of the level on screen; called for the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    let mut changed = Box::pin(page::poll::<Tables>(app)).await;
    // An opened queue takes the job an ARN named.
    if app.batch_state.view.is_some() && job_of(app).is_none() {
        if let Some(id) = app.batch_open_job.take() {
            open_job_by_id(app, id);
            changed = true;
        }
    }
    let Some(scope) = job_scope(app) else {
        return changed;
    };
    let config = app.aws.config.clone();
    let job = job_of_mut(app).unwrap();
    if !job.read.matches_scope(&scope) {
        // AWS context or owner moved: drop the job with no late repaint.
        close_job(app);
        return true;
    }
    let id = job.id.clone();
    // Boxed: an SDK read future can take tens of KiB.
    let read = Box::pin(async move { BatchClient::new(config).job_details(&id).await });
    let (moved, arrived) = job
        .read
        .drive(&scope, "Batch job read failed", || async move {
            read.await.map(Box::new).map_err(|e| format!("{e:#}"))
        })
        .await;
    if arrived {
        job.clear();
        job.fill();
    }
    changed | moved
}

pub fn breadcrumb(app: &App) -> Vec<String> {
    let mut parts = page::breadcrumb::<Tables>(app);
    if let Some(job) = job_of(app) {
        parts.push(job.id.clone());
    }
    parts
}

/// The console page of the level on screen.
pub fn console_url(app: &App) -> String {
    let Some(job) = job_of(app) else {
        return page::console_url::<Tables>(app);
    };
    let region = &app.aws.config.region;
    ConsoleUrl::regional(region, "/batch/home")
        .query("region", region)
        .fragment(format!("jobs/detail/{}", component(&job.id)))
        .finish()
}

/// The table on screen, for preferences and sort.
pub(crate) fn table(app: &App) -> &dyn spec_table::AnyTable {
    match job_of(app) {
        Some(job) => job.table(),
        None => page::table::<Tables>(app),
    }
}

pub(crate) fn table_mut(app: &mut App) -> &mut dyn spec_table::AnyTable {
    if job_of(app).is_some() {
        return job_of_mut(app).unwrap().table_mut();
    }
    page::table_mut::<Tables>(app)
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    match job_of(app) {
        Some(job) => render_job(frame, app, job, area),
        None => page::render::<Tables>(frame, app, area),
    }
}

/// The job: its status pane, the tab ribbon, then the table of its tab.
fn render_job(frame: &mut Frame, app: &App, job: &JobView, area: Rect) {
    let status = job.read.status();
    let fields = job_fields(job, status);
    let header = crate::ui::field::summary("Job information", fields, |_, t| style(t).fg);
    let tabs: Vec<(&str, usize)> = JobTab::NAMES
        .iter()
        .enumerate()
        .map(|(i, n)| (*n, i))
        .collect();
    let body = frame_detail(frame, header, &tabs, job.tab as usize, area);
    let error = job.read.error();
    match job.tab {
        JobTab::Attempts => {
            let texts = Texts {
                title: "Attempts",
                placeholder: "Filter attempts",
                no_items: "This job has not been attempted yet.",
            };
            let table = &job.attempts;
            states_table(frame, app, table, texts, status, error, None, body)
        }
        JobTab::Dependencies => {
            let texts = Texts {
                title: "Dependencies",
                placeholder: "Filter dependencies",
                no_items: "This job depends on no other job.",
            };
            let table = &job.dependencies;
            states_table(frame, app, table, texts, status, error, None, body)
        }
    }
}

/// `Cancel after 10m in Runnable (reason)`.
fn time_limit(a: &TimeLimitAction) -> String {
    let after = duration::seconds(a.max_seconds.map(i64::from));
    let text = format!(
        "{} after {} in {}",
        words::sentence(&a.action),
        after,
        words::sentence(&a.state)
    );
    match a.reason.as_str() {
        "" => text,
        reason => format!("{text} ({reason})"),
    }
}

/// The job status pane. The ID comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn job_fields(job: &JobView, status: ReadStatus) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let detail = job.read.detail();
    let f = |read: fn(&JobDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Job ID", value(&job.id)),
        ("Job name", f(|d| d.job.name.clone())),
        ("Status", f(|d| words::sentence(&d.job.status))),
        ("Status reason", f(|d| d.job.status_reason.clone())),
        ("Job queue", f(|d| last_part(&d.queue))),
        ("Job definition", f(|d| last_part(&d.definition))),
        ("Created", f(|d| d.job.created.clone())),
        ("Started", f(|d| d.job.started.clone())),
        ("Stopped", f(|d| d.job.stopped.clone())),
        ("Duration", f(|d| duration::seconds(d.job.duration))),
        ("Container image", f(|d| d.image.clone())),
        ("vCPUs", f(|d| d.vcpus.clone())),
        ("Memory", f(|d| d.memory.clone())),
        ("Exit code", f(|d| number::count(d.exit_code))),
        ("Log group", f(|d| d.log_group.clone())),
        ("Log stream", f(|d| d.log_stream.clone())),
        ("Job role", f(|d| d.job_role.clone())),
        ("Execution role", f(|d| d.execution_role.clone())),
        ("Job ARN", f(|d| d.job.arn.clone())),
    ]
}

/// The Details pane. The name comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &JobQueue,
    detail: Option<&JobQueueDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&JobQueue) -> String| fresh(status, detail, |d| value(&read(&d.queue)));
    vec![
        ("Name", value(&source.name)),
        ("ARN", f(|q| q.arn.clone())),
        ("State", f(|q| words::sentence(&q.state))),
        ("Status", f(|q| words::sentence(&q.status))),
        ("Status reason", f(|q| q.status_reason.clone())),
        ("Priority", f(|q| number::count(q.priority))),
        ("Type", f(|q| queue_type(&q.queue_type))),
        (
            "Scheduling policy",
            f(|q| last_part(&q.scheduling_policy_arn)),
        ),
        (
            "Job state time limit actions",
            f(|q| {
                let actions: Vec<String> = q.time_limit_actions.iter().map(time_limit).collect();
                actions.join("; ")
            }),
        ),
    ]
}

#[cfg(test)]
mod tests;
