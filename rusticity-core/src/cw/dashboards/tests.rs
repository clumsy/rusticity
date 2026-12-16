//! CloudWatch dashboard reads against a canned CloudWatch (RPC v2 CBOR,
//! written here as JSON).
use super::{widgets, Dashboard, DashboardsClient, Widget};
use crate::config::AwsConfig;
use crate::test_cbor::{cbor, ts};
use aws_smithy_http_client::test_util::infallible_client_fn;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

const ARN: &str = "arn:aws:cloudwatch::123456789012:dashboard/web";

const BODY: &str = r#"{"periodOverride":"auto","widgets":[
 {"type":"metric","properties":{"title":"CPU","region":"us-east-2","annotations":{"alarms":["arn:aws:cloudwatch:us-east-2:123456789012:alarm:hot"]},
  "metrics":[["AWS/EC2","CPUUtilization","InstanceId","i-1"],[".","NetworkIn",".","."],[{"expression":"m1*2","label":"x"}],["AWS/EC2","CPUUtilization","InstanceId","i-2"]]}},
 {"type":"log","properties":{"region":"us-east-2","title":"Errors","query":"SOURCE '/aws/lambda/a' | SOURCE \"/aws/lambda/b\" | fields @message"}},
 {"type":"alarm","properties":{"title":"Alarms","alarms":["arn:aws:cloudwatch:us-east-2:123456789012:alarm:cold"]}},
 {"type":"text","x":0,"properties":{"markdown":"hi"}}]}"#;

fn client(respond: fn(&str, &[u8]) -> (u16, Value)) -> (DashboardsClient, Arc<Mutex<Vec<String>>>) {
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
        log.lock().unwrap().push(operation.clone());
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
    (DashboardsClient::new(config), seen)
}

fn web() -> Dashboard {
    Dashboard {
        name: "web".into(),
        arn: ARN.into(),
        last_modified: "2024-01-01 00:00:00 (UTC)".into(),
        size: Some(512),
    }
}

fn answer(operation: &str, body: &[u8]) -> (u16, Value) {
    let has = |text: &str| body.windows(text.len()).any(|w| w == text.as_bytes());
    match operation {
        "ListDashboards" if has("p2") => (
            200,
            json!({"DashboardEntries": [{"DashboardName": "api",
                "DashboardArn": "arn:aws:cloudwatch::123456789012:dashboard/api"}]}),
        ),
        "ListDashboards" => (
            200,
            json!({"DashboardEntries": [{"DashboardName": "web", "DashboardArn": ARN,
                "LastModified": ts(1_704_067_200), "Size": 512}], "NextToken": "p2"}),
        ),
        "GetDashboard" => (
            200,
            json!({"DashboardName": "web", "DashboardArn": ARN, "DashboardBody": BODY}),
        ),
        _ => (
            400,
            json!({"__type": "com.amazonaws.cloudwatch#AccessDenied", "Message": "denied"}),
        ),
    }
}

#[tokio::test]
async fn the_list_reads_every_page_by_name() {
    let (client, seen) = client(answer);
    let rows = client.list_dashboards().await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 2);
    assert_eq!(rows[0].name, "api");
    assert_eq!(rows[0].size, None);
    assert_eq!(rows[1], web());
}

#[tokio::test]
async fn a_page_reads_the_body_as_widgets() {
    let (client, _) = client(answer);
    let d = client.dashboard_details(&web()).await.unwrap();
    assert_eq!(d.dashboard, web());
    assert_eq!(d.default_region, "us-east-2");
    assert_eq!(d.period_override, "auto");
    let widgets = d.widgets.unwrap();
    assert_eq!(widgets.len(), 4);
    assert_eq!(widgets[0].metrics, ["CPUUtilization", "NetworkIn", "m1*2"]);
    assert_eq!(widgets[0].alarms.len(), 1);
    assert_eq!(widgets[1].log_groups, ["/aws/lambda/a", "/aws/lambda/b"]);
    assert_eq!(
        widgets[2].alarms[0],
        "arn:aws:cloudwatch:us-east-2:123456789012:alarm:cold"
    );
    assert_eq!(
        widgets[3],
        Widget {
            kind: "text".into(),
            ..Default::default()
        }
    );
    assert_eq!(widgets[3].shows(), "");
}

#[tokio::test]
async fn a_failed_read_or_an_empty_body_fails_the_page() {
    let denied = |_: &str, _: &[u8]| {
        (
            400,
            json!({"__type": "com.amazonaws.cloudwatch#X", "Message": "no"}),
        )
    };
    let (failing, _) = client(denied);
    assert!(failing.dashboard_details(&web()).await.is_err());
    assert!(failing.list_dashboards().await.is_err());
    let (empty, _) = client(|_, _| (200, json!({"DashboardName": "web"})));
    let e = empty.dashboard_details(&web()).await.unwrap_err();
    assert!(e.to_string().contains("not found"), "{e}");
}

#[test]
fn a_body_that_is_not_json_is_an_error_not_no_widgets() {
    assert!(widgets("not json").unwrap_err().contains("not valid JSON"));
    assert!(widgets("[]").is_err());
    assert_eq!(widgets("{}").unwrap(), vec![]);
}

#[tokio::test]
async fn references_are_the_alarms_and_log_groups_the_widgets_show() {
    let (client, seen) = client(answer);
    let arns = client.references("web").await.unwrap();
    assert_eq!(
        arns,
        [
            "arn:aws:cloudwatch:us-east-2:123456789012:alarm:hot",
            "arn:aws:logs:us-east-2:123456789012:log-group:/aws/lambda/a",
            "arn:aws:logs:us-east-2:123456789012:log-group:/aws/lambda/b",
            "arn:aws:cloudwatch:us-east-2:123456789012:alarm:cold",
        ]
    );
    assert_eq!(
        *seen.lock().unwrap(),
        ["GetDashboard"],
        "only the body is read"
    );
}
