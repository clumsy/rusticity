use crate::config::AwsConfig;
use crate::EcsClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const DENIED: &str = r#"{"__type":"AccessDeniedException","message":"User is not authorized to perform: ecs:DescribeClusters"}"#;

/// Two pages of ARNs.
const PAGE_1: &str =
    r#"{"clusterArns":["arn:aws:ecs:us-east-1:123456789012:cluster/web"],"nextToken":"t2"}"#;
const PAGE_2: &str = r#"{"clusterArns":["arn:aws:ecs:us-east-1:123456789012:cluster/batch",
 "arn:aws:ecs:us-east-1:123456789012:cluster/gone"]}"#;

/// All three in one call: `gone` was deleted between the two reads.
const DESCRIBED: &str = r#"{"clusters":[{"clusterName":"web",
 "clusterArn":"arn:aws:ecs:us-east-1:123456789012:cluster/web","status":"ACTIVE",
 "activeServicesCount":3,"runningTasksCount":8,"pendingTasksCount":1,
 "registeredContainerInstancesCount":2,
 "settings":[{"name":"containerInsights","value":"enhanced"}],
 "defaultCapacityProviderStrategy":[{"capacityProvider":"FARGATE","weight":1,"base":0},
  {"capacityProvider":"FARGATE_SPOT","weight":4}]},
 {"clusterName":"batch",
 "clusterArn":"arn:aws:ecs:us-east-1:123456789012:cluster/batch","status":"PROVISIONING",
 "activeServicesCount":0,"runningTasksCount":0,"pendingTasksCount":0,
 "registeredContainerInstancesCount":0}],
 "failures":[{"arn":"arn:aws:ecs:us-east-1:123456789012:cluster/gone","reason":"MISSING"}]}"#;

type Respond = fn(&str, &str) -> (u16, &'static str);

/// A client in us-east-1 that answers each ECS request with
/// `respond(operation, body)`; it records each method and operation.
fn client(respond: Respond) -> (EcsClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock()
            .unwrap()
            .push(format!("{} {operation} {body}", request.method()));
        let (status, answer) = respond(&operation, &body);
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
    let client = EcsClient::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-1",
        "123456789012",
    ));
    (client, seen)
}

fn answer(operation: &str, body: &str) -> (u16, &'static str) {
    match operation {
        "ListClusters" if body.contains("t2") => (200, PAGE_2),
        "ListClusters" => (200, PAGE_1),
        "DescribeClusters" => (200, DESCRIBED),
        _ => (
            400,
            r#"{"__type":"InvalidParameterException","message":"unexpected"}"#,
        ),
    }
}

#[tokio::test]
async fn every_page_of_clusters_reads_with_its_settings() {
    let (ecs, seen) = client(answer);
    let clusters = ecs.list_clusters().await.unwrap();
    let names: Vec<_> = clusters.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["batch", "web"], "by name, without the deleted one");

    let web = &clusters[1];
    assert_eq!(
        *web,
        crate::ecs::EcsCluster {
            name: "web".into(),
            arn: "arn:aws:ecs:us-east-1:123456789012:cluster/web".into(),
            status: "ACTIVE".into(),
            active_services: 3,
            running_tasks: 8,
            pending_tasks: 1,
            container_instances: 2,
            container_insights: "enhanced".into(),
            capacity_providers: vec!["FARGATE".into(), "FARGATE_SPOT".into()],
        }
    );
    // A setting or strategy the API did not return stays unread.
    let batch = &clusters[0];
    assert_eq!(batch.status, "PROVISIONING");
    assert_eq!(batch.container_insights, "");
    assert!(batch.capacity_providers.is_empty());

    // Only reads, each describe with the settings.
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().all(|r| r.starts_with("POST ")), "{seen:?}");
    let operations: Vec<_> = seen
        .iter()
        .map(|r| r.split(' ').nth(1).unwrap_or_default())
        .collect();
    assert_eq!(
        operations,
        ["ListClusters", "ListClusters", "DescribeClusters"],
        "{seen:?}"
    );
    assert_eq!(seen[2].matches("cluster/").count(), 3, "one call for all");
    assert!(
        seen.iter()
            .filter(|r| r.contains("DescribeClusters"))
            .all(|r| r.contains("SETTINGS")),
        "{seen:?}"
    );
}

#[tokio::test]
async fn more_than_a_hundred_clusters_are_described_a_hundred_at_a_time() {
    fn many(operation: &str, _: &str) -> (u16, &'static str) {
        static PAGE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let page = PAGE.get_or_init(|| {
            let arns: Vec<String> = (0..150)
                .map(|i| format!("\"arn:aws:ecs:us-east-1:123456789012:cluster/c{i:03}\""))
                .collect();
            format!(r#"{{"clusterArns":[{}]}}"#, arns.join(","))
        });
        match operation {
            "ListClusters" => (200, page.as_str()),
            _ => (200, r#"{"clusters":[],"failures":[]}"#),
        }
    }
    let (ecs, seen) = client(many);
    ecs.list_clusters().await.unwrap();
    let seen = seen.lock().unwrap().clone();
    let batches: Vec<usize> = seen
        .iter()
        .filter(|r| r.contains("DescribeClusters"))
        .map(|r| r.matches("cluster/c").count())
        .collect();
    assert_eq!(batches, [100, 50], "{seen:?}");
}

#[tokio::test]
async fn a_denied_describe_fails_the_list() {
    let (ecs, _) = client(|operation, body| match operation {
        "DescribeClusters" => (400, DENIED),
        _ => answer(operation, body),
    });
    let error = ecs.list_clusters().await.unwrap_err().to_string();
    assert!(error.contains("not authorized"), "{error}");
}
