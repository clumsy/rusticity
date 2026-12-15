//! Related resources of a SageMaker HyperPod cluster: its EKS cluster,
//! network, roles and lifecycle scripts bucket.
use super::*;

const TRAIN: &str = "arn:aws:sagemaker:us-east-1:123456789012:cluster/abc123";
const EKS: &str = "arn:aws:eks:us-east-1:123456789012:cluster/ml";

type Respond = fn(&str, &str) -> (u16, String);

async fn discover_with(respond: Respond) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(format!("{target} {body}"));
        let (status, answer) = respond(&target, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(TRAIN).unwrap();
    assert_eq!(source.kind, ResourceKind::HyperPodCluster);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

fn answer(target: &str, _body: &str) -> (u16, String) {
    match target {
        "SageMaker.DescribeCluster" => (
            200,
            format!(
                r#"{{"ClusterArn":"{TRAIN}","ClusterName":"train","ClusterStatus":"InService","CreationTime":1700000000,
"ClusterRole":"arn:aws:iam::123456789012:role/hyperpod-cluster",
"InstanceGroups":[
 {{"InstanceGroupName":"workers","InstanceType":"ml.p5.48xlarge","ExecutionRole":"arn:aws:iam::123456789012:role/hyperpod-exec",
  "LifeCycleConfig":{{"SourceS3Uri":"s3://hp-scripts/lifecycle","OnCreate":"on_create.sh"}}}},
 {{"InstanceGroupName":"controller","InstanceType":"ml.m5.xlarge","ExecutionRole":"arn:aws:iam::123456789012:role/hyperpod-exec",
  "LifeCycleConfig":{{"SourceS3Uri":"s3://hp-scripts/controller","OnCreate":"on_create.sh"}}}}
],
"VpcConfig":{{"SecurityGroupIds":["sg-0hp"],"Subnets":["subnet-0a","subnet-0b"]}},
"Orchestrator":{{"Eks":{{"ClusterArn":"{EKS}"}}}}}}"#
            ),
        ),
        "SageMaker.ListClusterNodes" => (200, r#"{"ClusterNodeSummaries":[]}"#.into()),
        "SageMaker.ListTags" => (200, r#"{"Tags":[]}"#.into()),
        _ => (
            400,
            r#"{"__type":"AccessDeniedException","Message":"not authorized"}"#.into(),
        ),
    }
}

#[test]
fn hyperpod_clusters_have_related_resources() {
    assert!(supported(ResourceKind::HyperPodCluster));
}

#[tokio::test]
async fn a_cluster_names_what_it_runs_on_and_with_once_each() {
    let (resources, warnings, seen) = discover_with(answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::EksCluster, "ml"),
            (ResourceKind::Subnet, "subnet-0a"),
            (ResourceKind::Subnet, "subnet-0b"),
            (ResourceKind::SecurityGroup, "sg-0hp"),
            (ResourceKind::Role, "hyperpod-cluster"),
            (ResourceKind::Role, "hyperpod-exec"),
            (ResourceKind::Bucket, "hp-scripts"),
        ]
    );
    let describe = seen
        .iter()
        .find(|c| c.starts_with("SageMaker.DescribeCluster "))
        .unwrap();
    assert!(describe.contains(TRAIN), "read by its ARN: {describe}");
    assert!(
        seen.iter().all(|c| c.starts_with("SageMaker.Describe")
            || c.starts_with("SageMaker.List")
            || c.contains("Action=DescribeSubnets")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn an_unreadable_cluster_fails_the_search() {
    let (resources, warnings, _) = discover_with(|target, body| match target {
        "SageMaker.DescribeCluster" => (
            400,
            r#"{"__type":"AccessDeniedException","Message":"not authorized"}"#.into(),
        ),
        _ => answer(target, body),
    })
    .await;
    assert!(resources.is_empty(), "{resources:?}");
    assert!(
        warnings.iter().any(|w| w.contains("DescribeCluster")),
        "{warnings:?}"
    );
}
