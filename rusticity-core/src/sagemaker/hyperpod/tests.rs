use super::{ClusterNode, HyperPodClusterDetail, InstanceGroup, RestrictedGroup};
use crate::config::AwsConfig;
use crate::SageMakerClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const TRAIN: &str = "arn:aws:sagemaker:us-east-2:123456789012:cluster/abc123";
const EKS: &str = "arn:aws:eks:us-east-2:123456789012:cluster/ml";
const ROLE: &str = "arn:aws:iam::123456789012:role/hyperpod-exec";

fn clusters(body: &str) -> String {
    if body.contains(r#""NextToken":"t2""#) {
        format!(
            r#"{{"ClusterSummaries":[{{"ClusterArn":"{TRAIN}","ClusterName":"train","CreationTime":1700000000,"ClusterStatus":"InService"}}]}}"#
        )
    } else {
        r#"{"ClusterSummaries":[{"ClusterArn":"arn:aws:sagemaker:us-east-2:123456789012:cluster/def456","ClusterName":"eval",
"CreationTime":1700000000,"ClusterStatus":"Failed"}],"NextToken":"t2"}"#
            .into()
    }
}

fn cluster() -> String {
    format!(
        r#"{{"ClusterArn":"{TRAIN}","ClusterName":"train","ClusterStatus":"InService","CreationTime":1700000000,
"InstanceGroups":[
 {{"CurrentCount":2,"TargetCount":4,"InstanceGroupName":"workers","InstanceType":"ml.p5.48xlarge",
  "LifeCycleConfig":{{"SourceS3Uri":"s3://hp-scripts/lifecycle","OnCreate":"on_create.sh"}},
  "ExecutionRole":"{ROLE}","ThreadsPerCore":1,"Status":"Updating",
  "CurrentImageReleaseVersion":"3.0.8","ImageVersionStatus":"UpdateAvailable",
  "TrainingPlanArn":"arn:aws:sagemaker:us-east-2:123456789012:training-plan/p5-week",
  "ActiveOperations":{{"Scaling":2}},"CapacityRequirements":{{"OnDemand":{{}}}},
  "InstanceStorageConfigs":[{{"EbsVolumeConfig":{{"VolumeSizeInGB":500}}}}],
  "KubernetesConfig":{{"CurrentLabels":{{"nvidia.com/mig.config":"all-1g.10gb"}}}}}}
],
"VpcConfig":{{"SecurityGroupIds":["sg-0hp"],"Subnets":["subnet-0a"]}},
"RestrictedInstanceGroups":[{{"InstanceGroupName":"forge","Status":"InService","InstanceType":"ml.p5.48xlarge","CurrentCount":1,
  "ExecutionRole":"{ROLE}","TrainingPlanArn":"arn:aws:sagemaker:us-east-2:123456789012:training-plan/p5-week",
  "InstanceStorageConfigs":[{{"EbsVolumeConfig":{{"VolumeSizeInGB":200}}}}]}}],
"NodeProvisioningMode":"Continuous",
"Orchestrator":{{"Eks":{{"ClusterArn":"{EKS}"}}}},"NodeRecovery":"Automatic"}}"#
    )
}

fn nodes(body: &str) -> String {
    if body.contains(r#""NextToken":"n2""#) {
        r#"{"ClusterNodeSummaries":[{"InstanceGroupName":"workers","InstanceId":"i-0b","InstanceType":"ml.p5.48xlarge",
"LaunchTime":1700000600,"InstanceStatus":{"Status":"Pending","Message":"booting"}}]}"#
            .into()
    } else {
        r#"{"ClusterNodeSummaries":[{"InstanceGroupName":"workers","InstanceId":"i-0a","InstanceType":"ml.p5.48xlarge",
"LaunchTime":1700000000,"InstanceStatus":{"Status":"Running"},"PrivateDnsHostname":"ip-10-0-0-1.ec2.internal",
"LastSoftwareUpdateTime":1700000300,"CurrentImageReleaseVersion":"3.0.8","ImageVersionStatus":"UpdateAvailable"}],"NextToken":"n2"}"#
            .into()
    }
}

fn denied(operation: &str) -> (u16, String) {
    (
        400,
        format!(
            r#"{{"__type":"AccessDeniedException","Message":"User is not authorized to perform: sagemaker:{operation}"}}"#
        ),
    )
}

/// EC2 DescribeSubnets, a Query call with no target: `subnet-0a` in
/// us-east-2a.
const SUBNETS: &str = r#"<DescribeSubnetsResponse xmlns="http://ec2.amazonaws.com/doc/2016-11-15/"><subnetSet>
<item><subnetId>subnet-0a</subnetId><availabilityZone>us-east-2a</availabilityZone></item></subnetSet></DescribeSubnetsResponse>"#;

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "" if body.contains("Action=DescribeSubnets") => (200, SUBNETS.into()),
        "ListClusters" => (200, clusters(body)),
        "DescribeCluster" => (200, cluster()),
        "ListClusterNodes" => (200, nodes(body)),
        "ListTags" => (200, r#"{"Tags":[{"Key":"team","Value":"ml"}]}"#.into()),
        other => denied(other),
    }
}

type Respond = fn(&str, &str) -> (u16, String);

/// A client in us-east-2 that answers each operation and body with
/// `respond`; it records each call as `operation body`.
fn client(respond: Respond) -> (SageMakerClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("SageMaker."))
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
    (SageMakerClient::new(config), seen)
}

#[tokio::test]
async fn clusters_are_every_page_by_name() {
    let (sagemaker, seen) = client(answer);
    let clusters = sagemaker.list_clusters().await.unwrap();
    let names: Vec<&str> = clusters.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["eval", "train"]);
    assert_eq!(clusters[1].arn, TRAIN);
    assert_eq!(clusters[1].status, "InService");
    assert_eq!(clusters[1].created, "2023-11-14 22:13:20 (UTC)");
    assert_eq!(clusters[0].status, "Failed");
    assert_eq!(seen.lock().unwrap().len(), 2);
}

/// The page of the cluster `name`, then the own read of each of its tabs.
async fn with_tabs(sagemaker: &SageMakerClient, name: &str) -> HyperPodClusterDetail {
    let mut detail = sagemaker.cluster_details(name).await.unwrap();
    detail.nodes = Some(sagemaker.cluster_nodes(name).await);
    detail.tags = Some(sagemaker.tags(&detail.cluster.arn).await);
    detail
}

#[tokio::test]
async fn a_page_reads_its_groups_and_each_tab_every_page_of_nodes_and_its_tags() {
    let (sagemaker, seen) = client(answer);
    let detail = sagemaker.cluster_details("train").await.unwrap();
    assert_eq!((&detail.nodes, &detail.tags), (&None, &None));
    assert!(
        !seen
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.starts_with("ListClusterNodes") || c.starts_with("ListTags")),
        "no tab is read with the page"
    );
    let detail = with_tabs(&sagemaker, "train").await;
    assert_eq!(detail.cluster.arn, TRAIN);
    assert_eq!(detail.orchestrator, "EKS");
    assert_eq!(detail.eks_cluster, EKS);
    assert_eq!(detail.node_recovery, "Automatic");
    assert_eq!(detail.subnets, ["subnet-0a"]);
    assert_eq!(detail.security_groups, ["sg-0hp"]);
    assert_eq!(
        detail.groups,
        [InstanceGroup {
            name: "workers".into(),
            instance_type: "ml.p5.48xlarge".into(),
            current: Some(2),
            target: Some(4),
            status: "Updating".into(),
            execution_role: ROLE.into(),
            lifecycle_scripts: "s3://hp-scripts/lifecycle".into(),
            scripts: vec!["on_create.sh".into()],
            image_status: "UpdateAvailable".into(),
            image_version: "3.0.8".into(),
            capacity: "On-Demand".into(),
            training_plan: "arn:aws:sagemaker:us-east-2:123456789012:training-plan/p5-week".into(),
            zones: vec!["us-east-2a".into()],
            operations: vec![("Scaling".into(), 2)],
            storage: Some(500),
            gpu_partitions: "all-1g.10gb".into(),
        }]
    );
    let nodes = detail.nodes.clone().unwrap().unwrap();
    assert_eq!(nodes.len(), 2, "every page");
    assert_eq!(
        nodes[0],
        ClusterNode {
            instance_id: "i-0a".into(),
            group: "workers".into(),
            instance_type: "ml.p5.48xlarge".into(),
            status: "Running".into(),
            launched: "2023-11-14 22:13:20 (UTC)".into(),
            private_dns: "ip-10-0-0-1.ec2.internal".into(),
            last_software_update: "2023-11-14 22:18:20 (UTC)".into(),
            image_version: "3.0.8".into(),
            image_status: "UpdateAvailable".into(),
        }
    );
    assert_eq!(detail.node_provisioning, "Continuous");
    assert_eq!(detail.auto_scaling, "", "none returned");
    assert_eq!(
        detail.restricted_groups,
        [RestrictedGroup {
            name: "forge".into(),
            status: "InService".into(),
            instance_type: "ml.p5.48xlarge".into(),
            current: Some(1),
            training_plan: "arn:aws:sagemaker:us-east-2:123456789012:training-plan/p5-week".into(),
            execution_role: ROLE.into(),
            storage: Some(200),
        }]
    );
    assert_eq!(nodes[1].status, "Pending");
    assert_eq!(detail.tags, Some(Ok(vec![("team".into(), "ml".into())])));
    let seen = seen.lock().unwrap().clone();
    let tags = seen.iter().find(|c| c.starts_with("ListTags")).unwrap();
    assert!(tags.contains(TRAIN), "{tags}");
    assert!(
        seen.iter().all(|c| c.starts_with("Describe")
            || c.starts_with("List")
            || c.starts_with(" Action=DescribeSubnets")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn failed_sections_keep_the_page_and_a_denied_read_fails_it() {
    let (sagemaker, _) = client(|operation, body| match operation {
        "ListClusterNodes" | "ListTags" => denied(operation),
        _ => answer(operation, body),
    });
    let detail = with_tabs(&sagemaker, "train").await;
    assert_eq!(detail.groups.len(), 1, "the rest stays");
    let error = detail.nodes.unwrap().unwrap_err();
    assert!(error.starts_with("SageMaker ListClusterNodes"), "{error}");
    let error = detail.tags.unwrap().unwrap_err();
    assert!(error.starts_with("SageMaker ListTags"), "{error}");

    let (sagemaker, _) = client(|operation, _| denied(operation));
    let error = sagemaker.list_clusters().await.unwrap_err().to_string();
    assert!(
        error.starts_with("SageMaker ListClusters") && error.contains("not authorized"),
        "{error}"
    );
    let error = sagemaker
        .cluster_details("train")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.starts_with("SageMaker DescribeCluster"), "{error}");

    let (sagemaker, _) = client(|operation, body| match operation {
        "DescribeCluster" => (200, "{}".into()),
        _ => answer(operation, body),
    });
    let error = sagemaker
        .cluster_details("gone")
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("not found or not accessible: gone"),
        "{error}"
    );
}

#[tokio::test]
async fn a_cluster_with_auto_scaling_off_reads_though_its_status_is_left_out() {
    // SageMaker leaves the auto scaling status out when the mode is Disable.
    let (sagemaker, seen) = client(|operation, body| match operation {
        "DescribeCluster" => (
            200,
            cluster().replacen('{', r#"{"AutoScaling":{"Mode":"Disable"},"#, 1),
        ),
        _ => answer(operation, body),
    });
    let detail = sagemaker.cluster_details(TRAIN).await.unwrap();
    assert_eq!(detail.cluster.name, "train");
    assert_eq!(detail.eks_cluster, EKS);
    assert_eq!(detail.groups.len(), 1);
    let describes = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.starts_with("DescribeCluster "))
        .count();
    assert_eq!(describes, 1, "read once, never asked again");
}

#[tokio::test]
async fn auto_scaling_reads_its_mode_and_status() {
    let (sagemaker, _) = client(|operation, body| match operation {
        "DescribeCluster" => (
            200,
            cluster().replacen(
                '{',
                r#"{"AutoScaling":{"Mode":"Enable","Status":"InService"},"#,
                1,
            ),
        ),
        _ => answer(operation, body),
    });
    let detail = sagemaker.cluster_details(TRAIN).await.unwrap();
    assert_eq!(detail.auto_scaling, "Enable");
    assert_eq!(detail.auto_scaling_status, "InService");
}

#[test]
fn only_an_auto_scaling_with_no_status_is_dropped() {
    let off = br#"{"ClusterName":"train","AutoScaling":{"Mode":"Disable"}}"#;
    let dropped = super::without_statusless_auto_scaling(off).unwrap();
    let dropped: serde_json::Value = serde_json::from_slice(&dropped).unwrap();
    assert_eq!(dropped, serde_json::json!({"ClusterName":"train"}));
    let on = br#"{"AutoScaling":{"Mode":"Enable","Status":"InService"}}"#;
    assert_eq!(super::without_statusless_auto_scaling(on), None, "kept");
    assert_eq!(super::without_statusless_auto_scaling(b"{}"), None);
    assert_eq!(super::without_statusless_auto_scaling(b"not json"), None);
}
