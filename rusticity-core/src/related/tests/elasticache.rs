//! Related resources of a cache: its KMS key, VPC, subnets and security
//! groups, notification topic and log destinations.
use super::*;

const GROUP: &str = "arn:aws:elasticache:us-east-1:123456789012:replicationgroup:web";
const CLUSTER: &str = "arn:aws:elasticache:us-east-1:123456789012:cluster:sessions";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";
const TOPIC: &str = "arn:aws:sns:us-east-1:123456789012:cache-events";
const NS: &str = r#"xmlns="http://elasticache.amazonaws.com/doc/2015-02-02/""#;

fn xml(action: &str, result: &str) -> String {
    format!(
        "<{action}Response {NS}><{action}Result>{result}</{action}Result><ResponseMetadata><RequestId>1</RequestId></ResponseMetadata></{action}Response>"
    )
}

fn answer(action: &str, body: &str) -> (u16, String) {
    let logs = "<LogDeliveryConfigurations>\
        <LogDeliveryConfiguration><LogType>slow-log</LogType><DestinationType>cloudwatch-logs</DestinationType>\
        <DestinationDetails><CloudWatchLogsDetails><LogGroup>/elasticache/web</LogGroup></CloudWatchLogsDetails></DestinationDetails></LogDeliveryConfiguration>\
        <LogDeliveryConfiguration><LogType>engine-log</LogType><DestinationType>kinesis-firehose</DestinationType>\
        <DestinationDetails><KinesisFirehoseDetails><DeliveryStream>cache-logs</DeliveryStream></KinesisFirehoseDetails></DestinationDetails></LogDeliveryConfiguration>\
        </LogDeliveryConfigurations>";
    match action {
        "DescribeReplicationGroups" => (200, xml(action, &format!(
            "<ReplicationGroups><ReplicationGroup><ReplicationGroupId>web</ReplicationGroupId>\
             <MemberClusters><ClusterId>web-001</ClusterId><ClusterId>web-002</ClusterId></MemberClusters>\
             <KmsKeyId>{KEY}</KmsKeyId><ARN>{GROUP}</ARN>{logs}</ReplicationGroup></ReplicationGroups>"
        ))),
        "DescribeCacheClusters" => {
            let id = if body.contains("CacheClusterId=web-001") { "web-001" } else { "sessions" };
            let topic = if id == "sessions" {
                format!("<NotificationConfiguration><TopicArn>{TOPIC}</TopicArn><TopicStatus>active</TopicStatus></NotificationConfiguration>")
            } else {
                String::new()
            };
            (200, xml(action, &format!(
                "<CacheClusters><CacheCluster><CacheClusterId>{id}</CacheClusterId>\
                 <CacheSubnetGroupName>cache-subnets</CacheSubnetGroupName>{topic}\
                 <SecurityGroups><member><SecurityGroupId>sg-0cache</SecurityGroupId><Status>active</Status></member></SecurityGroups>\
                 </CacheCluster></CacheClusters>"
            )))
        }
        "DescribeCacheSubnetGroups" => (200, xml(action,
            "<CacheSubnetGroups><CacheSubnetGroup><CacheSubnetGroupName>cache-subnets</CacheSubnetGroupName><VpcId>vpc-0cache</VpcId>\
             <Subnets><Subnet><SubnetIdentifier>subnet-0a</SubnetIdentifier></Subnet><Subnet><SubnetIdentifier>subnet-0b</SubnetIdentifier></Subnet></Subnets>\
             </CacheSubnetGroup></CacheSubnetGroups>"
        )),
        _ => (400, format!(
            r#"<ErrorResponse {NS}><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>not authorized: elasticache:{action}</Message></Error><RequestId>1</RequestId></ErrorResponse>"#
        )),
    }
}

/// Discover what the cache of `arn` uses, `respond` answering each call;
/// every call body, in order.
async fn discover_with(
    arn: &str,
    respond: fn(&str, &str) -> (u16, String),
) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let config = test_config(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap())
            .unwrap()
            .to_string();
        let action = body
            .split('&')
            .find_map(|pair| pair.strip_prefix("Action="))
            .unwrap_or_default()
            .to_string();
        seen.lock().unwrap().push(body.clone());
        let (status, answer) = respond(&action, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "text/xml")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(arn).unwrap();
    assert_eq!(source.kind, ResourceKind::Cache);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let calls = calls.lock().unwrap().clone();
    (resources, warnings, calls)
}

fn found(resources: &[Resource]) -> Vec<(ResourceKind, &str)> {
    resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect()
}

#[test]
fn caches_have_related_resources() {
    assert!(supported(ResourceKind::Cache));
}

#[tokio::test]
async fn a_replication_group_names_its_key_network_and_log_destinations() {
    let (resources, warnings, calls) = discover_with(GROUP, answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        found(&resources),
        [
            (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
            (ResourceKind::Vpc, "vpc-0cache"),
            (ResourceKind::Subnet, "subnet-0a"),
            (ResourceKind::Subnet, "subnet-0b"),
            (ResourceKind::SecurityGroup, "sg-0cache"),
            (ResourceKind::LogGroup, "/elasticache/web"),
            (ResourceKind::Reference, "deliverystream/cache-logs"),
        ]
    );
    assert!(calls[0].contains("ReplicationGroupId=web"), "{calls:?}");
    assert!(
        calls[1].contains("CacheClusterId=web-001"),
        "its first member: {calls:?}"
    );
    assert!(
        calls[2].contains("CacheSubnetGroupName=cache-subnets"),
        "{calls:?}"
    );
    assert_eq!(calls.len(), 3, "a key ARN needs no DescribeKey: {calls:?}");
}

#[tokio::test]
async fn a_cluster_outside_a_group_names_its_network_and_topic() {
    let (resources, warnings, calls) = discover_with(CLUSTER, answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let kinds: Vec<ResourceKind> = resources.iter().map(|r| r.kind).collect();
    assert_eq!(
        kinds,
        [
            ResourceKind::Vpc,
            ResourceKind::Subnet,
            ResourceKind::Subnet,
            ResourceKind::SecurityGroup,
            ResourceKind::Topic,
        ]
    );
    assert_eq!(resources[4].arn, TOPIC);
    assert!(
        calls[0].contains("Action=DescribeCacheClusters"),
        "{calls:?}"
    );
    assert!(calls[0].contains("CacheClusterId=sessions"), "{calls:?}");
}

#[tokio::test]
async fn a_cache_that_is_gone_or_denied_warns() {
    let (resources, warnings, _) = discover_with(GROUP, |action, body| match action {
        "DescribeReplicationGroups" => (200, xml(action, "<ReplicationGroups/>")),
        _ => answer(action, body),
    })
    .await;
    assert!(resources.is_empty());
    assert!(
        warnings.iter().any(|w| w.contains("not found")),
        "{warnings:?}"
    );

    let (_, warnings, _) = discover_with(CLUSTER, |action, _| {
        (400, format!(r#"<ErrorResponse {NS}><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>not authorized: elasticache:{action}</Message></Error><RequestId>1</RequestId></ErrorResponse>"#))
    })
    .await;
    assert!(
        warnings.iter().any(|w| w.contains("DescribeCacheClusters")),
        "{warnings:?}"
    );
}
