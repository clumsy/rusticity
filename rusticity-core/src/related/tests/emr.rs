//! Related resources of an EMR cluster: its subnet and security groups, its
//! service role, instance profile and log bucket, from DescribeCluster only.
use super::*;

const ARN: &str = "arn:aws:elasticmapreduce:us-east-1:123456789012:cluster/j-WEB";

async fn discover_with(
    status: u16,
    answer: &'static str,
) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(target);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer.as_bytes().to_vec())
            .unwrap()
    });
    let source = Resource::from_arn(ARN).unwrap();
    assert_eq!(source.kind, ResourceKind::EmrCluster);
    let (tx, mut rx) = mpsc::channel(32);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

#[test]
fn clusters_have_related_resources() {
    assert!(supported(ResourceKind::EmrCluster));
}

#[tokio::test]
async fn a_cluster_names_its_network_roles_and_log_bucket_and_only_reads() {
    let (resources, warnings, seen) = discover_with(
        200,
        r#"{"Cluster":{"Id":"j-WEB","Name":"web","LogUri":"s3n://emr-logs/web/","ServiceRole":"EMR_DefaultRole",
"Ec2InstanceAttributes":{"Ec2SubnetId":"subnet-a","IamInstanceProfile":"EMR_EC2_DefaultRole",
"EmrManagedMasterSecurityGroup":"sg-m","EmrManagedSlaveSecurityGroup":"sg-s",
"AdditionalMasterSecurityGroups":["sg-m2"],"AdditionalSlaveSecurityGroups":[]}}}"#,
    )
    .await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let mut found: Vec<(ResourceKind, String)> =
        resources.iter().map(|r| (r.kind, r.arn.clone())).collect();
    found.sort();
    let mut expected = vec![
        (
            ResourceKind::Subnet,
            "arn:aws:ec2:us-east-1:123456789012:subnet/subnet-a".to_string(),
        ),
        (
            ResourceKind::SecurityGroup,
            "arn:aws:ec2:us-east-1:123456789012:security-group/sg-m".to_string(),
        ),
        (
            ResourceKind::SecurityGroup,
            "arn:aws:ec2:us-east-1:123456789012:security-group/sg-s".to_string(),
        ),
        (
            ResourceKind::SecurityGroup,
            "arn:aws:ec2:us-east-1:123456789012:security-group/sg-m2".to_string(),
        ),
        (
            ResourceKind::Role,
            "arn:aws:iam::123456789012:role/EMR_DefaultRole".to_string(),
        ),
        (
            ResourceKind::Reference,
            "arn:aws:iam::123456789012:instance-profile/EMR_EC2_DefaultRole".to_string(),
        ),
        (ResourceKind::Bucket, "arn:aws:s3:::emr-logs".to_string()),
    ];
    expected.sort();
    assert_eq!(found, expected);
    assert_eq!(seen, ["ElasticMapReduce.DescribeCluster"], "read-only");
}

#[tokio::test]
async fn a_denied_describe_is_a_warning_not_a_result() {
    let (resources, warnings, _) = discover_with(
        400,
        r#"{"__type":"AccessDeniedException","message":"not allowed"}"#,
    )
    .await;
    assert!(resources.is_empty(), "{resources:?}");
    assert!(!warnings.is_empty());
}
