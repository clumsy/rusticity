//! Related resources of a Glue job: its role, script bucket, connections
//! and security configuration.
use super::*;

const JOB: &str = "arn:aws:glue:us-east-1:123456789012:job/nightly-etl";

async fn discover_with(respond: fn(&str) -> (u16, String)) -> (Vec<Resource>, Vec<String>) {
    let config = test_config(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let (status, answer) = respond(&target);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(JOB).unwrap();
    assert_eq!(source.kind, ResourceKind::GlueJob);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    (resources, warnings)
}

fn job(target: &str) -> (u16, String) {
    assert_eq!(target, "AWSGlue.GetJob", "read-only, one read");
    (
        200,
        r#"{"Job":{"Name":"nightly-etl","Role":"arn:aws:iam::123456789012:role/glue-etl",
"Command":{"Name":"glueetl","ScriptLocation":"s3://glue-scripts/etl/nightly.py"},
"DefaultArguments":{"--db-password":"hunter2"},
"Connections":{"Connections":["warehouse"]},"SecurityConfiguration":"encrypted","MaxRetries":0}}"#
            .into(),
    )
}

#[test]
fn glue_jobs_have_related_resources() {
    assert!(supported(ResourceKind::GlueJob));
}

#[tokio::test]
async fn a_job_names_its_role_script_bucket_connections_and_security_configuration() {
    let (resources, warnings) = discover_with(job).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Role, "glue-etl"),
            (ResourceKind::Bucket, "glue-scripts"),
            (ResourceKind::Reference, "connection/warehouse"),
            (ResourceKind::Reference, "securityConfiguration/encrypted"),
        ]
    );
    assert!(
        !format!("{resources:?}").contains("hunter2"),
        "never an argument"
    );
}

#[tokio::test]
async fn a_job_that_is_gone_warns() {
    let (resources, warnings) = discover_with(|_| {
        (
            400,
            r#"{"__type":"EntityNotFoundException","Message":"Job not found"}"#.into(),
        )
    })
    .await;
    assert!(resources.is_empty());
    assert!(
        warnings.iter().any(|w| w.contains("GetJob")),
        "{warnings:?}"
    );
}
