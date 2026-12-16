//! Related resources of an RDS snapshot: the DB instance or cluster it was
//! taken from, its KMS key and its VPC, from one describe call.
use super::*;

const NS: &str = r#"xmlns="http://rds.amazonaws.com/doc/2014-10-31/""#;

async fn discover_with(arn: &str) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(body.clone());
        let answer = if body.contains("Action=DescribeDBClusterSnapshots") {
            format!("<DescribeDBClusterSnapshotsResponse {NS}><DescribeDBClusterSnapshotsResult><DBClusterSnapshots>\
<DBClusterSnapshot><DBClusterSnapshotIdentifier>shop-final</DBClusterSnapshotIdentifier>\
<DBClusterIdentifier>shop</DBClusterIdentifier><VpcId>vpc-2</VpcId></DBClusterSnapshot>\
</DBClusterSnapshots></DescribeDBClusterSnapshotsResult></DescribeDBClusterSnapshotsResponse>")
        } else {
            format!(
                "<DescribeDBSnapshotsResponse {NS}><DescribeDBSnapshotsResult><DBSnapshots>\
<DBSnapshot><DBSnapshotIdentifier>rds:orders-2024</DBSnapshotIdentifier>\
<DBInstanceIdentifier>orders</DBInstanceIdentifier><VpcId>vpc-1</VpcId>\
<KmsKeyId>arn:aws:kms:us-east-1:123456789012:key/k1</KmsKeyId></DBSnapshot>\
</DBSnapshots></DescribeDBSnapshotsResult></DescribeDBSnapshotsResponse>"
            )
        };
        http::Response::builder()
            .status(200)
            .header("content-type", "text/xml")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(arn).unwrap();
    assert_eq!(source.kind, ResourceKind::RdsSnapshot);
    let (tx, mut rx) = mpsc::channel(32);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

fn arns(resources: &[Resource]) -> Vec<(ResourceKind, String)> {
    let mut found: Vec<_> = resources.iter().map(|r| (r.kind, r.arn.clone())).collect();
    found.sort();
    found
}

#[test]
fn snapshots_have_related_resources() {
    assert!(supported(ResourceKind::RdsSnapshot));
}

#[tokio::test]
async fn a_db_snapshot_names_its_instance_key_and_vpc_and_only_describes() {
    let (resources, warnings, seen) =
        discover_with("arn:aws:rds:us-east-1:123456789012:snapshot:rds:orders-2024").await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let mut expected = vec![
        (
            ResourceKind::Database,
            "arn:aws:rds:us-east-1:123456789012:db:orders".to_string(),
        ),
        (
            ResourceKind::Key,
            "arn:aws:kms:us-east-1:123456789012:key/k1".to_string(),
        ),
        (
            ResourceKind::Vpc,
            "arn:aws:ec2:us-east-1:123456789012:vpc/vpc-1".to_string(),
        ),
    ];
    expected.sort();
    assert_eq!(arns(&resources), expected);
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].contains("Action=DescribeDBSnapshots")
            && seen[0].contains("DBSnapshotIdentifier=rds%3Aorders-2024"),
        "{seen:?}"
    );
}

#[tokio::test]
async fn a_cluster_snapshot_names_its_cluster_and_vpc() {
    let (resources, warnings, seen) =
        discover_with("arn:aws:rds:us-east-1:123456789012:cluster-snapshot:shop-final").await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found = arns(&resources);
    assert!(
        found.contains(&(
            ResourceKind::Vpc,
            "arn:aws:ec2:us-east-1:123456789012:vpc/vpc-2".to_string()
        )),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .any(|(_, arn)| arn == "arn:aws:rds:us-east-1:123456789012:cluster:shop"),
        "{found:?}"
    );
    assert_eq!(found.len(), 2);
    assert!(
        seen[0].contains("Action=DescribeDBClusterSnapshots"),
        "{seen:?}"
    );
}
