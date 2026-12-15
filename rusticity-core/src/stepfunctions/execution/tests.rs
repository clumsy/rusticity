use crate::stepfunctions::tests::mock;
use serde_json::{json, Value};

const SM: &str = "arn:aws:states:us-east-1:123456789012:stateMachine:orders";
const EXEC: &str = "arn:aws:states:us-east-1:123456789012:execution:orders:run-1";

fn describe() -> Value {
    json!({
        "executionArn": EXEC, "stateMachineArn": SM, "name": "run-1", "status": "FAILED",
        "startDate": 1_700_000_000, "stopDate": 1_700_000_010,
        "input": "{\"a\":1}", "inputDetails": {"included": true},
        "output": "{\"b\":2}", "outputDetails": {"included": true},
        "error": "States.TaskFailed", "cause": "boom", "mapRunArn": "arn:aws:states:us-east-1:123456789012:mapRun:orders/m:1",
        "redriveCount": 1, "redriveStatus": "REDRIVABLE", "redriveDate": 1_700_000_020,
        "stateMachineVersionArn": format!("{SM}:3")
    })
}

fn event(id: i64, previous: i64, at: f64, kind: &str, details: (&str, Value)) -> Value {
    json!({"id": id, "previousEventId": previous, "timestamp": at, "type": kind, details.0: details.1})
}

fn history(token: Option<&str>) -> Value {
    let lambda = r#"{"FunctionName":"charge:live","Payload":{"id":1}}"#;
    // Page 2 comes first in the list on purpose: events are ordered by ID.
    if token == Some("more") {
        return json!({"events": [
            event(5, 4, 1_700_000_002.0, "TaskSucceeded",
                ("taskSucceededEventDetails", json!({"resourceType": "lambda", "resource": "invoke"}))),
            event(6, 5, 1_700_000_002.0, "TaskStateExited",
                ("stateExitedEventDetails", json!({"name": "Charge"}))),
        ]});
    }
    json!({"nextToken": "more", "events": [
        event(1, 0, 1_700_000_000.0, "ExecutionStarted",
            ("executionStartedEventDetails", json!({"roleArn": "r"}))),
        event(2, 0, 1_700_000_000.5, "TaskStateEntered",
            ("stateEnteredEventDetails", json!({"name": "Charge"}))),
        event(3, 2, 1_700_000_001.5, "TaskScheduled",
            ("taskScheduledEventDetails", json!({"resourceType": "lambda", "resource": "invoke",
                "region": "us-east-1", "parameters": lambda}))),
        event(4, 3, 1_700_000_001.75, "TaskStarted",
            ("taskStartedEventDetails", json!({"resourceType": "lambda", "resource": "invoke"}))),
    ]})
}

fn service(target: &str, request: &Value) -> Value {
    match target {
        "DescribeExecution" => describe(),
        "GetExecutionHistory" => history(request["nextToken"].as_str()),
        other => panic!("unexpected call {other}"),
    }
}

#[tokio::test]
async fn an_execution_reads_its_details_and_every_page_of_events_in_order() {
    let (client, calls) = mock(service);
    let d = client.execution_detail(EXEC).await.unwrap();
    assert_eq!((d.status.as_str(), d.name.as_str()), ("FAILED", "run-1"));
    assert_eq!(d.start_date, "2023-11-14 22:13:20 (UTC)");
    assert_eq!(d.duration_millis, Some(10_000));
    assert_eq!(
        (d.input.as_str(), d.input_included),
        ("{\"a\":1}", Some(true))
    );
    assert_eq!(
        (d.redrive_count, d.redrive_status.as_str()),
        (Some(1), "REDRIVABLE")
    );
    assert_eq!(d.version_arn, format!("{SM}:3"));
    assert_eq!(
        (d.error.as_str(), d.cause.as_str()),
        ("States.TaskFailed", "boom")
    );
    let events = d.events.unwrap();
    assert_eq!(
        events.iter().map(|e| e.id).collect::<Vec<_>>(),
        [1, 2, 3, 4, 5, 6]
    );
    let row = |i: usize| {
        (
            events[i].kind.as_str(),
            events[i].step.as_str(),
            events[i].resource.as_str(),
        )
    };
    assert_eq!(row(0), ("ExecutionStarted", "", ""));
    assert_eq!(row(1), ("TaskStateEntered", "Charge", ""));
    // The call is named by what its parameters say; its later events follow it.
    assert_eq!(row(2), ("TaskScheduled", "Charge", "charge"));
    assert_eq!(row(3), ("TaskStarted", "Charge", "charge"));
    assert_eq!(row(4), ("TaskSucceeded", "Charge", "charge"));
    assert_eq!(row(5), ("TaskStateExited", "Charge", ""));
    assert_eq!(events[2].elapsed_millis, Some(1500));
    assert_eq!(events[2].timestamp, "2023-11-14 22:13:21 (UTC)");
    assert_eq!(
        d.functions,
        ["arn:aws:lambda:us-east-1:123456789012:function:charge"]
    );
    // Read-only: a describe and the pages of the history.
    let targets: Vec<_> = calls
        .lock()
        .unwrap()
        .iter()
        .map(|(t, _)| t.clone())
        .collect();
    assert_eq!(
        targets,
        [
            "DescribeExecution",
            "GetExecutionHistory",
            "GetExecutionHistory"
        ]
    );
}

#[tokio::test]
async fn events_that_fail_leave_the_details_and_say_why() {
    let (client, _) = mock(|target, request| match target {
        "GetExecutionHistory" => json!({"events": "not a list"}),
        _ => service(target, request),
    });
    let d = client.execution_detail(EXEC).await.unwrap();
    assert_eq!(d.status, "FAILED");
    assert!(d.events.unwrap_err().contains("GetExecutionHistory"));
}

#[tokio::test]
async fn an_execution_of_another_region_or_no_execution_arn_is_refused_before_any_call() {
    let (client, calls) = mock(service);
    for arn in [
        "arn:aws:states:eu-west-1:123456789012:execution:orders:run-1",
        SM,
        "arn:aws:states:us-east-1:123456789012:execution:orders",
    ] {
        assert!(client.execution_detail(arn).await.is_err(), "{arn}");
    }
    assert!(calls.lock().unwrap().is_empty());
}
