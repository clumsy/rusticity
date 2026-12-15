//! Related resources of a Step Functions state machine (its role, logs, key
//! and what its definition calls) and of an execution (its machine and the
//! functions its events called).
use super::*;

const MACHINE: &str = "arn:aws:states:us-east-1:123456789012:stateMachine:orders";
const EXECUTION: &str = "arn:aws:states:us-east-1:123456789012:execution:orders:run-1";

type Respond = fn(&str, &str) -> (u16, String);

async fn discover_with(
    source: &str,
    respond: Respond,
) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(target.clone());
        let (status, answer) = respond(&target, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.0")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(source).unwrap();
    let (tx, mut rx) = mpsc::channel(32);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

const DEFINITION: &str = r#"{"StartAt":"A","States":{
"A":{"Type":"Task","Resource":"arn:aws:states:::lambda:invoke","Parameters":{"FunctionName":"charge:live"},"Next":"B"},
"B":{"Type":"Task","Resource":"arn:aws:states:::sns:publish","Parameters":{"TopicArn":"arn:aws:sns:us-east-1:123456789012:alerts"},"Next":"C"},
"C":{"Type":"Task","Resource":"arn:aws:states:::states:startExecution.sync:2","Parameters":{"StateMachineArn":"arn:aws:states:us-east-1:123456789012:stateMachine:child"},"End":true}}}"#;

fn answer(target: &str, _body: &str) -> (u16, String) {
    match target {
        "AWSStepFunctions.DescribeStateMachine" => (
            200,
            serde_json::json!({
                "stateMachineArn": MACHINE, "name": "orders", "type": "STANDARD",
                "creationDate": 1_700_000_000, "roleArn": "arn:aws:iam::123456789012:role/sfn",
                "definition": DEFINITION,
                "loggingConfiguration": {"level": "ALL", "includeExecutionData": false,
                    "destinations": [{"cloudWatchLogsLogGroup": {
                        "logGroupArn": "arn:aws:logs:us-east-1:123456789012:log-group:/sfn/orders:*"}}]},
                "encryptionConfiguration": {"type": "CUSTOMER_MANAGED_KMS_KEY",
                    "kmsKeyId": "1234abcd-12ab-34cd-56ef-1234567890ab"}
            })
            .to_string(),
        ),
        "AWSStepFunctions.DescribeExecution" => (
            200,
            format!(
                r#"{{"executionArn":"{EXECUTION}","stateMachineArn":"{MACHINE}","name":"run-1","status":"SUCCEEDED","startDate":1700000000}}"#
            ),
        ),
        "AWSStepFunctions.GetExecutionHistory" => (
            200,
            r#"{"events":[
{"id":1,"previousEventId":0,"timestamp":1700000000,"type":"ExecutionStarted","executionStartedEventDetails":{}},
{"id":2,"previousEventId":0,"timestamp":1700000001,"type":"TaskStateEntered","stateEnteredEventDetails":{"name":"A"}},
{"id":3,"previousEventId":2,"timestamp":1700000002,"type":"TaskScheduled","taskScheduledEventDetails":{"resourceType":"lambda","resource":"invoke","region":"us-east-1","parameters":"{\"FunctionName\":\"charge:live\"}"}},
{"id":4,"previousEventId":3,"timestamp":1700000003,"type":"LambdaFunctionScheduled","lambdaFunctionScheduledEventDetails":{"resource":"arn:aws:lambda:us-east-1:123456789012:function:notify"}}
]}"#
            .into(),
        ),
        _ => (
            400,
            r#"{"__type":"AccessDeniedException","message":"not authorized"}"#.into(),
        ),
    }
}

#[test]
fn state_machines_and_executions_have_related_resources() {
    assert!(supported(ResourceKind::StateMachine));
    assert!(supported(ResourceKind::Execution));
}

#[tokio::test]
async fn a_machine_names_its_role_logs_key_and_what_its_tasks_call_once_each() {
    let (resources, warnings, seen) = discover_with(MACHINE, answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Role, "sfn"),
            (ResourceKind::LogGroup, "/sfn/orders"),
            (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
            (ResourceKind::Function, "charge"),
            (ResourceKind::Topic, "alerts"),
            (ResourceKind::StateMachine, "child"),
        ]
    );
    // Read-only, and one read: the definition is text, never run.
    assert_eq!(seen, ["AWSStepFunctions.DescribeStateMachine"]);
}

#[tokio::test]
async fn an_execution_names_its_machine_and_the_functions_its_events_called() {
    let (resources, warnings, seen) = discover_with(EXECUTION, answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::StateMachine, "orders"),
            (ResourceKind::Function, "charge"),
            (ResourceKind::Function, "notify"),
        ]
    );
    assert!(
        seen.iter()
            .all(|t| t.starts_with("AWSStepFunctions.Describe")
                || t == "AWSStepFunctions.GetExecutionHistory"),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn an_execution_whose_history_cannot_be_read_is_a_partial_answer() {
    let (resources, _, _) = discover_with(EXECUTION, |target, body| match target {
        "AWSStepFunctions.GetExecutionHistory" => (
            400,
            r#"{"__type":"AccessDeniedException","message":"not authorized"}"#.into(),
        ),
        _ => answer(target, body),
    })
    .await;
    assert_eq!(resources.len(), 1, "{resources:?}");
    assert_eq!(resources[0].kind, ResourceKind::StateMachine);
}

#[tokio::test]
async fn an_unreadable_machine_fails_the_search() {
    let (resources, warnings, _) = discover_with(MACHINE, |_, _| {
        (
            400,
            r#"{"__type":"AccessDeniedException","message":"not authorized"}"#.into(),
        )
    })
    .await;
    assert!(resources.is_empty(), "{resources:?}");
    assert!(
        warnings.iter().any(|w| w.contains("DescribeStateMachine")),
        "{warnings:?}"
    );
}
