//! Related resources of a WAF web ACL: what it protects, the sets its rules
//! reference and where it logs.
use super::*;

const ACL: &str = "arn:aws:wafv2:us-east-1:123456789012:regional/webacl/api-acl/a1";
const ALB: &str = "arn:aws:elasticloadbalancing:us-east-1:123456789012:loadbalancer/app/web/1";
const POOL: &str = "arn:aws:cognito-idp:us-east-1:123456789012:userpool/us-east-1_Web123";
const IP_SET: &str = "arn:aws:wafv2:us-east-1:123456789012:regional/ipset/office/i1";
const LOGS: &str = "arn:aws:logs:us-east-1:123456789012:log-group:aws-waf-logs-api";

type Respond = fn(&str, &str) -> (u16, String);

async fn discover_with(respond: Respond) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("AWSWAF_20190729."))
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(format!("{operation} {body}"));
        let (status, answer) = respond(&operation, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(ACL).unwrap();
    assert_eq!(
        (source.kind, source.id.as_str(), source.name.as_str()),
        (ResourceKind::WebAcl, "a1", "api-acl")
    );
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "GetWebACL" => (
            200,
            format!(
                r#"{{"WebACL":{{"Name":"api-acl","Id":"a1","ARN":"{ACL}","DefaultAction":{{"Allow":{{}}}},"Capacity":3,
"VisibilityConfig":{{"SampledRequestsEnabled":true,"CloudWatchMetricsEnabled":true,"MetricName":"api-acl"}},
"Rules":[
 {{"Name":"office","Priority":0,"Action":{{"Allow":{{}}}},"Statement":{{"IPSetReferenceStatement":{{"ARN":"{IP_SET}"}}}},
  "VisibilityConfig":{{"SampledRequestsEnabled":true,"CloudWatchMetricsEnabled":true,"MetricName":"office"}}}},
 {{"Name":"office-again","Priority":1,"Action":{{"Block":{{}}}},"Statement":{{"IPSetReferenceStatement":{{"ARN":"{IP_SET}"}}}},
  "VisibilityConfig":{{"SampledRequestsEnabled":true,"CloudWatchMetricsEnabled":true,"MetricName":"again"}}}}
]}},"LockToken":"t1"}}"#
            ),
        ),
        "ListResourcesForWebACL" if body.contains("APPLICATION_LOAD_BALANCER") => {
            (200, format!(r#"{{"ResourceArns":["{ALB}"]}}"#))
        }
        "ListResourcesForWebACL" if body.contains("COGNITO_USER_POOL") => {
            (200, format!(r#"{{"ResourceArns":["{POOL}"]}}"#))
        }
        "ListResourcesForWebACL" => (200, r#"{"ResourceArns":[]}"#.into()),
        "ListTagsForResource" => (200, r#"{"TagInfoForResource":{"TagList":[]}}"#.into()),
        "GetLoggingConfiguration" => (
            200,
            format!(
                r#"{{"LoggingConfiguration":{{"ResourceArn":"{ACL}","LogDestinationConfigs":["{LOGS}"]}}}}"#
            ),
        ),
        other => (
            400,
            format!(
                r#"{{"__type":"WAFAccessDeniedException","Message":"not authorized: wafv2:{other}"}}"#
            ),
        ),
    }
}

#[test]
fn web_acls_have_related_resources() {
    assert!(supported(ResourceKind::WebAcl));
}

#[tokio::test]
async fn a_cloudfront_web_acl_is_read_from_any_region() {
    let site = "arn:aws:wafv2:us-east-1:123456789012:global/webacl/site-acl/s1";
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let mut config = test_config(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(body);
        http::Response::builder()
            .status(400)
            .header("content-type", "application/x-amz-json-1.1")
            .body(br#"{"__type":"WAFNonexistentItemException","Message":"gone"}"#.to_vec())
            .unwrap()
    });
    config.region = "eu-west-1".into();
    let source = Resource::from_arn(site).unwrap();
    assert_eq!(source.region, "us-east-1");
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (_, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    assert!(
        warnings.iter().all(|w| !w.contains("cross-region")),
        "{warnings:?}"
    );
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter().any(|b| b.contains(r#""Scope":"CLOUDFRONT""#)),
        "{seen:?}"
    );
}

#[tokio::test]
async fn a_web_acl_names_what_it_protects_its_sets_and_its_logs_once_each() {
    let (resources, warnings, seen) = discover_with(answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::LoadBalancer, "web"),
            (ResourceKind::UserPool, "us-east-1_Web123"),
            (ResourceKind::LogGroup, "aws-waf-logs-api"),
            (ResourceKind::Reference, "regional/ipset/office/i1"),
        ],
        "the one IP set once"
    );
    assert!(
        seen.iter()
            .all(|c| !c.starts_with("Update") && !c.starts_with("Associate")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn an_unreadable_list_warns_and_keeps_the_rest() {
    let (resources, warnings, _) = discover_with(|operation, body| match operation {
        "GetLoggingConfiguration" => (
            400,
            r#"{"__type":"WAFAccessDeniedException","Message":"not authorized"}"#.into(),
        ),
        _ => answer(operation, body),
    })
    .await;
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("GetLoggingConfiguration")),
        "{warnings:?}"
    );
    assert_eq!(resources.len(), 3, "{resources:?}");

    let (resources, warnings, _) = discover_with(|operation, body| match operation {
        "GetWebACL" => (
            400,
            r#"{"__type":"WAFNonexistentItemException","Message":"gone"}"#.into(),
        ),
        _ => answer(operation, body),
    })
    .await;
    assert!(resources.is_empty());
    assert!(
        warnings.iter().any(|w| w.contains("GetWebACL")),
        "{warnings:?}"
    );
}
