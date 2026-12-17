use super::{BootstrapServers, Broker, Cluster, Operation};
use crate::config::AwsConfig;
use crate::MskClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const ARN: &str = "arn:aws:kafka:us-east-2:999999999999:cluster/web/abc-1";
const SERVERLESS: &str = "arn:aws:kafka:us-east-2:999999999999:cluster/events/def-2";

fn web() -> String {
    format!(
        r#"{{"clusterName":"web","clusterArn":"{ARN}","clusterType":"PROVISIONED","state":"ACTIVE",
"creationTime":"2023-11-14T22:13:20.000Z","currentVersion":"K1","activeOperationArn":"arn:aws:kafka:us-east-2:999999999999:cluster-operation/web/abc-1/op-9",
"stateInfo":{{"code":"InfoCode","message":"All good"}},"tags":{{"team":"web","env":"prod"}},
"provisioned":{{"numberOfBrokerNodes":3,"enhancedMonitoring":"PER_BROKER","storageMode":"LOCAL",
"zookeeperConnectString":"z-1.web:2181",
"brokerNodeGroupInfo":{{"instanceType":"kafka.m5.large","clientSubnets":["subnet-a","subnet-b"],"securityGroups":["sg-1"],
"storageInfo":{{"ebsStorageInfo":{{"volumeSize":100}}}}}},
"currentBrokerSoftwareInfo":{{"kafkaVersion":"3.6.0","configurationArn":"arn:aws:kafka:us-east-2:999999999999:configuration/conf/c-1","configurationRevision":2}},
"encryptionInfo":{{"encryptionAtRest":{{"dataVolumeKMSKeyId":"arn:aws:kms:us-east-2:999999999999:key/k-1"}},
"encryptionInTransit":{{"clientBroker":"TLS","inCluster":true}}}},
"clientAuthentication":{{"sasl":{{"iam":{{"enabled":true}},"scram":{{"enabled":true}}}},
"tls":{{"enabled":false,"certificateAuthorityArnList":[]}},"unauthenticated":{{"enabled":false}}}},
"openMonitoring":{{"prometheus":{{"jmxExporter":{{"enabledInBroker":true}},"nodeExporter":{{"enabledInBroker":false}}}}}},
"loggingInfo":{{"brokerLogs":{{"cloudWatchLogs":{{"enabled":true,"logGroup":"/msk/web"}},
"s3":{{"enabled":false,"bucket":"old-logs"}},"firehose":{{"enabled":true,"deliveryStream":"msk-stream"}}}}}}}}}}"#
    )
}

fn events() -> String {
    format!(
        r#"{{"clusterName":"events","clusterArn":"{SERVERLESS}","clusterType":"SERVERLESS","state":"CREATING",
"creationTime":"2023-11-14T22:23:20.000Z","serverless":{{"vpcConfigs":[{{"subnetIds":["subnet-c"],"securityGroupIds":["sg-2"]}}],
"clientAuthentication":{{"sasl":{{"iam":{{"enabled":true}}}}}}}}}}"#
    )
}

fn denied() -> (u16, String) {
    (
        403,
        r#"{"__type":"ForbiddenException","message":"not allowed"}"#.into(),
    )
}

fn answer(method: &str, path: &str, query: &str) -> (u16, String) {
    match (method, path) {
        ("GET", "/api/v2/clusters") if query.contains("t2") => {
            (200, format!(r#"{{"clusterInfoList":[{}]}}"#, events()))
        }
        ("GET", "/api/v2/clusters") => (
            200,
            format!(r#"{{"clusterInfoList":[{}],"nextToken":"t2"}}"#, web()),
        ),
        ("GET", p) if p.starts_with("/api/v2/clusters/") && p.ends_with("/operations") => {
            if query.contains("o2") {
                (
                    200,
                    r#"{"clusterOperationInfoList":[{"operationArn":"op-1","operationType":"CREATE","operationState":"CREATE_COMPLETE",
"startTime":"2023-11-14T22:13:20.000Z","endTime":"2023-11-14T22:33:20.000Z"}]}"#
                        .into(),
                )
            } else {
                (
                    200,
                    r#"{"clusterOperationInfoList":[{"operationArn":"op-2","operationType":"UPDATE_BROKER_COUNT","operationState":"UPDATE_IN_PROGRESS",
"startTime":"2023-11-15T22:13:20.000Z"}],"nextToken":"o2"}"#
                        .into(),
                )
            }
        }
        ("GET", p) if p.starts_with("/api/v2/clusters/") => {
            let body = if p.contains("events") { events() } else { web() };
            (200, format!(r#"{{"clusterInfo":{body}}}"#))
        }
        ("GET", p) if p.ends_with("/nodes") => (
            200,
            r#"{"nodeInfoList":[
{"nodeType":"BROKER","instanceType":"kafka.m5.large","brokerNodeInfo":{"brokerId":2.0,"clientSubnet":"subnet-b","clientVpcIpAddress":"10.0.1.5","attachedENIId":"eni-2","endpoints":["b-2.web.kafka.us-east-2.amazonaws.com"]}},
{"nodeType":"BROKER","instanceType":"kafka.m5.large","brokerNodeInfo":{"brokerId":1.0,"clientSubnet":"subnet-a","clientVpcIpAddress":"10.0.0.5","attachedENIId":"eni-1","endpoints":["b-1.web.kafka.us-east-2.amazonaws.com"]}}]}"#
                .into(),
        ),
        ("GET", p) if p.ends_with("/bootstrap-brokers") => (
            200,
            r#"{"bootstrapBrokerStringTls":"b-1.web:9094,b-2.web:9094","bootstrapBrokerStringSaslIam":"b-1.web:9098",
"bootstrapBrokerStringPublicSaslIam":"b-1-public.web:9198","bootstrapBrokerString":""}"#
                .into(),
        ),
        _ => denied(),
    }
}

type Respond = fn(&str, &str, &str) -> (u16, String);

fn client(respond: Respond) -> (MskClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let uri = request.uri().clone();
        let method = request.method().to_string();
        let path = uri.path().to_string();
        let query = uri.query().unwrap_or_default().to_string();
        log.lock().unwrap().push(format!("{method} {path}?{query}"));
        let (status, answer) = respond(&method, &path, &query);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .header("x-amzn-errortype", "ForbiddenException")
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "999999999999");
    (MskClient::new(config), seen)
}

#[tokio::test]
async fn clusters_are_every_page_provisioned_and_serverless_by_name() {
    let (msk, seen) = client(answer);
    let clusters = msk.list_clusters().await.unwrap();
    assert_eq!(
        clusters,
        [
            Cluster {
                name: "events".into(),
                arn: SERVERLESS.into(),
                state: "CREATING".into(),
                cluster_type: "SERVERLESS".into(),
                created: "2023-11-14 22:23:20 (UTC)".into(),
                ..Default::default()
            },
            Cluster {
                name: "web".into(),
                arn: ARN.into(),
                state: "ACTIVE".into(),
                cluster_type: "PROVISIONED".into(),
                kafka_version: "3.6.0".into(),
                broker_type: "kafka.m5.large".into(),
                brokers: Some(3),
                created: "2023-11-14 22:13:20 (UTC)".into(),
            },
        ]
    );
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(
        !seen[0].contains("clusterTypeFilter"),
        "both types: {seen:?}"
    );
}

#[tokio::test]
async fn a_page_reads_the_cluster_and_each_tab_reads_on_its_own() {
    let (msk, seen) = client(answer);
    let d = msk.cluster_details(ARN).await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the cluster alone");
    assert_eq!(
        (&d.brokers, &d.bootstrap, &d.operations),
        (&None, &None, &None)
    );
    assert!(MskClient::provisioned(&d));
    assert_eq!(d.cluster.name, "web");
    assert_eq!(d.state_message, "InfoCode: All good");
    assert_eq!(d.storage_per_broker, Some(100));
    assert_eq!(d.storage_mode, "LOCAL");
    assert_eq!(d.metadata_mode, "ZooKeeper");
    assert_eq!(d.client_broker_encryption, "TLS");
    assert_eq!(d.in_cluster_encryption, Some(true));
    assert_eq!(d.kms_key, "arn:aws:kms:us-east-2:999999999999:key/k-1");
    assert_eq!(d.authentication, ["IAM", "SASL/SCRAM"]);
    assert_eq!(d.monitoring, "PER_BROKER");
    assert_eq!((d.jmx_exporter, d.node_exporter), (Some(true), Some(false)));
    assert_eq!(d.log_group, "/msk/web");
    assert_eq!(d.log_bucket, "", "a destination turned off is not one");
    assert_eq!(d.firehose_stream, "msk-stream");
    assert_eq!(d.configuration_revision, Some(2));
    assert_eq!(d.subnets, ["subnet-a", "subnet-b"]);
    assert_eq!(d.security_groups, ["sg-1"]);
    assert_eq!(
        d.tags,
        [
            ("env".to_string(), "prod".to_string()),
            ("team".to_string(), "web".to_string())
        ]
    );
    let brokers = msk.brokers(ARN, true).await.unwrap();
    assert_eq!(
        brokers[0],
        Broker {
            id: Some(1.0),
            client_subnet: "subnet-a".into(),
            client_ip: "10.0.0.5".into(),
            instance_type: "kafka.m5.large".into(),
            endpoints: vec!["b-1.web.kafka.us-east-2.amazonaws.com".into()],
            eni: "eni-1".into(),
        },
        "by broker ID"
    );
    assert_eq!(brokers.len(), 2);
    assert_eq!(
        msk.bootstrap(ARN).await.unwrap(),
        [
            BootstrapServers {
                authentication: "TLS",
                network: "Private",
                servers: "b-1.web:9094,b-2.web:9094".into()
            },
            BootstrapServers {
                authentication: "IAM",
                network: "Private",
                servers: "b-1.web:9098".into()
            },
            BootstrapServers {
                authentication: "IAM",
                network: "Public",
                servers: "b-1-public.web:9198".into()
            },
        ]
    );
    let operations = msk.operations(ARN).await.unwrap();
    assert_eq!(
        operations[1],
        Operation {
            arn: "op-1".into(),
            operation_type: "CREATE".into(),
            state: "CREATE_COMPLETE".into(),
            start: "2023-11-14 22:13:20 (UTC)".into(),
            end: "2023-11-14 22:33:20 (UTC)".into(),
        }
    );
    assert_eq!(operations[0].arn, "op-2", "newest first");
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter().all(|c| c.starts_with("GET ")),
        "read-only: {seen:?}"
    );
    assert!(
        seen.iter().any(|c| c.contains("cluster%2Fweb%2Fabc-1")),
        "by the ARN: {seen:?}"
    );
}

#[tokio::test]
async fn a_serverless_cluster_has_no_brokers_to_ask_for() {
    let (msk, seen) = client(answer);
    let d = msk.cluster_details(SERVERLESS).await.unwrap();
    assert!(!MskClient::provisioned(&d));
    assert_eq!(msk.brokers(SERVERLESS, false).await, Ok(vec![]));
    assert_eq!(d.authentication, ["IAM"]);
    assert_eq!(d.metadata_mode, "");
    assert_eq!(d.subnets, ["subnet-c"]);
    assert_eq!(d.security_groups, ["sg-2"]);
    let seen = seen.lock().unwrap().clone();
    assert!(!seen.iter().any(|c| c.contains("/nodes")), "{seen:?}");
}

#[tokio::test]
async fn failed_sections_keep_the_page_and_a_failed_cluster_fails_it() {
    let (msk, _) = client(|method, path, query| {
        if path.ends_with("/nodes")
            || path.ends_with("/bootstrap-brokers")
            || path.ends_with("/operations")
        {
            denied()
        } else {
            answer(method, path, query)
        }
    });
    let d = msk.cluster_details(ARN).await.unwrap();
    assert_eq!(d.cluster.name, "web");
    assert!(msk
        .brokers(ARN, true)
        .await
        .unwrap_err()
        .starts_with("MSK ListNodes"));
    assert!(msk
        .bootstrap(ARN)
        .await
        .unwrap_err()
        .starts_with("MSK GetBootstrapBrokers"));
    assert!(msk
        .operations(ARN)
        .await
        .unwrap_err()
        .starts_with("MSK ListClusterOperationsV2"));

    let (msk, _) = client(|_, _, _| denied());
    let error = msk.list_clusters().await.unwrap_err().to_string();
    assert!(error.starts_with("MSK ListClustersV2"), "{error}");
    let error = msk.cluster_details(ARN).await.unwrap_err().to_string();
    assert!(error.starts_with("MSK DescribeClusterV2"), "{error}");

    let (msk, _) = client(|method, path, query| match path {
        p if p.starts_with("/api/v2/clusters/") && !p.ends_with("/operations") => {
            (200, "{}".into())
        }
        _ => answer(method, path, query),
    });
    let error = msk.cluster_details(ARN).await.unwrap_err().to_string();
    assert!(error.contains("not found or not accessible"), "{error}");
}

#[tokio::test]
async fn references_are_arns_of_what_the_cluster_uses_and_its_scram_secrets() {
    let (msk, seen) = client(|method, path, query| {
        if path.ends_with("/scram-secrets") {
            let arn = "arn:aws:secretsmanager:us-east-2:999999999999:secret:AmazonMSK_web-AbCdEf";
            return (200, format!(r#"{{"secretArnList":["{arn}"]}}"#));
        }
        answer(method, path, query)
    });
    let (d, arns) = msk.references(ARN).await.unwrap();
    assert_eq!(d.subnets, ["subnet-a", "subnet-b"]);
    assert_eq!(
        arns,
        [
            "arn:aws:kms:us-east-2:999999999999:key/k-1",
            "arn:aws:logs:us-east-2:999999999999:log-group:/msk/web",
            "arn:aws:firehose:us-east-2:999999999999:deliverystream/msk-stream",
            "arn:aws:kafka:us-east-2:999999999999:configuration/conf/c-1",
            "arn:aws:secretsmanager:us-east-2:999999999999:secret:AmazonMSK_web-AbCdEf",
        ]
    );
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().all(|c| c.starts_with("GET ")), "{seen:?}");
    assert!(
        !seen
            .iter()
            .any(|c| c.contains("/nodes") || c.contains("/bootstrap")),
        "no tab read: {seen:?}"
    );

    let (msk, seen) = client(answer);
    msk.references(SERVERLESS).await.unwrap();
    let seen = seen.lock().unwrap().clone();
    assert!(
        !seen.iter().any(|c| c.contains("scram")),
        "no SASL/SCRAM, no secrets read: {seen:?}"
    );
}
