use crate::stepfunctions::tests::mock;
use serde_json::json;

const ARN: &str = "arn:aws:states:us-east-1:123456789012:stateMachine:orders";

#[tokio::test]
async fn the_details_pane_reads_one_describe_state_machine() {
    let (client, calls) = mock(|target, _| {
        if target != "DescribeStateMachine" {
            return empty(target);
        }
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
    assert_eq!(
        d.tags.unwrap(),
        [
            ("env".to_string(), "prod".to_string()),
            ("team".to_string(), "pay".to_string())
        ]
    );
    assert_eq!(calls.lock().unwrap().len(), 4);
}

/// What the service answers a list of nothing.
fn empty(target: &str) -> serde_json::Value {
    match target {
        "ListStateMachineAliases" => json!({"stateMachineAliases": []}),
        "ListStateMachineVersions" => json!({"stateMachineVersions": []}),
        "ListTagsForResource" => {
            json!({"tags": [{"key": "team", "value": "pay"}, {"key": "env", "value": "prod"}]})
        }
        other => panic!("unexpected call {other}"),
    }
}

#[tokio::test]
async fn a_machine_without_logging_or_tracing_reads_as_not_returned() {
    let (client, _) = mock(|target, _| match target {
        "DescribeStateMachine" => json!({"stateMachineArn": ARN, "name": "orders",
            "type": "EXPRESS", "definition": "{}", "roleArn": "r", "creationDate": 1_700_000_000}),
        other => empty(other),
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

fn versioned(target: &str, request: &serde_json::Value) -> serde_json::Value {
    let describe = |arn: &str, description: &str| {
        json!({"stateMachineArn": arn, "name": "orders", "type": "STANDARD", "definition": "{}",
            "roleArn": "r", "creationDate": 1_700_000_000, "description": description})
    };
    match target {
        "ListStateMachineAliases" => json!({"stateMachineAliases": [
            {"stateMachineAliasArn": format!("{ARN}:live"), "creationDate": 1_700_000_100},
            {"stateMachineAliasArn": format!("{ARN}:beta"), "creationDate": 1_700_000_200}]}),
        "DescribeStateMachineAlias" => {
            let alias = request["stateMachineAliasArn"].as_str().unwrap();
            if alias.ends_with(":live") {
                json!({"stateMachineAliasArn": alias, "name": "live", "description": "Production",
                    "creationDate": 1_700_000_100, "updateDate": 1_700_000_300,
                    "routingConfiguration": [
                        {"stateMachineVersionArn": format!("{ARN}:10"), "weight": 90},
                        {"stateMachineVersionArn": format!("{ARN}:9"), "weight": 10}]})
            } else {
                json!({"stateMachineAliasArn": alias, "name": "beta", "creationDate": 1_700_000_200,
                    "routingConfiguration": [{"stateMachineVersionArn": format!("{ARN}:10"), "weight": 100}]})
            }
        }
        "ListStateMachineVersions" => json!({"stateMachineVersions": [
            {"stateMachineVersionArn": format!("{ARN}:9"), "creationDate": 1_700_000_050},
            {"stateMachineVersionArn": format!("{ARN}:10"), "creationDate": 1_700_000_150}]}),
        "DescribeStateMachine" => {
            let arn = request["stateMachineArn"].as_str().unwrap();
            describe(arn, if arn.ends_with(":10") { "Tenth" } else { "" })
        }
        "ListTagsForResource" => json!({"tags": []}),
        other => panic!("unexpected call {other}"),
    }
}

#[tokio::test]
async fn aliases_are_described_for_their_routing_and_versions_come_newest_first() {
    let (client, _) = mock(versioned);
    let d = client.state_machine_detail(ARN).await.unwrap();
    let aliases = d.aliases.unwrap();
    assert_eq!(
        aliases.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
        ["beta", "live"]
    );
    let live = &aliases[1];
    assert_eq!(live.description, "Production");
    assert_eq!(
        live.routing,
        [("10".to_string(), 90), ("9".to_string(), 10)]
    );
    assert_eq!(live.created, "2023-11-14 22:15:00 (UTC)");
    assert_eq!(live.updated, "2023-11-14 22:18:20 (UTC)");
    assert_eq!(aliases[0].updated, "");
    let versions = d.versions.unwrap();
    // 10 follows 9 as a number, so the newest is first.
    assert_eq!(
        versions
            .iter()
            .map(|v| v.version.as_str())
            .collect::<Vec<_>>(),
        ["10", "9"]
    );
    assert_eq!(versions[0].description, "Tenth");
    assert_eq!(versions[0].arn, format!("{ARN}:10"));
}

#[tokio::test]
async fn a_failed_alias_or_version_read_fails_its_tab_and_leaves_the_page() {
    let (client, _) = mock(|target, request| match target {
        "ListStateMachineAliases" => json!({"stateMachineAliases": "nope"}),
        "ListStateMachineVersions" | "DescribeStateMachine" => versioned(target, request),
        other => empty(other),
    });
    let d = client.state_machine_detail(ARN).await.unwrap();
    assert!(d.aliases.unwrap_err().contains("ListStateMachineAliases"));
    assert_eq!(d.versions.unwrap().len(), 2);
    assert_eq!(d.name, "orders");
}
