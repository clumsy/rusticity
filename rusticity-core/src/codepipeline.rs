//! Read-only CodePipeline pipelines, as the console Pipelines list and
//! pipeline page show them: ListPipelines, every page, for the list; then
//! GetPipeline for one pipeline, with its stage state (GetPipelineState),
//! its latest executions (one ListPipelineExecutions page, more on demand) and its tags
//! (ListTagsForResource), each failing on its own; then one execution of it
//! (GetPipelineExecution) with its action runs (ListActionExecutions, every
//! page), which fail on their own. Nothing is ever started, stopped, retried
//! or approved, and no action configuration or variable value is read out.
use crate::call::{bounded, section, Lazy};
use crate::config::AwsConfig;
use crate::pagination::{split_page, Page};
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_codepipeline::types::{
    PipelineExecutionSummary, PipelineSummary, StageConditionState, StageState,
};

/// The most items one List call returns.
const PAGE_SIZE: i32 = 100;
/// The executions a pipeline page shows: the latest, as the console does.
pub const EXECUTIONS: i32 = 25;

/// One pipeline, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pipeline {
    pub name: String,
    /// Built from the Region, account and name for a listed pipeline; as
    /// the API returns it on a pipeline page.
    pub arn: String,
    /// `V1` or `V2`.
    pub pipeline_type: String,
    /// `QUEUED`, `SUPERSEDED` or `PARALLEL`.
    pub execution_mode: String,
    pub version: Option<i32>,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub updated: String,
}

/// One action of a pipeline, in stage and run order, with its latest
/// execution.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PipelineAction {
    pub stage: String,
    /// Where its stage runs in the pipeline, from 0.
    pub stage_order: usize,
    pub name: String,
    /// `Source`, `Build`, `Deploy`, `Approval`, ...
    pub category: String,
    /// `CodeStarSourceConnection`, `CodeBuild`, `S3`, ...
    pub provider: String,
    pub run_order: Option<i32>,
    /// `InProgress`, `Succeeded`, `Failed` or `Abandoned`; empty when never
    /// run.
    pub status: String,
    pub summary: String,
    pub last_change: String,
    /// The latest execution status of its stage: `InProgress`, `Failed`, ...
    pub stage_status: String,
    /// `AWS`, `ThirdParty` or `Custom`.
    pub owner: String,
    pub execution_id: String,
    pub percent_complete: Option<i32>,
    pub external_url: String,
    /// `{code}: {message}` of its latest execution.
    pub error: String,
    pub current_revision: String,
    pub revision_url: String,
    pub input_artifacts: Vec<String>,
    pub output_artifacts: Vec<String>,
    pub namespace: String,
    pub region: String,
    pub role_arn: String,
    pub timeout_minutes: Option<i32>,
    /// Whether runs may enter its stage; `None` when not read.
    pub inbound_transition: Option<bool>,
    /// The latest status of each condition of its stage: `Succeeded`, ...
    pub before_entry: String,
    pub on_success: String,
    pub on_failure: String,
}

/// One execution of a pipeline.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PipelineExecution {
    pub id: String,
    /// `InProgress`, `Succeeded`, `Failed`, `Superseded`, ...
    pub status: String,
    pub status_summary: String,
    /// `Webhook`, `StartPipelineExecution`, ...
    pub trigger: String,
    /// `Source: Fix the build` for each source action.
    pub source_revisions: String,
    pub started: String,
    pub updated: String,
    /// Seconds from its start to its last update.
    pub duration: Option<i64>,
    /// What started it: a commit, a user ARN, ...
    pub trigger_detail: String,
    /// `QUEUED`, `SUPERSEDED` or `PARALLEL`.
    pub execution_mode: String,
    /// `STANDARD` or `ROLLBACK`.
    pub execution_type: String,
    /// The execution a rollback returned to.
    pub rollback_target: String,
    /// Why it was stopped.
    pub stop_reason: String,
}

/// Where a pipeline keeps its artifacts in one Region.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtifactStore {
    /// Empty for the pipeline's own Region.
    pub region: String,
    /// The S3 bucket.
    pub location: String,
    /// The KMS key; empty for the default key.
    pub key: String,
}

/// A pipeline-level variable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PipelineVariable {
    pub name: String,
    pub default: String,
    pub description: String,
}

/// One filter of a Git trigger: a push or a pull request filter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PipelineTrigger {
    /// `CodeStarSourceConnection`.
    pub provider: String,
    pub source_action: String,
    /// `Push` or `PullRequest`.
    pub event: String,
    /// `OPEN`, `UPDATED`, `CLOSED` of a pull request filter.
    pub pull_request_events: Vec<String>,
    pub branches_include: Vec<String>,
    pub branches_exclude: Vec<String>,
    pub tags_include: Vec<String>,
    pub tags_exclude: Vec<String>,
    pub file_paths_include: Vec<String>,
    pub file_paths_exclude: Vec<String>,
}

/// One source revision an execution ran.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExecutionRevision {
    /// The artifact, such as `SourceArtifact`.
    pub artifact: String,
    pub revision_id: String,
    /// Its first line, such as a commit message.
    pub summary: String,
    pub url: String,
    pub created: String,
}

/// One action run of an execution.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionRun {
    pub stage: String,
    pub action: String,
    /// `InProgress`, `Succeeded`, `Failed`, `Abandoned`.
    pub status: String,
    pub started: String,
    pub updated: String,
    /// Seconds from start to its last update.
    pub duration: Option<i64>,
    /// The external execution summary, such as a commit message.
    pub summary: String,
    pub provider: String,
    pub external_url: String,
    /// `{code}: {message}` when it failed.
    pub error: String,
    pub id: String,
    /// `{name} (s3://{bucket}/{key})` of each artifact it read.
    pub input_artifacts: Vec<String>,
    /// The same of each artifact it wrote.
    pub output_artifacts: Vec<String>,
    pub namespace: String,
    pub region: String,
    pub role_arn: String,
    /// Who or what last updated it.
    pub updated_by: String,
}

/// `{name} (s3://{bucket}/{key})`, without the parts not returned.
fn artifact(a: &aws_sdk_codepipeline::types::ArtifactDetail) -> String {
    let name = a.name().unwrap_or_default();
    let at = a.s3_location().map(|s| {
        format!(
            "s3://{}/{}",
            s.bucket().unwrap_or_default(),
            s.key().unwrap_or_default()
        )
    });
    match at {
        Some(at) if name.is_empty() => at,
        Some(at) => format!("{name} ({at})"),
        None => name.to_string(),
    }
}

/// The page of one execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionDetail {
    pub id: String,
    pub status: String,
    pub status_summary: String,
    pub pipeline_version: Option<i32>,
    pub trigger: String,
    pub trigger_detail: String,
    pub execution_mode: String,
    pub execution_type: String,
    pub rollback_target: String,
    pub revisions: Vec<ExecutionRevision>,
    /// By start time; the error alone when the read failed.
    pub actions: std::result::Result<Vec<ActionRun>, String>,
}

/// The page of one pipeline. Enum values keep the API names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineDetail {
    pub pipeline: Pipeline,
    pub role_arn: String,
    /// The S3 bucket of its artifacts.
    pub artifact_bucket: String,
    /// The KMS key of its artifacts; empty for the default key.
    pub artifact_key: String,
    pub stages: usize,
    /// By Region: the one store of a single-Region pipeline, else each.
    pub artifact_stores: Vec<ArtifactStore>,
    pub variables: Vec<PipelineVariable>,
    /// Each filter of each trigger, in declaration order.
    pub triggers: Vec<PipelineTrigger>,
    /// `2024-01-02 03:04:05 (UTC)` when polling for source changes stopped.
    pub polling_disabled: String,
    /// In stage and run order; the error alone when the state read failed.
    pub actions: std::result::Result<Vec<PipelineAction>, String>,
    /// The latest, newest first; the error alone when the read failed.
    pub executions: Lazy<Vec<PipelineExecution>>,
    /// The token of the next page of `executions`, when more remain.
    pub executions_next: Option<String>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: Lazy<Vec<(String, String)>>,
}

impl PipelineDetail {
    /// Put the first page of its executions, `page`, and its next token in.
    pub fn set_executions(&mut self, page: std::result::Result<Page<PipelineExecution>, String>) {
        let (executions, next) = split_page(page);
        self.executions = Some(executions);
        self.executions_next = next;
    }
}

/// `arn:aws:codepipeline:{region}:{account}:{name}`, empty while the
/// account is unknown.
fn arn(config: &AwsConfig, name: &str) -> String {
    crate::arn::regional(config, "codepipeline", name)
}

impl Pipeline {
    fn from_list(p: &PipelineSummary, config: &AwsConfig) -> Self {
        let name = text(p.name());
        Self {
            arn: arn(config, &name),
            pipeline_type: text(p.pipeline_type().map(|t| t.as_str())),
            execution_mode: text(p.execution_mode().map(|m| m.as_str())),
            version: p.version(),
            created: crate::time::utc(p.created()),
            updated: crate::time::utc(p.updated()),
            name,
        }
    }
}

impl PipelineExecution {
    fn from_sdk(e: &PipelineExecutionSummary) -> Self {
        let source_revisions = e
            .source_revisions()
            .iter()
            .map(|r| {
                let revision = r.revision_summary().or(r.revision_id()).unwrap_or_default();
                format!(
                    "{}: {}",
                    r.action_name(),
                    revision.lines().next().unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        Self {
            id: text(e.pipeline_execution_id()),
            status: text(e.status().map(|s| s.as_str())),
            status_summary: text(e.status_summary()),
            trigger: text(
                e.trigger()
                    .and_then(|t| t.trigger_type())
                    .map(|t| t.as_str()),
            ),
            source_revisions,
            started: crate::time::utc(e.start_time()),
            updated: crate::time::utc(e.last_update_time()),
            duration: seconds(e.start_time(), e.last_update_time()),
            trigger_detail: text(e.trigger().and_then(|t| t.trigger_detail())),
            execution_mode: text(e.execution_mode().map(|m| m.as_str())),
            execution_type: text(e.execution_type().map(|t| t.as_str())),
            rollback_target: text(
                e.rollback_metadata()
                    .and_then(|r| r.rollback_target_pipeline_execution_id()),
            ),
            stop_reason: text(e.stop_trigger().and_then(|s| s.reason())),
        }
    }
}

fn names(items: &[String]) -> Vec<String> {
    items.to_vec()
}

/// Each push and pull request filter of the Git triggers.
fn triggers(
    declared: &[aws_sdk_codepipeline::types::PipelineTriggerDeclaration],
) -> Vec<PipelineTrigger> {
    let mut rows = Vec::new();
    for trigger in declared {
        let Some(git) = trigger.git_configuration() else {
            continue;
        };
        let base = PipelineTrigger {
            provider: trigger.provider_type().as_str().to_string(),
            source_action: git.source_action_name().to_string(),
            ..Default::default()
        };
        for filter in git.push() {
            let branches = filter.branches();
            let tags = filter.tags();
            let paths = filter.file_paths();
            rows.push(PipelineTrigger {
                event: "Push".into(),
                branches_include: branches.map(|b| names(b.includes())).unwrap_or_default(),
                branches_exclude: branches.map(|b| names(b.excludes())).unwrap_or_default(),
                tags_include: tags.map(|t| names(t.includes())).unwrap_or_default(),
                tags_exclude: tags.map(|t| names(t.excludes())).unwrap_or_default(),
                file_paths_include: paths.map(|p| names(p.includes())).unwrap_or_default(),
                file_paths_exclude: paths.map(|p| names(p.excludes())).unwrap_or_default(),
                ..base.clone()
            });
        }
        for filter in git.pull_request() {
            let branches = filter.branches();
            let paths = filter.file_paths();
            rows.push(PipelineTrigger {
                event: "PullRequest".into(),
                pull_request_events: filter
                    .events()
                    .iter()
                    .map(|e| e.as_str().to_string())
                    .collect(),
                branches_include: branches.map(|b| names(b.includes())).unwrap_or_default(),
                branches_exclude: branches.map(|b| names(b.excludes())).unwrap_or_default(),
                file_paths_include: paths.map(|p| names(p.includes())).unwrap_or_default(),
                file_paths_exclude: paths.map(|p| names(p.excludes())).unwrap_or_default(),
                ..base.clone()
            });
        }
    }
    rows
}

/// `{code}: {message}`, or the one returned.
fn error_text(e: &aws_sdk_codepipeline::types::ErrorDetails) -> String {
    match (
        e.code().unwrap_or_default(),
        e.message().unwrap_or_default(),
    ) {
        ("", message) => message.to_string(),
        (code, "") => code.to_string(),
        (code, message) => format!("{code}: {message}"),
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

pub struct CodePipelineClient {
    config: AwsConfig,
}

impl CodePipelineClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every pipeline of the Region, by name.
    pub async fn list_pipelines(&self) -> Result<Vec<Pipeline>> {
        let pages = self
            .config
            .codepipeline_client()
            .list_pipelines()
            .max_results(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = bounded("CodePipeline ListPipelines", pages).await?;
        let mut pipelines: Vec<Pipeline> = pages
            .iter()
            .flat_map(|page| page.pipelines())
            .map(|p| Pipeline::from_list(p, &self.config))
            .collect();
        pipelines.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(pipelines)
    }

    async fn state(&self, name: &str) -> std::result::Result<Vec<StageState>, String> {
        let call = self
            .config
            .codepipeline_client()
            .get_pipeline_state()
            .name(name)
            .send();
        let out = section("CodePipeline GetPipelineState", call).await?;
        Ok(out.stage_states().to_vec())
    }

    /// One page of the executions of `name`, newest first, from `token`.
    pub async fn executions_page(
        &self,
        name: &str,
        token: Option<String>,
    ) -> std::result::Result<Page<PipelineExecution>, String> {
        let call = self
            .config
            .codepipeline_client()
            .list_pipeline_executions()
            .pipeline_name(name)
            .max_results(EXECUTIONS)
            .set_next_token(token)
            .send();
        let out = section("CodePipeline ListPipelineExecutions", call).await?;
        let rows = out
            .pipeline_execution_summaries()
            .iter()
            .map(PipelineExecution::from_sdk)
            .collect();
        Ok((rows, out.next_token().map(str::to_string)))
    }

    pub async fn tags(&self, arn: &str) -> std::result::Result<Vec<(String, String)>, String> {
        if arn.is_empty() {
            return Err("CodePipeline ListTagsForResource: the pipeline ARN is unknown".into());
        }
        let pages = self
            .config
            .codepipeline_client()
            .list_tags_for_resource()
            .resource_arn(arn)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = section("CodePipeline ListTagsForResource", pages).await?;
        Ok(crate::tags::sorted(
            pages
                .iter()
                .flat_map(|page| page.tags())
                .map(|t| (t.key(), t.value())),
        ))
    }

    async fn action_runs(
        &self,
        name: &str,
        id: &str,
    ) -> std::result::Result<Vec<ActionRun>, String> {
        let filter = aws_sdk_codepipeline::types::ActionExecutionFilter::builder()
            .pipeline_execution_id(id)
            .build();
        let pages = self
            .config
            .codepipeline_client()
            .list_action_executions()
            .pipeline_name(name)
            .filter(filter)
            .max_results(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = section("CodePipeline ListActionExecutions", pages).await?;
        let mut runs: Vec<(i64, ActionRun)> = pages
            .iter()
            .flat_map(|page| page.action_execution_details())
            .map(|a| {
                let result = a.output().and_then(|o| o.execution_result());
                let run = ActionRun {
                    stage: text(a.stage_name()),
                    action: text(a.action_name()),
                    status: text(a.status().map(|s| s.as_str())),
                    started: crate::time::utc(a.start_time()),
                    updated: crate::time::utc(a.last_update_time()),
                    duration: seconds(a.start_time(), a.last_update_time()),
                    summary: text(result.and_then(|r| r.external_execution_summary())),
                    provider: text(
                        a.input()
                            .and_then(|i| i.action_type_id())
                            .map(|t| t.provider()),
                    ),
                    external_url: text(result.and_then(|r| r.external_execution_url())),
                    error: result
                        .and_then(|r| r.error_details())
                        .map(error_text)
                        .unwrap_or_default(),
                    id: text(a.action_execution_id()),
                    input_artifacts: a
                        .input()
                        .map(|i| i.input_artifacts().iter().map(artifact).collect())
                        .unwrap_or_default(),
                    output_artifacts: a
                        .output()
                        .map(|o| o.output_artifacts().iter().map(artifact).collect())
                        .unwrap_or_default(),
                    namespace: text(a.input().and_then(|i| i.namespace())),
                    region: text(a.input().and_then(|i| i.region())),
                    role_arn: text(a.input().and_then(|i| i.role_arn())),
                    updated_by: text(a.updated_by()),
                };
                (a.start_time().map_or(i64::MAX, |t| t.secs()), run)
            })
            .collect();
        // In the order they started, as the console timeline lists them.
        runs.sort_by_key(|(start, _)| *start);
        Ok(runs.into_iter().map(|(_, run)| run).collect())
    }

    /// The page of the execution `id` of the pipeline `name`: the
    /// execution and its action runs at once.
    pub async fn execution_details(&self, name: &str, id: &str) -> Result<ExecutionDetail> {
        let call = self
            .config
            .codepipeline_client()
            .get_pipeline_execution()
            .pipeline_name(name)
            .pipeline_execution_id(id)
            .send();
        let (out, actions) = tokio::join!(
            bounded("CodePipeline GetPipelineExecution", call),
            self.action_runs(name, id)
        );
        let out = out?;
        let e = out
            .pipeline_execution()
            .filter(|e| e.pipeline_execution_id().is_some_and(|i| !i.is_empty()))
            .ok_or_else(|| anyhow!("CodePipeline execution not found or not accessible: {id}"))?;
        Ok(ExecutionDetail {
            id: text(e.pipeline_execution_id()),
            status: text(e.status().map(|s| s.as_str())),
            status_summary: text(e.status_summary()),
            pipeline_version: e.pipeline_version(),
            trigger: text(
                e.trigger()
                    .and_then(|t| t.trigger_type())
                    .map(|t| t.as_str()),
            ),
            trigger_detail: text(e.trigger().and_then(|t| t.trigger_detail())),
            execution_mode: text(e.execution_mode().map(|m| m.as_str())),
            execution_type: text(e.execution_type().map(|t| t.as_str())),
            rollback_target: text(
                e.rollback_metadata()
                    .and_then(|r| r.rollback_target_pipeline_execution_id()),
            ),
            revisions: e
                .artifact_revisions()
                .iter()
                .map(|r| ExecutionRevision {
                    artifact: text(r.name()),
                    revision_id: text(r.revision_id()),
                    summary: r
                        .revision_summary()
                        .unwrap_or_default()
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_string(),
                    url: text(r.revision_url()),
                    created: crate::time::utc(r.created()),
                })
                .collect(),
            actions,
        })
    }

    /// The page of the pipeline `name`: the pipeline and its stage state at
    /// once. Its latest executions and its tags are each read when their tab
    /// is first shown.
    pub async fn pipeline_details(&self, name: &str) -> Result<PipelineDetail> {
        let call = self
            .config
            .codepipeline_client()
            .get_pipeline()
            .name(name)
            .send();
        let (out, state) =
            tokio::join!(bounded("CodePipeline GetPipeline", call), self.state(name));
        let out = out?;
        // The SDK fills in a declaration the response left out: one without
        // a name is none.
        let declaration = out
            .pipeline()
            .filter(|p| !p.name().is_empty())
            .ok_or_else(|| anyhow!("CodePipeline pipeline not found or not accessible: {name}"))?;
        let metadata = out.metadata();
        let pipeline = Pipeline {
            name: declaration.name().to_string(),
            arn: metadata
                .and_then(|m| m.pipeline_arn())
                .map_or_else(|| arn(&self.config, name), str::to_string),
            pipeline_type: text(declaration.pipeline_type().map(|t| t.as_str())),
            execution_mode: text(declaration.execution_mode().map(|m| m.as_str())),
            version: declaration.version(),
            created: crate::time::utc(metadata.and_then(|m| m.created())),
            updated: crate::time::utc(metadata.and_then(|m| m.updated())),
        };
        let actions = state.map(|states| {
            let mut actions = Vec::new();
            for (stage_order, stage) in declaration.stages().iter().enumerate() {
                let stage_state = states.iter().find(|s| s.stage_name() == Some(stage.name()));
                let condition = |state: Option<&StageConditionState>| {
                    text(
                        state
                            .and_then(|c| c.latest_execution())
                            .and_then(|e| e.status())
                            .map(|s| s.as_str()),
                    )
                };
                for action in stage.actions() {
                    let action_state = stage_state.and_then(|s| {
                        s.action_states()
                            .iter()
                            .find(|a| a.action_name() == Some(action.name()))
                    });
                    let latest = action_state.and_then(|a| a.latest_execution());
                    let error = latest.and_then(|l| l.error_details()).map(error_text);
                    let kind = action.action_type_id();
                    actions.push(PipelineAction {
                        stage: stage.name().to_string(),
                        stage_order,
                        name: action.name().to_string(),
                        category: text(kind.map(|k| k.category().as_str())),
                        provider: text(kind.map(|k| k.provider())),
                        run_order: action.run_order(),
                        status: text(latest.and_then(|l| l.status()).map(|s| s.as_str())),
                        summary: text(latest.and_then(|l| l.summary())),
                        last_change: crate::time::utc(latest.and_then(|l| l.last_status_change())),
                        stage_status: text(
                            stage_state
                                .and_then(|s| s.latest_execution())
                                .map(|e| e.status().as_str()),
                        ),
                        owner: text(kind.map(|k| k.owner().as_str())),
                        execution_id: text(latest.and_then(|l| l.action_execution_id())),
                        percent_complete: latest.and_then(|l| l.percent_complete()),
                        external_url: text(latest.and_then(|l| l.external_execution_url())),
                        error: error.unwrap_or_default(),
                        current_revision: text(
                            action_state
                                .and_then(|a| a.current_revision())
                                .map(|r| r.revision_id()),
                        ),
                        revision_url: text(action_state.and_then(|a| a.revision_url())),
                        input_artifacts: action
                            .input_artifacts()
                            .iter()
                            .map(|a| a.name().to_string())
                            .collect(),
                        output_artifacts: action
                            .output_artifacts()
                            .iter()
                            .map(|a| a.name().to_string())
                            .collect(),
                        namespace: text(action.namespace()),
                        region: text(action.region()),
                        role_arn: text(action.role_arn()),
                        timeout_minutes: action.timeout_in_minutes(),
                        inbound_transition: stage_state
                            .and_then(|s| s.inbound_transition_state())
                            .map(|t| t.enabled()),
                        before_entry: condition(
                            stage_state.and_then(|s| s.before_entry_condition_state()),
                        ),
                        on_success: condition(
                            stage_state.and_then(|s| s.on_success_condition_state()),
                        ),
                        on_failure: condition(
                            stage_state.and_then(|s| s.on_failure_condition_state()),
                        ),
                    });
                }
            }
            actions
        });
        let store = declaration.artifact_store();
        let mut artifact_stores: Vec<ArtifactStore> = match declaration.artifact_stores() {
            Some(stores) if !stores.is_empty() => stores
                .iter()
                .map(|(region, s)| ArtifactStore {
                    region: region.clone(),
                    location: s.location().to_string(),
                    key: text(s.encryption_key().map(|k| k.id())),
                })
                .collect(),
            _ => store
                .map(|s| ArtifactStore {
                    region: String::new(),
                    location: s.location().to_string(),
                    key: text(s.encryption_key().map(|k| k.id())),
                })
                .into_iter()
                .collect(),
        };
        artifact_stores.sort_by(|a, b| a.region.cmp(&b.region));
        let variables = declaration
            .variables()
            .iter()
            .map(|v| PipelineVariable {
                name: v.name().to_string(),
                default: text(v.default_value()),
                description: text(v.description()),
            })
            .collect();
        Ok(PipelineDetail {
            role_arn: declaration.role_arn().to_string(),
            artifact_bucket: store.map(|s| s.location().to_string()).unwrap_or_default(),
            artifact_key: text(store.and_then(|s| s.encryption_key()).map(|k| k.id())),
            stages: declaration.stages().len(),
            artifact_stores,
            variables,
            triggers: triggers(declaration.triggers()),
            polling_disabled: crate::time::utc(metadata.and_then(|m| m.polling_disabled_at())),
            pipeline,
            actions,
            executions: None,
            executions_next: None,
            tags: None,
        })
    }
}

#[cfg(test)]
mod tests;
