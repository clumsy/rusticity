//! Related resources of a CodeDeploy application: for each deployment
//! group its service role, Auto Scaling groups, target groups, ECS cluster
//! and service and trigger topics. CodeDeploy speaks RPC v2 CBOR.
use super::*;
use crate::test_cbor::cbor;
use serde_json::{json, Value};

const APP: &str = "arn:aws:codedeploy:us-east-1:123456789012:application:web";
const ROLE: &str = "arn:aws:iam::123456789012:role/deploy";
const TOPIC: &str = "arn:aws:sns:us-east-1:123456789012:deploys";
const TG: &str =
    "arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/web-tg/73e2d6bc24d8a067";

type Respond = fn(&str, &str) -> (u16, Value);

async fn discover_with(respond: Respond) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let uri = request.uri().to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        if let Some((_, operation)) = uri.rsplit_once("/operation/") {
            log.lock().unwrap().push(operation.to_string());
            let (status, reply) = respond(operation, &body);
            return http::Response::builder()
                .status(status)
                .header("content-type", "application/cbor")
                .header("smithy-protocol", "rpc-v2-cbor")
                .body(cbor(reply))
                .unwrap();
        }
        // Elastic Load Balancing, a Query service.
        log.lock().unwrap().push(body.clone());
        let (status, reply) = if body.contains("Names.member.1=web-tg") {
            (
                200,
                format!(
                    r#"<DescribeTargetGroupsResponse xmlns="http://elasticloadbalancing.amazonaws.com/doc/2015-12-01/"><DescribeTargetGroupsResult><TargetGroups><member><TargetGroupArn>{TG}</TargetGroupArn><TargetGroupName>web-tg</TargetGroupName></member></TargetGroups></DescribeTargetGroupsResult><ResponseMetadata><RequestId>1</RequestId></ResponseMetadata></DescribeTargetGroupsResponse>"#
                ),
            )
        } else {
            (
                400,
                r#"<ErrorResponse xmlns="http://elasticloadbalancing.amazonaws.com/doc/2015-12-01/"><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>no</Message></Error><RequestId>1</RequestId></ErrorResponse>"#.into(),
            )
        };
        http::Response::builder()
            .status(status)
            .header("content-type", "text/xml")
            .body(reply.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(APP).unwrap();
    assert_eq!(source.kind, ResourceKind::CodeDeployApplication);
    let (tx, mut rx) = mpsc::channel(32);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

fn group(name: &str) -> Value {
    json!({"applicationName": "web", "deploymentGroupName": name, "serviceRoleArn": ROLE,
        "autoScalingGroups": [{"name": "web-asg"}],
        "triggerConfigurations": [{"triggerName": "t", "triggerTargetArn": TOPIC, "triggerEvents": []}],
        "loadBalancerInfo": {"targetGroupInfoList": [{"name": "web-tg"}]},
        "ecsServices": [{"serviceName": "svc", "clusterName": "prod"}]})
}

fn answer(operation: &str, _body: &str) -> (u16, Value) {
    match operation {
        "ListDeploymentGroups" => (200, json!({"deploymentGroups": ["prod", "stage"]})),
        "BatchGetDeploymentGroups" => (
            200,
            json!({"deploymentGroupsInfo": [group("prod"), group("stage")]}),
        ),
        _ => (
            400,
            json!({"__type": "com.amazonaws.codedeploy#AccessDeniedException", "message": "no"}),
        ),
    }
}

#[test]
fn applications_have_related_resources() {
    assert!(supported(ResourceKind::CodeDeployApplication));
}

#[tokio::test]
async fn an_application_names_what_its_groups_deploy_with_and_to_once_each() {
    let (resources, warnings, seen) = discover_with(answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::AutoScalingGroup, "web-asg"),
            (ResourceKind::Role, "deploy"),
            (ResourceKind::Topic, "deploys"),
            (ResourceKind::EcsCluster, "prod"),
            (ResourceKind::Reference, "service/prod/svc"),
            (ResourceKind::TargetGroup, "web-tg"),
        ]
    );
    let target_group_reads = seen
        .iter()
        .filter(|c| c.contains("DescribeTargetGroups"))
        .count();
    assert_eq!(target_group_reads, 1, "one read for both groups: {seen:?}");
    assert!(
        seen.iter().all(|c| c.starts_with("List")
            || c.starts_with("BatchGet")
            || c.contains("Action=Describe")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn an_unreadable_target_group_is_a_warning_and_unreadable_groups_fail_the_search() {
    let (resources, warnings, _) = discover_with(|operation, body| match operation {
        "BatchGetDeploymentGroups" => (
            200,
            json!({"deploymentGroupsInfo": [{"deploymentGroupName": "prod", "serviceRoleArn": ROLE,
                "loadBalancerInfo": {"targetGroupInfoList": [{"name": "other-tg"}]}}]}),
        ),
        _ => answer(operation, body),
    })
    .await;
    assert!(
        warnings
            .iter()
            .any(|w| w.starts_with("ELB DescribeTargetGroups")),
        "{warnings:?}"
    );
    assert!(
        resources.iter().any(|r| r.kind == ResourceKind::Role),
        "the rest stays"
    );

    let (resources, warnings, _) = discover_with(|operation, body| match operation {
        "ListDeploymentGroups" => (
            400,
            json!({"__type": "com.amazonaws.codedeploy#AccessDeniedException", "message": "no"}),
        ),
        _ => answer(operation, body),
    })
    .await;
    assert!(resources.is_empty(), "{resources:?}");
    assert!(
        warnings.iter().any(|w| w.contains("ListDeploymentGroups")),
        "{warnings:?}"
    );
}
