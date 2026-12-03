use crate::config::AwsConfig;
use crate::EksClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const DENIED: &str =
    r#"{"message":"User is not authorized to perform: eks:DescribeClusterVersions"}"#;

/// Two pages of names.
const PAGE_1: &str = r#"{"clusters":["web"],"nextToken":"t2"}"#;
const PAGE_2: &str = r#"{"clusters":["batch"]}"#;

const WEB: &str = r#"{"cluster":{"name":"web","arn":"arn:aws:eks:us-east-1:123456789012:cluster/web",
 "status":"ACTIVE","version":"1.31","createdAt":1767225600,
 "endpoint":"https://ABC.gr7.us-east-1.eks.amazonaws.com",
 "certificateAuthority":{"data":"LS0tLS1CRUdJTg=="},
 "computeConfig":{"enabled":true},
 "resourcesVpcConfig":{"vpcId":"vpc-1","subnetIds":["subnet-1"]},
 "accessConfig":{"authenticationMode":"API_AND_CONFIG_MAP"},
 "controlPlaneScalingConfig":{"tier":"tier-xl"},
 "upgradePolicy":{"supportType":"EXTENDED"}}}"#;

const BATCH: &str = r#"{"cluster":{"name":"batch","arn":"arn:aws:eks:us-east-1:123456789012:cluster/batch",
 "status":"UPDATING","version":"1.29","upgradePolicy":{"supportType":"STANDARD"},
 "connectorConfig":{"provider":"EKS_ANYWHERE"}}}"#;

const VERSIONS: &str = r#"{"clusterVersions":[
 {"clusterVersion":"1.31","versionStatus":"STANDARD_SUPPORT",
  "endOfStandardSupportDate":1795392000,"endOfExtendedSupportDate":1826928000},
 {"clusterVersion":"1.29","versionStatus":"EXTENDED_SUPPORT",
  "endOfStandardSupportDate":1742774400,"endOfExtendedSupportDate":1774310400}]}"#;

/// A client in us-east-1 that answers each EKS request with
/// `respond(uri)`, a status and a JSON body; it records each URI.
fn client(respond: fn(&str) -> (u16, &'static str)) -> (EksClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let uri = request.uri().to_string();
        log.lock()
            .unwrap()
            .push(format!("{} {uri}", request.method()));
        let (status, body) = respond(&uri);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(body)
            .unwrap()
    });
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    let client = EksClient::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-1",
        "123456789012",
    ));
    (client, seen)
}

fn answer(uri: &str) -> (u16, &'static str) {
    if uri.contains("/cluster-versions") {
        (200, VERSIONS)
    } else if uri.contains("/clusters/web") {
        (200, WEB)
    } else if uri.contains("/clusters/batch") {
        (200, BATCH)
    } else if uri.contains("nextToken=t2") {
        (200, PAGE_2)
    } else {
        (200, PAGE_1)
    }
}

#[tokio::test]
async fn every_page_of_clusters_reads_with_its_version_support() {
    let (eks, seen) = client(answer);
    let clusters = eks.list_clusters().await.unwrap();
    let names: Vec<_> = clusters.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["batch", "web"], "by name");

    let web = &clusters[1];
    assert_eq!(
        (web.status.as_str(), web.version.as_str()),
        ("ACTIVE", "1.31")
    );
    assert_eq!(web.support_type, "EXTENDED");
    assert_eq!(web.connector_provider, "", "an EKS cluster");
    assert_eq!(web.endpoint, "https://ABC.gr7.us-east-1.eks.amazonaws.com");
    assert_eq!(web.created, "2026-01-01T00:00:00Z");
    assert_eq!(web.certificate_authority, "LS0tLS1CRUdJTg==");
    assert_eq!(web.auto_mode, Some(true));
    assert_eq!(web.vpc_id, "vpc-1");
    assert_eq!(web.authentication_mode, "API_AND_CONFIG_MAP");
    assert_eq!(web.scaling_tier, "tier-xl");
    assert!(!web.on_outposts);
    // A field the API did not return stays unread.
    let batch = &clusters[0];
    assert_eq!((batch.auto_mode, batch.endpoint.as_str()), (None, ""));
    let support = web.support.as_ref().unwrap();
    assert_eq!(support.status, "STANDARD_SUPPORT");
    assert_eq!(support.end_of_standard, "2026-11-23");

    let batch = &clusters[0];
    assert_eq!(batch.connector_provider, "EKS_ANYWHERE");
    assert_eq!(batch.support.as_ref().unwrap().status, "EXTENDED_SUPPORT");

    // Only reads: the names, each cluster, and the versions once.
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().all(|r| r.starts_with("GET ")), "{seen:?}");
    assert_eq!(
        seen.iter()
            .filter(|r| r.contains("/cluster-versions"))
            .count(),
        1
    );
    assert_eq!(seen.len(), 5, "{seen:?}");
}

#[tokio::test]
async fn a_denied_versions_read_leaves_only_the_support_period_unread() {
    let (eks, _) = client(|uri| {
        if uri.contains("/cluster-versions") {
            (403, DENIED)
        } else {
            answer(uri)
        }
    });
    let clusters = eks.list_clusters().await.unwrap();
    assert_eq!(clusters.len(), 2);
    assert!(clusters.iter().all(|c| c.support.is_none()));
    assert_eq!(clusters[1].support_type, "EXTENDED");
}

#[tokio::test]
async fn a_denied_cluster_read_fails_the_list() {
    let (eks, _) = client(|uri| {
        if uri.contains("/clusters/web") {
            (403, DENIED)
        } else {
            answer(uri)
        }
    });
    assert!(eks.list_clusters().await.is_err());
}
