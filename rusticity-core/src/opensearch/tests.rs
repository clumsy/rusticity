use crate::config::AwsConfig;
use crate::opensearch::{DomainLog, Nodes};
use crate::OpenSearchClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const LOGS: &str = "arn:aws:es:us-east-2:123456789012:domain/logs";
const GROUP: &str = "arn:aws:logs:us-east-2:123456789012:log-group:/aws/opensearch/logs";

/// `logs`: a VPC domain with masters, UltraWarm and one log; `search`: a
/// public one, still creating.
fn status(name: &str) -> String {
    if name == "logs" {
        format!(
            r#"{{"DomainId":"123456789012/logs","DomainName":"logs","ARN":"{LOGS}","Created":true,"Deleted":false,
"Endpoints":{{"vpc":"vpc-logs-abc.us-east-2.es.amazonaws.com"}},"Processing":false,"EngineVersion":"OpenSearch_2.11",
"ClusterConfig":{{"InstanceType":"r6g.large.search","InstanceCount":3,"DedicatedMasterEnabled":true,
 "DedicatedMasterType":"m6g.large.search","DedicatedMasterCount":3,"ZoneAwarenessEnabled":true,"ZoneAwarenessConfig":{{"AvailabilityZoneCount":3}},"ColdStorageOptions":{{"Enabled":true}},
 "WarmEnabled":true,"WarmType":"ultrawarm1.medium.search","WarmCount":2,"MultiAZWithStandbyEnabled":false}},
"EBSOptions":{{"EBSEnabled":true,"VolumeType":"gp3","VolumeSize":100,"Iops":3000,"Throughput":125}},
"IPAddressType":"dualstack","CognitoOptions":{{"Enabled":true,"UserPoolId":"us-east-2_abc"}},
"ServiceSoftwareOptions":{{"CurrentVersion":"R20240101-P1","UpdateAvailable":true,"UpdateStatus":"PENDING_UPDATE"}},
"SoftwareUpdateOptions":{{"AutoSoftwareUpdateEnabled":true}},"AutoTuneOptions":{{"State":"ENABLED"}},
"OffPeakWindowOptions":{{"Enabled":true,"OffPeakWindow":{{"WindowStartTime":{{"Hours":2,"Minutes":30}}}}}},
"AccessPolicies":"{{\"Statement\":\"secret\"}}",
"VPCOptions":{{"VPCId":"vpc-1","SubnetIds":["subnet-1","subnet-2"],"SecurityGroupIds":["sg-1"]}},
"EncryptionAtRestOptions":{{"Enabled":true,"KmsKeyId":"arn:aws:kms:us-east-2:123456789012:key/k1"}},
"NodeToNodeEncryptionOptions":{{"Enabled":true}},
"DomainEndpointOptions":{{"EnforceHTTPS":true,"TLSSecurityPolicy":"Policy-Min-TLS-1-2-2019-07","CustomEndpointEnabled":false}},
"AdvancedSecurityOptions":{{"Enabled":true,"InternalUserDatabaseEnabled":false,"SAMLOptions":{{"Enabled":true}}}},
"LogPublishingOptions":{{"ES_APPLICATION_LOGS":{{"CloudWatchLogsLogGroupArn":"{GROUP}","Enabled":true}}}},
"DomainProcessingStatus":"Active"}}"#
        )
    } else {
        r#"{"DomainId":"123456789012/search","DomainName":"search","ARN":"arn:aws:es:us-east-2:123456789012:domain/search",
"Created":false,"Deleted":false,"Endpoint":"search-search-xyz.us-east-2.es.amazonaws.com","Processing":true,
"EngineVersion":"Elasticsearch_7.10","ClusterConfig":{"InstanceType":"t3.small.search","InstanceCount":1},
"EBSOptions":{"EBSEnabled":false}}"#
            .into()
    }
}

fn denied(operation: &str) -> (u16, String) {
    (
        403,
        format!(r#"{{"message":"User is not authorized to perform: es:{operation}"}}"#),
    )
}

fn answer(method: &str, uri: &str, body: &str) -> (u16, String) {
    if uri.contains("/domain/logs/packages") {
        let list = r#"{"DomainPackageDetailsList":[{"PackageID":"F1","PackageName":"synonyms","PackageType":"TXT-DICTIONARY","DomainPackageStatus":"ACTIVE","PackageVersion":"v2","ReferencePath":"/app/packages/F1"}]}"#;
        (200, list.into())
    } else if uri.contains("/2021-01-01/opensearch/domain/logs/vpcEndpoints") {
        let list = r#"{"VpcEndpointSummaryList":[{"VpcEndpointId":"aos-1","VpcEndpointOwner":"123456789012","Status":"ACTIVE"}],"NextToken":""}"#;
        (200, list.into())
    } else if uri.contains("/2021-01-01/domain") && method == "GET" && !uri.contains("/opensearch/")
    {
        let names = r#"{"DomainNames":[{"DomainName":"search","EngineType":"Elasticsearch"},{"DomainName":"logs","EngineType":"OpenSearch"}]}"#;
        (200, names.into())
    } else if uri.contains("/opensearch/domain-info") {
        let list: Vec<String> = ["search", "logs"]
            .iter()
            .filter(|n| body.contains(&format!("\"{n}\"")))
            .map(|n| status(n))
            .collect();
        (
            200,
            format!(r#"{{"DomainStatusList":[{}]}}"#, list.join(",")),
        )
    } else if let Some(name) = uri.split("/opensearch/domain/").nth(1) {
        (200, format!(r#"{{"DomainStatus":{}}}"#, status(name)))
    } else if uri.contains("/2021-01-01/tags") {
        let tags = r#"{"TagList":[{"Key":"team","Value":"search"},{"Key":"app","Value":"shop"}]}"#;
        (200, tags.into())
    } else {
        denied(uri)
    }
}

type Respond = fn(&str, &str, &str) -> (u16, String);

/// A client in us-east-2 that answers each method, URI and body with
/// `respond`; it records each call as `method uri body`.
fn client(respond: Respond) -> (OpenSearchClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let uri = request.uri().to_string();
        let method = request.method().to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(format!("{method} {uri} {body}"));
        let (status, answer) = respond(&method, &uri, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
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
    (OpenSearchClient::new(config), seen)
}

#[tokio::test]
async fn domains_are_listed_then_described_by_name() {
    let (opensearch, seen) = client(answer);
    let domains = opensearch.list_domains().await.unwrap();
    let names: Vec<&str> = domains.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["logs", "search"]);
    let logs = &domains[0];
    assert_eq!(logs.id, "123456789012/logs");
    assert_eq!(logs.arn, LOGS);
    assert_eq!(logs.status, "Active");
    assert_eq!(logs.version, "OpenSearch_2.11");
    assert_eq!(logs.instance_type, "r6g.large.search");
    assert_eq!(logs.instance_count, Some(3));
    assert_eq!(
        (
            logs.volume_type.as_str(),
            logs.volume_size,
            logs.iops,
            logs.throughput
        ),
        ("gp3", Some(100), Some(3000), Some(125))
    );
    assert_eq!(logs.endpoint, "vpc-logs-abc.us-east-2.es.amazonaws.com");
    assert_eq!(logs.vpc_id, "vpc-1");
    assert_eq!(logs.subnets, ["subnet-1", "subnet-2"]);
    assert_eq!(logs.security_groups, ["sg-1"]);
    assert_eq!(logs.zone_awareness, Some(true));
    assert_eq!(logs.standby, Some(false));
    assert_eq!(logs.encryption_at_rest, Some(true));
    assert_eq!(logs.kms_key, "arn:aws:kms:us-east-2:123456789012:key/k1");
    assert_eq!(logs.node_to_node, Some(true));
    assert_eq!(logs.enforce_https, Some(true));
    assert_eq!(logs.tls_policy, "Policy-Min-TLS-1-2-2019-07");
    assert_eq!(logs.fine_grained, Some(true));
    assert_eq!(logs.ip_address_type, "dualstack");
    assert_eq!(logs.availability_zones, Some(3));
    assert_eq!(logs.cold_storage, Some(true));
    assert_eq!(logs.internal_user_database, Some(false));
    assert_eq!(logs.saml, Some(true));
    assert_eq!(logs.user_pool_id, "us-east-2_abc");
    assert_eq!(logs.software_version, "R20240101-P1");
    assert_eq!(logs.software_update_available, Some(true));
    assert_eq!(logs.software_update_status, "PENDING_UPDATE");
    assert_eq!(logs.auto_software_update, Some(true));
    assert_eq!(logs.auto_tune, "ENABLED");
    assert_eq!(logs.off_peak_window, "02:30 UTC");
    assert_eq!(logs.custom_endpoint, "");
    assert_eq!(
        logs.nodes,
        [
            Nodes {
                role: "Data nodes".into(),
                instance_type: "r6g.large.search".into(),
                count: Some(3),
            },
            Nodes {
                role: "Dedicated master nodes".into(),
                instance_type: "m6g.large.search".into(),
                count: Some(3),
            },
            Nodes {
                role: "UltraWarm nodes".into(),
                instance_type: "ultrawarm1.medium.search".into(),
                count: Some(2),
            },
        ]
    );
    let kinds: Vec<(&str, Option<bool>)> = logs
        .logs
        .iter()
        .map(|l| (l.kind.as_str(), l.enabled))
        .collect();
    assert_eq!(
        kinds,
        [
            ("Search slow logs", Some(false)),
            ("Index slow logs", Some(false)),
            ("Error logs", Some(true)),
            ("Audit logs", Some(false)),
        ]
    );
    assert_eq!(
        logs.logs[2],
        DomainLog {
            kind: "Error logs".into(),
            enabled: Some(true),
            log_group_arn: GROUP.into(),
        }
    );
    let search = &domains[1];
    assert_eq!(search.status, "Creating", "from the flags");
    assert_eq!(
        search.endpoint,
        "search-search-xyz.us-east-2.es.amazonaws.com"
    );
    assert_eq!(search.volume_type, "", "no EBS");
    assert_eq!(search.volume_size, None);
    assert_eq!(search.nodes.len(), 1, "data nodes only");
    let seen = seen.lock().unwrap().clone();
    let described = seen.iter().filter(|c| c.contains("domain-info")).count();
    assert_eq!(described, 1, "two names fit one batch: {seen:?}");
    assert!(
        !format!("{domains:?}").contains("secret"),
        "never the access policy"
    );
}

#[tokio::test]
async fn names_are_described_five_at_a_time() {
    let (opensearch, seen) = client(|method, uri, body| {
        if method == "GET" && !uri.contains("/opensearch/") {
            let names: Vec<String> = (0..12)
                .map(|i| format!(r#"{{"DomainName":"d{i:02}"}}"#))
                .collect();
            (200, format!(r#"{{"DomainNames":[{}]}}"#, names.join(",")))
        } else {
            let statuses: Vec<String> = (0..12)
                .map(|i| format!("d{i:02}"))
                .filter(|n| body.contains(&format!("\"{n}\"")))
                .map(|n| {
                    format!(
                        r#"{{"DomainId":"1/{n}","DomainName":"{n}","ARN":"arn:aws:es:us-east-2:1:domain/{n}","ClusterConfig":{{}}}}"#
                    )
                })
                .collect();
            (
                200,
                format!(r#"{{"DomainStatusList":[{}]}}"#, statuses.join(",")),
            )
        }
    });
    let domains = opensearch.list_domains().await.unwrap();
    assert_eq!(domains.len(), 12);
    assert_eq!(domains[0].name, "d00");
    assert_eq!(domains[11].name, "d11");
    let seen = seen.lock().unwrap().clone();
    let batches = seen.iter().filter(|c| c.contains("domain-info")).count();
    assert_eq!(batches, 3, "{seen:?}");
}

#[tokio::test]
async fn a_page_reads_its_domain_and_each_tab_its_packages_endpoints_and_tags() {
    let (opensearch, seen) = client(answer);
    let mut detail = opensearch.domain_details("logs").await.unwrap();
    assert_eq!(
        (&detail.packages, &detail.vpc_endpoints, &detail.tags),
        (&None, &None, &None),
        "each read by its tab"
    );
    detail.packages = Some(opensearch.packages("logs").await);
    detail.vpc_endpoints = Some(opensearch.vpc_endpoints("logs").await);
    detail.tags = Some(opensearch.tags(LOGS).await);
    assert_eq!(detail.domain.name, "logs");
    assert_eq!(detail.domain.version, "OpenSearch_2.11");
    let tags = vec![
        ("app".into(), "shop".into()),
        ("team".into(), "search".into()),
    ];
    assert_eq!(detail.tags, Some(Ok(tags)));
    let packages = detail.packages.unwrap().unwrap();
    assert_eq!(
        (packages[0].name.as_str(), packages[0].status.as_str()),
        ("synonyms", "ACTIVE")
    );
    assert_eq!(detail.vpc_endpoints.unwrap().unwrap()[0].id, "aos-1");
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter().any(|c| c.contains("/opensearch/domain/logs")),
        "{seen:?}"
    );
    assert!(seen.iter().any(|c| c.contains("arn=arn")), "{seen:?}");
    assert!(seen
        .iter()
        .all(|c| c.starts_with("GET") || c.contains("domain-info")));
}

#[tokio::test]
async fn failed_tags_keep_the_page_and_a_denied_read_fails_it() {
    let (opensearch, _) = client(|method, uri, body| {
        if uri.contains("/tags") {
            denied("ListTags")
        } else {
            answer(method, uri, body)
        }
    });
    let detail = opensearch.domain_details("logs").await.unwrap();
    assert_eq!(detail.domain.name, "logs", "the rest stays");
    let error = opensearch.tags(LOGS).await.unwrap_err();
    assert!(error.starts_with("OpenSearch ListTags"), "{error}");

    let (opensearch, _) = client(|_, _, _| denied("ListDomainNames"));
    let error = opensearch.list_domains().await.unwrap_err().to_string();
    assert!(
        error.starts_with("OpenSearch ListDomainNames") && error.contains("not authorized"),
        "{error}"
    );
    let error = opensearch.domain("logs").await.unwrap_err().to_string();
    assert!(error.starts_with("OpenSearch DescribeDomain"), "{error}");
}

#[tokio::test]
async fn a_missing_domain_is_not_found() {
    let (opensearch, _) = client(|_, _, _| (200, r#"{"DomainStatus":{}}"#.into()));
    let error = opensearch.domain("gone").await.unwrap_err().to_string();
    assert!(
        error.contains("not found or not accessible: gone"),
        "{error}"
    );
}
