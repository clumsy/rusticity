//! Related resources of a build project: its role, key, network, log
//! group, image repository and source. CodeBuild speaks RPC v2 CBOR.
use super::*;
use crate::test_cbor::cbor;
use serde_json::{json, Value};

const PROJECT: &str = "arn:aws:codebuild:us-east-1:123456789012:project/web-build";
const ROLE: &str = "arn:aws:iam::123456789012:role/codebuild";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";

fn project(source: Value, logs: Value) -> Value {
    json!({"projects": [{
        "name": "web-build", "arn": PROJECT, "serviceRole": ROLE, "encryptionKey": KEY,
        "source": source,
        "environment": {"type": "LINUX_CONTAINER", "computeType": "BUILD_GENERAL1_SMALL",
                        "image": "123456789012.dkr.ecr.us-east-1.amazonaws.com/builder:7.0",
                        "environmentVariables": [{"name": "TOKEN", "value": "hunter2"}]},
        "vpcConfig": {"vpcId": "vpc-0build", "subnets": ["subnet-0a"], "securityGroupIds": ["sg-0build"]},
        "logsConfig": logs,
        "artifacts": {"type": "NO_ARTIFACTS"},
    }], "projectsNotFound": []})
}

/// Discover what the project uses, BatchGetProjects answered with `reply`;
/// every operation called, in order.
async fn discover_with(status: u16, reply: Value) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let config = test_config(move |request| {
        let uri = request.uri().to_string();
        let operation = uri
            .rsplit("/operation/")
            .next()
            .unwrap_or_default()
            .to_string();
        seen.lock().unwrap().push(operation);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/cbor")
            .header("smithy-protocol", "rpc-v2-cbor")
            .body(cbor(reply.clone()))
            .unwrap()
    });
    let source = Resource::from_arn(PROJECT).unwrap();
    assert_eq!(source.kind, ResourceKind::BuildProject);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let calls = calls.lock().unwrap().clone();
    (resources, warnings, calls)
}

fn found(resources: &[Resource]) -> Vec<(ResourceKind, &str)> {
    resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect()
}

#[test]
fn build_projects_have_related_resources() {
    assert!(supported(ResourceKind::BuildProject));
}

#[tokio::test]
async fn a_project_names_its_role_key_network_logs_image_and_source() {
    let source = json!({"type": "CODECOMMIT",
                        "location": "https://git-codecommit.us-east-1.amazonaws.com/v1/repos/web"});
    let logs = json!({"cloudWatchLogs": {"status": "ENABLED", "groupName": "/builds/web"}});
    let (resources, warnings, calls) = discover_with(200, project(source, logs)).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        found(&resources),
        [
            (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
            (ResourceKind::Role, "codebuild"),
            (ResourceKind::Vpc, "vpc-0build"),
            (ResourceKind::Subnet, "subnet-0a"),
            (ResourceKind::SecurityGroup, "sg-0build"),
            (ResourceKind::LogGroup, "/builds/web"),
            (ResourceKind::Repository, "builder"),
            (ResourceKind::CodeCommitRepository, "web"),
        ]
    );
    assert_eq!(
        calls,
        ["BatchGetProjects"],
        "a key ARN needs no DescribeKey"
    );
    assert!(
        !format!("{resources:?}").contains("hunter2"),
        "never a variable"
    );
}

#[tokio::test]
async fn an_s3_source_names_its_bucket_and_logs_default_to_the_project_group() {
    let source = json!({"type": "S3", "location": "web-sources/app.zip"});
    let logs = json!({"cloudWatchLogs": {"status": "ENABLED"}});
    let (resources, _, _) = discover_with(200, project(source, logs)).await;
    let found = found(&resources);
    assert!(
        found.contains(&(ResourceKind::Bucket, "web-sources")),
        "{found:?}"
    );
    assert!(
        found.contains(&(ResourceKind::LogGroup, "/aws/codebuild/web-build")),
        "{found:?}"
    );

    let logs = json!({"cloudWatchLogs": {"status": "DISABLED"}});
    let (resources, _, _) = discover_with(200, project(json!({"type": "NO_SOURCE"}), logs)).await;
    assert!(
        resources.iter().all(|r| r.kind != ResourceKind::LogGroup),
        "logs off"
    );
}

#[tokio::test]
async fn a_project_that_is_gone_or_denied_warns() {
    let (resources, warnings, _) = discover_with(
        200,
        json!({"projects": [], "projectsNotFound": ["web-build"]}),
    )
    .await;
    assert!(resources.is_empty());
    assert!(
        warnings.iter().any(|w| w.contains("not found")),
        "{warnings:?}"
    );

    let denied = json!({"__type": "com.amazonaws.codebuild#AccessDeniedException",
                        "message": "not authorized: codebuild:BatchGetProjects"});
    let (_, warnings, _) = discover_with(400, denied).await;
    assert!(
        warnings.iter().any(|w| w.contains("BatchGetProjects")),
        "{warnings:?}"
    );
}

#[test]
fn an_ecr_image_names_its_repository_and_another_image_none() {
    let config = test_config(|_| http::Response::builder().body(Vec::new()).unwrap());
    let image = "123456789012.dkr.ecr.eu-west-1.amazonaws.com/team/builder@sha256:abc";
    assert_eq!(
        crate::related::ecr_image_repository(&config, image).as_deref(),
        Some("arn:aws:ecr:eu-west-1:123456789012:repository/team/builder")
    );
    for other in [
        "aws/codebuild/standard:7.0",
        "public.ecr.aws/acme/builder:1",
        "",
    ] {
        assert_eq!(
            crate::related::ecr_image_repository(&config, other),
            None,
            "{other}"
        );
    }
}
