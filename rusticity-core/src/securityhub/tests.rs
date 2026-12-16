use super::Finding;
use crate::config::AwsConfig;
use crate::SecurityHubClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const ID: &str = "arn:aws:securityhub:us-east-2:999999999999:subscription/aws-foundational-security-best-practices/v/1.0.0/EC2.1/finding/f1";

fn finding(id: &str, updated: &str, extra: &str) -> String {
    format!(
        r#"{{"SchemaVersion":"2018-10-08","Id":"{id}","ProductArn":"arn:aws:securityhub:us-east-2::product/aws/securityhub",
"ProductName":"Security Hub","CompanyName":"AWS","Region":"us-east-2","GeneratorId":"aws-foundational-security-best-practices/v/1.0.0/EC2.1",
"AwsAccountId":"999999999999","Types":["Software and Configuration Checks/Industry and Regulatory Standards"],
"FirstObservedAt":"2023-11-14T22:13:20.000Z","LastObservedAt":"2023-11-15T01:00:00.000Z",
"CreatedAt":"2023-11-14T22:13:20.000Z","UpdatedAt":"{updated}","Title":"Title {id}","Description":"Describes {id}",
"Severity":{{"Label":"HIGH","Normalized":70,"Original":"HIGH"}},
"Resources":[{{"Type":"AwsEc2Instance","Id":"arn:aws:ec2:us-east-2:999999999999:instance/i-0abc","Partition":"aws","Region":"us-east-2"}},{{"Type":"Other","Id":"plain"}}],
"Compliance":{{"Status":"FAILED","RelatedRequirements":["NIST.800-53.r5 AC-4"]}},
"Workflow":{{"Status":"NEW"}},"RecordState":"ACTIVE"{extra}}}"#
    )
}

const EXTRA: &str = r#","Remediation":{"Recommendation":{"Text":"Fix it","Url":"https://docs.aws.amazon.com/x"}},
"Network":{"Direction":"IN","Protocol":"TCP","SourceIpV4":"198.51.100.7","SourcePort":4444,"DestinationIpV4":"10.0.0.5","DestinationPort":22}"#;

type Respond = fn(&str, &str) -> (u16, String);

fn answer(route: &str, body: &str) -> (u16, String) {
    match route {
        "POST /findings" if body.contains(&format!("\"{ID}\"")) => (
            200,
            format!(
                r#"{{"Findings":[{}]}}"#,
                finding(ID, "2023-11-15T01:00:00.000Z", EXTRA)
            ),
        ),
        "POST /findings" if body.contains("\"t2\"") => (
            200,
            format!(
                r#"{{"Findings":[{}]}}"#,
                finding("f3", "2023-11-14T01:00:00.000Z", "")
            ),
        ),
        "POST /findings" => (
            200,
            format!(
                r#"{{"Findings":[{},{}],"NextToken":"t2"}}"#,
                finding("f1", "2023-11-16T01:00:00.000Z", ""),
                finding("f2", "2023-11-15T01:00:00.000Z", "")
            ),
        ),
        other => (
            400,
            format!(r#"{{"__type":"InvalidInputException","message":"not allowed: {other}"}}"#),
        ),
    }
}

fn client(respond: Respond) -> (SecurityHubClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let uri = request.uri().to_string();
        let path = uri.split('?').next().unwrap_or_default();
        let path = path.split_once("://").map_or(path, |(_, rest)| rest);
        let path = path.find('/').map_or("", |at| &path[at..]);
        let route = format!("{} {path}", request.method());
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(format!("{route} {body}"));
        let (status, answer) = respond(&route, &body);
        let kind = answer
            .split("\"__type\":\"")
            .nth(1)
            .and_then(|t| t.split('"').next())
            .unwrap_or_default()
            .to_string();
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .header("x-amzn-errortype", kind)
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
    (SecurityHubClient::new(config), seen)
}

#[tokio::test]
async fn findings_are_the_active_new_or_notified_ones_every_page_newest_update_first() {
    let (hub, seen) = client(answer);
    let read = Box::pin(hub.list_findings()).await.unwrap();
    assert!(read.complete, "the last page has no token");
    let findings = read.rows;
    let ids: Vec<&str> = findings.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, ["f1", "f2", "f3"], "the order the API returns");
    assert_eq!(
        findings[0],
        Finding {
            id: "f1".into(),
            generator_id: "aws-foundational-security-best-practices/v/1.0.0/EC2.1".into(),
            title: "Title f1".into(),
            description: "Describes f1".into(),
            severity_label: "HIGH".into(),
            severity_score: Some(70),
            workflow_status: "NEW".into(),
            record_state: "ACTIVE".into(),
            region: "us-east-2".into(),
            account_id: "999999999999".into(),
            company: "AWS".into(),
            product: "Security Hub".into(),
            compliance_status: "FAILED".into(),
            related_requirements: vec!["NIST.800-53.r5 AC-4".into()],
            types: vec![
                "Software and Configuration Checks/Industry and Regulatory Standards".into()
            ],
            created: "2023-11-14 22:13:20 (UTC)".into(),
            updated: "2023-11-16 01:00:00 (UTC)".into(),
            first_observed: "2023-11-14 22:13:20 (UTC)".into(),
            last_observed: "2023-11-15 01:00:00 (UTC)".into(),
            resources: vec![
                super::FindingResource {
                    resource_type: "AwsEc2Instance".into(),
                    id: "arn:aws:ec2:us-east-2:999999999999:instance/i-0abc".into(),
                    partition: "aws".into(),
                    region: "us-east-2".into(),
                },
                super::FindingResource {
                    resource_type: "Other".into(),
                    id: "plain".into(),
                    ..Default::default()
                },
            ],
            recommendation_text: String::new(),
            recommendation_url: String::new(),
            network: None,
        }
    );
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
    let sent: serde_json::Value =
        serde_json::from_str(seen[0].strip_prefix("POST /findings ").unwrap()).unwrap();
    let equals = |value: &str| serde_json::json!({"Value": value, "Comparison": "EQUALS"});
    assert_eq!(
        sent,
        serde_json::json!({
            "Filters": {
                "RecordState": [equals("ACTIVE")],
                "WorkflowStatus": [equals("NEW"), equals("NOTIFIED")]
            },
            "SortCriteria": [{"Field": "UpdatedAt", "SortOrder": "desc"}],
            "MaxResults": 100
        })
    );
    assert!(seen.iter().all(|s| s.starts_with("POST /findings ")));
}

#[tokio::test]
async fn a_list_stops_at_ten_pages_without_failing() {
    let (hub, seen) = client(|_, _| {
        (
            200,
            format!(
                r#"{{"Findings":[{}],"NextToken":"again"}}"#,
                finding("f1", "2023-11-16T01:00:00.000Z", "")
            ),
        )
    });
    let read = Box::pin(hub.list_findings()).await.unwrap();
    assert_eq!(read.rows.len(), 10);
    assert!(!read.complete, "it stopped with pages left");
    assert_eq!(seen.lock().unwrap().len(), 10);
}

#[tokio::test]
async fn security_hub_not_turned_on_is_an_empty_list() {
    let (hub, _) = client(|_, _| {
        (
            403,
            r#"{"__type":"InvalidAccessException","message":"Account 999999999999 is not subscribed to AWS Security Hub"}"#.into(),
        )
    });
    let read = Box::pin(hub.list_findings()).await.unwrap();
    assert!(read.rows.is_empty() && read.complete);
}

#[tokio::test]
async fn a_denied_list_names_the_call() {
    let (hub, _) = client(|_, _| {
        (
            403,
            r#"{"__type":"AccessDeniedException","message":"denied"}"#.into(),
        )
    });
    let error = Box::pin(hub.list_findings()).await.unwrap_err();
    assert!(
        error.to_string().starts_with("Security Hub GetFindings"),
        "{error}"
    );
}

#[tokio::test]
async fn a_finding_page_reads_it_by_id_with_its_remediation_and_network() {
    let (hub, seen) = client(answer);
    let found = Box::pin(hub.finding_details(ID)).await.unwrap();
    assert_eq!(found.id, ID);
    assert_eq!(found.recommendation_text, "Fix it");
    assert_eq!(found.recommendation_url, "https://docs.aws.amazon.com/x");
    let network = found.network.unwrap();
    assert_eq!(
        (
            network.direction.as_str(),
            network.protocol.as_str(),
            network.source_ipv4.as_str(),
            network.source_port,
            network.destination_ipv4.as_str(),
            network.destination_port
        ),
        (
            "IN",
            "TCP",
            "198.51.100.7",
            Some(4444),
            "10.0.0.5",
            Some(22)
        )
    );
    let seen = seen.lock().unwrap().clone();
    let sent: serde_json::Value =
        serde_json::from_str(seen[0].strip_prefix("POST /findings ").unwrap()).unwrap();
    assert_eq!(
        sent["Filters"]["Id"],
        serde_json::json!([{"Value": ID, "Comparison": "EQUALS"}])
    );
}

#[tokio::test]
async fn a_finding_that_is_not_returned_is_not_found() {
    let (hub, _) = client(|_, _| (200, r#"{"Findings":[]}"#.into()));
    let error = Box::pin(hub.finding_details("f9")).await.unwrap_err();
    assert!(error.to_string().contains("not found"), "{error}");
}
