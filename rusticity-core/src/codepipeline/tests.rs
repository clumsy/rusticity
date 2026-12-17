//! CodePipeline speaks RPC v2 CBOR: each reply is written here as JSON and
//! encoded with `crate::test_cbor`.
use crate::codepipeline::{Pipeline, PipelineAction, PipelineDetail, PipelineExecution};
use crate::config::AwsConfig;
use crate::test_cbor::{cbor, ts};
use crate::CodePipelineClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

const WEB: &str = "arn:aws:codepipeline:us-east-2:123456789012:web";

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
        json!({"name": name, "runOrder": 1, "namespace": format!("{name}Variables"),
               "inputArtifacts": [{"name": "SourceArtifact"}], "outputArtifacts": [{"name": format!("{name}Artifact")}],
               "actionTypeId": {"category": category, "owner": "AWS", "provider": provider, "version": "1"}})
    };
    json!({
        "pipeline": {
            "name": "web", "roleArn": "arn:aws:iam::123456789012:role/pipeline", "version": 3,
            "pipelineType": "V2", "executionMode": "QUEUED",
            "variables": [{"name": "STAGE", "defaultValue": "beta", "description": "Where it deploys"}],
            "triggers": [{"providerType": "CodeStarSourceConnection", "gitConfiguration": {
                "sourceActionName": "Source",
                "push": [{"branches": {"includes": ["main"], "excludes": ["wip/*"]}, "tags": {"includes": ["v*"]}}],
                "pullRequest": [{"events": ["OPEN", "UPDATED"], "filePaths": {"includes": ["src/**"]}}],
            }}],
            "artifactStore": {"type": "S3", "location": "web-artifacts",
                              "encryptionKey": {"id": "alias/pipeline", "type": "KMS"}},
            "stages": [
                {"name": "Source", "actions": [action("Source", "Source", "CodeStarSourceConnection")]},
                {"name": "Build", "actions": [action("Build", "Build", "CodeBuild"), action("Test", "Test", "CodeBuild")]},
            ],
        },
        "metadata": {"pipelineArn": WEB, "created": ts(1700000000), "updated": ts(1700007200),
                     "pollingDisabledAt": ts(1700003600)},
    })
}

fn state() -> Value {
    json!({
        "pipelineName": "web",
        "stageStates": [
            {"stageName": "Source", "latestExecution": {"pipelineExecutionId": "e2", "status": "Succeeded"},
             "inboundTransitionState": {"enabled": true},
             "actionStates": [{"actionName": "Source",
                               "currentRevision": {"revisionId": "1a2b3c", "revisionChangeId": "c1", "created": ts(1700010000)},
                               "revisionUrl": "https://github.com/acme/web/commit/1a2b3c",
                               "latestExecution": {"status": "Succeeded", "summary": "Fix the build",
                                                   "actionExecutionId": "a1",
                                                   "lastStatusChange": ts(1700010000)}}]},
            {"stageName": "Build", "latestExecution": {"pipelineExecutionId": "e2", "status": "Failed"},
             "inboundTransitionState": {"enabled": false, "disabledReason": "freeze"},
             "beforeEntryConditionState": {"latestExecution": {"status": "Succeeded"}},
             "actionStates": [{"actionName": "Build", "latestExecution": {"status": "Failed",
                               "errorDetails": {"code": "JobFailed", "message": "Build failed"},
                               "externalExecutionUrl": "https://console.aws.amazon.com/codebuild",
                               "percentComplete": 40,
                               "lastStatusChange": ts(1700010600)}}]},
        ],
    })
}

fn executions() -> Value {
    json!({"pipelineExecutionSummaries": [
        {"pipelineExecutionId": "e2", "status": "Failed", "startTime": ts(1700010000),
         "lastUpdateTime": ts(1700010600),
         "trigger": {"triggerType": "Webhook", "triggerDetail": "arn:aws:codeconnections:us-east-2:123456789012:connection/c1"},
         "executionMode": "QUEUED", "executionType": "STANDARD", "stopTrigger": {"reason": "Superseded by hand"},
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

/// The page of the pipeline `name`, then the own read of each of its tabs.
async fn with_tabs(codepipeline: &CodePipelineClient, name: &str) -> PipelineDetail {
    let mut detail = codepipeline.pipeline_details(name).await.unwrap();
    detail.set_executions(codepipeline.executions_page(name, None).await);
    detail.tags = Some(codepipeline.tags(&detail.pipeline.arn).await);
    detail
}

#[tokio::test]
async fn a_pipeline_page_reads_its_actions_and_each_tab_its_executions_and_tags() {
    let (codepipeline, seen) = client(answer);
    let detail = codepipeline.pipeline_details("web").await.unwrap();
    assert_eq!((&detail.executions, &detail.tags), (&None, &None));
    seen.lock().unwrap().clear();
    let detail = with_tabs(&codepipeline, "web").await;
    assert_eq!(detail.pipeline.arn, WEB);
    assert_eq!(detail.pipeline.pipeline_type, "V2");
    assert_eq!(detail.pipeline.updated, "2023-11-15 00:13:20 (UTC)");
    assert_eq!(detail.role_arn, "arn:aws:iam::123456789012:role/pipeline");
    assert_eq!(detail.artifact_bucket, "web-artifacts");
    assert_eq!(detail.artifact_key, "alias/pipeline");
    assert_eq!(detail.stages, 2);
    assert_eq!(
        detail.artifact_stores,
        [crate::codepipeline::ArtifactStore {
            region: String::new(),
            location: "web-artifacts".into(),
            key: "alias/pipeline".into(),
        }],
        "a single-Region pipeline has its one store"
    );
    assert_eq!(
        detail.variables,
        [crate::codepipeline::PipelineVariable {
            name: "STAGE".into(),
            default: "beta".into(),
            description: "Where it deploys".into(),
        }]
    );
    let triggers: Vec<_> = detail
        .triggers
        .iter()
        .map(|t| (t.source_action.as_str(), t.event.as_str()))
        .collect();
    assert_eq!(triggers, [("Source", "Push"), ("Source", "PullRequest")]);
    let push = &detail.triggers[0];
    assert_eq!(push.provider, "CodeStarSourceConnection");
    assert_eq!(push.branches_include, ["main"]);
    assert_eq!(push.branches_exclude, ["wip/*"]);
    assert_eq!(push.tags_include, ["v*"]);
    let pull = &detail.triggers[1];
    assert_eq!(pull.pull_request_events, ["OPEN", "UPDATED"]);
    assert_eq!(pull.file_paths_include, ["src/**"]);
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
            stage_status: "Succeeded".into(),
            owner: "AWS".into(),
            execution_id: "a1".into(),
            current_revision: "1a2b3c".into(),
            revision_url: "https://github.com/acme/web/commit/1a2b3c".into(),
            input_artifacts: vec!["SourceArtifact".into()],
            output_artifacts: vec!["SourceArtifact".into()],
            namespace: "SourceVariables".into(),
            inbound_transition: Some(true),
            ..Default::default()
        }
    );
    let build = &actions[1];
    assert_eq!(build.stage_status, "Failed");
    assert_eq!(build.error, "JobFailed: Build failed");
    assert_eq!(build.percent_complete, Some(40));
    assert_eq!(
        build.external_url,
        "https://console.aws.amazon.com/codebuild"
    );
    assert_eq!(build.inbound_transition, Some(false));
    assert_eq!(build.before_entry, "Succeeded");
    assert_eq!(build.on_success, "", "no such condition");
    assert_eq!(detail.polling_disabled, "2023-11-14 23:13:20 (UTC)");
    let executions = detail.executions.unwrap().unwrap();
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
            duration: Some(600),
            trigger_detail: "arn:aws:codeconnections:us-east-2:123456789012:connection/c1".into(),
            execution_mode: "QUEUED".into(),
            execution_type: "STANDARD".into(),
            rollback_target: String::new(),
            stop_reason: "Superseded by hand".into(),
        },
        "the first line of a revision summary"
    );
    assert_eq!(executions[1].status_summary, "Done");
    let tags = vec![("app".into(), "site".into()), ("team".into(), "web".into())];
    assert_eq!(detail.tags, Some(Ok(tags)), "by key");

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

fn execution_answer(operation: &str, body: &[u8]) -> (u16, Value) {
    match operation {
        "GetPipelineExecution" => (
            200,
            json!({"pipelineExecution": {
                "pipelineName": "web", "pipelineVersion": 3, "pipelineExecutionId": "e2",
                "status": "Failed", "statusSummary": "Build failed",
                "trigger": {"triggerType": "Webhook", "triggerDetail": "commit 1a2b3c"},
                "executionMode": "QUEUED", "executionType": "STANDARD",
                "artifactRevisions": [{"name": "SourceArtifact", "revisionId": "1a2b3c",
                                       "revisionSummary": "Fix the build\n\nLong body",
                                       "revisionUrl": "https://github.com/acme/web/commit/1a2b3c",
                                       "created": ts(1700010000)}],
                "variables": [{"name": "STAGE", "resolvedValue": "hunter2"}],
            }}),
        ),
        "ListActionExecutions" if contains(body, "p2") => (
            200,
            json!({"actionExecutionDetails": [
                {"pipelineExecutionId": "e2", "actionExecutionId": "a1", "stageName": "Source",
                 "actionName": "Source", "status": "Succeeded",
                 "startTime": ts(1700010000), "lastUpdateTime": ts(1700010005),
                 "input": {"actionTypeId": {"category": "Source", "owner": "AWS",
                                            "provider": "CodeStarSourceConnection", "version": "1"},
                           "configuration": {"Token": "hunter3"}, "namespace": "SourceVariables",
                           "region": "us-east-2", "roleArn": "arn:aws:iam::123456789012:role/source"},
                 "output": {"executionResult": {"externalExecutionSummary": "Fix the build"},
                            "outputArtifacts": [{"name": "SourceArtifact",
                                                 "s3location": {"bucket": "web-artifacts", "key": "web/Source/a1.zip"}}],
                            "outputVariables": {"CommitId": "hunter4"}}},
            ]}),
        ),
        "ListActionExecutions" => (
            200,
            json!({"nextToken": "p2", "actionExecutionDetails": [
                {"pipelineExecutionId": "e2", "actionExecutionId": "a2", "stageName": "Build",
                 "actionName": "Build", "status": "Failed",
                 "startTime": ts(1700010010), "lastUpdateTime": ts(1700010135),
                 "output": {"executionResult": {"externalExecutionUrl": "https://console.aws.amazon.com/codebuild",
                                                "errorDetails": {"code": "JobFailed", "message": "Build failed"}}}},
            ]}),
        ),
        other => denied(other),
    }
}

#[tokio::test]
async fn an_execution_page_reads_the_execution_and_every_action_run() {
    let (codepipeline, seen) = client(execution_answer);
    let detail = codepipeline.execution_details("web", "e2").await.unwrap();
    assert_eq!(
        (
            detail.id.as_str(),
            detail.status.as_str(),
            detail.pipeline_version
        ),
        ("e2", "Failed", Some(3))
    );
    assert_eq!(detail.trigger_detail, "commit 1a2b3c");
    assert_eq!(detail.revisions.len(), 1);
    assert_eq!(
        detail.revisions[0].summary, "Fix the build",
        "its first line"
    );
    let runs = detail.actions.unwrap();
    let rows: Vec<_> = runs
        .iter()
        .map(|r| {
            (
                r.stage.as_str(),
                r.action.as_str(),
                r.status.as_str(),
                r.duration,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("Source", "Source", "Succeeded", Some(5)),
            ("Build", "Build", "Failed", Some(125)),
        ],
        "every page, in the order they started"
    );
    assert_eq!(runs[0].summary, "Fix the build");
    assert_eq!(runs[0].provider, "CodeStarSourceConnection");
    assert_eq!(runs[1].error, "JobFailed: Build failed");
    assert_eq!(
        runs[0].output_artifacts,
        ["SourceArtifact (s3://web-artifacts/web/Source/a1.zip)"]
    );
    assert_eq!(runs[0].namespace, "SourceVariables");
    assert_eq!(runs[0].region, "us-east-2");
    assert_eq!(runs[0].role_arn, "arn:aws:iam::123456789012:role/source");
    let text = format!("{runs:?}{:?}", detail.revisions);
    assert!(
        !text.contains("hunter"),
        "no variable or configuration value"
    );
    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        operations(&seen),
        [
            "GetPipelineExecution",
            "ListActionExecutions",
            "ListActionExecutions"
        ],
        "never a stop, retry or approval"
    );
    let first = seen
        .iter()
        .find(|(op, _)| op == "ListActionExecutions")
        .unwrap();
    assert!(contains(&first.1, "e2"), "by the execution ID");

    let (codepipeline, _) = client(|operation, body| match operation {
        "ListActionExecutions" => denied(operation),
        _ => execution_answer(operation, body),
    });
    let detail = codepipeline.execution_details("web", "e2").await.unwrap();
    assert_eq!(detail.status, "Failed", "the rest stays");
    let error = detail.actions.unwrap_err();
    assert!(
        error.starts_with("CodePipeline ListActionExecutions"),
        "{error}"
    );

    let (codepipeline, _) = client(|operation, body| match operation {
        "GetPipelineExecution" => (200, json!({})),
        _ => execution_answer(operation, body),
    });
    let error = codepipeline
        .execution_details("web", "gone")
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "CodePipeline execution not found or not accessible: gone"
    );
}

#[tokio::test]
async fn a_failed_section_keeps_the_rest_of_the_page() {
    let (codepipeline, _) = client(|operation, body| match operation {
        "GetPipelineState" | "ListPipelineExecutions" | "ListTagsForResource" => denied(operation),
        _ => answer(operation, body),
    });
    let detail = with_tabs(&codepipeline, "web").await;
    assert_eq!(detail.stages, 2, "the details stay");
    for (error, call) in [
        (detail.actions.unwrap_err(), "GetPipelineState"),
        (
            detail.executions.unwrap().unwrap_err(),
            "ListPipelineExecutions",
        ),
        (detail.tags.unwrap().unwrap_err(), "ListTagsForResource"),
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
