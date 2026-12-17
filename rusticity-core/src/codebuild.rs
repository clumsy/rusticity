//! Read-only CodeBuild build projects, as the console Build projects list
//! and project page show them: ListProjects, every page, and
//! BatchGetProjects, 100 a call, for the list; then the one project read
//! again, with its latest builds (one ListBuildsForProject page, then
//! BatchGetBuilds) and its latest batch builds (one
//! ListBuildBatchesForProject page, then BatchGetBuildBatches), which fail
//! on their own; then one build of it
//! (BatchGetBuilds) with its reports (BatchGetReports), which fail on their
//! own. No build is ever started, stopped or retried, and no
//! environment variable, buildspec or log is read out.
use crate::call::{bounded, section, Lazy};
use crate::config::AwsConfig;
use crate::pagination::{split_page, Page};
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_codebuild::types::{Build, Project as SdkProject, SortOrderType};

/// The most projects one BatchGetProjects call takes.
const BATCH: usize = 100;
/// The builds a project page shows: the latest, as the console does.
pub const BUILDS: usize = 25;

/// One build project. Enum values keep the API names (`GITHUB`,
/// `LINUX_CONTAINER`); empty strings and `None` are fields the API did not
/// return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Project {
    pub name: String,
    pub arn: String,
    pub description: String,
    /// `GITHUB`, `CODECOMMIT`, `S3`, `CODEPIPELINE`, `NO_SOURCE`, ...
    pub source_type: String,
    /// The repository URL or bucket path.
    pub location: String,
    pub source_version: String,
    pub image: String,
    /// `BUILD_GENERAL1_SMALL`, ...
    pub compute_type: String,
    /// `LINUX_CONTAINER`, `ARM_CONTAINER`, ...
    pub environment_type: String,
    pub service_role: String,
    pub timeout_minutes: Option<i32>,
    pub queued_timeout_minutes: Option<i32>,
    /// `NO_ARTIFACTS`, `S3`, `CODEPIPELINE`.
    pub artifacts_type: String,
    pub encryption_key: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub modified: String,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
    /// The rest of the console Project details.
    pub config: ProjectConfig,
    /// Its webhook, when it has one.
    pub webhook: Option<Webhook>,
}

/// The console Project details beyond the list columns. Enum values keep
/// the API names; lists keep the API order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectConfig {
    /// `{identifier}: {type} {location}` of each.
    pub secondary_sources: Vec<String>,
    /// `{identifier}: {version}` of each.
    pub secondary_source_versions: Vec<String>,
    /// The buildspec file; empty when inline or the default.
    pub buildspec: String,
    /// The buildspec is in the project: its text is never kept.
    pub buildspec_inline: bool,
    pub git_clone_depth: Option<i32>,
    pub git_submodules: Option<bool>,
    pub report_build_status: Option<bool>,
    pub insecure_ssl: Option<bool>,
    pub artifacts_location: String,
    pub artifacts_path: String,
    pub artifacts_name: String,
    /// `NONE` or `BUILD_ID`.
    pub artifacts_namespace: String,
    /// `NONE` or `ZIP`.
    pub artifacts_packaging: String,
    pub artifacts_encryption_disabled: Option<bool>,
    /// `{identifier}: {type} {location}` of each.
    pub secondary_artifacts: Vec<String>,
    /// `NO_CACHE`, `S3` or `LOCAL`.
    pub cache_type: String,
    pub cache_location: String,
    pub cache_modes: Vec<String>,
    pub badge_enabled: Option<bool>,
    pub badge_url: String,
    /// `PUBLIC_READ` or `PRIVATE`.
    pub visibility: String,
    pub public_alias: String,
    pub resource_access_role: String,
    pub privileged: Option<bool>,
    /// `CODEBUILD` or `SERVICE_ROLE`.
    pub image_pull_credentials: String,
    pub registry_credential: String,
    pub certificate: String,
    pub fleet: String,
    pub vcpu: Option<i64>,
    /// GiB.
    pub memory: Option<i64>,
    /// GiB.
    pub disk: Option<i64>,
    pub machine_type: String,
    pub instance_type: String,
    pub concurrent_build_limit: Option<i32>,
    pub auto_retry_limit: Option<i32>,
    /// The project runs batch builds.
    pub batch: bool,
    pub batch_service_role: String,
    pub batch_combine_artifacts: Option<bool>,
    pub batch_timeout_minutes: Option<i32>,
    pub batch_max_builds: Option<i32>,
    pub batch_compute_types: Vec<String>,
    /// `REPORT_INDIVIDUAL_BUILDS` or `REPORT_AGGREGATED_BATCH`.
    pub batch_report_mode: String,
    /// `ENABLED` or `DISABLED`.
    pub cloudwatch_logs: String,
    pub log_group: String,
    pub log_stream_prefix: String,
    pub s3_logs: String,
    pub s3_logs_location: String,
    pub s3_logs_encryption_disabled: Option<bool>,
    pub vpc_id: String,
    pub subnets: Vec<String>,
    pub security_groups: Vec<String>,
    /// `{identifier}: {type} {location} at {mount point}` of each.
    pub file_systems: Vec<String>,
}

/// The webhook that starts builds from source events. Its secret is never
/// kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Webhook {
    pub payload_url: String,
    /// `BUILD` or `BUILD_BATCH`.
    pub build_type: String,
    /// `CREATING`, `ACTIVE`, `CREATE_FAILED` or `DELETING`.
    pub status: String,
    pub status_message: String,
    /// `GITHUB_ORGANIZATION` or `GITHUB_GLOBAL` with its name.
    pub scope: String,
    pub manual_creation: Option<bool>,
    /// Pull request comment approval: `DISABLED`, `ALL_PULL_REQUESTS`, ...
    pub comment_approval: String,
    /// Each group starts a build when all its filters match.
    pub filter_groups: Vec<Vec<WebhookFilter>>,
}

/// One filter of a webhook filter group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebhookFilter {
    /// `EVENT`, `HEAD_REF`, `BASE_REF`, `FILE_PATH`, `ACTOR_ACCOUNT_ID`, ...
    pub filter_type: String,
    pub pattern: String,
    /// A match keeps the build from starting.
    pub exclude: bool,
}

/// One build of a project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectBuild {
    pub id: String,
    pub number: Option<i64>,
    /// `SUCCEEDED`, `FAILED`, `IN_PROGRESS`, `STOPPED`, ...
    pub status: String,
    /// The commit it built, else the version it asked for.
    pub source_version: String,
    /// Who or what started it: a user, `codepipeline/web`, `GitHub-Hookshot`.
    pub initiator: String,
    pub started: String,
    pub completed: String,
    /// Seconds from start to end; `None` while it runs.
    pub duration: Option<i64>,
    /// `BUILD`, `POST_BUILD`, `COMPLETED`, ...
    pub current_phase: String,
    pub arn: String,
}

/// One phase of a build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildPhase {
    /// `SUBMITTED`, `QUEUED`, `PROVISIONING`, `DOWNLOAD_SOURCE`, `INSTALL`, ...
    pub name: String,
    /// `SUCCEEDED`, `FAILED`, ...; empty while it runs.
    pub status: String,
    pub started: String,
    pub ended: String,
    pub duration: Option<i64>,
    /// The messages of its contexts, such as why it failed.
    pub context: String,
}

/// One artifact of a build: the primary one first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildArtifact {
    /// Empty for the primary artifact.
    pub identifier: String,
    pub location: String,
    pub sha256: String,
    pub md5: String,
}

/// The page of one build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildDetail {
    pub build: ProjectBuild,
    pub project: String,
    pub complete: bool,
    /// `GITHUB`, ... as on the project.
    pub source_type: String,
    pub location: String,
    /// The version it asked for; the commit it built is
    /// `build.source_version`.
    pub requested_version: String,
    /// `{identifier}: {version}` of each.
    pub secondary_source_versions: Vec<String>,
    pub image: String,
    pub compute_type: String,
    pub environment_type: String,
    pub service_role: String,
    pub timeout_minutes: Option<i32>,
    pub queued_timeout_minutes: Option<i32>,
    pub encryption_key: String,
    pub batch_arn: String,
    pub log_group: String,
    pub log_stream: String,
    /// The console page of its CloudWatch log stream.
    pub log_link: String,
    pub s3_logs: String,
    pub phases: Vec<BuildPhase>,
    pub artifacts: Vec<BuildArtifact>,
}

/// One report a build wrote: test results or code coverage.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BuildReport {
    pub name: String,
    pub arn: String,
    pub report_group: String,
    /// `TEST` or `CODE_COVERAGE`.
    pub kind: String,
    /// `SUCCEEDED`, `FAILED`, `INCOMPLETE`, `GENERATING`, ...
    pub status: String,
    pub created: String,
    /// Milliseconds the tests ran.
    pub duration_ms: Option<i64>,
    pub total: Option<i32>,
    pub passed: Option<i32>,
    pub failed: Option<i32>,
    /// Percent.
    pub line_coverage: Option<f64>,
    pub branch_coverage: Option<f64>,
}

/// The page of one build: the build and its reports.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildPage {
    pub build: BuildDetail,
    /// In the order the build lists them; the error alone when the read
    /// failed.
    pub reports: std::result::Result<Vec<BuildReport>, String>,
}

impl BuildReport {
    fn from_sdk(r: &aws_sdk_codebuild::types::Report) -> Self {
        let tests = r.test_summary();
        let count =
            |status: &str| tests.map(|t| t.status_counts().get(status).copied().unwrap_or(0));
        let coverage = r.code_coverage_summary();
        Self {
            name: text(r.name()),
            arn: text(r.arn()),
            report_group: text(r.report_group_arn()),
            kind: text(r.r#type().map(|t| t.as_str())),
            status: text(r.status().map(|s| s.as_str())),
            created: crate::time::utc(r.created()),
            duration_ms: tests.map(|t| t.duration_in_nano_seconds() / 1_000_000),
            total: tests.map(|t| t.total()),
            passed: count("SUCCEEDED"),
            failed: count("FAILED"),
            line_coverage: coverage.and_then(|c| c.line_coverage_percentage()),
            branch_coverage: coverage.and_then(|c| c.branch_coverage_percentage()),
        }
    }
}

/// One batch build of a project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectBatch {
    pub id: String,
    pub arn: String,
    pub number: Option<i64>,
    /// `SUCCEEDED`, `FAILED`, `IN_PROGRESS`, `STOPPED`, ...
    pub status: String,
    /// The commit it built, else the version it asked for.
    pub source_version: String,
    pub initiator: String,
    pub started: String,
    pub completed: String,
    pub duration: Option<i64>,
    pub current_phase: String,
}

/// The page of one project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDetail {
    pub project: Project,
    /// The latest, newest first; the error alone when the read failed.
    pub builds: Lazy<Vec<ProjectBuild>>,
    /// The latest batch builds, newest first; the error alone when the read
    /// failed.
    pub batches: Lazy<Vec<ProjectBatch>>,
    /// The token of the next page of `builds`, when more remain.
    pub builds_next: Option<String>,
    /// The token of the next page of `batches`, when more remain.
    pub batches_next: Option<String>,
}

impl ProjectDetail {
    /// Put the first page of its builds, `page`, and its next token in.
    pub fn set_builds(&mut self, page: std::result::Result<Page<ProjectBuild>, String>) {
        let (builds, next) = split_page(page);
        self.builds = Some(builds);
        self.builds_next = next;
    }

    /// Put the first page of its batch builds, `page`, and its next token in.
    pub fn set_batches(&mut self, page: std::result::Result<Page<ProjectBatch>, String>) {
        let (batches, next) = split_page(page);
        self.batches = Some(batches);
        self.batches_next = next;
    }
}

/// A token is `{ids shown of the API page}:{API token}`: the API returns up
/// to 100 ids a page, a page of rows shows `BUILDS` of them.
fn split_token(token: Option<String>) -> (Option<String>, usize) {
    let Some(token) = token else {
        return (None, 0);
    };
    let (skip, api) = token.split_once(':').unwrap_or(("0", ""));
    (
        Some(api.to_string()).filter(|a| !a.is_empty()),
        skip.parse().unwrap_or(0),
    )
}

/// The ids to describe after `skip` of this API page, and the token of the
/// rows after them: the rest of this API page, else its next one.
fn window(
    ids: &[String],
    token: Option<&str>,
    next: Option<&str>,
    skip: usize,
) -> (Vec<String>, Option<String>) {
    let page: Vec<String> = ids.iter().skip(skip).take(BUILDS).cloned().collect();
    let shown = skip + page.len();
    let next = if shown < ids.len() {
        Some(format!("{shown}:{}", token.unwrap_or_default()))
    } else {
        next.filter(|n| !n.is_empty()).map(|n| format!("0:{n}"))
    };
    (page, next)
}

impl ProjectBatch {
    fn from_sdk(b: &aws_sdk_codebuild::types::BuildBatch) -> Self {
        Self {
            id: text(b.id()),
            arn: text(b.arn()),
            number: b.build_batch_number(),
            status: text(b.build_batch_status().map(|s| s.as_str())),
            source_version: text(b.resolved_source_version().or(b.source_version())),
            initiator: text(b.initiator()),
            started: crate::time::utc(b.start_time()),
            completed: crate::time::utc(b.end_time()),
            duration: seconds(b.start_time(), b.end_time()),
            current_phase: text(b.current_phase()),
        }
    }
}

impl Project {
    fn from_sdk(p: &SdkProject) -> Self {
        let source = p.source();
        let environment = p.environment();
        Self {
            name: text(p.name()),
            arn: text(p.arn()),
            description: text(p.description()),
            source_type: text(source.map(|s| s.r#type().as_str())),
            location: text(source.and_then(|s| s.location())),
            source_version: text(p.source_version()),
            image: text(environment.map(|e| e.image())),
            compute_type: text(environment.map(|e| e.compute_type().as_str())),
            environment_type: text(environment.map(|e| e.r#type().as_str())),
            service_role: text(p.service_role()),
            timeout_minutes: p.timeout_in_minutes(),
            queued_timeout_minutes: p.queued_timeout_in_minutes(),
            artifacts_type: text(p.artifacts().map(|a| a.r#type().as_str())),
            encryption_key: text(p.encryption_key()),
            created: crate::time::utc(p.created()),
            modified: crate::time::utc(p.last_modified()),
            tags: crate::tags::sorted(p.tags().iter().map(|t| (t.key(), t.value()))),
            config: ProjectConfig::from_sdk(p),
            webhook: p.webhook().map(Webhook::from_sdk),
        }
    }
}

/// `{identifier}: {type} {location}`, without the parts not returned.
fn labeled(identifier: Option<&str>, kind: &str, location: Option<&str>) -> String {
    let rest = [kind, location.unwrap_or_default()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    match identifier.filter(|i| !i.is_empty()) {
        Some(identifier) => format!("{identifier}: {rest}"),
        None => rest,
    }
}

/// An inline buildspec is YAML text, a file is a path or an S3 ARN.
fn inline(buildspec: &str) -> bool {
    buildspec.contains('\n') || buildspec.contains(": ")
}

impl ProjectConfig {
    fn from_sdk(p: &SdkProject) -> Self {
        let source = p.source();
        let buildspec = text(source.and_then(|s| s.buildspec()));
        let buildspec_inline = inline(&buildspec);
        let artifacts = p.artifacts();
        let cache = p.cache();
        let badge = p.badge();
        let env = p.environment();
        let compute = env.and_then(|e| e.compute_configuration());
        let batch = p.build_batch_config();
        let restrictions = batch.and_then(|b| b.restrictions());
        let cloudwatch = p.logs_config().and_then(|l| l.cloud_watch_logs());
        let s3_logs = p.logs_config().and_then(|l| l.s3_logs());
        let vpc = p.vpc_config();
        Self {
            secondary_sources: p
                .secondary_sources()
                .iter()
                .map(|s| labeled(s.source_identifier(), s.r#type().as_str(), s.location()))
                .collect(),
            secondary_source_versions: p
                .secondary_source_versions()
                .iter()
                .map(|v| format!("{}: {}", v.source_identifier(), v.source_version()))
                .collect(),
            buildspec: if buildspec_inline {
                String::new()
            } else {
                buildspec
            },
            buildspec_inline,
            git_clone_depth: source.and_then(|s| s.git_clone_depth()),
            git_submodules: source
                .and_then(|s| s.git_submodules_config())
                .map(|g| g.fetch_submodules()),
            report_build_status: source.and_then(|s| s.report_build_status()),
            insecure_ssl: source.and_then(|s| s.insecure_ssl()),
            artifacts_location: text(artifacts.and_then(|a| a.location())),
            artifacts_path: text(artifacts.and_then(|a| a.path())),
            artifacts_name: text(artifacts.and_then(|a| a.name())),
            artifacts_namespace: text(
                artifacts
                    .and_then(|a| a.namespace_type())
                    .map(|n| n.as_str()),
            ),
            artifacts_packaging: text(artifacts.and_then(|a| a.packaging()).map(|n| n.as_str())),
            artifacts_encryption_disabled: artifacts.and_then(|a| a.encryption_disabled()),
            secondary_artifacts: p
                .secondary_artifacts()
                .iter()
                .map(|a| labeled(a.artifact_identifier(), a.r#type().as_str(), a.location()))
                .collect(),
            cache_type: text(cache.map(|c| c.r#type().as_str())),
            cache_location: text(cache.and_then(|c| c.location())),
            cache_modes: cache
                .map(|c| c.modes().iter().map(|m| m.as_str().to_string()).collect())
                .unwrap_or_default(),
            badge_enabled: badge.map(|b| b.badge_enabled()),
            badge_url: text(badge.and_then(|b| b.badge_request_url())),
            visibility: text(p.project_visibility().map(|v| v.as_str())),
            public_alias: text(p.public_project_alias()),
            resource_access_role: text(p.resource_access_role()),
            privileged: env.and_then(|e| e.privileged_mode()),
            image_pull_credentials: text(
                env.and_then(|e| e.image_pull_credentials_type())
                    .map(|t| t.as_str()),
            ),
            registry_credential: text(
                env.and_then(|e| e.registry_credential())
                    .map(|r| r.credential()),
            ),
            certificate: text(env.and_then(|e| e.certificate())),
            fleet: text(env.and_then(|e| e.fleet()).and_then(|f| f.fleet_arn())),
            vcpu: compute.and_then(|c| c.v_cpu()),
            memory: compute.and_then(|c| c.memory()),
            disk: compute.and_then(|c| c.disk()),
            machine_type: text(compute.and_then(|c| c.machine_type()).map(|m| m.as_str())),
            instance_type: text(compute.and_then(|c| c.instance_type())),
            concurrent_build_limit: p.concurrent_build_limit(),
            auto_retry_limit: p.auto_retry_limit(),
            batch: batch.is_some(),
            batch_service_role: text(batch.and_then(|b| b.service_role())),
            batch_combine_artifacts: batch.and_then(|b| b.combine_artifacts()),
            batch_timeout_minutes: batch.and_then(|b| b.timeout_in_mins()),
            batch_max_builds: restrictions.and_then(|r| r.maximum_builds_allowed()),
            batch_compute_types: restrictions
                .map(|r| r.compute_types_allowed().to_vec())
                .unwrap_or_default(),
            batch_report_mode: text(
                batch
                    .and_then(|b| b.batch_report_mode())
                    .map(|m| m.as_str()),
            ),
            cloudwatch_logs: text(cloudwatch.map(|c| c.status().as_str())),
            log_group: text(cloudwatch.and_then(|c| c.group_name())),
            log_stream_prefix: text(cloudwatch.and_then(|c| c.stream_name())),
            s3_logs: text(s3_logs.map(|s| s.status().as_str())),
            s3_logs_location: text(s3_logs.and_then(|s| s.location())),
            s3_logs_encryption_disabled: s3_logs.and_then(|s| s.encryption_disabled()),
            vpc_id: text(vpc.and_then(|v| v.vpc_id())),
            subnets: vpc.map(|v| v.subnets().to_vec()).unwrap_or_default(),
            security_groups: vpc
                .map(|v| v.security_group_ids().to_vec())
                .unwrap_or_default(),
            file_systems: p
                .file_system_locations()
                .iter()
                .map(|f| {
                    let kind = f.r#type().map(|t| t.as_str()).unwrap_or_default();
                    let at = labeled(f.identifier(), kind, f.location());
                    match f.mount_point().filter(|m| !m.is_empty()) {
                        Some(mount) => format!("{at} at {mount}"),
                        None => at,
                    }
                })
                .collect(),
        }
    }
}

impl Webhook {
    fn from_sdk(w: &aws_sdk_codebuild::types::Webhook) -> Self {
        let scope = w.scope_configuration().map(|s| {
            let name = match s.domain().filter(|d| !d.is_empty()) {
                Some(domain) => format!("{} ({domain})", s.name()),
                None => s.name().to_string(),
            };
            format!("{}: {name}", s.scope().as_str())
        });
        Self {
            payload_url: text(w.payload_url()),
            build_type: text(w.build_type().map(|t| t.as_str())),
            status: text(w.status().map(|s| s.as_str())),
            status_message: text(w.status_message()),
            scope: scope.unwrap_or_default(),
            manual_creation: w.manual_creation(),
            comment_approval: text(
                w.pull_request_build_policy()
                    .map(|p| p.requires_comment_approval().as_str()),
            ),
            filter_groups: w
                .filter_groups()
                .iter()
                .map(|group| {
                    group
                        .iter()
                        .map(|f| WebhookFilter {
                            filter_type: f.r#type().as_str().to_string(),
                            pattern: f.pattern().to_string(),
                            exclude: f.exclude_matched_pattern().unwrap_or(false),
                        })
                        .collect()
                })
                .collect(),
        }
    }
}

impl ProjectBuild {
    fn from_sdk(b: &Build) -> Self {
        let duration = seconds(b.start_time(), b.end_time());
        Self {
            id: text(b.id()),
            number: b.build_number(),
            status: text(b.build_status().map(|s| s.as_str())),
            source_version: text(b.resolved_source_version().or(b.source_version())),
            initiator: text(b.initiator()),
            started: crate::time::utc(b.start_time()),
            completed: crate::time::utc(b.end_time()),
            duration,
            current_phase: text(b.current_phase()),
            arn: text(b.arn()),
        }
    }
}

fn seconds(
    start: Option<&aws_smithy_types::DateTime>,
    end: Option<&aws_smithy_types::DateTime>,
) -> Option<i64> {
    match (start, end) {
        (Some(start), Some(end)) => Some(end.secs() - start.secs()),
        _ => None,
    }
}

impl BuildDetail {
    fn from_sdk(b: &Build) -> Self {
        let source = b.source();
        let environment = b.environment();
        let logs = b.logs();
        let artifact = |a: &aws_sdk_codebuild::types::BuildArtifacts| BuildArtifact {
            identifier: text(a.artifact_identifier()),
            location: text(a.location()),
            sha256: text(a.sha256_sum()),
            md5: text(a.md5_sum()),
        };
        Self {
            build: ProjectBuild::from_sdk(b),
            project: text(b.project_name()),
            complete: b.build_complete(),
            source_type: text(source.map(|s| s.r#type().as_str())),
            location: text(source.and_then(|s| s.location())),
            requested_version: text(b.source_version()),
            secondary_source_versions: b
                .secondary_source_versions()
                .iter()
                .map(|v| format!("{}: {}", v.source_identifier(), v.source_version()))
                .collect(),
            image: text(environment.map(|e| e.image())),
            compute_type: text(environment.map(|e| e.compute_type().as_str())),
            environment_type: text(environment.map(|e| e.r#type().as_str())),
            service_role: text(b.service_role()),
            timeout_minutes: b.timeout_in_minutes(),
            queued_timeout_minutes: b.queued_timeout_in_minutes(),
            encryption_key: text(b.encryption_key()),
            batch_arn: text(b.build_batch_arn()),
            log_group: text(logs.and_then(|l| l.group_name())),
            log_stream: text(logs.and_then(|l| l.stream_name())),
            log_link: text(logs.and_then(|l| l.deep_link())),
            s3_logs: text(logs.and_then(|l| l.s3_logs()).and_then(|s| s.location())),
            phases: b
                .phases()
                .iter()
                .map(|p| BuildPhase {
                    name: text(p.phase_type().map(|t| t.as_str())),
                    status: text(p.phase_status().map(|s| s.as_str())),
                    started: crate::time::utc(p.start_time()),
                    ended: crate::time::utc(p.end_time()),
                    duration: p
                        .duration_in_seconds()
                        .or_else(|| seconds(p.start_time(), p.end_time())),
                    context: p
                        .contexts()
                        .iter()
                        .filter_map(|c| c.message())
                        .filter(|m| !m.is_empty())
                        .collect::<Vec<_>>()
                        .join("; "),
                })
                .collect(),
            artifacts: b
                .artifacts()
                .into_iter()
                .chain(b.secondary_artifacts())
                .map(artifact)
                .filter(|a| !a.location.is_empty() || !a.identifier.is_empty())
                .collect(),
        }
    }
}

pub struct CodeBuildClient {
    config: AwsConfig,
}

impl CodeBuildClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    async fn projects(&self, names: &[String]) -> Result<Vec<Project>> {
        let call = self
            .config
            .codebuild_client()
            .batch_get_projects()
            .set_names(Some(names.to_vec()))
            .send();
        let out = bounded("CodeBuild BatchGetProjects", call).await?;
        Ok(out.projects().iter().map(Project::from_sdk).collect())
    }

    /// Every build project of the Region, by name.
    pub async fn list_projects(&self) -> Result<Vec<Project>> {
        let pages = self
            .config
            .codebuild_client()
            .list_projects()
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = bounded("CodeBuild ListProjects", pages).await?;
        let names: Vec<String> = pages
            .iter()
            .flat_map(|page| page.projects())
            .cloned()
            .collect();
        let mut projects = Vec::new();
        for batch in names.chunks(BATCH) {
            projects.extend(self.projects(batch).await?);
        }
        projects.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(projects)
    }

    /// One page of the batch builds of `name`, newest first, and the token of
    /// the next page (see [`window`]); the error alone when the read failed.
    pub async fn batches_page(
        &self,
        name: &str,
        token: Option<String>,
    ) -> std::result::Result<Page<ProjectBatch>, String> {
        let (api, skip) = split_token(token);
        let call = self
            .config
            .codebuild_client()
            .list_build_batches_for_project()
            .project_name(name)
            .sort_order(SortOrderType::Descending)
            .set_next_token(api.clone())
            .send();
        let out = section("CodeBuild ListBuildBatchesForProject", call).await?;
        let (ids, next) = window(out.ids(), api.as_deref(), out.next_token(), skip);
        if ids.is_empty() {
            return Ok((Vec::new(), next));
        }
        let call = self
            .config
            .codebuild_client()
            .batch_get_build_batches()
            .set_ids(Some(ids.clone()))
            .send();
        let out = section("CodeBuild BatchGetBuildBatches", call).await?;
        // Newest first, as ListBuildBatchesForProject ordered them.
        let rows = ids
            .iter()
            .filter_map(|id| {
                out.build_batches()
                    .iter()
                    .find(|b| b.id() == Some(id.as_str()))
            })
            .map(ProjectBatch::from_sdk)
            .collect();
        Ok((rows, next))
    }

    /// One page of the builds of `name`, newest first, and the token of the
    /// next page (see [`window`]); the error alone when the read failed.
    pub async fn builds_page(
        &self,
        name: &str,
        token: Option<String>,
    ) -> std::result::Result<Page<ProjectBuild>, String> {
        let (api, skip) = split_token(token);
        let call = self
            .config
            .codebuild_client()
            .list_builds_for_project()
            .project_name(name)
            .sort_order(SortOrderType::Descending)
            .set_next_token(api.clone())
            .send();
        let out = section("CodeBuild ListBuildsForProject", call).await?;
        let (ids, next) = window(out.ids(), api.as_deref(), out.next_token(), skip);
        if ids.is_empty() {
            return Ok((Vec::new(), next));
        }
        let call = self
            .config
            .codebuild_client()
            .batch_get_builds()
            .set_ids(Some(ids.clone()))
            .send();
        let out = section("CodeBuild BatchGetBuilds", call).await?;
        // Newest first, as ListBuildsForProject ordered them.
        let rows = ids
            .iter()
            .filter_map(|id| out.builds().iter().find(|b| b.id() == Some(id.as_str())))
            .map(ProjectBuild::from_sdk)
            .collect();
        Ok((rows, next))
    }

    /// The page of the build `id` (`{project}:{uuid}`).
    pub async fn build_details(&self, id: &str) -> Result<BuildPage> {
        let call = self
            .config
            .codebuild_client()
            .batch_get_builds()
            .ids(id)
            .send();
        let out = bounded("CodeBuild BatchGetBuilds", call).await?;
        let found = out
            .builds()
            .iter()
            .find(|b| b.id() == Some(id))
            .ok_or_else(|| anyhow!("CodeBuild build not found or not accessible: {id}"))?;
        let arns: Vec<String> = found.report_arns().iter().take(BATCH).cloned().collect();
        let reports = self.reports(&arns).await;
        Ok(BuildPage {
            build: BuildDetail::from_sdk(found),
            reports,
        })
    }

    /// The reports `arns`, in that order; none to read is none.
    async fn reports(&self, arns: &[String]) -> std::result::Result<Vec<BuildReport>, String> {
        if arns.is_empty() {
            return Ok(Vec::new());
        }
        let call = self
            .config
            .codebuild_client()
            .batch_get_reports()
            .set_report_arns(Some(arns.to_vec()))
            .send();
        let out = section("CodeBuild BatchGetReports", call).await?;
        Ok(arns
            .iter()
            .filter_map(|arn| out.reports().iter().find(|r| r.arn() == Some(arn.as_str())))
            .map(BuildReport::from_sdk)
            .collect())
    }

    /// The page of the project `name`: the project, read again. Its latest
    /// builds and batch builds are each read when their tab is first shown.
    pub async fn project_details(&self, name: &str) -> Result<ProjectDetail> {
        let names = [name.to_string()];
        let project = self
            .projects(&names)
            .await?
            .into_iter()
            .find(|p| p.name == name)
            .ok_or_else(|| anyhow!("CodeBuild project not found or not accessible: {name}"))?;
        Ok(ProjectDetail {
            project,
            builds: None,
            builds_next: None,
            batches: None,
            batches_next: None,
        })
    }
}

#[cfg(test)]
mod tests;
