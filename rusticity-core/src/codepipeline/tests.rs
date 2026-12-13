//! CodePipeline speaks RPC v2 CBOR: each reply is written here as JSON and
//! encoded to CBOR, a `{"$ts": seconds}` object standing for a timestamp.
use crate::codepipeline::{Pipeline, PipelineAction, PipelineExecution};
use crate::config::AwsConfig;
use crate::CodePipelineClient;
use aws_smithy_cbor::Encoder;
use aws_smithy_http_client::test_util::infallible_client_fn;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

const WEB: &str = "arn:aws:codepipeline:us-east-2:123456789012:web";

fn encode(value: &Value, out: &mut Encoder) {
    match value {
        Value::Object(map) if map.contains_key("$ts") => {
            let secs = map["$ts"].as_i64().unwrap();
            out.timestamp(&aws_smithy_types::DateTime::from_secs(secs));
        }
        Value::Object(map) => {
            out.map(map.len());
            for (key, value) in map {
                out.str(key);
                encode(value, out);
            }
        }
        Value::Array(items) => {
            out.array(items.len());
            for item in items {
                encode(item, out);
            }
        }
        Value::String(text) => {
            out.str(text);
        }
        Value::Bool(flag) => {
            out.boolean(*flag);
        }
        Value::Number(n) => {
            out.integer(n.as_i64().unwrap() as i32);
        }
        Value::Null => {
            out.null();
        }
    }
}

fn cbor(value: Value) -> Vec<u8> {
    let mut out = Encoder::new(Vec::new());
    encode(&value, &mut out);
    out.into_writer()
}

fn ts(secs: i64) -> Value {
    json!({ "$ts": secs })
}

/// `web` and `api`, over two pages.
fn pipelines(body: &[u8]) -> Value {
    let summary = |name: &str, kind: &str, mode: &str, created: i64| {
        json!({"name": name, "version": 3, "pipelineType": kind, "executionMode": mode,
               "created": ts(created), "updated": ts(created + 3600)})
    };
    if contains(body, "p2") {
        json!({"pipelines": [summary("api", "V1", "SUPERSEDED", 1700003600)]})
    } else {
        json!({"pipelines": [summary("web", "V2", "QUEUED", 1700000000)], "nextToken": "p2"})
    }
}

fn pipeline() -> Value {
    let action = |name: &str, category: &str, provider: &str| {
        json!({"name": name, "runOrder": 1,
               "actionTypeId": {"category": category, "owner": "AWS", "provider": provider, "version": "1"}})
    };
    json!({
        "pipeline": {
            "name": "web", "roleArn": "arn:aws:iam::123456789012:role/pipeline", "version": 3,
            "pipelineType": "V2", "executionMode": "QUEUED",
            "artifactStore": {"type": "S3", "location": "web-artifacts",
                              "encryptionKey": {"id": "alias/pipeline", "type": "KMS"}},
            "stages": [
                {"name": "Source", "actions": [action("Source", "Source", "CodeStarSourceConnection")]},
                {"name": "Build", "actions": [action("Build", "Build", "CodeBuild"), action("Test", "Test", "CodeBuild")]},
            ],
        },
        "metadata": {"pipelineArn": WEB, "created": ts(1700000000), "updated": ts(1700007200)},
    })
}

fn state() -> Value {
    json!({
        "pipelineName": "web",
        "stageStates": [
            {"stageName": "Source", "latestExecution": {"pipelineExecutionId": "e2", "status": "Succeeded"},
             "actionStates": [{"actionName": "Source",
                               "latestExecution": {"status": "Succeeded", "summary": "Fix the build",
                                                   "lastStatusChange": ts(1700010000)}}]},
            {"stageName": "Build", "latestExecution": {"pipelineExecutionId": "e2", "status": "Failed"},
             "actionStates": [{"actionName": "Build", "latestExecution": {"status": "Failed",
                               "lastStatusChange": ts(1700010600)}}]},
        ],
    })
}

fn executions() -> Value {
    json!({"pipelineExecutionSummaries": [
        {"pipelineExecutionId": "e2", "status": "Failed", "startTime": ts(1700010000),
         "lastUpdateTime": ts(1700010600), "trigger": {"triggerType": "Webhook"},
         "sourceRevisions": [{"actionName": "Source", "revisionId": "1a2b3c",
                              "revisionSummary": "Fix the build\n\nLong body"}]},
        {"pipelineExecutionId": "e1", "status": "Succeeded", "statusSummary": "Done",
         "startTime": ts(1700000000), "lastUpdateTime": ts(1700000600),
         "trigger": {"triggerType": "StartPipelineExecution"}},
    ]})
}

fn tags() -> Value {
    json!({"tags": [{"key": "team", "value": "web"}, {"key": "app", "value": "site"}]})
}

fn contains(body: &[u8], text: &str) -> bool {
    body.windows(text.len()).any(|w| w == text.as_bytes())
}

/// `(status, reply)` for an operation, by the request body.
type Respond = fn(&str, &[u8]) -> (u16, Value);

fn denied(operation: &str) -> (u16, Value) {
    (
        400,
        json!({"__type": "com.amazonaws.codepipeline#AccessDeniedException",
               "message": format!("User is not authorized to perform: codepipeline:{operation}")}),
    )
}

fn answer(operation: &str, body: &[u8]) -> (u16, Value) {
    match operation {
        "ListPipelines" => (200, pipelines(body)),
        "GetPipeline" => (200, pipeline()),
        "GetPipelineState" => (200, state()),
        "ListPipelineExecutions" => (200, executions()),
        "ListTagsForResource" => (200, tags()),
        other => denied(other),
    }
}

/// A client in us-east-2 that answers each operation with `respond`; it
/// records each operation and its request body.
/// Each call's operation and request body, in order.
type Calls = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

fn client(respond: Respond) -> (CodePipelineClient, Calls) {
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
    (CodePipelineClient::new(config), seen)
}

fn operations(seen: &[(String, Vec<u8>)]) -> Vec<&str> {
    let mut operations: Vec<&str> = seen.iter().map(|(op, _)| op.as_str()).collect();
    operations.sort();
    operations
}

#[tokio::test]
async fn pipelines_are_every_page_by_name_with_their_arn() {
    let (codepipeline, seen) = client(answer);
    let pipelines = codepipeline.list_pipelines().await.unwrap();
    assert_eq!(
        pipelines,
        [
            Pipeline {
                name: "api".into(),
                arn: "arn:aws:codepipeline:us-east-2:123456789012:api".into(),
                pipeline_type: "V1".into(),
                execution_mode: "SUPERSEDED".into(),
                version: Some(3),
                created: "2023-11-14 23:13:20 (UTC)".into(),
                updated: "2023-11-15 00:13:20 (UTC)".into(),
            },
            Pipeline {
                name: "web".into(),
                arn: WEB.into(),
                pipeline_type: "V2".into(),
                execution_mode: "QUEUED".into(),
                version: Some(3),
                created: "2023-11-14 22:13:20 (UTC)".into(),
                updated: "2023-11-14 23:13:20 (UTC)".into(),
            },
        ]
    );
    let seen = seen.lock().unwrap().clone();
    assert_eq!(operations(&seen), ["ListPipelines", "ListPipelines"]);
    assert!(contains(&seen[1].1, "p2"), "the second page by its token");
}

#[tokio::test]
async fn a_pipeline_page_reads_its_actions_executions_and_tags() {
    let (codepipeline, seen) = client(answer);
    let detail = codepipeline.pipeline_details("web").await.unwrap();
    assert_eq!(detail.pipeline.arn, WEB);
    assert_eq!(detail.pipeline.pipeline_type, "V2");
    assert_eq!(detail.pipeline.updated, "2023-11-15 00:13:20 (UTC)");
    assert_eq!(detail.role_arn, "arn:aws:iam::123456789012:role/pipeline");
    assert_eq!(detail.artifact_bucket, "web-artifacts");
    assert_eq!(detail.artifact_key, "alias/pipeline");
    assert_eq!(detail.stages, 2);
    let actions = detail.actions.unwrap();
    let names: Vec<(&str, &str, &str)> = actions
        .iter()
        .map(|a| (a.stage.as_str(), a.name.as_str(), a.status.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("Source", "Source", "Succeeded"),
            ("Build", "Build", "Failed"),
            ("Build", "Test", ""),
        ],
        "stage and run order; an action never run has no status"
    );
    assert_eq!(actions[2].stage_order, 1);
    assert_eq!(
        actions[0],
        PipelineAction {
            stage: "Source".into(),
            stage_order: 0,
            name: "Source".into(),
            category: "Source".into(),
            provider: "CodeStarSourceConnection".into(),
            run_order: Some(1),
            status: "Succeeded".into(),
            summary: "Fix the build".into(),
            last_change: "2023-11-15 01:00:00 (UTC)".into(),
        }
    );
    let executions = detail.executions.unwrap();
    assert_eq!(
        executions[0],
        PipelineExecution {
            id: "e2".into(),
            status: "Failed".into(),
            status_summary: String::new(),
            trigger: "Webhook".into(),
            source_revisions: "Source: Fix the build".into(),
            started: "2023-11-15 01:00:00 (UTC)".into(),
            updated: "2023-11-15 01:10:00 (UTC)".into(),
        },
        "the first line of a revision summary"
    );
    assert_eq!(executions[1].status_summary, "Done");
    let tags = vec![("app".into(), "site".into()), ("team".into(), "web".into())];
    assert_eq!(detail.tags, Ok(tags), "by key");

    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        operations(&seen),
        [
            "GetPipeline",
            "GetPipelineState",
            "ListPipelineExecutions",
            "ListTagsForResource"
        ],
        "never a start, stop or approval"
    );
    let executions = seen
        .iter()
        .find(|(op, _)| op == "ListPipelineExecutions")
        .unwrap();
    assert!(contains(&executions.1, "maxResults"), "the latest only");
    let tags = seen
        .iter()
        .find(|(op, _)| op == "ListTagsForResource")
        .unwrap();
    assert!(contains(&tags.1, WEB), "by the ARN GetPipeline returns");
}

#[tokio::test]
async fn a_failed_section_keeps_the_rest_of_the_page() {
    let (codepipeline, _) = client(|operation, body| match operation {
        "GetPipelineState" | "ListPipelineExecutions" | "ListTagsForResource" => denied(operation),
        _ => answer(operation, body),
    });
    let detail = codepipeline.pipeline_details("web").await.unwrap();
    assert_eq!(detail.stages, 2, "the details stay");
    for (error, call) in [
        (detail.actions.unwrap_err(), "GetPipelineState"),
        (detail.executions.unwrap_err(), "ListPipelineExecutions"),
        (detail.tags.unwrap_err(), "ListTagsForResource"),
    ] {
        assert!(
            error.starts_with(&format!("CodePipeline {call}")),
            "{error}"
        );
        assert!(error.contains("not authorized"), "{error}");
    }
}

#[tokio::test]
async fn a_denied_or_missing_read_fails_and_says_why() {
    let (codepipeline, _) = client(|operation, _| denied(operation));
    let error = codepipeline.list_pipelines().await.unwrap_err().to_string();
    let named = error.starts_with("CodePipeline ListPipelines");
    assert!(named && error.contains("not authorized"), "{error}");
    let error = codepipeline.pipeline_details("web").await.unwrap_err();
    assert!(
        error.to_string().starts_with("CodePipeline GetPipeline"),
        "{error}"
    );

    let (codepipeline, _) = client(|operation, body| match operation {
        "GetPipeline" => (200, json!({})),
        _ => answer(operation, body),
    });
    let error = codepipeline.pipeline_details("gone").await.unwrap_err();
    let gone = "CodePipeline pipeline not found or not accessible: gone";
    assert_eq!(error.to_string(), gone);
}
