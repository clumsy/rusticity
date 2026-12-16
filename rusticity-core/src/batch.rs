//! Read-only AWS Batch job queues, as the console Job queues list and queue
//! page show them: DescribeJobQueues, every page; then one queue with its
//! compute environments (DescribeComputeEnvironments) and its jobs
//! (ListJobs for each status, the latest [`JOBS`] of each), each failing on
//! its own; and one job with DescribeJobs. No job is ever submitted,
//! cancelled or terminated, and no queue or environment changed.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::{every_page, Capped};
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};
use aws_sdk_batch::types::JobStatus;
use aws_smithy_types::DateTime;

/// The pages read before a list stops.
const PAGES: usize = 500;
/// The jobs listed for each status. shortcut: older jobs of a status are
/// not listed; upgrade by paging ListJobs.
const JOBS: i32 = 100;
/// The job statuses the console lists, in its order.
const STATUSES: [JobStatus; 7] = [
    JobStatus::Submitted,
    JobStatus::Pending,
    JobStatus::Runnable,
    JobStatus::Starting,
    JobStatus::Running,
    JobStatus::Succeeded,
    JobStatus::Failed,
];
/// Where a job logs when its log configuration names no group.
const DEFAULT_LOG_GROUP: &str = "/aws/batch/job";

/// One job state time limit action of a queue.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimeLimitAction {
    /// The job state it watches, such as `RUNNABLE`.
    pub state: String,
    /// What it does, such as `CANCEL`.
    pub action: String,
    pub max_seconds: Option<i32>,
    pub reason: String,
}

/// One job queue, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JobQueue {
    pub name: String,
    pub arn: String,
    /// `ENABLED` or `DISABLED`.
    pub state: String,
    /// `VALID`, `INVALID`, `CREATING`, ...
    pub status: String,
    pub status_reason: String,
    pub priority: Option<i32>,
    /// `ECS`, `ECS_FARGATE`, `EKS`, ...; empty when not returned.
    pub queue_type: String,
    pub scheduling_policy_arn: String,
    /// The ARNs of the compute environments, in their order.
    pub compute_environments: Vec<String>,
    pub time_limit_actions: Vec<TimeLimitAction>,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

/// One compute environment of a queue.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComputeEnvironment {
    pub name: String,
    pub arn: String,
    /// Its place in the queue, from 1.
    pub order: Option<i32>,
    pub state: String,
    pub status: String,
    /// `MANAGED` or `UNMANAGED`.
    pub kind: String,
    /// `EC2`, `SPOT`, `FARGATE`, `FARGATE_SPOT`, ...
    pub provisioning: String,
    pub min_vcpus: Option<i32>,
    pub desired_vcpus: Option<i32>,
    pub max_vcpus: Option<i32>,
    pub instance_types: Vec<String>,
    pub allocation_strategy: String,
    pub service_role: String,
    pub instance_role: String,
    pub subnets: Vec<String>,
    pub security_groups: Vec<String>,
    pub ecs_cluster_arn: String,
    pub eks_cluster_arn: String,
    pub launch_template_id: String,
    pub launch_template_name: String,
}

/// One job, as the Jobs tab lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub name: String,
    pub arn: String,
    /// `RUNNING`, `FAILED`, ...
    pub status: String,
    pub status_reason: String,
    pub created: String,
    pub started: String,
    pub stopped: String,
    /// Whole seconds from start to stop; none while it runs.
    pub duration: Option<i64>,
}

/// The page of one queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobQueueDetail {
    pub queue: JobQueue,
    /// In the queue's order; the error alone when the read failed.
    pub compute_environments: std::result::Result<Vec<ComputeEnvironment>, String>,
    /// Newest first; the error alone when the read failed.
    pub jobs: std::result::Result<Capped<Job>, String>,
}

/// One attempt of a job.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Attempt {
    pub started: String,
    pub stopped: String,
    pub exit_code: Option<i32>,
    pub reason: String,
    pub log_stream: String,
}

/// The page of one job.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JobDetail {
    pub job: Job,
    pub queue: String,
    pub definition: String,
    pub image: String,
    /// `2` or `0.5`.
    pub vcpus: String,
    /// `4096 MiB` for ECS, as the Kubernetes limit for EKS.
    pub memory: String,
    pub exit_code: Option<i32>,
    pub log_stream: String,
    pub log_group: String,
    pub job_role: String,
    pub execution_role: String,
    pub attempts: Vec<Attempt>,
    /// The job IDs it waits for.
    pub dependencies: Vec<String>,
}

/// The name after `/` in an ARN's resource, `web` for `...:job-queue/web`.
pub fn resource_name(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

fn millis(ms: Option<i64>) -> String {
    ms.filter(|ms| *ms > 0)
        .map(DateTime::from_millis)
        .map(|t| utc(Some(&t)))
        .unwrap_or_default()
}

fn queue(q: &aws_sdk_batch::types::JobQueueDetail) -> JobQueue {
    let mut order: Vec<_> = q.compute_environment_order().to_vec();
    order.sort_by_key(|o| o.order());
    JobQueue {
        name: text(q.job_queue_name()),
        arn: text(q.job_queue_arn()),
        state: text(q.state().map(|s| s.as_str())),
        status: text(q.status().map(|s| s.as_str())),
        status_reason: text(q.status_reason()),
        priority: q.priority(),
        queue_type: text(q.job_queue_type().map(|t| t.as_str())),
        scheduling_policy_arn: text(q.scheduling_policy_arn()),
        compute_environments: order
            .iter()
            .map(|o| text(o.compute_environment()))
            .collect(),
        time_limit_actions: q
            .job_state_time_limit_actions()
            .iter()
            .map(|a| TimeLimitAction {
                state: text(a.state().map(|s| s.as_str())),
                action: text(a.action().map(|s| s.as_str())),
                max_seconds: a.max_time_seconds(),
                reason: text(a.reason()),
            })
            .collect(),
        tags: q
            .tags()
            .map(|t| crate::tags::sorted(t.iter()))
            .unwrap_or_default(),
    }
}

fn job(j: &aws_sdk_batch::types::JobSummary) -> Job {
    Job {
        id: text(j.job_id()),
        name: text(j.job_name()),
        arn: text(j.job_arn()),
        status: text(j.status().map(|s| s.as_str())),
        status_reason: text(j.status_reason()),
        created: millis(j.created_at()),
        started: millis(j.started_at()),
        stopped: millis(j.stopped_at()),
        duration: seconds(j.started_at(), j.stopped_at()),
    }
}

fn seconds(started: Option<i64>, stopped: Option<i64>) -> Option<i64> {
    match (started, stopped) {
        (Some(a), Some(b)) if a > 0 && b >= a => Some((b - a) / 1000),
        _ => None,
    }
}

fn environment(e: &aws_sdk_batch::types::ComputeEnvironmentDetail) -> ComputeEnvironment {
    let r = e.compute_resources();
    let template = r.and_then(|r| r.launch_template());
    ComputeEnvironment {
        name: text(e.compute_environment_name()),
        arn: text(e.compute_environment_arn()),
        order: None,
        state: text(e.state().map(|s| s.as_str())),
        status: text(e.status().map(|s| s.as_str())),
        kind: text(e.r#type().map(|s| s.as_str())),
        provisioning: text(r.and_then(|r| r.r#type()).map(|t| t.as_str())),
        min_vcpus: r.and_then(|r| r.minv_cpus()),
        desired_vcpus: r.and_then(|r| r.desiredv_cpus()),
        max_vcpus: r.and_then(|r| r.maxv_cpus()),
        instance_types: r.map(|r| r.instance_types().to_vec()).unwrap_or_default(),
        allocation_strategy: text(r.and_then(|r| r.allocation_strategy()).map(|a| a.as_str())),
        service_role: text(e.service_role()),
        instance_role: text(r.and_then(|r| r.instance_role())),
        subnets: r.map(|r| r.subnets().to_vec()).unwrap_or_default(),
        security_groups: r
            .map(|r| r.security_group_ids().to_vec())
            .unwrap_or_default(),
        ecs_cluster_arn: text(e.ecs_cluster_arn()),
        eks_cluster_arn: text(e.eks_configuration().and_then(|c| c.eks_cluster_arn())),
        launch_template_id: text(template.and_then(|t| t.launch_template_id())),
        launch_template_name: text(template.and_then(|t| t.launch_template_name())),
    }
}

fn detail(j: &aws_sdk_batch::types::JobDetail) -> JobDetail {
    use aws_sdk_batch::types::ResourceType;
    let container = j.container();
    let required = |kind: ResourceType| {
        container.and_then(|c| {
            c.resource_requirements()
                .iter()
                .find(|r| r.r#type() == Some(&kind))
                .and_then(|r| r.value())
                .map(str::to_string)
        })
    };
    let eks = j
        .eks_properties()
        .and_then(|p| p.pod_properties())
        .and_then(|p| p.containers().first());
    let limit = |key: &str| {
        eks.and_then(|c| c.resources())
            .and_then(|r| r.limits())
            .and_then(|l| l.get(key))
            .cloned()
    };
    let vcpus = required(ResourceType::Vcpu)
        .or_else(|| container.and_then(|c| c.vcpus()).map(|v| v.to_string()))
        .or_else(|| limit("cpu"))
        .unwrap_or_default();
    let memory = required(ResourceType::Memory)
        .or_else(|| container.and_then(|c| c.memory()).map(|m| m.to_string()))
        .map(|m| format!("{m} MiB"))
        .or_else(|| limit("memory"))
        .unwrap_or_default();
    let group = container
        .and_then(|c| c.log_configuration())
        .and_then(|l| l.options())
        .and_then(|o| o.get("awslogs-group"))
        .cloned()
        .unwrap_or_else(|| DEFAULT_LOG_GROUP.to_string());
    let mut attempts: Vec<Attempt> = j
        .attempts()
        .iter()
        .map(|a| {
            let c = a.container();
            Attempt {
                started: millis(a.started_at()),
                stopped: millis(a.stopped_at()),
                exit_code: c.and_then(|c| c.exit_code()),
                reason: [a.status_reason(), c.and_then(|c| c.reason())]
                    .into_iter()
                    .flatten()
                    .filter(|r| !r.is_empty())
                    .collect::<Vec<_>>()
                    .join(": "),
                log_stream: text(c.and_then(|c| c.log_stream_name())),
            }
        })
        .collect();
    attempts.extend(j.eks_attempts().iter().map(|a| {
        let c = a.containers().first();
        Attempt {
            started: millis(a.started_at()),
            stopped: millis(a.stopped_at()),
            exit_code: c.and_then(|c| c.exit_code()),
            reason: text(a.status_reason()),
            log_stream: String::new(),
        }
    }));
    JobDetail {
        job: Job {
            id: text(j.job_id()),
            name: text(j.job_name()),
            arn: text(j.job_arn()),
            status: text(j.status().map(|s| s.as_str())),
            status_reason: text(j.status_reason()),
            created: millis(j.created_at()),
            started: millis(j.started_at()),
            stopped: millis(j.stopped_at()),
            duration: seconds(j.started_at(), j.stopped_at()),
        },
        queue: text(j.job_queue()),
        definition: text(j.job_definition()),
        image: text(container.and_then(|c| c.image())),
        vcpus,
        memory,
        exit_code: container.and_then(|c| c.exit_code()),
        log_stream: text(container.and_then(|c| c.log_stream_name())),
        log_group: group,
        job_role: text(container.and_then(|c| c.job_role_arn())),
        execution_role: text(container.and_then(|c| c.execution_role_arn())),
        attempts,
        dependencies: j
            .depends_on()
            .iter()
            .filter_map(|d| d.job_id().map(str::to_string))
            .collect(),
    }
}

pub struct BatchClient {
    config: AwsConfig,
}

impl BatchClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every job queue, by name; `names` limits the read to those.
    async fn queues(&self, names: Option<&str>) -> Result<Vec<JobQueue>> {
        let client = self.config.batch_client();
        let what = "Batch DescribeJobQueues";
        let mut rows: Vec<JobQueue> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client
                .describe_job_queues()
                .set_job_queues(names.map(|n| vec![n.to_string()]))
                .set_next_token(token)
                .send();
            async move {
                let page = bounded(what, call).await?;
                let rows = page.job_queues().iter().map(queue).collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(rows)
    }

    pub async fn list_job_queues(&self) -> Result<Vec<JobQueue>> {
        self.queues(None).await
    }

    /// The queue `name`, read fresh.
    pub async fn job_queue(&self, name: &str) -> Result<JobQueue> {
        self.queues(Some(name))
            .await?
            .into_iter()
            .find(|q| !q.name.is_empty())
            .ok_or_else(|| anyhow!("Batch job queue not found or not accessible: {name}"))
    }

    /// The compute environments `arns`, in that order.
    async fn compute_environments(
        &self,
        arns: &[String],
    ) -> std::result::Result<Vec<ComputeEnvironment>, String> {
        if arns.is_empty() {
            return Ok(Vec::new());
        }
        let client = self.config.batch_client();
        let what = "Batch DescribeComputeEnvironments";
        let mut found: Vec<ComputeEnvironment> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .describe_compute_environments()
                .set_compute_environments(Some(arns.to_vec()))
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page.compute_environments().iter().map(environment);
                Ok((rows.collect(), page.next_token().map(str::to_string)))
            }
        })
        .await?;
        let mut ordered = Vec::new();
        for (at, arn) in arns.iter().enumerate() {
            if let Some(i) = found.iter().position(|e| &e.arn == arn) {
                let mut e = found.remove(i);
                e.order = Some(at as i32 + 1);
                ordered.push(e);
            }
        }
        Ok(ordered)
    }

    /// The latest jobs of every status of the queue, newest first, and
    /// whether they are all of them.
    async fn jobs(&self, queue: &str) -> std::result::Result<Capped<Job>, String> {
        let client = self.config.batch_client();
        let reads = STATUSES.iter().map(|status| {
            let call = client
                .list_jobs()
                .job_queue(queue)
                .job_status(status.clone())
                .max_results(JOBS)
                .send();
            async move {
                let out = section("Batch ListJobs", call).await?;
                let more = out.next_token().is_some_and(|t| !t.is_empty());
                let rows = out.job_summary_list().iter().map(job).collect::<Vec<_>>();
                Ok::<_, String>((rows, more))
            }
        });
        let mut jobs = Vec::new();
        let mut complete = true;
        for read in futures::future::join_all(reads).await {
            let (rows, more) = read?;
            jobs.extend(rows);
            complete &= !more;
        }
        // Timestamps read as text sort in time order.
        jobs.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.id.cmp(&a.id)));
        Ok(Capped {
            rows: jobs,
            complete,
        })
    }

    /// The page of the queue `name`: the queue, its compute environments and
    /// its jobs at once.
    pub async fn job_queue_details(&self, name: &str) -> Result<JobQueueDetail> {
        let queue = self.job_queue(name).await?;
        let (compute_environments, jobs) = tokio::join!(
            self.compute_environments(&queue.compute_environments),
            self.jobs(name)
        );
        Ok(JobQueueDetail {
            queue,
            compute_environments,
            jobs,
        })
    }

    /// The page of the job `id`.
    pub async fn job_details(&self, id: &str) -> Result<JobDetail> {
        let call = self.config.batch_client().describe_jobs().jobs(id).send();
        let out = bounded("Batch DescribeJobs", call).await?;
        out.jobs()
            .iter()
            .find(|j| !j.job_id().unwrap_or_default().is_empty())
            .map(detail)
            .ok_or_else(|| anyhow!("Batch job not found or not accessible: {id}"))
    }

    /// The compute environments of the queue `name`, for its related
    /// resources.
    pub async fn queue_environments(&self, name: &str) -> Result<Vec<ComputeEnvironment>> {
        let queue = self.job_queue(name).await?;
        self.compute_environments(&queue.compute_environments)
            .await
            .map_err(anyhow::Error::msg)
    }
}

#[cfg(test)]
mod tests;
