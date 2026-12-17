//! CodeDeploy speaks RPC v2 CBOR: each reply is written here as JSON and
//! encoded with `crate::test_cbor`.
use super::{Application, ApplicationDetail, Deployment, DeploymentGroup};
use crate::config::AwsConfig;
use crate::pagination::Capped;
use crate::test_cbor::{cbor, ts};
use crate::CodeDeployClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

const ROLE: &str = "arn:aws:iam::123456789012:role/deploy";
const TOPIC: &str = "arn:aws:sns:us-east-2:123456789012:deploys";

fn contains(body: &[u8], text: &str) -> bool {
    body.windows(text.len()).any(|w| w == text.as_bytes())
}

fn app_info(name: &str, platform: &str, created: i64) -> Value {
    json!({"applicationId": format!("id-{name}"), "applicationName": name,
           "createTime": ts(created), "linkedToGitHub": false, "computePlatform": platform})
}

fn group(name: &str) -> Value {
    json!({"applicationName": "web", "deploymentGroupId": format!("g-{name}"),
        "deploymentGroupName": name, "deploymentConfigName": "CodeDeployDefault.OneAtATime",
        "serviceRoleArn": ROLE, "computePlatform": "Server",
        "autoScalingGroups": [{"name": "web-asg", "hook": "h"}],
        "triggerConfigurations": [{"triggerName": "t", "triggerTargetArn": TOPIC, "triggerEvents": ["DeploymentFailure"]}],
        "loadBalancerInfo": {"targetGroupInfoList": [{"name": "web-tg"}], "elbInfoList": [{"name": "classic"}]},
        "ecsServices": [{"serviceName": "svc", "clusterName": "prod"}],
        "lastAttemptedDeployment": {"deploymentId": "d-2", "status": "Failed", "createTime": ts(1700010000)},
        "lastSuccessfulDeployment": {"deploymentId": "d-1", "status": "Succeeded", "endTime": ts(1700000600)}})
}

fn deployment(id: &str, status: &str, created: i64) -> Value {
    json!({"applicationName": "web", "deploymentId": id, "deploymentGroupName": "prod",
           "deploymentConfigName": "CodeDeployDefault.OneAtATime", "status": status,
           "createTime": ts(created), "completeTime": ts(created + 60)})
}

type Respond = fn(&str, &[u8]) -> (u16, Value);

fn denied(operation: &str) -> (u16, Value) {
    (
        400,
        json!({"__type": "com.amazonaws.codedeploy#AccessDeniedException",
               "message": format!("not authorized: codedeploy:{operation}")}),
    )
}

fn answer(operation: &str, body: &[u8]) -> (u16, Value) {
    match operation {
        "ListApplications" if contains(body, "p2") => (200, json!({"applications": ["api"]})),
        "ListApplications" => (200, json!({"applications": ["web"], "nextToken": "p2"})),
        "BatchGetApplications" => (
            200,
            json!({"applicationsInfo": [app_info("web", "Server", 1700000000), app_info("api", "ECS", 1700003600)]}),
        ),
        "GetApplication" => (
            200,
            json!({"application": app_info("web", "Server", 1700000000)}),
        ),
        "ListDeploymentGroups" => (
            200,
            json!({"applicationName": "web", "deploymentGroups": ["prod", "stage"]}),
        ),
        "BatchGetDeploymentGroups" => (
            200,
            json!({"deploymentGroupsInfo": [group("stage"), group("prod")]}),
        ),
        "ListDeployments" => (200, json!({"deployments": ["d-1", "d-2"]})),
        "BatchGetDeployments" => (
            200,
            json!({"deploymentsInfo": [deployment("d-1", "Succeeded", 1700000000), deployment("d-2", "Failed", 1700010000)]}),
        ),
        "ListApplicationRevisions" => (
            200,
            json!({"revisions": [
                {"revisionType": "S3", "s3Location": {"bucket": "builds", "key": "web.zip", "bundleType": "zip", "version": "v1"}},
                {"revisionType": "GitHub", "gitHubLocation": {"repository": "acme/web", "commitId": "abc123"}}]}),
        ),
        "BatchGetApplicationRevisions" => (
            200,
            json!({"applicationName": "web", "revisions": [
                {"revisionLocation": {"revisionType": "GitHub", "gitHubLocation": {"repository": "acme/web", "commitId": "abc123"}},
                 "genericRevisionInfo": {"description": "old", "deploymentGroups": ["prod"], "lastUsedTime": ts(1700000000)}},
                {"revisionLocation": {"revisionType": "S3", "s3Location": {"bucket": "builds", "key": "web.zip", "bundleType": "zip", "version": "v1"}},
                 "genericRevisionInfo": {"description": "new", "deploymentGroups": ["prod", "stage"], "registerTime": ts(1700000000), "lastUsedTime": ts(1700010000)}}]}),
        ),
        "ListTagsForResource" => (
            200,
            json!({"Tags": [{"Key": "team", "Value": "web"}, {"Key": "app", "Value": "site"}]}),
        ),
        other => denied(other),
    }
}

type Calls = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

fn client(respond: Respond) -> (CodeDeployClient, Calls) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let uri = request.uri().to_string();
        let operation = uri
            .rsplit("/operation/")
            .next()
            .unwrap_or_default()
            .to_string();
        let body = request.body().bytes().unwrap_or_default().to_vec();
        log.lock().unwrap().push((operation.clone(), body.clone()));
        let (status, reply) = respond(&operation, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/cbor")
            .header("smithy-protocol", "rpc-v2-cbor")
            .body(cbor(reply))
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
    (CodeDeployClient::new(config), seen)
}

#[tokio::test]
async fn applications_are_every_page_by_name_with_their_columns() {
    let (codedeploy, seen) = client(answer);
    let applications = codedeploy.list_applications().await.unwrap();
    let names: Vec<&str> = applications.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["api", "web"]);
    assert_eq!(
        applications[1],
        Application {
            name: "web".into(),
            id: "id-web".into(),
            arn: "arn:aws:codedeploy:us-east-2:123456789012:application:web".into(),
            compute_platform: "Server".into(),
            created: "2023-11-14 22:13:20 (UTC)".into(),
            linked_to_github: false,
            github_account: String::new(),
        }
    );
    let seen = seen.lock().unwrap().clone();
    let lists = seen
        .iter()
        .filter(|(op, _)| op == "ListApplications")
        .count();
    let batches = seen
        .iter()
        .filter(|(op, _)| op == "BatchGetApplications")
        .count();
    assert_eq!((lists, batches), (2, 1));
}

/// The page of the application `name`, then the own read of each of its
/// tabs.
async fn with_tabs(codedeploy: &CodeDeployClient, name: &str) -> ApplicationDetail {
    let mut detail = codedeploy.application_details(name).await.unwrap();
    detail.groups = Some(codedeploy.groups(name).await);
    detail.deployments = Some(codedeploy.deployments(name).await);
    detail.revisions = Some(codedeploy.revisions(name).await);
    detail.tags = Some(codedeploy.tags(&codedeploy.arn(name)).await);
    detail
}

#[tokio::test]
async fn a_page_reads_the_application_and_each_tab_its_groups_deployments_and_tags() {
    let (codedeploy, seen) = client(answer);
    let detail = codedeploy.application_details("web").await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the application alone");
    assert_eq!(detail.groups, None, "read by its tab");
    let detail = with_tabs(&codedeploy, "web").await;
    assert_eq!(detail.application.name, "web");
    let groups = detail.groups.unwrap().unwrap();
    let names: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["prod", "stage"], "by name");
    assert_eq!(
        groups[0],
        DeploymentGroup {
            name: "prod".into(),
            id: "g-prod".into(),
            deployment_config: "CodeDeployDefault.OneAtATime".into(),
            service_role: ROLE.into(),
            compute_platform: "Server".into(),
            last_status: "Failed".into(),
            last_deployment_id: "d-2".into(),
            last_attempted: "2023-11-15 01:00:00 (UTC)".into(),
            last_succeeded: "2023-11-14 22:23:20 (UTC)".into(),
            auto_scaling_groups: vec!["web-asg".into()],
            load_balancers: vec!["classic".into(), "web-tg".into()],
            target_groups: vec!["web-tg".into()],
            ecs_services: vec!["prod/svc".into()],
            trigger_targets: vec![TOPIC.into()],
        }
    );
    let deployments = detail.deployments.unwrap().unwrap();
    assert!(deployments.complete);
    assert_eq!(
        deployments.rows,
        [
            Deployment {
                id: "d-2".into(),
                status: "Failed".into(),
                group: "prod".into(),
                config: "CodeDeployDefault.OneAtATime".into(),
                created: "2023-11-15 01:00:00 (UTC)".into(),
                completed: "2023-11-15 01:01:00 (UTC)".into(),
            },
            Deployment {
                id: "d-1".into(),
                status: "Succeeded".into(),
                group: "prod".into(),
                config: "CodeDeployDefault.OneAtATime".into(),
                created: "2023-11-14 22:13:20 (UTC)".into(),
                completed: "2023-11-14 22:14:20 (UTC)".into(),
            },
        ],
        "newest first"
    );
    let revisions = detail.revisions.unwrap().unwrap();
    assert!(revisions.complete);
    let revisions = revisions.rows;
    let found: Vec<(&str, &str)> = revisions
        .iter()
        .map(|r| (r.kind.as_str(), r.location.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("S3", "s3://builds/web.zip?versionId=v1"),
            ("GitHub", "acme/web@abc123")
        ],
        "last used first"
    );
    assert_eq!(revisions[0].groups, ["prod", "stage"]);
    assert_eq!(revisions[0].last_used, "2023-11-15 01:00:00 (UTC)");
    assert_eq!(
        detail.tags,
        Some(Ok(vec![
            ("app".into(), "site".into()),
            ("team".into(), "web".into())
        ]))
    );
    let seen = seen.lock().unwrap().clone();
    let tags = seen
        .iter()
        .find(|(op, _)| op == "ListTagsForResource")
        .unwrap();
    assert!(
        contains(
            &tags.1,
            "arn:aws:codedeploy:us-east-2:123456789012:application:web"
        ),
        "read by the application ARN"
    );
    assert!(
        seen.iter().all(|(op, _)| op.starts_with("Get")
            || op.starts_with("List")
            || op.starts_with("BatchGet")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn failed_sections_keep_the_page_and_a_failed_application_fails_it() {
    let (codedeploy, _) = client(|operation, body| match operation {
        "ListDeploymentGroups"
        | "ListDeployments"
        | "ListTagsForResource"
        | "ListApplicationRevisions" => denied(operation),
        _ => answer(operation, body),
    });
    let detail = with_tabs(&codedeploy, "web").await;
    assert_eq!(detail.application.name, "web");
    assert!(detail
        .groups
        .unwrap()
        .unwrap_err()
        .starts_with("CodeDeploy ListDeploymentGroups"));
    assert!(detail
        .deployments
        .unwrap()
        .unwrap_err()
        .starts_with("CodeDeploy ListDeployments"));
    assert!(detail
        .tags
        .unwrap()
        .unwrap_err()
        .starts_with("CodeDeploy ListTagsForResource"));
    assert!(detail
        .revisions
        .unwrap()
        .unwrap_err()
        .starts_with("CodeDeploy ListApplicationRevisions"));

    let (codedeploy, _) = client(|operation, _| denied(operation));
    let error = codedeploy
        .list_applications()
        .await
        .unwrap_err()
        .to_string();
    assert!(error.starts_with("CodeDeploy ListApplications"), "{error}");
    let error = codedeploy
        .application_details("web")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.starts_with("CodeDeploy GetApplication"), "{error}");

    let (codedeploy, _) = client(|operation, body| match operation {
        "GetApplication" => (200, json!({})),
        _ => answer(operation, body),
    });
    let error = codedeploy
        .application("gone")
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("not found or not accessible: gone"),
        "{error}"
    );
}

#[tokio::test]
async fn no_deployments_is_no_batch_read() {
    let (codedeploy, seen) = client(|operation, body| match operation {
        "ListDeployments" => (200, json!({"deployments": []})),
        _ => answer(operation, body),
    });
    assert_eq!(codedeploy.deployments("web").await, Ok(Capped::default()));
    let seen = seen.lock().unwrap().clone();
    assert!(!seen.iter().any(|(op, _)| op == "BatchGetDeployments"));
}

#[tokio::test]
async fn more_deployments_than_are_read_say_they_are_not_all() {
    let (codedeploy, _) = client(|operation, body| match operation {
        "ListDeployments" => {
            let ids: Vec<String> = (1..=30).map(|i| format!("d-{i}")).collect();
            (200, json!({ "deployments": ids }))
        }
        _ => answer(operation, body),
    });
    let detail = with_tabs(&codedeploy, "web").await;
    assert!(
        !detail.deployments.unwrap().unwrap().complete,
        "30 listed, 25 read"
    );
    assert!(detail.revisions.unwrap().unwrap().complete);
}
