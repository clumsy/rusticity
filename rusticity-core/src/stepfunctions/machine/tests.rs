use crate::stepfunctions::tests::mock;
use serde_json::json;

const ARN: &str = "arn:aws:states:us-east-1:123456789012:stateMachine:orders";

#[tokio::test]
async fn the_details_pane_reads_one_describe_state_machine() {
    let (client, calls) = mock(|target, _| {
        assert_eq!(target, "DescribeStateMachine");
        json!({
            "stateMachineArn": ARN, "name": "orders", "status": "ACTIVE", "type": "STANDARD",
            "definition": "{\"StartAt\":\"A\"}", "roleArn": "arn:aws:iam::123456789012:role/sfn",
            "creationDate": 1_700_000_000, "description": "Takes orders", "revisionId": "rev-1",
            "tracingConfiguration": {"enabled": true},
            "loggingConfiguration": {"level": "ERROR", "includeExecutionData": true,
                "destinations": [{"cloudWatchLogsLogGroup":
                    {"logGroupArn": "arn:aws:logs:us-east-1:123456789012:log-group:/sfn/orders:*"}}]},
            "encryptionConfiguration": {"type": "CUSTOMER_MANAGED_KMS_KEY",
                "kmsKeyId": "arn:aws:kms:us-east-1:123456789012:key/k"}
        })
    });
    let d = client.state_machine_detail(ARN).await.unwrap();
    assert_eq!(d.status, "ACTIVE");
    assert_eq!(d.machine_type, "STANDARD");
    assert_eq!(d.creation_date, "2023-11-14 22:13:20 (UTC)");
    assert_eq!(d.tracing, Some(true));
    assert_eq!(d.log_level, "ERROR");
    assert_eq!(d.include_execution_data, Some(true));
    assert_eq!(
        d.log_groups,
        ["arn:aws:logs:us-east-1:123456789012:log-group:/sfn/orders:*"]
    );
    assert_eq!(d.encryption_type, "CUSTOMER_MANAGED_KMS_KEY");
    assert_eq!(d.kms_key, "arn:aws:kms:us-east-1:123456789012:key/k");
    assert_eq!(d.revision_id, "rev-1");
    assert_eq!(d.definition, r#"{"StartAt":"A"}"#);
    assert_eq!(d.description, "Takes orders");
    assert_eq!(calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_machine_without_logging_or_tracing_reads_as_not_returned() {
    let (client, _) = mock(|_, _| {
        json!({"stateMachineArn": ARN, "name": "orders", "type": "EXPRESS", "definition": "{}",
            "roleArn": "r", "creationDate": 1_700_000_000})
    });
    let d = client.state_machine_detail(ARN).await.unwrap();
    assert_eq!((d.tracing, d.include_execution_data), (None, None));
    assert!(d.log_level.is_empty() && d.log_groups.is_empty() && d.kms_key.is_empty());
}

#[tokio::test]
async fn another_region_or_a_qualified_arn_is_refused_before_any_call() {
    let (client, calls) = mock(|_, _| json!({}));
    assert!(client
        .state_machine_detail("arn:aws:states:eu-west-1:123456789012:stateMachine:orders")
        .await
        .is_err());
    assert!(client
        .state_machine_detail(&format!("{ARN}:1"))
        .await
        .is_err());
    assert!(calls.lock().unwrap().is_empty());
}
