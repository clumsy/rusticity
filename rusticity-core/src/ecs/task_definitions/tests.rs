use super::*;
use crate::config::AwsConfig;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const WEB_1: &str = "arn:aws:ecs:us-east-1:123456789012:task-definition/web:1";
const WEB_10: &str = "arn:aws:ecs:us-east-1:123456789012:task-definition/web:10";
const WEB_2: &str = "arn:aws:ecs:us-east-1:123456789012:task-definition/web:2";
const API_3: &str = "arn:aws:ecs:us-east-1:123456789012:task-definition/api:3";

const DESCRIBED: &str = r#"{"taskDefinition":{
 "taskDefinitionArn":"arn:aws:ecs:us-east-1:123456789012:task-definition/web:10",
 "family":"web","revision":10,"status":"ACTIVE","networkMode":"awsvpc",
 "compatibilities":["EC2","FARGATE"],"requiresCompatibilities":["FARGATE"],
 "cpu":"512","memory":"1024",
 "runtimePlatform":{"cpuArchitecture":"ARM64","operatingSystemFamily":"LINUX"},
 "taskRoleArn":"arn:aws:iam::123456789012:role/task",
 "executionRoleArn":"arn:aws:iam::123456789012:role/exec",
 "registeredAt":1700000000,
 "containerDefinitions":[{"name":"app","image":"123456789012.dkr.ecr.us-east-1.amazonaws.com/web:latest",
  "cpu":256,"memory":512,"essential":true,
  "portMappings":[{"containerPort":80,"hostPort":8080,"protocol":"tcp"},{"containerPort":443}],
  "environment":[{"name":"STAGE","value":"hunter2-value"},{"name":"MODE","value":"x"}],
  "secrets":[{"name":"DB","valueFrom":"arn:aws:secretsmanager:us-east-1:123456789012:secret:db"}],
  "logConfiguration":{"logDriver":"awslogs","options":{"awslogs-group":"/ecs/web"}}}]},
 "tags":[{"key":"b","value":"2"},{"key":"a","value":"1"}]}"#;

type Respond = fn(&str, &str) -> (u16, &'static str);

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
        log.lock().unwrap().push(format!("{operation} {body}"));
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-1", "123456789012");
    (EcsClient::new(config), seen)
}

fn answer(operation: &str, body: &str) -> (u16, &'static str) {
    match operation {
        "ListTaskDefinitions" if body.contains("t2") => (
            200,
            r#"{"taskDefinitionArns":["arn:aws:ecs:us-east-1:123456789012:task-definition/web:10",
            "arn:aws:ecs:us-east-1:123456789012:task-definition/web:2"]}"#,
        ),
        "ListTaskDefinitions" => (
            200,
            r#"{"taskDefinitionArns":["arn:aws:ecs:us-east-1:123456789012:task-definition/web:1",
            "arn:aws:ecs:us-east-1:123456789012:task-definition/api:3"],"nextToken":"t2"}"#,
        ),
        "DescribeTaskDefinition" => (200, DESCRIBED),
        _ => (
            400,
            r#"{"__type":"InvalidParameterException","message":"unexpected"}"#,
        ),
    }
}

#[test]
fn revisions_group_by_family_newest_first_with_ten_after_two() {
    let arns: Vec<String> = [WEB_1, API_3, WEB_10, WEB_2, "garbage"]
        .map(String::from)
        .into();
    let families = group(&arns);
    let names: Vec<_> = families.iter().map(|f| f.family.as_str()).collect();
    assert_eq!(names, ["api", "web"]);
    let web = &families[1];
    assert_eq!(web.latest_revision, 10);
    assert_eq!(web.latest_arn, WEB_10);
    let revisions: Vec<_> = web.revisions.iter().map(|r| r.revision).collect();
    assert_eq!(revisions, [10, 2, 1]);
}

#[test]
fn an_arn_names_its_family_and_revision() {
    assert_eq!(parse_arn(WEB_10), Some(("web", 10)));
    assert_eq!(parse_arn("arn:aws:ecs:r:1:cluster/web"), None);
}

#[tokio::test]
async fn every_page_of_active_revisions_reads_into_families() {
    let (ecs, seen) = client(answer);
    let families = ecs.list_task_definitions().await.unwrap();
    assert_eq!(families.len(), 2);
    assert_eq!(families[1].revisions.len(), 3);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "two pages, nothing described per row");
    assert!(seen[0].contains(r#""status":"ACTIVE""#), "{}", seen[0]);
}

#[tokio::test]
async fn a_family_page_describes_its_latest_revision_with_tags_and_no_values() {
    let (ecs, seen) = client(answer);
    let families = group(&[WEB_1, WEB_10].map(String::from));
    let d = ecs.task_definition_details(&families[0]).await.unwrap();
    let sent = seen.lock().unwrap()[0].clone();
    assert!(sent.contains(WEB_10) && sent.contains("TAGS"), "{sent}");
    assert_eq!(d.status, "ACTIVE");
    assert_eq!(d.compatibilities, ["EC2", "FARGATE"]);
    assert_eq!(d.launch_types, ["FARGATE"]);
    assert_eq!((d.cpu.as_str(), d.memory.as_str()), ("512", "1024"));
    assert_eq!(
        (d.operating_system.as_str(), d.architecture.as_str()),
        ("LINUX", "ARM64")
    );
    assert!(d.created.starts_with("2023-11-14"), "{}", d.created);
    assert_eq!(d.tags[0], ("a".into(), "1".into()));
    let app = &d.containers[0];
    assert_eq!(app.ports, ["80:8080/tcp", "443"]);
    assert_eq!(app.environment, ["STAGE", "MODE"]);
    assert_eq!(
        app.secrets,
        ["arn:aws:secretsmanager:us-east-1:123456789012:secret:db"]
    );
    assert_eq!(
        (app.log_driver.as_str(), app.log_group.as_str()),
        ("awslogs", "/ecs/web")
    );
    assert!(!format!("{d:?}").contains("hunter2"), "a value was kept");
}

#[tokio::test]
async fn a_failed_list_fails_with_the_call() {
    let (ecs, _) = client(|_, _| (400, r#"{"__type":"AccessDeniedException","message":"no"}"#));
    let error = ecs.list_task_definitions().await.unwrap_err();
    assert!(
        format!("{error:#}").contains("ListTaskDefinitions"),
        "{error:#}"
    );
}

#[tokio::test]
async fn references_are_roles_images_logs_and_secrets_by_arn() {
    let (ecs, seen) = client(answer);
    let arns = ecs.task_definition_references("web").await.unwrap();
    assert_eq!(
        arns,
        [
            "arn:aws:iam::123456789012:role/task",
            "arn:aws:iam::123456789012:role/exec",
            "arn:aws:ecr:us-east-1:123456789012:repository/web",
            "arn:aws:logs:us-east-1:123456789012:log-group:/ecs/web",
            "arn:aws:secretsmanager:us-east-1:123456789012:secret:db",
        ]
    );
    let seen = seen.lock().unwrap();
    assert!(
        seen.iter().all(|c| c.contains("DescribeTaskDefinition")),
        "{seen:?}"
    );
}
