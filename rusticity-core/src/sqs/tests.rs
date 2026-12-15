use super::*;
use aws_smithy_http_client::test_util::infallible_client_fn;
use aws_smithy_types::body::SdkBody;
use std::sync::{Arc, Mutex};

const QUEUE: &str = "arn:aws:sqs:us-east-1:123456789012:orders-dlq";

fn config(
    http_client: impl Fn(http::Request<SdkBody>) -> http::Response<Vec<u8>> + Send + Sync + 'static,
) -> AwsConfig {
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(infallible_client_fn(http_client))
        .build();
    AwsConfig::from_sdk_config(sdk_config, "us-east-1", "123456789012")
}

fn body(request: &http::Request<SdkBody>) -> String {
    String::from_utf8(request.body().bytes().unwrap_or_default().to_vec()).unwrap()
}

#[tokio::test]
async fn move_tasks_are_read_for_the_queue_arn_and_a_failure_is_an_error() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let captured = seen.clone();
    let client = SqsClient::new(config(move |request| {
        captured.lock().unwrap().push(body(&request));
        http::Response::builder()
            .status(200)
            .header("content-type", "application/x-amz-json-1.0")
            .body(
                serde_json::json!({"Results": [{
                    "TaskHandle": "task-1",
                    "Status": "RUNNING",
                    "SourceArn": QUEUE,
                    "DestinationArn": "arn:aws:sqs:us-east-1:123456789012:orders",
                    "ApproximateNumberOfMessagesMoved": 25,
                    "ApproximateNumberOfMessagesToMove": 100,
                    "StartedTimestamp": 1_764_500_000_000_i64
                }, {
                    "TaskHandle": "task-0",
                    "Status": "COMPLETED",
                    "SourceArn": QUEUE,
                    "ApproximateNumberOfMessagesMoved": 3,
                    "StartedTimestamp": 1_764_400_000_000_i64
                }]})
                .to_string()
                .into_bytes(),
            )
            .unwrap()
    }));
    let tasks = client.list_message_move_tasks(QUEUE).await.unwrap();
    assert!(seen.lock().unwrap()[0].contains(&format!("\"SourceArn\":\"{QUEUE}\"")));
    assert_eq!(
        tasks[0],
        MessageMoveTask {
            task_handle: "task-1".into(),
            started: "2025-11-30 10:53:20 (UTC)".into(),
            status: "RUNNING".into(),
            percent: "25%".into(),
            destination: "arn:aws:sqs:us-east-1:123456789012:orders".into(),
            messages_moved: 25,
            messages_to_move: Some(100),
            failure_reason: String::new(),
        }
    );
    assert_eq!(tasks[1].percent, "", "no total to move: no percent");

    let denied = SqsClient::new(config(|_| {
        http::Response::builder()
            .status(400)
            .header("content-type", "application/x-amz-json-1.0")
            .body(br#"{"__type":"AccessDenied","message":"denied"}"#.to_vec())
            .unwrap()
    }));
    assert!(denied.list_message_move_tasks(QUEUE).await.is_err());
}

#[tokio::test]
async fn queue_subscriptions_read_every_page_in_the_chosen_region() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let captured = seen.clone();
    let client = SqsClient::new(config(move |request| {
        let body = body(&request);
        captured
            .lock()
            .unwrap()
            .push(format!("{} {body}", request.uri()));
        let member = |arn: &str, protocol: &str, endpoint: &str| {
            format!(
                "<member><SubscriptionArn>{arn}</SubscriptionArn><Protocol>{protocol}</Protocol>\
                 <Endpoint>{endpoint}</Endpoint><TopicArn>arn:aws:sns:eu-west-1:123456789012:orders</TopicArn></member>"
            )
        };
        let (rows, next) = if body.contains("NextToken=page2") {
            (member("arn:sub:a", "sqs", QUEUE), "")
        } else {
            (
                member("arn:sub:b", "sqs", QUEUE)
                    + &member(
                        "arn:sub:other",
                        "sqs",
                        "arn:aws:sqs:us-east-1:123456789012:other",
                    )
                    + &member("arn:sub:mail", "email", QUEUE),
                "<NextToken>page2</NextToken>",
            )
        };
        http::Response::builder()
            .status(200)
            .body(
                format!(
                    "<ListSubscriptionsResponse><ListSubscriptionsResult><Subscriptions>{rows}\
                     </Subscriptions>{next}</ListSubscriptionsResult></ListSubscriptionsResponse>"
                )
                .into_bytes(),
            )
            .unwrap()
    }));
    let rows = client
        .list_queue_subscriptions(QUEUE, "eu-west-1")
        .await
        .unwrap();
    let arns: Vec<_> = rows.iter().map(|r| r.subscription_arn.as_str()).collect();
    assert_eq!(arns, ["arn:sub:a", "arn:sub:b"], "this queue over sqs only");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert!(seen
        .iter()
        .all(|r| r.contains("sns.eu-west-1.amazonaws.com")));
}

#[tokio::test]
async fn a_queue_page_reads_only_the_attributes_of_its_queues() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let captured = seen.clone();
    let client = SqsClient::new(config(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = body(&request);
        captured.lock().unwrap().push(format!("{target} {body}"));
        let reply = if target == "AmazonSQS.ListQueues" {
            serde_json::json!({
                "QueueUrls": [
                    "https://sqs.us-east-1.amazonaws.com/123456789012/orders",
                    "https://sqs.us-east-1.amazonaws.com/123456789012/billing"
                ],
                "NextToken": "page2"
            })
        } else {
            serde_json::json!({"Attributes": {"Policy": "{\"Version\":\"2012-10-17\"}", "KmsDataKeyReusePeriodSeconds": "300"}})
        };
        http::Response::builder()
            .status(200)
            .header("content-type", "application/x-amz-json-1.0")
            .body(reply.to_string().into_bytes())
            .unwrap()
    }));
    let (queues, next) = client
        .list_queues_page("", 2, Some("page1".into()))
        .await
        .unwrap();
    let names: Vec<_> = queues.iter().map(|q| q.name.as_str()).collect();
    assert_eq!(names, ["billing", "orders"]);
    assert_eq!(next.as_deref(), Some("page2"));
    assert_eq!(queues[0].policy, r#"{"Version":"2012-10-17"}"#);
    assert_eq!(queues[0].kms_data_key_reuse_period, "300");
    let seen = seen.lock().unwrap();
    assert!(seen[0].starts_with("AmazonSQS.ListQueues"));
    assert!(seen[0].contains("\"MaxResults\":2") && seen[0].contains("\"NextToken\":\"page1\""));
    assert_eq!(
        seen.len(),
        3,
        "one ListQueues and one GetQueueAttributes per queue"
    );
}
