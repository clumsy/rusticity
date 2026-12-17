use super::{resource_name, Job, JobQueueDetail};
use crate::config::AwsConfig;
use crate::BatchClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const QUEUE: &str = "arn:aws:batch:us-east-2:999999999999:job-queue/work";
const ENV_A: &str = "arn:aws:batch:us-east-2:999999999999:compute-environment/spot";
const ENV_B: &str = "arn:aws:batch:us-east-2:999999999999:compute-environment/ondemand";

fn queue(name: &str) -> String {
    format!(
        r#"{{"jobQueueName":"{name}","jobQueueArn":"arn:aws:batch:us-east-2:999999999999:job-queue/{name}",
"state":"ENABLED","status":"VALID","statusReason":"JobQueue Healthy","priority":10,"jobQueueType":"ECS",
"schedulingPolicyArn":"arn:aws:batch:us-east-2:999999999999:scheduling-policy/fair",
"computeEnvironmentOrder":[{{"order":2,"computeEnvironment":"{ENV_B}"}},{{"order":1,"computeEnvironment":"{ENV_A}"}}],
"jobStateTimeLimitActions":[{{"reason":"CAPACITY:INSUFFICIENT_INSTANCE_CAPACITY","state":"RUNNABLE","maxTimeSeconds":600,"action":"CANCEL"}}],
"tags":{{"team":"data","env":"prod"}}}}"#
    )
}

fn denied(operation: &str) -> (u16, String) {
    (
        403,
        format!(
            r#"{{"__type":"AccessDeniedException","message":"not allowed: batch:{operation}"}}"#
        ),
    )
}

fn summary(id: &str, status: &str, created: i64) -> String {
    format!(
        r#"{{"jobId":"{id}","jobName":"n-{id}","jobArn":"arn:aws:batch:us-east-2:999999999999:job/{id}",
"status":"{status}","createdAt":{created},"startedAt":1700000100000,"stoppedAt":1700000160000,"jobDefinition":"d"}}"#
    )
}

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "describejobqueues" if body.contains("t2") => {
            (200, format!(r#"{{"jobQueues":[{}]}}"#, queue("alpha")))
        }
        "describejobqueues" if body.contains("work") => {
            (200, format!(r#"{{"jobQueues":[{}]}}"#, queue("work")))
        }
        "describejobqueues" => (
            200,
            format!(r#"{{"jobQueues":[{}],"nextToken":"t2"}}"#, queue("work")),
        ),
        "describecomputeenvironments" => (
            200,
            format!(
                r#"{{"computeEnvironments":[
{{"computeEnvironmentName":"ondemand","computeEnvironmentArn":"{ENV_B}","state":"ENABLED","status":"VALID","type":"MANAGED",
"serviceRole":"arn:aws:iam::999999999999:role/service","ecsClusterArn":"arn:aws:ecs:us-east-2:999999999999:cluster/c2",
"computeResources":{{"type":"EC2","minvCpus":0,"desiredvCpus":4,"maxvCpus":64,"instanceTypes":["m5","c5"],"allocationStrategy":"BEST_FIT_PROGRESSIVE",
"subnets":["subnet-1"],"securityGroupIds":["sg-1"],"instanceRole":"arn:aws:iam::999999999999:instance-profile/ecsInstance",
"launchTemplate":{{"launchTemplateId":"lt-1","launchTemplateName":"tpl"}},"tags":{{}}}}}},
{{"computeEnvironmentName":"spot","computeEnvironmentArn":"{ENV_A}","state":"DISABLED","status":"VALID","type":"MANAGED",
"computeResources":{{"type":"SPOT","minvCpus":0,"maxvCpus":16,"instanceTypes":["optimal"],"subnets":[],"securityGroupIds":[]}}}}]}}"#
            ),
        ),
        "listjobs" if body.contains("FAILED") => (
            200,
            format!(r#"{{"jobSummaryList":[{}]}}"#, summary("f1", "FAILED", 1700000300000)),
        ),
        "listjobs" if body.contains("RUNNING") => (
            200,
            r#"{"jobSummaryList":[{"jobId":"r1","jobName":"n-r1","status":"RUNNING","createdAt":1700000500000,"startedAt":1700000600000}]}"#.into(),
        ),
        "listjobs" if body.contains("SUCCEEDED") => (
            200,
            format!(r#"{{"jobSummaryList":[{}]}}"#, summary("s1", "SUCCEEDED", 1700000100000)),
        ),
        "listjobs" => (200, r#"{"jobSummaryList":[]}"#.into()),
        "describejobs" => (
            200,
            r#"{"jobs":[{"jobId":"f1","jobName":"n-f1","jobArn":"arn:aws:batch:us-east-2:999999999999:job/f1",
"jobQueue":"arn:aws:batch:us-east-2:999999999999:job-queue/work","status":"FAILED","statusReason":"Essential container in task exited",
"createdAt":1700000300000,"startedAt":1700000400000,"stoppedAt":1700000460000,
"jobDefinition":"arn:aws:batch:us-east-2:999999999999:job-definition/run:3",
"attempts":[{"startedAt":1700000400000,"stoppedAt":1700000430000,"statusReason":"Host EC2 terminated","container":{"exitCode":137,"logStreamName":"run/default/aaa"}},
{"startedAt":1700000440000,"stoppedAt":1700000460000,"container":{"exitCode":1,"reason":"OutOfMemory","logStreamName":"run/default/bbb"}}],
"dependsOn":[{"jobId":"d1"},{"jobId":"d2","type":"SEQUENTIAL"}],
"container":{"image":"repo/run:1","resourceRequirements":[{"type":"VCPU","value":"2"},{"type":"MEMORY","value":"4096"}],
"jobRoleArn":"arn:aws:iam::999999999999:role/job","executionRoleArn":"arn:aws:iam::999999999999:role/exec","exitCode":1,"logStreamName":"run/default/bbb",
"logConfiguration":{"logDriver":"awslogs","options":{"awslogs-group":"/work/logs"}}}}]}"#
                .into(),
        ),
        other => denied(other),
    }
}

type Respond = fn(&str, &str) -> (u16, String);

fn client(respond: Respond) -> (BatchClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let operation = request
            .uri()
            .to_string()
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(format!("{operation} {body}"));
        let (status, answer) = respond(&operation, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(answer)
            .unwrap()
    });
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-2"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "999999999999");
    (BatchClient::new(config), seen)
}

#[tokio::test]
async fn queues_are_every_page_by_name_with_their_columns() {
    let (batch, seen) = client(answer);
    let queues = Box::pin(batch.list_job_queues()).await.unwrap();
    let names: Vec<&str> = queues.iter().map(|q| q.name.as_str()).collect();
    assert_eq!(names, ["alpha", "work"]);
    let q = &queues[1];
    assert_eq!(q.arn, QUEUE);
    assert_eq!((q.state.as_str(), q.status.as_str()), ("ENABLED", "VALID"));
    assert_eq!(q.priority, Some(10));
    assert_eq!(q.queue_type, "ECS");
    // In the queue's order, not the API's.
    assert_eq!(q.compute_environments, [ENV_A, ENV_B]);
    assert_eq!(q.time_limit_actions[0].max_seconds, Some(600));
    assert_eq!(q.time_limit_actions[0].state, "RUNNABLE");
    assert_eq!(q.tags[0], ("env".to_string(), "prod".to_string()));
    assert_eq!(resource_name(&q.scheduling_policy_arn), "fair");
    assert_eq!(seen.lock().unwrap().len(), 2);
}

/// The page of the queue `name`, then the own read of each of its tabs.
async fn with_tabs(batch: &BatchClient, name: &str) -> JobQueueDetail {
    let mut page = Box::pin(batch.job_queue_details(name)).await.unwrap();
    let arns = page.queue.compute_environments.clone();
    page.compute_environments = Some(batch.compute_environments(&arns).await);
    page.jobs = Some(Box::pin(batch.jobs(name)).await);
    page
}

#[tokio::test]
async fn a_queue_page_reads_the_queue_and_each_tab_on_its_own() {
    let (batch, seen) = client(answer);
    let page = Box::pin(batch.job_queue_details("work")).await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the queue alone");
    assert_eq!((&page.compute_environments, &page.jobs), (&None, &None));
}

#[tokio::test]
async fn a_queue_page_holds_its_environments_in_order_and_its_jobs_newest_first() {
    let (batch, seen) = client(answer);
    let page = with_tabs(&batch, "work").await;
    let environments = page.compute_environments.unwrap().unwrap();
    let names: Vec<&str> = environments.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["spot", "ondemand"]);
    assert_eq!(environments[0].order, Some(1));
    assert_eq!(environments[0].provisioning, "SPOT");
    let ondemand = &environments[1];
    assert_eq!(ondemand.order, Some(2));
    assert_eq!(ondemand.kind, "MANAGED");
    assert_eq!(
        (
            ondemand.min_vcpus,
            ondemand.desired_vcpus,
            ondemand.max_vcpus
        ),
        (Some(0), Some(4), Some(64))
    );
    assert_eq!(ondemand.instance_types, ["m5", "c5"]);
    assert_eq!(ondemand.allocation_strategy, "BEST_FIT_PROGRESSIVE");
    assert_eq!(ondemand.launch_template_id, "lt-1");
    assert_eq!(ondemand.subnets, ["subnet-1"]);
    let jobs = page.jobs.unwrap().unwrap();
    assert!(jobs.complete, "no status has a next page");
    let jobs = jobs.rows;
    let ids: Vec<&str> = jobs.iter().map(|j| j.id.as_str()).collect();
    assert_eq!(ids, ["r1", "f1", "s1"]);
    // A running job has no end and no duration.
    assert_eq!(jobs[0].stopped, "");
    assert_eq!(jobs[0].duration, None);
    assert_eq!(
        jobs[1],
        Job {
            id: "f1".into(),
            name: "n-f1".into(),
            arn: "arn:aws:batch:us-east-2:999999999999:job/f1".into(),
            status: "FAILED".into(),
            status_reason: String::new(),
            created: "2023-11-14 22:18:20 (UTC)".into(),
            started: "2023-11-14 22:15:00 (UTC)".into(),
            stopped: "2023-11-14 22:16:00 (UTC)".into(),
            duration: Some(60),
        }
    );
    let seen = seen.lock().unwrap().clone();
    let lists: Vec<&String> = seen.iter().filter(|s| s.starts_with("listjobs")).collect();
    // One read per status, never per job.
    assert_eq!(lists.len(), 7);
    assert!(lists.iter().all(|s| s.contains(r#""maxResults":100"#)));
}

#[tokio::test]
async fn each_part_of_a_queue_page_fails_on_its_own() {
    fn no_jobs(operation: &str, body: &str) -> (u16, String) {
        match operation {
            "listjobs" => denied("ListJobs"),
            other => answer(other, body),
        }
    }
    let (batch, _) = client(no_jobs);
    let page = with_tabs(&batch, "work").await;
    assert!(page.jobs.unwrap().unwrap_err().contains("batch:ListJobs"));
    assert_eq!(page.compute_environments.unwrap().unwrap().len(), 2);

    fn no_environments(operation: &str, body: &str) -> (u16, String) {
        match operation {
            "describecomputeenvironments" => denied("DescribeComputeEnvironments"),
            other => answer(other, body),
        }
    }
    let (batch, _) = client(no_environments);
    let page = with_tabs(&batch, "work").await;
    assert!(page.compute_environments.unwrap().is_err());
    assert_eq!(page.jobs.unwrap().unwrap().rows.len(), 3);
}

#[tokio::test]
async fn a_missing_queue_is_an_error_not_an_empty_page() {
    fn none(_: &str, _: &str) -> (u16, String) {
        (200, r#"{"jobQueues":[]}"#.into())
    }
    let (batch, _) = client(none);
    let error = Box::pin(batch.job_queue_details("gone")).await.unwrap_err();
    assert!(error.to_string().contains("not found"), "{error}");
}

#[tokio::test]
async fn a_job_page_holds_attempts_container_and_dependencies() {
    let (batch, seen) = client(answer);
    let job = Box::pin(batch.job_details("f1")).await.unwrap();
    assert_eq!(job.job.status, "FAILED");
    assert_eq!(job.job.status_reason, "Essential container in task exited");
    assert_eq!(job.queue, QUEUE);
    assert_eq!(job.image, "repo/run:1");
    assert_eq!((job.vcpus.as_str(), job.memory.as_str()), ("2", "4096 MiB"));
    assert_eq!(job.exit_code, Some(1));
    assert_eq!(job.log_group, "/work/logs");
    assert_eq!(job.log_stream, "run/default/bbb");
    assert!(job.job_role.ends_with("role/job"));
    assert!(job.execution_role.ends_with("role/exec"));
    assert_eq!(job.dependencies, ["d1", "d2"]);
    assert_eq!(job.attempts.len(), 2);
    assert_eq!(job.attempts[0].exit_code, Some(137));
    assert_eq!(job.attempts[0].reason, "Host EC2 terminated");
    assert_eq!(job.attempts[1].reason, "OutOfMemory");
    assert_eq!(job.attempts[1].log_stream, "run/default/bbb");
    assert!(seen.lock().unwrap()[0].contains(r#""jobs":["f1"]"#));
}

#[tokio::test]
async fn a_job_not_yet_started_reads_with_the_default_log_group() {
    fn queued(_: &str, _: &str) -> (u16, String) {
        (
            200,
            r#"{"jobs":[{"jobId":"q1","jobName":"n","jobQueue":"work","status":"RUNNABLE","createdAt":1700000300000,"jobDefinition":"d"}]}"#
                .into(),
        )
    }
    let (batch, _) = client(queued);
    let job = Box::pin(batch.job_details("q1")).await.unwrap();
    assert_eq!(job.job.status, "RUNNABLE");
    assert_eq!(job.job.started, "");
    assert_eq!(job.log_group, "/aws/batch/job");
    assert!(job.attempts.is_empty());
}

#[tokio::test]
async fn jobs_of_a_status_with_a_next_page_say_they_are_not_all() {
    fn more(operation: &str, body: &str) -> (u16, String) {
        match operation {
            "listjobs" if body.contains("RUNNING") => (
                200,
                format!(
                    r#"{{"jobSummaryList":[{}],"nextToken":"t2"}}"#,
                    summary("r1", "RUNNING", 1700000500000)
                ),
            ),
            other => answer(other, body),
        }
    }
    let (batch, seen) = client(more);
    let page = with_tabs(&batch, "work").await;
    let jobs = page.jobs.unwrap().unwrap();
    assert!(!jobs.complete, "RUNNING has more than the latest page");
    assert!(jobs.rows.iter().any(|j| j.id == "r1"));
    let lists = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|s| s.starts_with("listjobs") && s.contains("RUNNING"))
        .count();
    assert_eq!(lists, 1, "the next page is never read");
}
