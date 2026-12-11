use crate::config::AwsConfig;
use crate::CloudWatchClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const PAGE_1: &str = r#"{"logGroups":[{"logGroupName":"/aws/lambda/a","storedBytes":10},
 {"logGroupName":"/aws/lambda/b"}],"nextToken":"t2"}"#;
/// The last page: an empty token is no page after it.
const PAGE_2: &str = r#"{"logGroups":[{"logGroupName":"/ecs/web"}],"nextToken":""}"#;
const DENIED: &str = r#"{"__type":"AccessDeniedException","message":"User is not authorized to perform: logs:DescribeLogGroups"}"#;

type Respond = fn(&str) -> (u16, &'static str);

/// A client in us-east-1 that answers each request body with `respond`; it
/// records each body.
fn client(respond: Respond) -> (CloudWatchClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(format!("{target} {body}"));
        let (status, answer) = respond(&body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer)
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
    let client = CloudWatchClient::from_config(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-1",
        "123456789012",
    ));
    (client, seen)
}

#[tokio::test]
async fn log_groups_read_one_page_at_a_time_from_its_token() {
    let (logs, seen) = client(|body| {
        if body.contains("t2") {
            (200, PAGE_2)
        } else {
            (200, PAGE_1)
        }
    });
    let (groups, next) = logs.list_log_groups_page("", None).await.unwrap();
    let names: Vec<_> = groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["/aws/lambda/a", "/aws/lambda/b"]);
    assert_eq!(groups[0].stored_bytes, Some(10));
    assert_eq!(next.as_deref(), Some("t2"));

    let (groups, next) = logs.list_log_groups_page("", next).await.unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(next, None, "no page after the last");

    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "one call a page: {seen:?}");
    assert!(
        seen.iter()
            .all(|r| r.starts_with("Logs_20140328.DescribeLogGroups ")
                && r.contains(r#""limit":50"#)),
        "{seen:?}"
    );
    assert!(!seen[0].contains("nextToken"), "{seen:?}");
    assert!(seen[1].contains(r#""nextToken":"t2""#), "{seen:?}");
    assert!(
        seen.iter().all(|r| !r.contains("logGroupNamePrefix")),
        "no prefix, every group: {seen:?}"
    );
}

#[tokio::test]
async fn a_prefix_goes_to_every_page_it_reads() {
    let (logs, seen) = client(|body| {
        if body.contains("t2") {
            (200, PAGE_2)
        } else {
            (200, PAGE_1)
        }
    });
    let (_, next) = logs
        .list_log_groups_page("/aws/lambda", None)
        .await
        .unwrap();
    logs.list_log_groups_page("/aws/lambda", next)
        .await
        .unwrap();
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter()
            .all(|r| r.contains(r#""logGroupNamePrefix":"/aws/lambda""#)),
        "{seen:?}"
    );
}

#[tokio::test]
async fn a_denied_page_says_which_call_failed() {
    let (logs, _) = client(|_| (400, DENIED));
    let error = logs
        .list_log_groups_page("", None)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("DescribeLogGroups") && error.contains("not authorized"),
        "{error}"
    );
}
