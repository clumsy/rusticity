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

#[tokio::test]
async fn a_group_and_a_stream_keep_the_fields_the_console_shows() {
    let (logs, _) = client(|body| {
        if body.contains("DescribeLogStreams") || body.contains("logGroupName") {
            (
                200,
                r#"{"logStreams":[{"logStreamName":"s","arn":"arn:s","firstEventTimestamp":1000,
                "lastIngestionTime":2000,"uploadSequenceToken":"tok"}]}"#,
            )
        } else {
            (
                200,
                r#"{"logGroups":[{"logGroupName":"g","dataProtectionStatus":"ACTIVATED",
                "retentionPolicyName":"p","bearerTokenAuthenticationEnabled":true,
                "inheritedProperties":["ACCOUNT_DATA_PROTECTION"]}]}"#,
            )
        }
    });
    let (groups, _) = logs.list_log_groups_page("", None).await.unwrap();
    assert_eq!(
        groups[0].data_protection_status.as_deref(),
        Some("ACTIVATED")
    );
    assert_eq!(groups[0].retention_policy_name.as_deref(), Some("p"));
    assert_eq!(groups[0].bearer_token_authentication_enabled, Some(true));
    assert_eq!(groups[0].inherited_properties, ["ACCOUNT_DATA_PROTECTION"]);

    let streams = logs.list_log_streams("g").await.unwrap();
    assert_eq!(streams[0].arn.as_deref(), Some("arn:s"));
    assert_eq!(streams[0].upload_sequence_token.as_deref(), Some("tok"));
    assert_eq!(streams[0].first_event_time.unwrap().timestamp(), 1);
    assert_eq!(streams[0].last_ingestion_time.unwrap().timestamp(), 2);
}

#[tokio::test]
async fn metric_and_subscription_filters_read_every_field_the_tabs_show() {
    let (logs, seen) = client(|body| {
        if body.contains("DescribeSubscriptionFilters") || body.contains("sub") {
            (
                200,
                r#"{"subscriptionFilters":[{"filterName":"to-kinesis","destinationArn":"arn:aws:kinesis:us-east-1:1:stream/s",
                "roleArn":"arn:aws:iam::1:role/r","filterPattern":"ERROR","distribution":"ByLogStream","creationTime":2000}]}"#,
            )
        } else {
            (
                200,
                r#"{"metricFilters":[{"filterName":"errors","filterPattern":"ERROR","creationTime":1000,
                "metricTransformations":[{"metricName":"Errors","metricNamespace":"App","metricValue":"1","defaultValue":0.0,"unit":"Count",
                "dimensions":{"Host":"$host"}}]}]}"#,
            )
        }
    });
    let metric = logs.list_metric_filters("g").await.unwrap();
    assert_eq!(metric[0].name, "errors");
    assert_eq!(metric[0].metric_namespace, "App");
    assert_eq!(metric[0].metric_value, "1");
    assert_eq!(metric[0].default_value.as_deref(), Some("0"));
    assert_eq!(metric[0].unit, "Count");
    assert_eq!(metric[0].dimensions, "Host=$host");
    assert_eq!(metric[0].created.unwrap().timestamp(), 1);
    assert!(seen.lock().unwrap()[0].contains("DescribeMetricFilters"));

    let (logs, _) = client(|_| {
        (
            200,
            r#"{"subscriptionFilters":[{"filterName":"to-kinesis","destinationArn":"arn:d","roleArn":"arn:r","filterPattern":"ERROR","distribution":"ByLogStream","creationTime":2000}]}"#,
        )
    });
    let subscription = logs.list_subscription_filters("g").await.unwrap();
    assert_eq!(subscription[0].destination_arn, "arn:d");
    assert_eq!(subscription[0].distribution, "ByLogStream");
    assert_eq!(subscription[0].created.unwrap().timestamp(), 2);
}
