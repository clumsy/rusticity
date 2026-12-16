use super::{Finding, PAGES};
use crate::config::AwsConfig;
use crate::GuardDutyClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const ARN: &str = "arn:aws:guardduty:us-east-2:999999999999:detector/d1/finding/f1";

fn finding(id: &str, updated: &str, resource: &str) -> String {
    format!(
        r#"{{"accountId":"999999999999","arn":"arn:aws:guardduty:us-east-2:999999999999:detector/d1/finding/{id}",
"createdAt":"2023-11-14T22:13:20.000Z","description":"Probe on {id}","id":"{id}","partition":"aws",
"region":"us-east-2","schemaVersion":"2.0","severity":8.9,"title":"Title {id}","type":"Recon:EC2/Portscan",
"updatedAt":"{updated}","resource":{resource},
"service":{{"archived":false,"count":3,"detectorId":"d1","eventFirstSeen":"2023-11-14T22:13:20.000Z",
"eventLastSeen":"2023-11-15T01:00:00.000Z","serviceName":"guardduty",
"action":{{"actionType":"NETWORK_CONNECTION","networkConnectionAction":{{"blocked":false,"remoteIpDetails":{{"ipAddressV4":"198.51.100.7","country":{{"countryName":"Nowhere"}}}},"localPortDetails":{{"port":22}}}}}}}}}}"#
    )
}

const INSTANCE: &str = r#"{"resourceType":"Instance","instanceDetails":{"instanceId":"i-0abc","instanceType":"t3.micro","tags":[{"key":"Name","value":"web"}]}}"#;
const KEY: &str = r#"{"resourceType":"AccessKey","accessKeyDetails":{"accessKeyId":"AKIAX","principalId":"P1","userName":"alex","userType":"IAMUser"}}"#;
const ROLE: &str = r#"{"resourceType":"AccessKey","accessKeyDetails":{"accessKeyId":"ASIAX","userName":"deploy","userType":"AssumedRole"}}"#;
const BUCKET: &str =
    r#"{"resourceType":"S3Bucket","s3BucketDetails":[{"name":"logs","arn":"arn:aws:s3:::logs"}]}"#;

type Respond = fn(&str, &str) -> (u16, String);

fn answer(route: &str, body: &str) -> (u16, String) {
    match route {
        "GET /detector" => (200, r#"{"detectorIds":["d1"]}"#.into()),
        "POST /detector/d1/findings" if body.contains("t2") => {
            (200, r#"{"findingIds":["f3"]}"#.into())
        }
        "POST /detector/d1/findings" => {
            (200, r#"{"findingIds":["f1","f2"],"nextToken":"t2"}"#.into())
        }
        "POST /detector/d1/findings/get" if body.contains("\"f1\"") && !body.contains("f2") => (
            200,
            format!(
                r#"{{"findings":[{}]}}"#,
                finding("f1", "2023-11-15T01:00:00.000Z", INSTANCE)
            ),
        ),
        "POST /detector/d1/findings/get" => (
            200,
            format!(
                r#"{{"findings":[{},{},{},{}]}}"#,
                finding("f1", "2023-11-15T01:00:00.000Z", INSTANCE),
                finding("f3", "2023-11-14T23:00:00.000Z", BUCKET),
                finding("f2", "2023-11-16T01:00:00.000Z", KEY),
                finding("f4", "2023-11-14T22:00:00.000Z", ROLE),
            ),
        ),
        other => (
            400,
            format!(r#"{{"__type":"BadRequestException","message":"not allowed: {other}"}}"#),
        ),
    }
}

fn no_detector(route: &str, _: &str) -> (u16, String) {
    match route {
        "GET /detector" => (200, r#"{"detectorIds":[]}"#.into()),
        other => answer(other, ""),
    }
}

fn client(respond: Respond) -> (GuardDutyClient, Arc<Mutex<Vec<String>>>) {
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "999999999999");
    (GuardDutyClient::new(config), seen)
}

#[tokio::test]
async fn findings_are_every_page_newest_update_first_read_in_one_batch_call() {
    let (guardduty, seen) = client(answer);
    let read = Box::pin(guardduty.list_findings()).await.unwrap();
    assert!(read.complete);
    let findings = read.rows;
    let ids: Vec<&str> = findings.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, ["f2", "f1", "f3", "f4"], "by update, newest first");
    assert_eq!(
        findings[1],
        Finding {
            id: "f1".into(),
            arn: ARN.into(),
            detector_id: "d1".into(),
            finding_type: "Recon:EC2/Portscan".into(),
            title: "Title f1".into(),
            description: "Probe on f1".into(),
            severity: Some(8.9),
            account_id: "999999999999".into(),
            region: "us-east-2".into(),
            created: "2023-11-14 22:13:20 (UTC)".into(),
            updated: "2023-11-15 01:00:00 (UTC)".into(),
            first_seen: "2023-11-14 22:13:20 (UTC)".into(),
            last_seen: "2023-11-15 01:00:00 (UTC)".into(),
            count: Some(3),
            archived: Some(false),
            resource_type: "Instance".into(),
            resource_id: "i-0abc".into(),
            resource_arn: "arn:aws:ec2:us-east-2:999999999999:instance/i-0abc".into(),
        }
    );
    assert_eq!(
        findings[0].resource_arn,
        "arn:aws:iam::999999999999:user/alex"
    );
    assert_eq!(findings[0].resource_id, "AKIAX");
    assert_eq!(findings[2].resource_arn, "arn:aws:s3:::logs");
    assert_eq!(findings[2].resource_id, "logs");
    assert_eq!(
        findings[3].resource_arn,
        "arn:aws:iam::999999999999:role/deploy"
    );

    let seen = seen.lock().unwrap().clone();
    let lists: Vec<&String> = seen
        .iter()
        .filter(|s| s.starts_with("POST /detector/d1/findings "))
        .collect();
    assert_eq!(lists.len(), 2, "{seen:?}");
    assert!(lists[0].contains(r#""updatedAt""#) && lists[0].contains("DESC"));
    assert!(lists[0].contains(r#""service.archived""#) && lists[0].contains("false"));
    let gets = seen.iter().filter(|s| s.contains("findings/get")).count();
    assert_eq!(gets, 1, "one batch for three IDs: {seen:?}");
    assert!(seen
        .iter()
        .all(|s| s.starts_with("GET") || s.starts_with("POST")));
}

/// Every page of finding IDs has one more behind it.
fn endless(route: &str, body: &str) -> (u16, String) {
    static PAGE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    match route {
        "POST /detector/d1/findings" => {
            let page = PAGE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            (
                200,
                format!(r#"{{"findingIds":["f1"],"nextToken":"t{page}"}}"#),
            )
        }
        "POST /detector/d1/findings/get" => (200, r#"{"findings":[]}"#.into()),
        other => answer(other, body),
    }
}

#[tokio::test]
async fn a_list_that_stops_at_its_page_bound_says_it_is_not_complete() {
    let (guardduty, seen) = client(endless);
    let read = Box::pin(guardduty.list_findings()).await.unwrap();
    assert!(!read.complete);
    let lists = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|s| s.starts_with("POST") && s.contains("/findings") && !s.contains("get"))
        .count();
    assert_eq!(lists, PAGES);
}

#[tokio::test]
async fn no_detector_is_an_empty_list_and_reads_no_findings() {
    let (guardduty, seen) = client(no_detector);
    assert!(Box::pin(guardduty.list_findings())
        .await
        .unwrap()
        .rows
        .is_empty());
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_failed_list_names_the_call() {
    let (guardduty, _) = client(|_, _| (403, r#"{"message":"denied"}"#.into()));
    let error = Box::pin(guardduty.list_findings()).await.unwrap_err();
    assert!(
        error.to_string().starts_with("GuardDuty ListDetectors"),
        "{error}"
    );
}

#[tokio::test]
async fn a_finding_page_shows_its_resource_and_action_with_keys_joined_by_dots() {
    let (guardduty, _) = client(answer);
    let detail = Box::pin(guardduty.finding_details("d1", "f1"))
        .await
        .unwrap();
    assert_eq!(detail.finding.id, "f1");
    let resource = detail.resource.unwrap();
    let get = |rows: &[(String, String)], key: &str| {
        rows.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    };
    assert_eq!(get(&resource, "resourceType").as_deref(), Some("Instance"));
    assert_eq!(
        get(&resource, "instanceDetails.instanceType").as_deref(),
        Some("t3.micro")
    );
    assert_eq!(
        get(&resource, "instanceDetails.tags.0.key").as_deref(),
        Some("Name")
    );
    let action = detail.action.unwrap();
    assert_eq!(
        get(&action, "networkConnectionAction.localPortDetails.port").as_deref(),
        Some("22")
    );
    assert_eq!(
        get(&action, "networkConnectionAction.blocked").as_deref(),
        Some("false")
    );
    assert_eq!(
        get(
            &action,
            "networkConnectionAction.remoteIpDetails.country.countryName"
        )
        .as_deref(),
        Some("Nowhere")
    );
}

#[tokio::test]
async fn a_finding_that_is_not_returned_is_not_found() {
    let (guardduty, _) = client(|_, _| (200, r#"{"findings":[]}"#.into()));
    let error = Box::pin(guardduty.finding_details("d1", "f9"))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("not found"), "{error}");
}

#[tokio::test]
async fn references_are_the_arn_of_the_affected_resource() {
    let (guardduty, _) = client(answer);
    let arns = Box::pin(guardduty.references("d1", "f1")).await.unwrap();
    assert_eq!(arns, ["arn:aws:ec2:us-east-2:999999999999:instance/i-0abc"]);
}

/// `finding` with members the SDK models as strings sent as other JSON:
/// GuardDuty adds and changes members, and the SDK fails the whole answer
/// on one it types differently.
fn odd(id: &str) -> String {
    finding(id, "2023-11-15T01:00:00.000Z", INSTANCE)
        .replace(r#""schemaVersion":"2.0""#, r#""schemaVersion":2.0"#)
        .replace(
            r#""serviceName":"guardduty""#,
            r#""serviceName":"guardduty","additionalInfo":{"value":{"unusual":true},"type":"default"}"#,
        )
}

fn odd_answer(route: &str, body: &str) -> (u16, String) {
    match route {
        "POST /detector/d1/findings/get" => (200, format!(r#"{{"findings":[{}]}}"#, odd("f1"))),
        "POST /detector/d1/findings" => (200, r#"{"findingIds":["f1"]}"#.into()),
        _ => answer(route, body),
    }
}

#[tokio::test]
async fn a_finding_the_sdk_cannot_type_still_reads() {
    let (guardduty, _) = client(odd_answer);
    let findings = guardduty.list_findings().await.unwrap().rows;
    assert_eq!(findings.len(), 1);
    let f = &findings[0];
    assert_eq!((f.id.as_str(), f.title.as_str()), ("f1", "Title f1"));
    assert_eq!(f.severity, Some(8.9));
    assert_eq!(f.count, Some(3));
    assert_eq!(f.resource_id, "i-0abc");
    assert_eq!(f.last_seen, "2023-11-15 01:00:00 (UTC)");
    let detail = guardduty.finding_details("d1", "f1").await.unwrap();
    assert_eq!(detail.finding.id, "f1");
    let resource = detail.resource.unwrap();
    assert!(resource.contains(&("instanceDetails.instanceId".into(), "i-0abc".into())));
    let refs = guardduty.references("d1", "f1").await.unwrap();
    assert_eq!(refs, ["arn:aws:ec2:us-east-2:999999999999:instance/i-0abc"]);
}

#[tokio::test]
async fn a_denied_get_findings_still_fails_and_names_the_call() {
    let (guardduty, _) = client(|route, body| match route {
        "POST /detector/d1/findings/get" => (
            403,
            r#"{"__type":"AccessDeniedException","message":"not authorized"}"#.into(),
        ),
        _ => answer(route, body),
    });
    let error = guardduty.list_findings().await.unwrap_err().to_string();
    assert!(error.starts_with("GuardDuty GetFindings"), "{error}");
}
