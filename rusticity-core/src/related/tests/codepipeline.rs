//! Related resources of a pipeline: its role, artifact bucket and key, and
//! what its actions name. CodePipeline speaks RPC v2 CBOR.
use super::*;
use crate::test_cbor::cbor;
use serde_json::{json, Value};

const PIPELINE: &str = "arn:aws:codepipeline:us-east-1:123456789012:web";
const ROLE: &str = "arn:aws:iam::123456789012:role/pipeline";
const DEPLOY_ROLE: &str = "arn:aws:iam::123456789012:role/deploy";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";
const CONNECTION: &str = "arn:aws:codeconnections:us-east-1:123456789012:connection/c1";

fn action(name: &str, provider: &str, configuration: Value) -> Value {
    json!({"name": name, "configuration": configuration,
           "actionTypeId": {"category": "Build", "owner": "AWS", "provider": provider, "version": "1"}})
}

fn pipeline() -> Value {
    json!({
        "pipeline": {
            "name": "web", "roleArn": ROLE,
            "artifactStore": {"type": "S3", "location": "web-artifacts",
                              "encryptionKey": {"id": KEY, "type": "KMS"}},
            "stages": [
                {"name": "Source", "actions": [
                    action("Source", "CodeStarSourceConnection",
                           json!({"ConnectionArn": CONNECTION, "FullRepositoryId": "acme/web", "BranchName": "main"})),
                ]},
                {"name": "Build", "actions": [
                    action("Build", "CodeBuild", json!({"ProjectName": "web-build"})),
                    action("Image", "ECR", json!({"RepositoryName": "web"})),
                ]},
                {"name": "Deploy", "actions": [
                    {"name": "Stack", "roleArn": DEPLOY_ROLE, "configuration": {"StackName": "web-prod", "ActionMode": "CREATE_UPDATE"},
                     "actionTypeId": {"category": "Deploy", "owner": "AWS", "provider": "CloudFormation", "version": "1"}},
                    action("Service", "ECS", json!({"ClusterName": "prod", "ServiceName": "web"})),
                    action("Notify", "Lambda", json!({"FunctionName": "notify", "UserParameters": "secret-ish"})),
                    action("Site", "S3", json!({"BucketName": "web-site", "Extract": "true"})),
                    action("Again", "CodeBuild", json!({"ProjectName": "web-build"})),
                ]},
            ],
        },
        "metadata": {"pipelineArn": PIPELINE},
    })
}

/// Discover what the pipeline uses, GetPipeline answered with `reply`;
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
    let source = Resource::from_arn(PIPELINE).unwrap();
    assert_eq!(source.kind, ResourceKind::Pipeline);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let calls = calls.lock().unwrap().clone();
    (resources, warnings, calls)
}

#[test]
fn pipelines_have_related_resources() {
    assert!(supported(ResourceKind::Pipeline));
}

#[tokio::test]
async fn a_pipeline_names_its_role_store_key_and_what_its_actions_name_once_each() {
    let (resources, warnings, calls) = discover_with(200, pipeline()).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
            (ResourceKind::Role, "pipeline"),
            (ResourceKind::Bucket, "web-artifacts"),
            (ResourceKind::Reference, "connection/c1"),
            (ResourceKind::Reference, "project/web-build"),
            (ResourceKind::Repository, "web"),
            (ResourceKind::Role, "deploy"),
            (ResourceKind::Stack, "web-prod"),
            (ResourceKind::EcsCluster, "prod"),
            (ResourceKind::Function, "notify"),
            (ResourceKind::Bucket, "web-site"),
        ],
        "the second Build names the same project"
    );
    assert_eq!(calls, ["GetPipeline"], "a key ARN needs no DescribeKey");
    assert!(
        resources
            .iter()
            .all(|r| !r.id.contains("secret") && !r.name.contains("acme")),
        "no other configuration value"
    );
}

#[tokio::test]
async fn a_pipeline_that_is_gone_or_denied_warns() {
    let (resources, warnings, _) = discover_with(200, json!({})).await;
    assert!(resources.is_empty());
    assert!(
        warnings.iter().any(|w| w.contains("not found")),
        "{warnings:?}"
    );

    let denied = json!({"__type": "com.amazonaws.codepipeline#AccessDeniedException",
                        "message": "not authorized: codepipeline:GetPipeline"});
    let (_, warnings, _) = discover_with(400, denied).await;
    assert!(
        warnings.iter().any(|w| w.contains("GetPipeline")),
        "{warnings:?}"
    );
}
