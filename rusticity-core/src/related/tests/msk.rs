//! Related resources of an MSK cluster: its network, KMS key, broker log
//! destinations, configuration and SASL/SCRAM secrets, by ARN only.
use super::*;

const WEB: &str = "arn:aws:kafka:us-east-1:123456789012:cluster/web/abc-1";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";
const CONF: &str = "arn:aws:kafka:us-east-1:123456789012:configuration/conf/c-1";
const SECRET: &str = "arn:aws:secretsmanager:us-east-1:123456789012:secret:AmazonMSK_web-AbCdEf";

type Respond = fn(&str) -> (u16, String);

async fn discover_with(respond: Respond) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let line = format!("{} {}", request.method(), request.uri());
        log.lock().unwrap().push(line.clone());
        let (status, answer) = respond(&line);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .header("x-amzn-errortype", "ForbiddenException")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(WEB).unwrap();
    assert_eq!(source.kind, ResourceKind::MskCluster);
    let (tx, mut rx) = mpsc::channel(32);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

fn answer(line: &str) -> (u16, String) {
    if line.contains("/scram-secrets") {
        return (200, format!(r#"{{"secretArnList":["{SECRET}"]}}"#));
    }
    if line.contains("/api/v2/clusters/") {
        return (
            200,
            format!(
                r#"{{"clusterInfo":{{"clusterName":"web","clusterArn":"{WEB}","clusterType":"PROVISIONED","state":"ACTIVE",
"provisioned":{{"brokerNodeGroupInfo":{{"instanceType":"kafka.m5.large","clientSubnets":["subnet-0a"],"securityGroups":["sg-0a"]}},
"currentBrokerSoftwareInfo":{{"configurationArn":"{CONF}","configurationRevision":1}},
"encryptionInfo":{{"encryptionAtRest":{{"dataVolumeKMSKeyId":"{KEY}"}}}},
"clientAuthentication":{{"sasl":{{"scram":{{"enabled":true}}}}}},
"loggingInfo":{{"brokerLogs":{{"cloudWatchLogs":{{"enabled":true,"logGroup":"/msk/web"}},
"s3":{{"enabled":true,"bucket":"msk-logs","prefix":"web"}},"firehose":{{"enabled":true,"deliveryStream":"msk-stream"}}}}}}}}}}}}"#
            ),
        );
    }
    (
        403,
        r#"{"__type":"ForbiddenException","message":"not authorized"}"#.into(),
    )
}

#[test]
fn clusters_have_related_resources() {
    assert!(supported(ResourceKind::MskCluster));
}

#[tokio::test]
async fn a_cluster_names_its_network_key_logs_configuration_and_secrets() {
    let (resources, warnings, seen) = discover_with(answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    for expected in [
        (ResourceKind::Subnet, "subnet-0a"),
        (ResourceKind::SecurityGroup, "sg-0a"),
        (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
        (ResourceKind::LogGroup, "/msk/web"),
        (ResourceKind::Bucket, "msk-logs"),
        (ResourceKind::DeliveryStream, "msk-stream"),
        (ResourceKind::Secret, "AmazonMSK_web-AbCdEf"),
    ] {
        assert!(found.contains(&expected), "{expected:?}: {found:?}");
    }
    assert!(
        resources.iter().any(|r| r.arn == CONF),
        "the configuration: {resources:?}"
    );
    assert!(
        seen.iter().all(|c| c.starts_with("GET ")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn a_denied_cluster_read_fails_the_search() {
    let (resources, warnings, _) = discover_with(|_| {
        (
            403,
            r#"{"__type":"ForbiddenException","message":"not authorized"}"#.into(),
        )
    })
    .await;
    assert!(resources.is_empty(), "{resources:?}");
    assert!(
        warnings.iter().any(|w| w.contains("DescribeClusterV2")),
        "{warnings:?}"
    );
}
