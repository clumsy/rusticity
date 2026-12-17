use crate::config::AwsConfig;
use crate::glue::{GlueJobDetail, GlueJobRun};
use crate::GlueClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const NIGHTLY: &str = "arn:aws:glue:us-east-2:123456789012:job/nightly-etl";
const ROLE: &str = "arn:aws:iam::123456789012:role/glue-etl";

fn job(name: &str) -> String {
    format!(
        r#"{{"Name":"{name}","Description":"Nightly load","Role":"{ROLE}","CreatedOn":1700000000,"LastModifiedOn":1700000600,
"Command":{{"Name":"glueetl","ScriptLocation":"s3://scripts/{name}.py","PythonVersion":"3"}},
"DefaultArguments":{{"--db-password":"hunter2","--job-bookmark-option":"job-bookmark-enable","--TempDir":"s3://tmp/"}},"ExecutionProperty":{{"MaxConcurrentRuns":3}},"JobRunQueuingEnabled":true,"LogUri":"s3://logs/","NonOverridableArguments":{{"--token":"hunter3"}},
"Connections":{{"Connections":["warehouse"]}},"MaxRetries":1,"Timeout":120,"WorkerType":"G.1X","NumberOfWorkers":10,
"SecurityConfiguration":"encrypted","GlueVersion":"4.0","ExecutionClass":"STANDARD","JobMode":"SCRIPT"}}"#
    )
}

fn jobs(body: &str) -> String {
    if body.contains(r#""NextToken":"t2""#) {
        format!(r#"{{"Jobs":[{}]}}"#, job("nightly-etl"))
    } else {
        r#"{"Jobs":[{"Name":"adhoc","Command":{"Name":"pythonshell"},"MaxCapacity":0.0625,"MaxRetries":0}],"NextToken":"t2"}"#
            .into()
    }
}

fn runs() -> String {
    r#"{"JobRuns":[
 {"Id":"jr_old","Attempt":0,"JobName":"nightly-etl","StartedOn":1700000000,"CompletedOn":1700000300,
  "JobRunState":"SUCCEEDED","ExecutionTime":290,"Arguments":{"--db-password":"hunter2"},"WorkerType":"G.1X","NumberOfWorkers":10},
 {"Id":"jr_new","Attempt":1,"TriggerName":"nightly","JobName":"nightly-etl","StartedOn":1700086400,
  "JobRunState":"FAILED","ErrorMessage":"secret in a stack trace","ExecutionTime":12,"DPUSeconds":7200.0,"PreviousRunId":"jr_old","LogGroupName":"/aws-glue/jobs"}
]}"#
    .into()
}

fn denied(operation: &str) -> (u16, String) {
    (
        400,
        format!(
            r#"{{"__type":"AccessDeniedException","Message":"User is not authorized to perform: glue:{operation}"}}"#
        ),
    )
}

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "GetJobs" => (200, jobs(body)),
        "GetJob" => (200, format!(r#"{{"Job":{}}}"#, job("nightly-etl"))),
        "GetJobRuns" => (200, runs()),
        "GetTriggers" => (
            200,
            r#"{"Triggers":[{"Name":"nightly","Type":"SCHEDULED","State":"ACTIVATED","Schedule":"cron(0 9 * * ? *)"}]}"#.into(),
        ),
        "GetTags" => (200, r#"{"Tags":{"team":"data","app":"shop"}}"#.into()),
        other => denied(other),
    }
}

type Respond = fn(&str, &str) -> (u16, String);

/// A client in us-east-2 of account 123456789012 that answers each
/// operation and body with `respond`; it records each call as `operation
/// body`.
fn client(respond: Respond) -> (GlueClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("AWSGlue."))
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(format!("{operation} {body}"));
        let (status, answer) = respond(&operation, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "123456789012");
    (GlueClient::new(config), seen)
}

#[tokio::test]
async fn jobs_are_every_page_by_name_without_their_arguments() {
    let (glue, seen) = client(answer);
    let jobs = glue.list_jobs().await.unwrap();
    let names: Vec<&str> = jobs.iter().map(|j| j.name.as_str()).collect();
    assert_eq!(names, ["adhoc", "nightly-etl"]);
    let (adhoc, nightly) = (&jobs[0], &jobs[1]);
    assert_eq!(adhoc.command, "pythonshell");
    assert_eq!(adhoc.max_capacity, Some(0.0625));
    assert_eq!(adhoc.workers, None);
    assert_eq!(nightly.arn, NIGHTLY);
    assert_eq!(nightly.description, "Nightly load");
    assert_eq!(nightly.command, "glueetl");
    assert_eq!(nightly.script_location, "s3://scripts/nightly-etl.py");
    assert_eq!(nightly.glue_version, "4.0");
    assert_eq!(
        (nightly.worker_type.as_str(), nightly.workers),
        ("G.1X", Some(10))
    );
    assert_eq!(nightly.timeout, Some(120));
    assert_eq!(nightly.max_retries, 1);
    assert_eq!(nightly.role, ROLE);
    assert_eq!(nightly.connections, ["warehouse"]);
    assert_eq!(nightly.security_configuration, "encrypted");
    assert_eq!(nightly.execution_class, "STANDARD");
    assert_eq!(nightly.job_mode, "SCRIPT");
    assert_eq!(nightly.created, "2023-11-14 22:13:20 (UTC)");
    assert_eq!(nightly.modified, "2023-11-14 22:23:20 (UTC)");
    assert!(!format!("{jobs:?}").contains("hunter"), "never an argument");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
}

/// The page of the job `name`, then the own read of each of its tabs.
async fn with_tabs(glue: &GlueClient, name: &str) -> GlueJobDetail {
    let mut detail = glue.job_details(name).await.unwrap();
    detail.set_runs(glue.runs_page(name, None).await);
    detail.triggers = Some(glue.triggers(name).await);
    detail.tags = Some(glue.tags(&glue.arn(name)).await);
    detail
}

#[tokio::test]
async fn a_page_reads_its_job_and_each_tab_its_runs_and_tags() {
    let (glue, seen) = client(answer);
    let detail = glue.job_details("nightly-etl").await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the job alone");
    assert_eq!(
        (&detail.runs, &detail.triggers, &detail.tags),
        (&None, &None, &None)
    );
    let detail = with_tabs(&glue, "nightly-etl").await;
    assert_eq!(detail.job.name, "nightly-etl");
    let runs = detail.runs.clone().unwrap().unwrap();
    assert_eq!(
        runs,
        [
            GlueJobRun {
                id: "jr_new".into(),
                attempt: 1,
                state: "FAILED".into(),
                trigger: "nightly".into(),
                started: "2023-11-15 22:13:20 (UTC)".into(),
                execution_time: 12,
                previous_run_id: "jr_old".into(),
                dpu_seconds: Some(7200.0),
                error: "secret in a stack trace".into(),
                log_group: "/aws-glue/jobs".into(),
                ..Default::default()
            },
            GlueJobRun {
                id: "jr_old".into(),
                attempt: 0,
                state: "SUCCEEDED".into(),
                started: "2023-11-14 22:13:20 (UTC)".into(),
                completed: "2023-11-14 22:18:20 (UTC)".into(),
                execution_time: 290,
                workers: Some(10),
                worker_type: "G.1X".into(),
                ..Default::default()
            },
        ],
        "latest first"
    );
    assert!(
        !format!("{detail:?}").contains("hunter"),
        "never an argument"
    );
    let triggers = detail.triggers.clone().unwrap().unwrap();
    assert_eq!(
        (triggers[0].name.as_str(), triggers[0].schedule.as_str()),
        ("nightly", "cron(0 9 * * ? *)")
    );
    assert_eq!(detail.job.settings.bookmark, "job-bookmark-enable");
    assert_eq!(detail.job.settings.temp_dir, "s3://tmp/");
    assert_eq!(detail.job.max_concurrency, Some(3));
    assert_eq!(detail.job.queuing, Some(true));
    assert_eq!(detail.job.log_uri, "s3://logs/");
    let tags = vec![
        ("app".into(), "shop".into()),
        ("team".into(), "data".into()),
    ];
    assert_eq!(detail.tags, Some(Ok(tags)));
    let seen = seen.lock().unwrap().clone();
    let triggers = seen.iter().find(|c| c.starts_with("GetTriggers")).unwrap();
    assert!(
        triggers.contains(r#""DependentJobName":"nightly-etl""#),
        "{triggers}"
    );
    let tags = seen.iter().find(|c| c.starts_with("GetTags")).unwrap();
    assert!(tags.contains(NIGHTLY), "{tags}");
    assert!(
        seen.iter()
            .all(|c| c.starts_with("Get") || c.starts_with("BatchGet")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn failed_sections_keep_the_page_and_a_denied_read_fails_it() {
    let (glue, _) = client(|operation, body| match operation {
        "GetJobRuns" | "GetTags" | "GetTriggers" => denied(operation),
        _ => answer(operation, body),
    });
    let detail = with_tabs(&glue, "nightly-etl").await;
    assert_eq!(detail.job.glue_version, "4.0", "the rest stays");
    let error = detail.runs.unwrap().unwrap_err();
    assert!(error.starts_with("Glue GetJobRuns"), "{error}");
    let error = detail.tags.unwrap().unwrap_err();
    assert!(error.starts_with("Glue GetTags"), "{error}");
    let error = detail.triggers.unwrap().unwrap_err();
    assert!(error.starts_with("Glue GetTriggers"), "{error}");

    let (glue, _) = client(|operation, _| denied(operation));
    let error = glue.list_jobs().await.unwrap_err().to_string();
    assert!(
        error.starts_with("Glue GetJobs") && error.contains("not authorized"),
        "{error}"
    );
    let error = glue.job("nightly-etl").await.unwrap_err().to_string();
    assert!(error.starts_with("Glue GetJob"), "{error}");
}

#[tokio::test]
async fn a_missing_job_is_not_found() {
    let (glue, _) = client(|operation, body| match operation {
        "GetJob" => (200, r#"{"Job":{}}"#.into()),
        _ => answer(operation, body),
    });
    let error = glue.job("gone").await.unwrap_err().to_string();
    assert!(
        error.contains("not found or not accessible: gone"),
        "{error}"
    );
}
