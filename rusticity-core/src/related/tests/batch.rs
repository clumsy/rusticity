//! Related resources of a Batch job queue and job: what the compute
//! environments run with and in, and where a job logs and which roles it
//! runs as.
use super::*;

const QUEUE: &str = "arn:aws:batch:us-east-1:123456789012:job-queue/work";
const JOB: &str = "arn:aws:batch:us-east-1:123456789012:job/1a2b";

type Respond = fn(&str, &str) -> (u16, String);

async fn discover_with(arn: &str, respond: Respond) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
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
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(arn).unwrap();
    let (tx, mut rx) = mpsc::channel(32);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

fn answer(operation: &str, _body: &str) -> (u16, String) {
    match operation {
        "describejobqueues" => (
            200,
            r#"{"jobQueues":[{"jobQueueName":"work","jobQueueArn":"arn:aws:batch:us-east-1:123456789012:job-queue/work",
"state":"ENABLED","status":"VALID","priority":1,
"computeEnvironmentOrder":[{"order":1,"computeEnvironment":"arn:aws:batch:us-east-1:123456789012:compute-environment/a"}]}]}"#
                .into(),
        ),
        "describecomputeenvironments" => (
            200,
            r#"{"computeEnvironments":[{"computeEnvironmentName":"a","computeEnvironmentArn":"arn:aws:batch:us-east-1:123456789012:compute-environment/a",
"state":"ENABLED","status":"VALID","type":"MANAGED",
"serviceRole":"arn:aws:iam::123456789012:role/service","ecsClusterArn":"arn:aws:ecs:us-east-1:123456789012:cluster/c1",
"computeResources":{"type":"EC2","minvCpus":0,"maxvCpus":8,"instanceTypes":["m5"],
"subnets":["subnet-1"],"securityGroupIds":["sg-1"],
"launchTemplate":{"launchTemplateId":"lt-1"}}}]}"#
                .into(),
        ),
        "describejobs" => (
            200,
            r#"{"jobs":[{"jobId":"1a2b","jobName":"n","jobQueue":"work","status":"RUNNING","startedAt":1700000000000,"jobDefinition":"d",
"container":{"jobRoleArn":"arn:aws:iam::123456789012:role/job","executionRoleArn":"arn:aws:iam::123456789012:role/exec",
"logConfiguration":{"logDriver":"awslogs","options":{"awslogs-group":"/work/logs"}}}}]}"#
                .into(),
        ),
        _ => (
            403,
            r#"{"__type":"AccessDeniedException","message":"not authorized"}"#.into(),
        ),
    }
}

#[test]
fn queues_and_jobs_have_related_resources() {
    assert!(supported(ResourceKind::BatchJobQueue));
    assert!(supported(ResourceKind::BatchJob));
}

#[tokio::test]
async fn a_queue_names_what_its_compute_environments_run_with_and_in() {
    let (resources, warnings, seen) = discover_with(QUEUE, answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Subnet, "subnet-1"),
            (ResourceKind::SecurityGroup, "sg-1"),
            (ResourceKind::Role, "service"),
            (ResourceKind::EcsCluster, "c1"),
            (ResourceKind::Reference, "launch-template/lt-1"),
        ]
    );
    assert!(
        seen.iter().all(|c| c.starts_with("describe")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn a_job_names_its_log_group_and_roles() {
    let (resources, warnings, seen) = discover_with(JOB, answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::LogGroup, "/work/logs"),
            (ResourceKind::Role, "job"),
            (ResourceKind::Role, "exec"),
        ]
    );
    assert!(
        seen.iter().all(|c| c.starts_with("describejobs")),
        "{seen:?}"
    );
}

#[tokio::test]
async fn a_denied_read_fails_the_search() {
    let (resources, warnings, _) = discover_with(QUEUE, |_, _| answer("denied", "")).await;
    assert!(resources.is_empty(), "{resources:?}");
    assert!(!warnings.is_empty());
}
