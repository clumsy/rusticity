use crate::config::AwsConfig;
use crate::eks::EksClusterDetail;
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
    // ListInsights is a POST read.
    assert!(
        seen.iter()
            .all(|r| r.starts_with("GET ") || r.starts_with("POST ") && r.contains("/insights")),
        "{seen:?}"
    );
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

/// The web cluster with the fields its page reads.
const WEB_DETAIL: &str = r#"{"cluster":{"name":"web","arn":"arn:aws:eks:us-east-1:123456789012:cluster/web",
 "status":"ACTIVE","version":"1.31","roleArn":"arn:aws:iam::123456789012:role/eks",
 "platformVersion":"eks.12","identity":{"oidc":{"issuer":"https://oidc.eks.us-east-1.amazonaws.com/id/ABC"}},
 "resourcesVpcConfig":{"vpcId":"vpc-1","subnetIds":["subnet-1","subnet-2"],"securityGroupIds":["sg-2"],
  "clusterSecurityGroupId":"sg-1","endpointPublicAccess":true,"endpointPrivateAccess":false,
  "publicAccessCidrs":["0.0.0.0/0"]},
 "kubernetesNetworkConfig":{"serviceIpv4Cidr":"10.100.0.0/16","ipFamily":"ipv4","serviceIpv6Cidr":"fd00::/108"},
 "encryptionConfig":[{"resources":["secrets"],"provider":{"keyArn":"arn:aws:kms:us-east-1:123456789012:key/k1"}}],
 "deletionProtection":true,"zonalShiftConfig":{"enabled":false},
 "remoteNetworkConfig":{"remoteNodeNetworks":[{"cidrs":["10.50.0.0/16"]}],"remotePodNetworks":[{"cidrs":["10.60.0.0/16"]}]},
 "logging":{"clusterLogging":[{"types":["api","audit"],"enabled":true},{"types":["scheduler"],"enabled":false}]},
 "health":{"issues":[{"code":"VpcNotFound","message":"gone","resourceIds":["vpc-1"]}]},
 "tags":{"team":"web","env":"prod"}}}"#;

/// The 1.31 support, as DescribeClusterVersions answers for one version.
const VERSION: &str = r#"{"clusterVersions":[{"clusterVersion":"1.31","versionStatus":"STANDARD_SUPPORT",
 "endOfStandardSupportDate":1795392000,"endOfExtendedSupportDate":1826928000}]}"#;

/// Each tab read of the web cluster, most specific path first.
fn detail(uri: &str) -> (u16, &'static str) {
    let path = uri.split('?').next().unwrap_or(uri);
    if uri.contains("/cluster-versions") {
        (200, VERSION)
    } else if path.ends_with("/node-groups") {
        (200, r#"{"nodegroups":["ng-1"]}"#)
    } else if path.contains("/node-groups/") {
        (
            200,
            r#"{"nodegroup":{"nodegroupName":"ng-1","status":"ACTIVE","releaseVersion":"1.31.0-20241115",
             "scalingConfig":{"desiredSize":2},"launchTemplate":{"name":"lt","version":"3","id":"lt-1"}}}"#,
        )
    } else if path.ends_with("/fargate-profiles") {
        (200, r#"{"fargateProfileNames":["fp-1"]}"#)
    } else if path.contains("/fargate-profiles/") {
        (
            200,
            r#"{"fargateProfile":{"fargateProfileName":"fp-1","status":"ACTIVE",
             "selectors":[{"namespace":"default"},{"namespace":"kube-system"}]}}"#,
        )
    } else if path.ends_with("/addons") {
        (200, r#"{"addons":["vpc-cni"]}"#)
    } else if path.contains("/addons/") {
        (
            200,
            r#"{"addon":{"addonName":"vpc-cni","addonVersion":"v1.18.0-eksbuild.1","status":"ACTIVE",
             "serviceAccountRoleArn":"arn:aws:iam::123456789012:role/cni",
             "podIdentityAssociations":["arn:aws:eks:us-east-1:123456789012:podidentityassociation/web/a-1"]}}"#,
        )
    } else if path.ends_with("/pod-identity-associations") {
        (
            200,
            r#"{"associations":[{"clusterName":"web","namespace":"kube-system","serviceAccount":"aws-node","associationId":"a-1"}]}"#,
        )
    } else if path.contains("/pod-identity-associations/") {
        (
            200,
            r#"{"association":{"associationId":"a-1","namespace":"kube-system","serviceAccount":"aws-node",
             "roleArn":"arn:aws:iam::123456789012:role/pod"}}"#,
        )
    } else if path.ends_with("/insights") {
        (
            200,
            r#"{"insights":[{"id":"i-1","name":"Deprecated APIs","category":"UPGRADE_READINESS","kubernetesVersion":"1.33",
             "lastRefreshTime":1767225600,"description":"Checks for removed APIs",
             "insightStatus":{"status":"PASSING","reason":"ok"}}]}"#,
        )
    } else if path.ends_with("/access-policies") {
        (
            200,
            r#"{"associatedAccessPolicies":[{"policyArn":"arn:aws:eks::aws:cluster-access-policy/AmazonEKSClusterAdminPolicy",
             "accessScope":{"type":"cluster"}}]}"#,
        )
    } else if path.ends_with("/access-entries") {
        (
            200,
            r#"{"accessEntries":["arn:aws:iam::123456789012:role/admin"]}"#,
        )
    } else if path.contains("/access-entries/") {
        (
            200,
            r#"{"accessEntry":{"principalArn":"arn:aws:iam::123456789012:role/admin","type":"STANDARD",
             "username":"admin","kubernetesGroups":["ops"]}}"#,
        )
    } else if path.ends_with("/updates") {
        (200, r#"{"updateIds":["u-1"]}"#)
    } else if path.contains("/updates/") {
        (
            200,
            r#"{"update":{"id":"u-1","status":"Successful","type":"VersionUpdate","createdAt":1767225600}}"#,
        )
    } else if path.ends_with("/clusters/web") {
        (200, WEB_DETAIL)
    } else {
        (404, r#"{"message":"unexpected"}"#)
    }
}

/// The page of the cluster `name`, then the own read of each of its tabs.
async fn with_tabs(eks: &EksClient, name: &str) -> EksClusterDetail {
    let mut page = eks.cluster_details(name).await.unwrap();
    (page.node_groups, page.fargate_profiles) = eks.compute(name).await;
    page.addons = Some(eks.addons(name).await);
    (page.access_entries, page.pod_identities) = eks.access(name).await;
    page.insights = Some(eks.insights(name).await);
    page.updates = Some(eks.updates(name).await);
    page
}

#[tokio::test]
async fn a_cluster_page_reads_the_cluster_and_its_version_and_each_tab_on_its_own() {
    let (eks, seen) = client(detail);
    let page = eks.cluster_details("web").await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 2, "the cluster and its version");
    assert_eq!((&page.node_groups, &page.updates), (&None, &None));
    let page = with_tabs(&eks, "web").await;
    assert_eq!(page.cluster.name, "web");
    assert_eq!(page.role_arn, "arn:aws:iam::123456789012:role/eks");
    assert_eq!(page.platform_version, "eks.12");
    assert_eq!(
        page.oidc_issuer,
        "https://oidc.eks.us-east-1.amazonaws.com/id/ABC"
    );
    assert_eq!(page.subnet_ids, ["subnet-1", "subnet-2"]);
    assert_eq!(page.security_group_ids, ["sg-2"]);
    assert_eq!(page.cluster_security_group_id, "sg-1");
    assert!(page.endpoint_public_access && !page.endpoint_private_access);
    assert_eq!(
        (page.service_ipv4_cidr.as_str(), page.ip_family.as_str()),
        ("10.100.0.0/16", "ipv4")
    );
    assert_eq!(page.service_ipv6_cidr, "fd00::/108");
    assert_eq!(page.public_access_cidrs, ["0.0.0.0/0"]);
    assert_eq!(
        page.secrets_key_arns,
        ["arn:aws:kms:us-east-1:123456789012:key/k1"]
    );
    assert_eq!(
        (page.deletion_protection, page.zonal_shift),
        (Some(true), Some(false))
    );
    assert_eq!(page.remote_node_cidrs, ["10.50.0.0/16"]);
    assert_eq!(page.remote_pod_cidrs, ["10.60.0.0/16"]);
    assert_eq!(page.enabled_logs, ["api", "audit"]);
    assert_eq!(page.health_issues, ["VpcNotFound: gone"]);
    assert_eq!(
        page.tags,
        [
            ("env".to_string(), "prod".to_string()),
            ("team".to_string(), "web".to_string())
        ],
        "by key"
    );
    let support = page.cluster.support.as_ref().unwrap();
    assert_eq!(support.status, "STANDARD_SUPPORT");

    assert_eq!(
        page.node_groups.unwrap().unwrap(),
        [crate::eks::NodeGroup {
            name: "ng-1".into(),
            desired_size: Some(2),
            release_version: "1.31.0-20241115".into(),
            launch_template: "lt (3)".into(),
            status: "ACTIVE".into(),
        }]
    );
    assert_eq!(
        page.fargate_profiles.unwrap().unwrap(),
        [crate::eks::FargateProfile {
            name: "fp-1".into(),
            namespaces: vec!["default".into(), "kube-system".into()],
            status: "ACTIVE".into(),
        }]
    );
    assert_eq!(
        page.addons.unwrap().unwrap(),
        [crate::eks::Addon {
            name: "vpc-cni".into(),
            version: "v1.18.0-eksbuild.1".into(),
            status: "ACTIVE".into(),
            role_arn: "arn:aws:iam::123456789012:role/cni".into(),
            pod_identities: vec!["a-1".into()],
        }]
    );
    assert_eq!(
        page.pod_identities.unwrap().unwrap(),
        [crate::eks::PodIdentity {
            id: "a-1".into(),
            namespace: "kube-system".into(),
            service_account: "aws-node".into(),
            role_arn: "arn:aws:iam::123456789012:role/pod".into(),
        }]
    );
    assert_eq!(
        page.insights.unwrap().unwrap(),
        [crate::eks::Insight {
            name: "Deprecated APIs".into(),
            status: "PASSING".into(),
            category: "UPGRADE_READINESS".into(),
            kubernetes_version: "1.33".into(),
            description: "Checks for removed APIs".into(),
            last_refresh: "2026-01-01T00:00:00Z".into(),
        }]
    );
    assert_eq!(
        page.access_entries.unwrap().unwrap(),
        [crate::eks::AccessEntry {
            principal_arn: "arn:aws:iam::123456789012:role/admin".into(),
            kind: "STANDARD".into(),
            username: "admin".into(),
            groups: vec!["ops".into()],
            policies: vec![
                "arn:aws:eks::aws:cluster-access-policy/AmazonEKSClusterAdminPolicy".into()
            ],
        }]
    );
    assert_eq!(
        page.updates.unwrap().unwrap(),
        [crate::eks::ClusterUpdate {
            id: "u-1".into(),
            status: "Successful".into(),
            kind: "VersionUpdate".into(),
            created: "2026-01-01T00:00:00Z".into(),
        }]
    );

    // Only reads: the cluster, its version, and a list and a describe per
    // tab (two reads per access entry).
    let seen = seen.lock().unwrap().clone();
    // ListInsights is a POST read.
    assert!(
        seen.iter()
            .all(|r| r.starts_with("GET ") || r.starts_with("POST ") && r.contains("/insights")),
        "{seen:?}"
    );
    assert!(
        seen.iter()
            .any(|r| r.contains("/cluster-versions") && r.contains("1.31")),
        "{seen:?}"
    );
    assert_eq!(seen.len(), 18, "{seen:?}");
}

#[tokio::test]
async fn a_denied_tab_read_fails_only_that_table() {
    let (eks, _) = client(|uri| {
        let path = uri.split('?').next().unwrap_or(uri);
        if path.ends_with("/node-groups") || path.ends_with("/access-policies") {
            (403, DENIED)
        } else {
            detail(uri)
        }
    });
    let page = with_tabs(&eks, "web").await;
    assert!(page
        .node_groups
        .unwrap()
        .unwrap_err()
        .contains("not authorized"));
    assert!(
        page.access_entries.unwrap().is_err(),
        "its policies are unread"
    );
    assert_eq!(page.fargate_profiles.unwrap().unwrap().len(), 1);
    assert_eq!(page.addons.unwrap().unwrap().len(), 1);
    assert_eq!(page.updates.unwrap().unwrap().len(), 1);
}

#[tokio::test]
async fn a_denied_versions_read_leaves_the_page_support_unread() {
    let (eks, _) = client(|uri| {
        if uri.contains("/cluster-versions") {
            (403, DENIED)
        } else {
            detail(uri)
        }
    });
    let page = eks.cluster_details("web").await.unwrap();
    assert!(page.cluster.support.is_none());
    assert_eq!(page.cluster.version, "1.31");
}

#[tokio::test]
async fn a_denied_cluster_read_fails_the_page() {
    let (eks, seen) = client(|uri| {
        if uri
            .split('?')
            .next()
            .unwrap_or(uri)
            .ends_with("/clusters/web")
        {
            (403, DENIED)
        } else {
            detail(uri)
        }
    });
    assert!(eks.cluster_details("web").await.is_err());
    assert_eq!(seen.lock().unwrap().len(), 1, "no tab read without it");
}
