//! Read-only AWS Glue ETL jobs, as the console ETL jobs list and job page
//! show them: GetJobs, every page; then GetJob for one, with its latest
//! runs (GetJobRuns), the triggers that start it (GetTriggers) and its tags
//! (GetTags), each failing on its own. Of a job's arguments only a fixed
//! list of console settings is read (never a free-form one: arguments can
//! hold secrets), and nothing runs.
use crate::call::{bounded, section, Lazy};
use crate::config::AwsConfig;
use crate::pagination::{every_page, split_page, Page};
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};
use aws_sdk_glue::types::{Job, JobRun, Trigger};

/// The most jobs one GetJobs call returns.
const PAGE_SIZE: i32 = 200;
/// The pages read before a list stops.
const PAGES: usize = 100;
/// The runs a job page shows: one GetJobRuns page, more on demand.
const RUNS: i32 = 25;
/// The pages of triggers read for one job.
const TRIGGER_PAGES: usize = 20;

/// One job. Empty strings and `None` are fields the API did not return;
/// never its arguments.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GlueJob {
    pub name: String,
    /// Built from the Region, account and name: the API names none.
    pub arn: String,
    pub description: String,
    /// `glueetl` (Spark), `gluestreaming`, `pythonshell` or `glueray`.
    pub command: String,
    pub script_location: String,
    pub python_version: String,
    /// `4.0`.
    pub glue_version: String,
    /// `G.1X`, `G.2X`, `Z.2X`, ...
    pub worker_type: String,
    pub workers: Option<i32>,
    /// DPUs of a job with no worker type.
    pub max_capacity: Option<f64>,
    /// Minutes.
    pub timeout: Option<i32>,
    pub max_retries: i32,
    pub role: String,
    pub security_configuration: String,
    pub connections: Vec<String>,
    /// `STANDARD` or `FLEX`.
    pub execution_class: String,
    /// `SCRIPT`, `VISUAL` or `NOTEBOOK`.
    pub job_mode: String,
    pub created: String,
    pub modified: String,
    pub queuing: Option<bool>,
    pub log_uri: String,
    /// Runs of the job at once.
    pub max_concurrency: Option<i32>,
    /// Minutes a run may be delayed before a notification.
    pub notify_delay_after: Option<i32>,
    pub maintenance_window: String,
    pub profile_name: String,
    /// The console settings the job keeps in its default arguments; only
    /// these keys are read, see [`SETTINGS`].
    pub settings: Settings,
}

/// The values of the default arguments the console shows as settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// `python` or `scala`.
    pub language: String,
    /// `job-bookmark-enable`, `job-bookmark-disable` or `job-bookmark-pause`.
    pub bookmark: String,
    pub spark_ui: String,
    pub spark_ui_path: String,
    pub temp_dir: String,
    pub continuous_logging: String,
    pub hive_metastore: String,
    pub py_files: String,
    pub files: String,
    pub jars: String,
    pub auto_scaling: String,
}

/// One trigger that starts a job.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GlueTrigger {
    pub name: String,
    /// `SCHEDULED`, `CONDITIONAL`, `ON_DEMAND` or `EVENT`.
    pub kind: String,
    /// `CREATED`, `ACTIVATED`, ...
    pub state: String,
    /// A cron expression.
    pub schedule: String,
    pub description: String,
    pub workflow: String,
}

/// One run of a job, without its arguments.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GlueJobRun {
    pub id: String,
    pub attempt: i32,
    /// `STARTING`, `RUNNING`, `SUCCEEDED`, `FAILED`, `TIMEOUT`, ...
    pub state: String,
    pub trigger: String,
    pub started: String,
    pub completed: String,
    /// Seconds.
    pub execution_time: i32,
    pub workers: Option<i32>,
    pub worker_type: String,
    pub previous_run_id: String,
    pub modified: String,
    pub glue_version: String,
    pub execution_class: String,
    pub security_configuration: String,
    pub timeout: Option<i32>,
    pub max_capacity: Option<f64>,
    /// DPU-seconds.
    pub dpu_seconds: Option<f64>,
    pub error: String,
    pub state_detail: String,
    pub log_group: String,
}

/// The page of one job.
#[derive(Debug, Clone, PartialEq)]
pub struct GlueJobDetail {
    pub job: GlueJob,
    /// Latest first; the error alone when the read failed.
    pub runs: Lazy<Vec<GlueJobRun>>,
    /// The token of the next page of `runs`, when more remain.
    pub runs_next: Option<String>,
    /// The triggers that start it, by name; the error alone when the read
    /// failed.
    pub triggers: Lazy<Vec<GlueTrigger>>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: Lazy<Vec<(String, String)>>,
}

impl GlueJobDetail {
    /// Put the first page of its runs, `page`, and its next token in.
    pub fn set_runs(&mut self, page: std::result::Result<Page<GlueJobRun>, String>) {
        let (runs, next) = split_page(page);
        self.runs = Some(runs);
        self.runs_next = next;
    }
}

impl Settings {
    /// Only the keys of the console settings are looked up.
    fn from_arguments(args: Option<&std::collections::HashMap<String, String>>) -> Self {
        let get = |key: &str| text(args.and_then(|a| a.get(key)).map(String::as_str));
        Self {
            language: get("--job-language"),
            bookmark: get("--job-bookmark-option"),
            spark_ui: get("--enable-spark-ui"),
            spark_ui_path: get("--spark-event-logs-path"),
            temp_dir: get("--TempDir"),
            continuous_logging: get("--enable-continuous-cloudwatch-log"),
            hive_metastore: get("--enable-glue-datacatalog"),
            py_files: get("--extra-py-files"),
            files: get("--extra-files"),
            jars: get("--extra-jars"),
            auto_scaling: get("--enable-auto-scaling"),
        }
    }
}

impl GlueTrigger {
    fn from_sdk(t: &Trigger) -> Self {
        Self {
            name: text(t.name()),
            kind: text(t.r#type().map(|k| k.as_str())),
            state: text(t.state().map(|s| s.as_str())),
            schedule: text(t.schedule()),
            description: text(t.description()),
            workflow: text(t.workflow_name()),
        }
    }
}

impl GlueJob {
    fn from_sdk(j: &Job, arn: String) -> Self {
        let command = j.command();
        Self {
            name: text(j.name()),
            arn,
            description: text(j.description()),
            command: text(command.and_then(|c| c.name())),
            script_location: text(command.and_then(|c| c.script_location())),
            python_version: text(command.and_then(|c| c.python_version())),
            glue_version: text(j.glue_version()),
            worker_type: text(j.worker_type().map(|w| w.as_str())),
            workers: j.number_of_workers(),
            max_capacity: j.max_capacity(),
            timeout: j.timeout(),
            max_retries: j.max_retries(),
            role: text(j.role()),
            security_configuration: text(j.security_configuration()),
            connections: j
                .connections()
                .map(|c| c.connections().to_vec())
                .unwrap_or_default(),
            execution_class: text(j.execution_class().map(|e| e.as_str())),
            job_mode: text(j.job_mode().map(|m| m.as_str())),
            created: utc(j.created_on()),
            modified: utc(j.last_modified_on()),
            queuing: j.job_run_queuing_enabled(),
            log_uri: text(j.log_uri()),
            max_concurrency: j.execution_property().map(|e| e.max_concurrent_runs()),
            notify_delay_after: j
                .notification_property()
                .and_then(|n| n.notify_delay_after()),
            maintenance_window: text(j.maintenance_window()),
            profile_name: text(j.profile_name()),
            settings: Settings::from_arguments(j.default_arguments()),
        }
    }
}

impl GlueJobRun {
    fn from_sdk(r: &JobRun) -> Self {
        Self {
            id: text(r.id()),
            attempt: r.attempt(),
            state: text(r.job_run_state().map(|s| s.as_str())),
            trigger: text(r.trigger_name()),
            started: utc(r.started_on()),
            completed: utc(r.completed_on()),
            execution_time: r.execution_time(),
            workers: r.number_of_workers(),
            worker_type: text(r.worker_type().map(|w| w.as_str())),
            previous_run_id: text(r.previous_run_id()),
            modified: utc(r.last_modified_on()),
            glue_version: text(r.glue_version()),
            execution_class: text(r.execution_class().map(|e| e.as_str())),
            security_configuration: text(r.security_configuration()),
            timeout: r.timeout(),
            max_capacity: r.max_capacity(),
            dpu_seconds: r.dpu_seconds(),
            error: text(r.error_message()),
            state_detail: text(r.state_detail()),
            log_group: text(r.log_group_name()),
        }
    }
}

pub struct GlueClient {
    config: AwsConfig,
}

impl GlueClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    pub fn arn(&self, name: &str) -> String {
        crate::arn::regional(&self.config, "glue", &format!("job/{name}"))
    }

    /// Every job of the Region, by name.
    pub async fn list_jobs(&self) -> Result<Vec<GlueJob>> {
        let client = self.config.glue_client();
        let what = "Glue GetJobs";
        let mut jobs: Vec<GlueJob> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client
                .get_jobs()
                .max_results(PAGE_SIZE)
                .set_next_token(token)
                .send();
            async move {
                let page = bounded(what, call).await?;
                let jobs = page
                    .jobs()
                    .iter()
                    .map(|j| GlueJob::from_sdk(j, self.arn(j.name().unwrap_or_default())))
                    .collect();
                Ok((jobs, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        jobs.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(jobs)
    }

    /// The job `name`, read fresh.
    pub async fn job(&self, name: &str) -> Result<GlueJob> {
        let call = self.config.glue_client().get_job().job_name(name).send();
        let out = bounded("Glue GetJob", call).await?;
        out.job()
            .filter(|j| !j.name().unwrap_or_default().is_empty())
            .map(|j| GlueJob::from_sdk(j, self.arn(name)))
            .ok_or_else(|| anyhow!("Glue job not found or not accessible: {name}"))
    }

    /// One page of the runs of `name`, latest first, from `token`.
    pub async fn runs_page(
        &self,
        name: &str,
        token: Option<String>,
    ) -> std::result::Result<Page<GlueJobRun>, String> {
        let call = self
            .config
            .glue_client()
            .get_job_runs()
            .job_name(name)
            .max_results(RUNS)
            .set_next_token(token)
            .send();
        let out = section("Glue GetJobRuns", call).await?;
        let mut runs: Vec<GlueJobRun> = out.job_runs().iter().map(GlueJobRun::from_sdk).collect();
        // `2024-01-02 03:04:05 (UTC)` sorts as its time.
        runs.sort_by(|a, b| b.started.cmp(&a.started));
        Ok((runs, out.next_token().map(str::to_string)))
    }

    /// The triggers that start the job, every page, by name.
    pub async fn triggers(&self, name: &str) -> std::result::Result<Vec<GlueTrigger>, String> {
        let client = self.config.glue_client();
        let what = "Glue GetTriggers";
        let mut triggers: Vec<GlueTrigger> =
            every_page(what, TRIGGER_PAGES, String::from, |token| {
                let call = client
                    .get_triggers()
                    .dependent_job_name(name)
                    .set_next_token(token)
                    .send();
                async move {
                    let page = section(what, call).await?;
                    let rows = page.triggers().iter().map(GlueTrigger::from_sdk).collect();
                    Ok((rows, page.next_token().map(str::to_string)))
                }
            })
            .await?;
        triggers.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(triggers)
    }

    pub async fn tags(&self, arn: &str) -> std::result::Result<Vec<(String, String)>, String> {
        if arn.is_empty() {
            return Err("Glue GetTags: the account is unknown".into());
        }
        let call = self
            .config
            .glue_client()
            .get_tags()
            .resource_arn(arn)
            .send();
        let out = section("Glue GetTags", call).await?;
        Ok(crate::tags::sorted(out.tags().into_iter().flatten()))
    }

    /// The page of the job `name`: the job, read again. Its latest runs,
    /// its triggers and its tags are each read when their tab is first
    /// shown.
    pub async fn job_details(&self, name: &str) -> Result<GlueJobDetail> {
        Ok(GlueJobDetail {
            job: self.job(name).await?,
            runs: None,
            runs_next: None,
            triggers: None,
            tags: None,
        })
    }
}

#[cfg(test)]
mod tests;
