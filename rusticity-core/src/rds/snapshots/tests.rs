use super::RdsSnapshotClient;
use crate::config::AwsConfig;
use aws_smithy_http_client::test_util::infallible_client_fn;

const NS: &str = r#"xmlns="http://rds.amazonaws.com/doc/2014-10-31/""#;
const DENIED: &str = "<ErrorResponse><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>denied</Message></Error><RequestId>1</RequestId></ErrorResponse>";

fn instance_snapshots(body: &str) -> String {
    let data = "<DBSnapshot><DBSnapshotIdentifier>orders-2024</DBSnapshotIdentifier>\
<DBInstanceIdentifier>orders</DBInstanceIdentifier><SnapshotCreateTime>2023-11-14T22:13:20.000Z</SnapshotCreateTime>\
<OriginalSnapshotCreateTime>2023-11-01T00:00:00.000Z</OriginalSnapshotCreateTime>\
<Engine>postgres</Engine><EngineVersion>17.2</EngineVersion><Status>available</Status><PercentProgress>100</PercentProgress>\
<SnapshotType>manual</SnapshotType><AllocatedStorage>20</AllocatedStorage><Encrypted>true</Encrypted>\
<AvailabilityZone>us-east-2a</AvailabilityZone><KmsKeyId>arn:aws:kms:us-east-2:123456789012:key/k1</KmsKeyId>\
<VpcId>vpc-1</VpcId><Port>5432</Port><LicenseModel>postgresql-license</LicenseModel>\
<IAMDatabaseAuthenticationEnabled>false</IAMDatabaseAuthenticationEnabled><OptionGroupName>default:postgres-17</OptionGroupName>\
<DBSnapshotArn>arn:aws:rds:us-east-2:123456789012:snapshot:orders-2024</DBSnapshotArn>\
<TagList><Tag><Key>team</Key><Value>core</Value></Tag><Tag><Key>env</Key><Value>prod</Value></Tag></TagList></DBSnapshot>";
    let bare = "<DBSnapshot><DBSnapshotIdentifier>a-bare</DBSnapshotIdentifier></DBSnapshot>";
    let (rows, marker) = if body.contains("Marker=m2") {
        (bare, "")
    } else if body.contains("DBSnapshotIdentifier=orders-2024") {
        (data, "")
    } else {
        (data, "<Marker>m2</Marker>")
    };
    format!("<DescribeDBSnapshotsResponse {NS}><DescribeDBSnapshotsResult><DBSnapshots>{rows}</DBSnapshots>{marker}</DescribeDBSnapshotsResult></DescribeDBSnapshotsResponse>")
}

fn cluster_snapshots(body: &str) -> String {
    let rows = if body.contains("DBClusterSnapshotIdentifier=missing") {
        ""
    } else {
        "<DBClusterSnapshot><DBClusterSnapshotIdentifier>rds:shop-2024</DBClusterSnapshotIdentifier>\
<DBClusterIdentifier>shop</DBClusterIdentifier><SnapshotCreateTime>2023-11-14T22:13:20.000Z</SnapshotCreateTime>\
<Engine>aurora-postgresql</Engine><EngineVersion>16.1</EngineVersion><Status>available</Status><PercentProgress>100</PercentProgress>\
<SnapshotType>automated</SnapshotType><AllocatedStorage>1</AllocatedStorage><StorageEncrypted>false</StorageEncrypted>\
<AvailabilityZones><member>us-east-2a</member><member>us-east-2b</member></AvailabilityZones>\
<VpcId>vpc-2</VpcId><Port>5432</Port><DBClusterSnapshotArn>arn:aws:rds:us-east-2:123456789012:cluster-snapshot:rds:shop-2024</DBClusterSnapshotArn></DBClusterSnapshot>"
    };
    format!("<DescribeDBClusterSnapshotsResponse {NS}><DescribeDBClusterSnapshotsResult><DBClusterSnapshots>{rows}</DBClusterSnapshots></DescribeDBClusterSnapshotsResult></DescribeDBClusterSnapshotsResponse>")
}

fn action(body: &str) -> &str {
    body.split('&')
        .find_map(|p| p.strip_prefix("Action="))
        .unwrap_or_default()
}

fn client(respond: fn(&str) -> (u16, String)) -> RdsSnapshotClient {
    let http = infallible_client_fn(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        let (status, answer) = respond(&body);
        http::Response::builder()
            .status(status)
            .header("content-type", "text/xml")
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
    RdsSnapshotClient::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-2",
        "123456789012",
    ))
}

fn answer(body: &str) -> (u16, String) {
    match action(body) {
        "DescribeDBSnapshots" => (200, instance_snapshots(body)),
        "DescribeDBClusterSnapshots" => (200, cluster_snapshots(body)),
        _ => (403, DENIED.into()),
    }
}

fn clusters_denied(body: &str) -> (u16, String) {
    match action(body) {
        "DescribeDBSnapshots" => (200, instance_snapshots(body)),
        _ => (403, DENIED.into()),
    }
}

#[tokio::test]
async fn the_list_reads_every_page_of_both_kinds_of_snapshot() {
    let list = Box::pin(client(answer).list_snapshots()).await.unwrap();
    let ids: Vec<(&str, bool)> = list.iter().map(|s| (s.id.as_str(), s.cluster)).collect();
    assert_eq!(
        ids,
        [
            ("a-bare", false),
            ("orders-2024", false),
            ("rds:shop-2024", true)
        ]
    );
    let orders = &list[1];
    assert_eq!(orders.source, "orders");
    assert_eq!(orders.created, "2023-11-14 22:13:20 (UTC)");
    assert_eq!(orders.original_created, "2023-11-01 00:00:00 (UTC)");
    assert_eq!(orders.engine, "postgres");
    assert_eq!(orders.progress, Some(100));
    assert_eq!(orders.kind, "manual");
    assert_eq!(orders.storage_gib, Some(20));
    assert_eq!(orders.encrypted, Some(true));
    assert_eq!(orders.iam_auth, Some(false));
    assert_eq!(orders.port, Some(5432));
    assert_eq!(orders.option_group, "default:postgres-17");
    assert_eq!(
        orders.tags,
        [
            ("env".to_string(), "prod".to_string()),
            ("team".to_string(), "core".to_string())
        ]
    );
    let shop = &list[2];
    assert_eq!(shop.source, "shop");
    assert_eq!(shop.kind, "automated");
    assert_eq!(shop.zone, "us-east-2a, us-east-2b");
    assert_eq!(shop.encrypted, Some(false));
    assert_eq!(shop.original_created, "");
    assert_eq!(list[0].progress, None);
    assert_eq!(list[0].encrypted, None);
}

#[tokio::test]
async fn a_failed_cluster_snapshots_read_fails_the_list() {
    let error = Box::pin(client(clusters_denied).list_snapshots())
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("DescribeDBClusterSnapshots"),
        "{error:#}"
    );
}

#[tokio::test]
async fn the_page_reads_the_one_snapshot_of_its_kind() {
    let c = client(answer);
    let one = Box::pin(c.snapshot("orders-2024", false)).await.unwrap();
    assert_eq!(one.id, "orders-2024");
    let one = Box::pin(c.snapshot("rds:shop-2024", true)).await.unwrap();
    assert!(one.cluster);
    let gone = Box::pin(c.snapshot("missing", true)).await.unwrap_err();
    assert!(gone.to_string().contains("not found"), "{gone}");
}
