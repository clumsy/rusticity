use crate::config::AwsConfig;
use crate::redshift::{AuditLogging, RedshiftNode, RedshiftRole};
use crate::RedshiftClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const NS: &str = r#"xmlns="http://redshift.amazonaws.com/doc/2012-12-01/""#;
const WAREHOUSE: &str = "arn:aws:redshift:us-east-2:123456789012:cluster:warehouse";
const ROLE: &str = "arn:aws:iam::123456789012:role/redshift-copy";

fn response(action: &str, result: &str) -> String {
    format!(
        "<{action}Response {NS}><{action}Result>{result}</{action}Result>\
<ResponseMetadata><RequestId>1</RequestId></ResponseMetadata></{action}Response>"
    )
}

fn warehouse() -> String {
    format!(
        "<Cluster><ClusterIdentifier>warehouse</ClusterIdentifier><NodeType>ra3.xlplus</NodeType>\
<ClusterStatus>available</ClusterStatus><ClusterAvailabilityStatus>Available</ClusterAvailabilityStatus>\
<MasterUsername>admin-secret-name</MasterUsername><DBName>dev</DBName>\
<Endpoint><Address>warehouse.abc.us-east-2.redshift.amazonaws.com</Address><Port>5439</Port></Endpoint>\
<ClusterCreateTime>2023-11-14T22:13:20Z</ClusterCreateTime><AutomatedSnapshotRetentionPeriod>7</AutomatedSnapshotRetentionPeriod>\
<VpcSecurityGroups><VpcSecurityGroup><VpcSecurityGroupId>sg-0dw</VpcSecurityGroupId><Status>active</Status></VpcSecurityGroup></VpcSecurityGroups>\
<ClusterSubnetGroupName>dw-subnets</ClusterSubnetGroupName><VpcId>vpc-0dw</VpcId><AvailabilityZone>us-east-2a</AvailabilityZone>\
<PreferredMaintenanceWindow>sun:05:00-sun:05:30</PreferredMaintenanceWindow><ClusterVersion>1.0</ClusterVersion>\
<NumberOfNodes>2</NumberOfNodes><PubliclyAccessible>false</PubliclyAccessible><Encrypted>true</Encrypted>\
<KmsKeyId>arn:aws:kms:us-east-2:123456789012:key/k1</KmsKeyId><EnhancedVpcRouting>true</EnhancedVpcRouting>\
<ClusterNodes><member><NodeRole>LEADER</NodeRole><PrivateIPAddress>10.0.0.10</PrivateIPAddress><PublicIPAddress></PublicIPAddress></member>\
<member><NodeRole>COMPUTE-0</NodeRole><PrivateIPAddress>10.0.0.11</PrivateIPAddress></member></ClusterNodes>\
<Tags><Tag><Key>team</Key><Value>data</Value></Tag><Tag><Key>app</Key><Value>shop</Value></Tag></Tags>\
<IamRoles><ClusterIamRole><IamRoleArn>{ROLE}</IamRoleArn><ApplyStatus>in-sync</ApplyStatus></ClusterIamRole></IamRoles>\
<DefaultIamRoleArn>{ROLE}</DefaultIamRoleArn><MultiAZ>Disabled</MultiAZ>\
<TotalStorageCapacityInMegaBytes>4194304</TotalStorageCapacityInMegaBytes>\
<ClusterNamespaceArn>arn:aws:redshift:us-east-2:123456789012:namespace:ns-uuid-1</ClusterNamespaceArn>\
<ModifyStatus>modifying</ModifyStatus><PendingModifiedValues><NodeType>ra3.4xlarge</NodeType><NumberOfNodes>4</NumberOfNodes></PendingModifiedValues>\
<PendingActions><member>resize</member></PendingActions><ClusterRevisionNumber>1234</ClusterRevisionNumber><AllowVersionUpgrade>true</AllowVersionUpgrade>\
<MaintenanceTrackName>current</MaintenanceTrackName><IpAddressType>dualstack</IpAddressType>\
<ClusterParameterGroups><ClusterParameterGroup><ParameterGroupName>default.redshift-1.0</ParameterGroupName><ParameterApplyStatus>in-sync</ParameterApplyStatus></ClusterParameterGroup></ClusterParameterGroups>\
<ElasticIpStatus><ElasticIp>52.1.2.3</ElasticIp><Status>active</Status></ElasticIpStatus>\
<ClusterSnapshotCopyStatus><DestinationRegion>us-west-2</DestinationRegion></ClusterSnapshotCopyStatus>\
<MasterPasswordSecretArn>arn:aws:secretsmanager:us-east-2:123456789012:secret:redshift!warehouse-admin-AbCdEf</MasterPasswordSecretArn>\
</Cluster>"
    )
}

fn clusters(body: &str) -> String {
    // The cluster asked for, or the second page.
    if body.contains("ClusterIdentifier=warehouse") || body.contains("Marker=m2") {
        response(
            "DescribeClusters",
            &format!("<Clusters>{}</Clusters>", warehouse()),
        )
    } else {
        response(
            "DescribeClusters",
            "<Clusters><Cluster><ClusterIdentifier>analytics</ClusterIdentifier><NodeType>dc2.large</NodeType>\
<ClusterStatus>paused</ClusterStatus><NumberOfNodes>1</NumberOfNodes></Cluster></Clusters><Marker>m2</Marker>",
        )
    }
}

fn logging() -> String {
    response(
        "DescribeLoggingStatus",
        "<LoggingEnabled>true</LoggingEnabled><BucketName>dw-audit</BucketName><S3KeyPrefix>warehouse/</S3KeyPrefix>\
<LogDestinationType>s3</LogDestinationType><LogExports></LogExports><LastSuccessfulDeliveryTime>2023-11-14T22:13:20Z</LastSuccessfulDeliveryTime>",
    )
}

fn denied(action: &str) -> String {
    format!(
        "<ErrorResponse {NS}><Error><Type>Sender</Type><Code>AccessDenied</Code>\
<Message>User is not authorized to perform: redshift:{action}</Message></Error><RequestId>1</RequestId></ErrorResponse>"
    )
}

fn action(body: &str) -> &str {
    body.split('&')
        .find_map(|p| p.strip_prefix("Action="))
        .unwrap_or_default()
}

fn answer(body: &str) -> (u16, String) {
    match action(body) {
        "DescribeClusters" => (200, clusters(body)),
        "DescribeLoggingStatus" => (200, logging()),
        "DescribeClusterSnapshots" => (
            200,
            response(
                "DescribeClusterSnapshots",
                "<Snapshots><Snapshot><SnapshotIdentifier>old</SnapshotIdentifier><Status>available</Status><SnapshotType>manual</SnapshotType>\
<SnapshotCreateTime>2023-11-01T00:00:00Z</SnapshotCreateTime><TotalBackupSizeInMegaBytes>2048.0</TotalBackupSizeInMegaBytes><NumberOfNodes>2</NumberOfNodes></Snapshot>\
<Snapshot><SnapshotIdentifier>new</SnapshotIdentifier><Status>available</Status><SnapshotType>automated</SnapshotType>\
<SnapshotCreateTime>2023-11-14T00:00:00Z</SnapshotCreateTime><Encrypted>true</Encrypted></Snapshot></Snapshots>",
            ),
        ),
        "DescribeDataSharesForProducer" => (
            200,
            response(
                "DescribeDataSharesForProducer",
                "<DataShares><member><DataShareArn>arn:aws:redshift:us-east-2:123456789012:datashare:ns-uuid-1/sales</DataShareArn>\
<ProducerArn>arn:aws:redshift:us-east-2:123456789012:namespace:ns-uuid-1</ProducerArn><AllowPubliclyAccessibleConsumers>false</AllowPubliclyAccessibleConsumers>\
<DataShareAssociations><member><ConsumerIdentifier>999999999999</ConsumerIdentifier><Status>ACTIVE</Status></member></DataShareAssociations></member></DataShares>",
            ),
        ),
        other => (400, denied(other)),
    }
}

/// A client in us-east-2 of account 123456789012 that answers each request
/// body with `respond`; it records each body.
fn client(respond: fn(&str) -> (u16, String)) -> (RedshiftClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(body.clone());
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "123456789012");
    (RedshiftClient::new(config), seen)
}

#[tokio::test]
async fn clusters_are_every_page_by_identifier() {
    let (redshift, seen) = client(answer);
    let clusters = redshift.list_clusters().await.unwrap();
    let ids: Vec<&str> = clusters.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["analytics", "warehouse"]);
    let (analytics, warehouse) = (&clusters[0], &clusters[1]);
    assert_eq!(analytics.status, "paused");
    assert_eq!(analytics.nodes, Some(1));
    assert_eq!(warehouse.arn, WAREHOUSE);
    assert_eq!(warehouse.status, "available");
    assert_eq!(warehouse.availability, "Available");
    assert_eq!(warehouse.node_type, "ra3.xlplus");
    assert_eq!(warehouse.nodes, Some(2));
    assert_eq!(warehouse.database, "dev");
    assert_eq!(
        warehouse.endpoint,
        "warehouse.abc.us-east-2.redshift.amazonaws.com:5439"
    );
    assert_eq!(warehouse.vpc_id, "vpc-0dw");
    assert_eq!(warehouse.subnet_group, "dw-subnets");
    assert_eq!(warehouse.security_groups, ["sg-0dw"]);
    assert_eq!(warehouse.public, Some(false));
    assert_eq!(warehouse.encrypted, Some(true));
    assert_eq!(
        warehouse.kms_key,
        "arn:aws:kms:us-east-2:123456789012:key/k1"
    );
    assert_eq!(warehouse.enhanced_vpc_routing, Some(true));
    assert_eq!(warehouse.storage_mb, Some(4194304));
    assert_eq!(warehouse.snapshot_retention, Some(7));
    assert_eq!(warehouse.created, "2023-11-14 22:13:20 (UTC)");
    assert_eq!(warehouse.namespace, "ns-uuid-1");
    assert_eq!(warehouse.modify_status, "modifying");
    assert_eq!(warehouse.pending_values, "Node type: ra3.4xlarge, Nodes: 4");
    assert_eq!(warehouse.pending_actions, ["resize"]);
    assert_eq!(warehouse.revision, "1234");
    assert_eq!(warehouse.allow_version_upgrade, Some(true));
    assert_eq!(warehouse.maintenance_track, "current");
    assert_eq!(warehouse.ip_address_type, "dualstack");
    assert_eq!(
        warehouse.parameter_groups,
        ["default.redshift-1.0 (in-sync)"]
    );
    assert_eq!(warehouse.elastic_ip, "52.1.2.3 (active)");
    assert_eq!(warehouse.snapshot_copy_region, "us-west-2");
    assert!(warehouse
        .password_secret
        .contains(":secret:redshift!warehouse"));
    assert_eq!(
        warehouse.roles,
        [RedshiftRole {
            arn: ROLE.into(),
            status: "in-sync".into(),
            default: true,
        }]
    );
    assert_eq!(
        warehouse.cluster_nodes[1],
        RedshiftNode {
            role: "COMPUTE-0".into(),
            private_ip: "10.0.0.11".into(),
            public_ip: String::new(),
        }
    );
    let tags = vec![
        ("app".into(), "shop".into()),
        ("team".into(), "data".into()),
    ];
    assert_eq!(warehouse.tags, tags);
    assert!(
        !format!("{clusters:?}").contains("admin-secret-name"),
        "never the admin user"
    );
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
}

#[tokio::test]
async fn a_page_reads_its_cluster_and_audit_logging_and_each_tab_on_its_own() {
    let (redshift, seen) = client(answer);
    let detail = redshift.cluster_details("warehouse").await.unwrap();
    assert_eq!((&detail.snapshots, &detail.datashares), (&None, &None));
    assert_eq!(seen.lock().unwrap().len(), 2, "the cluster and its logging");
    assert_eq!(detail.cluster.id, "warehouse");
    assert_eq!(
        detail.logging,
        Ok(AuditLogging {
            enabled: true,
            destination: "s3".into(),
            bucket: "dw-audit".into(),
            prefix: "warehouse/".into(),
            exports: vec![],
            last_delivery: "2023-11-14 22:13:20 (UTC)".into(),
            ..Default::default()
        })
    );
    let snapshots = redshift.snapshots("warehouse").await.unwrap();
    let ids: Vec<&str> = snapshots.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["new", "old"], "newest first");
    assert_eq!(snapshots[1].size_mb, Some(2048));
    assert_eq!(snapshots[0].encrypted, Some(true));
    let shares = redshift
        .datashares(&detail.cluster.namespace_arn)
        .await
        .unwrap();
    assert_eq!(shares[0].name, "ns-uuid-1/sales");
    assert_eq!(shares[0].consumers, ["999999999999"]);
    assert_eq!(shares[0].status, "ACTIVE");
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter()
            .any(|b| b.contains("ProducerArn=arn%3Aaws%3Aredshift")),
        "datashares of the namespace: {seen:?}"
    );
    assert!(
        seen.iter().all(|b| b.contains("Action=Describe")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn failed_logging_keeps_the_page_and_a_denied_read_fails_it() {
    let (redshift, _) = client(|body| match action(body) {
        "DescribeLoggingStatus" => (400, denied("DescribeLoggingStatus")),
        _ => answer(body),
    });
    let detail = redshift.cluster_details("warehouse").await.unwrap();
    assert_eq!(detail.cluster.node_type, "ra3.xlplus", "the rest stays");
    let error = detail.logging.unwrap_err();
    assert!(
        error.starts_with("Redshift DescribeLoggingStatus"),
        "{error}"
    );

    let (redshift, _) = client(|body| (400, denied(action(body))));
    let error = redshift.list_clusters().await.unwrap_err().to_string();
    assert!(
        error.starts_with("Redshift DescribeClusters") && error.contains("not authorized"),
        "{error}"
    );
}

#[tokio::test]
async fn a_missing_cluster_is_not_found() {
    let (redshift, _) = client(|body| match action(body) {
        "DescribeClusters" => (200, response("DescribeClusters", "<Clusters></Clusters>")),
        _ => answer(body),
    });
    let error = redshift.cluster("gone").await.unwrap_err().to_string();
    assert!(
        error.contains("not found or not accessible: gone"),
        "{error}"
    );
}
