use crate::config::AwsConfig;
use crate::elasticache::{Cache, CacheDetail, CacheNode};
use crate::ElastiCacheClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const NS: &str = r#"xmlns="http://elasticache.amazonaws.com/doc/2015-02-02/""#;
const GROUP_ARN: &str = "arn:aws:elasticache:us-east-2:123456789012:replicationgroup:web";
const SESSIONS_ARN: &str = "arn:aws:elasticache:us-east-2:123456789012:cluster:sessions";

fn response(action: &str, result: &str) -> String {
    format!(
        "<{action}Response {NS}><{action}Result>{result}</{action}Result>\
<ResponseMetadata><RequestId>1</RequestId></ResponseMetadata></{action}Response>"
    )
}

/// `web`: a Valkey replication group, one shard, a primary and a replica.
fn groups() -> String {
    let members = ["web-001", "web-002"]
        .map(|id| format!("<ClusterId>{id}</ClusterId>"))
        .concat();
    let group = format!(
        "<ReplicationGroup><ReplicationGroupId>web</ReplicationGroupId><Description>Web cache</Description>\
<Status>available</Status><MemberClusters>{members}</MemberClusters>\
<NodeGroups><NodeGroup><NodeGroupId>0001</NodeGroupId><Status>available</Status><Slots>0-5461</Slots>\
<PrimaryEndpoint><Address>web.abc.ng.0001.use2.cache.amazonaws.com</Address><Port>6379</Port></PrimaryEndpoint>\
<NodeGroupMembers>\
<NodeGroupMember><CacheClusterId>web-001</CacheClusterId><CacheNodeId>0001</CacheNodeId>\
<ReadEndpoint><Address>web-001.abc.0001.use2.cache.amazonaws.com</Address><Port>6379</Port></ReadEndpoint>\
<PreferredAvailabilityZone>us-east-2a</PreferredAvailabilityZone><CurrentRole>primary</CurrentRole></NodeGroupMember>\
<NodeGroupMember><CacheClusterId>web-002</CacheClusterId><CacheNodeId>0001</CacheNodeId>\
<PreferredAvailabilityZone>us-east-2b</PreferredAvailabilityZone><CurrentRole>replica</CurrentRole></NodeGroupMember>\
</NodeGroupMembers></NodeGroup></NodeGroups>\
<AutomaticFailover>enabled</AutomaticFailover><MultiAZ>enabled</MultiAZ>\
<ClusterEnabled>false</ClusterEnabled><CacheNodeType>cache.t4g.small</CacheNodeType>\
<TransitEncryptionEnabled>true</TransitEncryptionEnabled><AtRestEncryptionEnabled>true</AtRestEncryptionEnabled>\
<KmsKeyId>arn:aws:kms:us-east-2:123456789012:key/k1</KmsKeyId><ARN>{GROUP_ARN}</ARN>\
<ReplicationGroupCreateTime>2023-11-14T22:13:20Z</ReplicationGroupCreateTime>\
<ClusterMode>disabled</ClusterMode><Engine>valkey</Engine>\
<DataTiering>disabled</DataTiering><AutoMinorVersionUpgrade>true</AutoMinorVersionUpgrade>\
<NetworkType>dual_stack</NetworkType><IpDiscovery>ipv4</IpDiscovery><TransitEncryptionMode>preferred</TransitEncryptionMode>\
<UserGroupIds><member>ug-1</member></UserGroupIds><SnapshotRetentionLimit>7</SnapshotRetentionLimit><SnapshotWindow>03:00-04:00</SnapshotWindow>\
<GlobalReplicationGroupInfo><GlobalReplicationGroupId>gds</GlobalReplicationGroupId><GlobalReplicationGroupMemberRole>primary</GlobalReplicationGroupMemberRole></GlobalReplicationGroupInfo>\
<LogDeliveryConfigurations><LogDeliveryConfiguration><LogType>slow-log</LogType><DestinationType>cloudwatch-logs</DestinationType>\
<DestinationDetails><CloudWatchLogsDetails><LogGroup>/cache/slow</LogGroup></CloudWatchLogsDetails></DestinationDetails>\
<LogFormat>json</LogFormat><Status>active</Status></LogDeliveryConfiguration></LogDeliveryConfigurations>\
</ReplicationGroup>"
    );
    response(
        "DescribeReplicationGroups",
        &format!("<ReplicationGroups>{group}</ReplicationGroups>"),
    )
}

/// The two members of `web`, and `sessions`, a Memcached cluster of two
/// nodes on its own; the second page holds `sessions`.
fn clusters(page: u8) -> String {
    let member = |id: &str, status: &str| {
        format!(
            "<CacheCluster><CacheClusterId>{id}</CacheClusterId><CacheNodeType>cache.t4g.small</CacheNodeType>\
<Engine>valkey</Engine><EngineVersion>8.0.1</EngineVersion><CacheClusterStatus>{status}</CacheClusterStatus>\
<NumCacheNodes>1</NumCacheNodes><ReplicationGroupId>web</ReplicationGroupId>\
<CacheClusterCreateTime>2023-11-14T22:14:20Z</CacheClusterCreateTime>\
<PreferredMaintenanceWindow>sun:05:00-sun:06:00</PreferredMaintenanceWindow>\
<NotificationConfiguration><TopicArn>arn:aws:sns:us-east-2:123456789012:cache</TopicArn><TopicStatus>active</TopicStatus></NotificationConfiguration>\
<CacheSubnetGroupName>private</CacheSubnetGroupName>\
<SecurityGroups><member><SecurityGroupId>sg-1</SecurityGroupId><Status>active</Status></member></SecurityGroups></CacheCluster>"
        )
    };
    let node = |id: &str, zone: &str| {
        format!(
            "<CacheNode><CacheNodeId>{id}</CacheNodeId><CacheNodeStatus>available</CacheNodeStatus>\
<Endpoint><Address>sessions.{id}.use2.cache.amazonaws.com</Address><Port>11211</Port></Endpoint>\
<CustomerAvailabilityZone>{zone}</CustomerAvailabilityZone></CacheNode>"
        )
    };
    let (items, more) = if page == 1 {
        (
            format!(
                "{}{}",
                member("web-001", "available"),
                member("web-002", "modifying")
            ),
            "<Marker>m2</Marker>",
        )
    } else {
        let nodes = format!(
            "{}{}",
            node("0001", "us-east-2a"),
            node("0002", "us-east-2b")
        );
        (
            format!(
                "<CacheCluster><CacheClusterId>sessions</CacheClusterId>\
<ConfigurationEndpoint><Address>sessions.cfg.use2.cache.amazonaws.com</Address><Port>11211</Port></ConfigurationEndpoint>\
<CacheNodeType>cache.t4g.micro</CacheNodeType><Engine>memcached</Engine><EngineVersion>1.6.22</EngineVersion>\
<CacheClusterStatus>available</CacheClusterStatus><NumCacheNodes>2</NumCacheNodes>\
<CacheClusterCreateTime>2023-11-14T23:13:20Z</CacheClusterCreateTime>\
<CacheNodes>{nodes}</CacheNodes><TransitEncryptionEnabled>false</TransitEncryptionEnabled>\
<AtRestEncryptionEnabled>false</AtRestEncryptionEnabled><ARN>{SESSIONS_ARN}</ARN></CacheCluster>"
            ),
            "",
        )
    };
    response(
        "DescribeCacheClusters",
        &format!("<CacheClusters>{items}</CacheClusters>{more}"),
    )
}

fn tags() -> String {
    response(
        "ListTagsForResource",
        "<TagList><Tag><Key>team</Key><Value>web</Value></Tag><Tag><Key>app</Key><Value>site</Value></Tag></TagList>",
    )
}

fn snapshots() -> String {
    response(
        "DescribeSnapshots",
        "<Snapshots><Snapshot><SnapshotName>web-daily</SnapshotName><SnapshotStatus>available</SnapshotStatus>\
<SnapshotSource>automated</SnapshotSource><NumNodeGroups>1</NumNodeGroups><NodeSnapshots>\
<NodeSnapshot><CacheNodeId>0001</CacheNodeId><SnapshotCreateTime>2023-11-15T03:00:10Z</SnapshotCreateTime></NodeSnapshot>\
<NodeSnapshot><CacheNodeId>0002</CacheNodeId><SnapshotCreateTime>2023-11-15T03:00:05Z</SnapshotCreateTime></NodeSnapshot>\
</NodeSnapshots></Snapshot></Snapshots>",
    )
}

fn update_actions() -> String {
    response(
        "DescribeUpdateActions",
        "<UpdateActions><UpdateAction><ReplicationGroupId>web</ReplicationGroupId>\
<ServiceUpdateName>elasticache-20231101-001</ServiceUpdateName><ServiceUpdateType>security-update</ServiceUpdateType>\
<ServiceUpdateSeverity>important</ServiceUpdateSeverity><UpdateActionStatus>not-applied</UpdateActionStatus>\
<ServiceUpdateReleaseDate>2023-11-01T00:00:00Z</ServiceUpdateReleaseDate>\
<ServiceUpdateRecommendedApplyByDate>2023-12-01T00:00:00Z</ServiceUpdateRecommendedApplyByDate>\
<NodesUpdated>0/2</NodesUpdated></UpdateAction></UpdateActions>",
    )
}

fn denied(action: &str) -> String {
    format!(
        "<ErrorResponse {NS}><Error><Type>Sender</Type><Code>AccessDenied</Code>\
<Message>User is not authorized to perform: elasticache:{action}</Message></Error><RequestId>1</RequestId></ErrorResponse>"
    )
}

fn action(body: &str) -> &str {
    body.split('&')
        .find_map(|p| p.strip_prefix("Action="))
        .unwrap_or_default()
}

fn answer(body: &str) -> (u16, String) {
    match action(body) {
        "DescribeReplicationGroups" => (200, groups()),
        "DescribeCacheClusters" if body.contains("Marker=m2") => (200, clusters(2)),
        "DescribeCacheClusters" => (200, clusters(1)),
        "ListTagsForResource" => (200, tags()),
        "DescribeSnapshots" => (200, snapshots()),
        "DescribeCacheSubnetGroups" => (
            200,
            response(
                "DescribeCacheSubnetGroups",
                "<CacheSubnetGroups><CacheSubnetGroup><CacheSubnetGroupName>private</CacheSubnetGroupName><VpcId>vpc-1</VpcId><Subnets><Subnet><SubnetIdentifier>subnet-a</SubnetIdentifier></Subnet><Subnet><SubnetIdentifier>subnet-b</SubnetIdentifier></Subnet></Subnets></CacheSubnetGroup></CacheSubnetGroups>",
            ),
        ),
        "DescribeUpdateActions" => (200, update_actions()),
        other => (400, denied(other)),
    }
}

/// A client in us-east-2 that answers each request body with `respond`;
/// it records each body.
fn client(respond: fn(&str) -> (u16, String)) -> (ElastiCacheClient, Arc<Mutex<Vec<String>>>) {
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
    (ElastiCacheClient::new(config), seen)
}

fn expected_web() -> Cache {
    Cache {
        name: "web".into(),
        arn: GROUP_ARN.into(),
        group: true,
        engine: "valkey".into(),
        engine_version: "8.0.1".into(),
        node_type: "cache.t4g.small".into(),
        status: "available".into(),
        shards: Some(1),
        nodes: vec![
            CacheNode {
                name: "web-001".into(),
                shard: "0001".into(),
                role: "primary".into(),
                zone: "us-east-2a".into(),
                status: "available".into(),
                endpoint: "web-001.abc.0001.use2.cache.amazonaws.com:6379".into(),
                node_type: "cache.t4g.small".into(),
                created: "2023-11-14 22:14:20 (UTC)".into(),
            },
            CacheNode {
                name: "web-002".into(),
                shard: "0001".into(),
                role: "replica".into(),
                zone: "us-east-2b".into(),
                status: "modifying".into(),
                endpoint: String::new(),
                node_type: "cache.t4g.small".into(),
                created: "2023-11-14 22:14:20 (UTC)".into(),
            },
        ],
        cluster_mode: "disabled".into(),
        multi_az: "enabled".into(),
        automatic_failover: "enabled".into(),
        transit_encryption: Some(true),
        at_rest_encryption: Some(true),
        description: "Web cache".into(),
        endpoint: "web.abc.ng.0001.use2.cache.amazonaws.com:6379".into(),
        created: "2023-11-14 22:13:20 (UTC)".into(),
        kms_key: "arn:aws:kms:us-east-2:123456789012:key/k1".into(),
        shard_list: vec![crate::elasticache::Shard {
            name: "0001".into(),
            status: "available".into(),
            slots: "0-5461".into(),
            nodes: 2,
        }],
        data_tiering: "disabled".into(),
        global_datastore: "gds".into(),
        global_datastore_role: "primary".into(),
        network_type: "dual_stack".into(),
        ip_discovery: "ipv4".into(),
        transit_encryption_mode: "preferred".into(),
        user_groups: vec!["ug-1".into()],
        subnet_group: "private".into(),
        security_groups: vec!["sg-1".into()],
        maintenance_window: "sun:05:00-sun:06:00".into(),
        auto_minor_version_upgrade: Some(true),
        sns_topic: "arn:aws:sns:us-east-2:123456789012:cache".into(),
        backup_retention: Some(7),
        backup_window: "03:00-04:00".into(),
        logs: vec![crate::elasticache::LogDelivery {
            log_type: "slow-log".into(),
            format: "json".into(),
            destination_type: "cloudwatch-logs".into(),
            destination: "/cache/slow".into(),
            status: "active".into(),
        }],
        ..Default::default()
    }
}

#[tokio::test]
async fn caches_are_the_replication_groups_and_the_clusters_outside_one() {
    let (elasticache, seen) = client(answer);
    let caches = elasticache.list_caches().await.unwrap();
    let names: Vec<_> = caches.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["sessions", "web"], "members are nodes, not caches");
    assert_eq!(caches[1], expected_web());
    let sessions = &caches[0];
    assert!(!sessions.group);
    assert_eq!(
        (sessions.engine.as_str(), sessions.engine_version.as_str()),
        ("memcached", "1.6.22")
    );
    assert_eq!(sessions.shards, None);
    assert_eq!(
        sessions.endpoint,
        "sessions.cfg.use2.cache.amazonaws.com:11211"
    );
    assert_eq!(
        sessions.nodes[1],
        CacheNode {
            name: "0002".into(),
            zone: "us-east-2b".into(),
            status: "available".into(),
            endpoint: "sessions.0002.use2.cache.amazonaws.com:11211".into(),
            node_type: "cache.t4g.micro".into(),
            ..Default::default()
        }
    );
    assert_eq!(sessions.transit_encryption, Some(false));

    // Every page, 100 a call, with the nodes; never a data command.
    let seen = seen.lock().unwrap().clone();
    let mut actions: Vec<&str> = seen.iter().map(|b| action(b)).collect();
    actions.sort();
    assert_eq!(
        actions,
        [
            "DescribeCacheClusters",
            "DescribeCacheClusters",
            "DescribeReplicationGroups"
        ]
    );
    for body in &seen {
        assert!(body.contains("MaxRecords=100"), "{body}");
    }
    assert!(seen.iter().any(|b| b.contains("Marker=m2")), "{seen:?}");
    assert!(seen
        .iter()
        .filter(|b| action(b) == "DescribeCacheClusters")
        .all(|b| b.contains("ShowCacheNodeInfo=true")));
}

/// The page of the cache `name`, then the own read of each of its tabs.
async fn with_tabs(elasticache: &ElastiCacheClient, name: &str, group: bool) -> CacheDetail {
    let mut detail = elasticache.cache_details(name, group).await.unwrap();
    let cache = detail.cache.clone();
    detail.tags = Some(elasticache.tags(&cache.arn).await);
    detail.backups = Some(elasticache.backups(&cache).await);
    detail.service_updates = Some(elasticache.service_updates(&cache).await);
    detail.subnet_group = Some(elasticache.subnet_group(&cache.subnet_group).await);
    detail
}

#[tokio::test]
async fn a_cache_page_reads_the_cache_again_and_each_tab_on_its_own() {
    let (elasticache, seen) = client(answer);
    let detail = elasticache.cache_details("web", true).await.unwrap();
    assert_eq!(
        (&detail.tags, &detail.backups, &detail.subnet_group),
        (&None, &None, &None)
    );
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .all(|b| ["DescribeReplicationGroups", "DescribeCacheClusters"].contains(&action(b))),
        "the cache alone"
    );
    let detail = with_tabs(&elasticache, "web", true).await;
    assert_eq!(detail.cache, expected_web());
    let tags = vec![("app".into(), "site".into()), ("team".into(), "web".into())];
    assert_eq!(detail.tags, Some(Ok(tags)), "by key");
    assert_eq!(
        detail.backups,
        Some(Ok(vec![crate::elasticache::Backup {
            name: "web-daily".into(),
            status: "available".into(),
            source: "automated".into(),
            created: "2023-11-15 03:00:05 (UTC)".into(),
            shards: Some(1),
        }])),
        "the earliest node snapshot"
    );
    assert_eq!(
        detail.subnet_group,
        Some(Ok(crate::elasticache::SubnetGroup {
            vpc_id: "vpc-1".into(),
            subnet_ids: vec!["subnet-a".into(), "subnet-b".into()],
        }))
    );
    assert_eq!(
        detail.service_updates,
        Some(Ok(vec![crate::elasticache::ServiceUpdate {
            name: "elasticache-20231101-001".into(),
            status: "not-applied".into(),
            kind: "security-update".into(),
            severity: "important".into(),
            released: "2023-11-01 00:00:00 (UTC)".into(),
            apply_by: "2023-12-01 00:00:00 (UTC)".into(),
            nodes_updated: "0/2".into(),
        }]))
    );
    let seen = seen.lock().unwrap().clone();
    let groups = seen
        .iter()
        .find(|b| action(b) == "DescribeReplicationGroups");
    assert!(
        groups.unwrap().contains("ReplicationGroupId=web"),
        "{seen:?}"
    );
    let snapshots = seen.iter().find(|b| action(b) == "DescribeSnapshots");
    assert!(
        snapshots.unwrap().contains("ReplicationGroupId=web"),
        "{seen:?}"
    );
    let updates = seen.iter().find(|b| action(b) == "DescribeUpdateActions");
    assert!(
        updates
            .unwrap()
            .contains("ReplicationGroupIds.member.1=web"),
        "{seen:?}"
    );
    let tags = seen.iter().find(|b| action(b) == "ListTagsForResource");
    assert!(tags.unwrap().contains("ResourceName=arn"), "{seen:?}");

    let (elasticache, seen) = client(|body| match action(body) {
        "DescribeCacheClusters" => (200, clusters(2)),
        "ListTagsForResource" => (403, denied("ListTagsForResource")),
        other => (400, denied(other)),
    });
    let detail = with_tabs(&elasticache, "sessions", false).await;
    assert_eq!(detail.cache.nodes.len(), 2, "the rest of the page stays");
    let error = detail.tags.unwrap().unwrap_err();
    assert!(error.contains("ListTagsForResource"), "{error}");
    let error = detail.backups.unwrap().unwrap_err();
    assert!(error.contains("DescribeSnapshots"), "{error}");
    let error = detail.service_updates.unwrap().unwrap_err();
    assert!(error.contains("DescribeUpdateActions"), "{error}");
    let seen = seen.lock().unwrap().clone();
    assert!(seen[0].contains("CacheClusterId=sessions"), "{seen:?}");
}

#[tokio::test]
async fn a_denied_or_missing_read_fails_and_says_why() {
    let (elasticache, _) = client(|body| (403, denied(action(body))));
    let error = elasticache.list_caches().await.unwrap_err().to_string();
    let named = error.starts_with("ElastiCache Describe");
    assert!(named && error.contains("not authorized"), "{error}");
    let (elasticache, _) = client(|body| match action(body) {
        "DescribeCacheClusters" => (200, response("DescribeCacheClusters", "")),
        other => (400, denied(other)),
    });
    let error = elasticache.cache_details("gone", false).await.unwrap_err();
    let gone = "ElastiCache cache not found or not accessible: gone";
    assert_eq!(error.to_string(), gone);
}
