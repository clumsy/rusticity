//! CloudWatch metric reads against a canned CloudWatch (RPC v2 CBOR,
//! written here as JSON).
use super::{Metric, MetricsClient, Point, PAGES, PERIOD, WINDOW};
use crate::config::AwsConfig;
use crate::test_cbor::{cbor, ts};
use aws_smithy_http_client::test_util::infallible_client_fn;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

type Respond = fn(&str, &[u8]) -> (u16, Value);
/// Each call: its operation and request body.
type Calls = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

fn client(respond: Respond) -> (MetricsClient, Calls) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let uri = request.uri().to_string();
        let operation = uri
            .rsplit("/operation/")
            .next()
            .unwrap_or_default()
            .to_string();
        let body = request.body().bytes().unwrap_or_default().to_vec();
        log.lock().unwrap().push((operation.clone(), body.clone()));
        let (status, reply) = respond(&operation, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/cbor")
            .header("smithy-protocol", "rpc-v2-cbor")
            .body(cbor(reply))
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
    (MetricsClient::new(config), seen)
}

fn has(body: &[u8], text: &str) -> bool {
    body.windows(text.len()).any(|w| w == text.as_bytes())
}

fn answer(operation: &str, body: &[u8]) -> (u16, Value) {
    match operation {
        "ListMetrics" if has(body, "p2") => (
            200,
            json!({"Metrics": [{"Namespace": "AWS/EC2", "MetricName": "CPUUtilization",
                "Dimensions": [{"Name": "InstanceId", "Value": "i-1"}]}]}),
        ),
        "ListMetrics" => (
            200,
            json!({"Metrics": [
                {"Namespace": "AWS/Lambda", "MetricName": "Errors",
                 "Dimensions": [{"Name": "FunctionName", "Value": "web"}]},
                {"Namespace": "AWS/EC2", "MetricName": "CPUUtilization", "Dimensions": []}],
                "NextToken": "p2"}),
        ),
        "GetMetricStatistics" => (
            200,
            json!({"Label": "CPUUtilization", "Datapoints": [
                {"Timestamp": ts(1_700_000_600), "Average": 2.0, "Minimum": 1.0, "Maximum": 3.0,
                 "Sum": 4.0, "SampleCount": 2.0, "Unit": "Percent"},
                {"Timestamp": ts(1_700_000_300), "Average": 5.0, "Unit": "Percent"}]}),
        ),
        other => (
            400,
            json!({"__type": "AccessDenied", "message": format!("not allowed: {other}")}),
        ),
    }
}

#[tokio::test]
async fn metrics_are_every_page_by_namespace_name_and_dimensions() {
    let (client, seen) = client(answer);
    let read = client.list_metrics().await.unwrap();
    assert!(read.complete);
    let ids: Vec<&str> = read.rows.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "AWS/EC2|CPUUtilization|",
            "AWS/EC2|CPUUtilization|InstanceId=i-1",
            "AWS/Lambda|Errors|FunctionName=web",
        ]
    );
    assert_eq!(read.rows[2].dimension_text(), "FunctionName: web");
    let seen = seen.lock().unwrap();
    assert!(seen.iter().all(|(op, _)| op == "ListMetrics"), "read-only");
    assert_eq!(seen.len(), 2);
}

#[tokio::test]
async fn a_list_with_pages_left_at_its_bound_says_it_is_not_all() {
    fn endless(operation: &str, body: &[u8]) -> (u16, Value) {
        match operation {
            "ListMetrics" => {
                static PAGE: std::sync::atomic::AtomicUsize =
                    std::sync::atomic::AtomicUsize::new(0);
                let page = PAGE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                (
                    200,
                    json!({"Metrics": [{"Namespace": "N", "MetricName": format!("m{page}")}],
                        "NextToken": format!("t{page}")}),
                )
            }
            other => answer(other, body),
        }
    }
    let (client, seen) = client(endless);
    let read = client.list_metrics().await.unwrap();
    assert!(!read.complete);
    assert_eq!(read.rows.len(), PAGES);
    assert_eq!(seen.lock().unwrap().len(), PAGES);
}

#[tokio::test]
async fn a_page_reads_every_statistic_of_the_last_three_hours_oldest_first() {
    let (client, seen) = client(answer);
    let metric = Metric::new(
        "AWS/EC2",
        "CPUUtilization",
        vec![("InstanceId".into(), "i-1".into())],
    );
    let now = 1_700_003_600;
    let detail = client.metric_details(&metric, now).await.unwrap();
    assert_eq!(detail.metric, metric);
    let points = detail.points.unwrap();
    assert_eq!(
        points,
        [
            Point {
                time: 1_700_000_300,
                average: Some(5.0),
                unit: "Percent".into(),
                ..Default::default()
            },
            Point {
                time: 1_700_000_600,
                average: Some(2.0),
                minimum: Some(1.0),
                maximum: Some(3.0),
                sum: Some(4.0),
                samples: Some(2.0),
                unit: "Percent".into(),
            },
        ]
    );
    let seen = seen.lock().unwrap();
    let (operation, body) = &seen[0];
    assert_eq!(operation, "GetMetricStatistics");
    for part in [
        "AWS/EC2",
        "CPUUtilization",
        "InstanceId",
        "i-1",
        "SampleCount",
    ] {
        assert!(has(body, part), "{part}");
    }
    assert_eq!((PERIOD, WINDOW), (300, 3 * 3600));
}

#[tokio::test]
async fn a_denied_statistics_read_fails_only_its_section() {
    fn denied(operation: &str, body: &[u8]) -> (u16, Value) {
        match operation {
            "GetMetricStatistics" => (
                400,
                json!({"__type": "AccessDenied", "message": "not allowed: cloudwatch:GetMetricStatistics"}),
            ),
            other => answer(other, body),
        }
    }
    let (client, _) = client(denied);
    let metric = Metric::new("AWS/EC2", "CPUUtilization", vec![]);
    let detail = client.metric_details(&metric, 1_700_003_600).await.unwrap();
    let error = detail.points.unwrap_err();
    assert!(
        error.starts_with("CloudWatch GetMetricStatistics"),
        "{error}"
    );
}
