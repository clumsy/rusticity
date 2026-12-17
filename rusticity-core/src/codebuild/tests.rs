//! CodeBuild speaks RPC v2 CBOR: each reply is written here as JSON and
//! encoded with `crate::test_cbor`.
use crate::codebuild::{
    Project, ProjectBuild, ProjectConfig, ProjectDetail, Webhook, WebhookFilter,
};
use crate::config::AwsConfig;
use crate::test_cbor::{cbor, ts};
use crate::CodeBuildClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

const WEB: &str = "arn:aws:codebuild:us-east-2:123456789012:project/web-build";

fn contains(body: &[u8], text: &str) -> bool {
    body.windows(text.len()).any(|w| w == text.as_bytes())
}

fn project(name: &str) -> Value {
    json!({
        "name": name, "arn": format!("arn:aws:codebuild:us-east-2:123456789012:project/{name}"),
        "description": "Builds the site",
        "source": {"type": "GITHUB", "location": "https://github.com/acme/web.git", "buildspec": "secret: in-line",
                   "gitCloneDepth": 1, "gitSubmodulesConfig": {"fetchSubmodules": true},
                   "reportBuildStatus": true, "insecureSsl": false},
        "secondarySources": [{"type": "S3", "location": "acme-assets/site.zip", "sourceIdentifier": "assets"}],
        "secondarySourceVersions": [{"sourceIdentifier": "assets", "sourceVersion": "v3"}],
        "sourceVersion": "main",
        "artifacts": {"type": "NO_ARTIFACTS"},
        "secondaryArtifacts": [{"type": "S3", "location": "acme-out", "artifactIdentifier": "site"}],
        "cache": {"type": "LOCAL", "modes": ["LOCAL_DOCKER_LAYER_CACHE"]},
        "badge": {"badgeEnabled": true, "badgeRequestUrl": "https://badge.example/web"},
        "environment": {"type": "LINUX_CONTAINER", "image": "aws/codebuild/standard:7.0",
                        "computeType": "BUILD_GENERAL1_SMALL", "privilegedMode": true,
                        "imagePullCredentialsType": "CODEBUILD",
                        "environmentVariables": [{"name": "TOKEN", "value": "hunter2", "type": "PLAINTEXT"}]},
        "concurrentBuildLimit": 2,
        "logsConfig": {"cloudWatchLogs": {"status": "ENABLED", "groupName": "/codebuild/web"},
                       "s3Logs": {"status": "DISABLED"}},
        "vpcConfig": {"vpcId": "vpc-1", "subnets": ["subnet-1", "subnet-2"], "securityGroupIds": ["sg-1"]},
        "webhook": {"payloadUrl": "https://codebuild.us-east-2.amazonaws.com/webhooks", "secret": "hunter3",
                    "buildType": "BUILD", "status": "ACTIVE",
                    "filterGroups": [[{"type": "EVENT", "pattern": "PUSH"},
                                      {"type": "HEAD_REF", "pattern": "^refs/heads/main$", "excludeMatchedPattern": false}],
                                     [{"type": "FILE_PATH", "pattern": "docs/", "excludeMatchedPattern": true}]]},
        "serviceRole": "arn:aws:iam::123456789012:role/codebuild",
        "timeoutInMinutes": 60, "queuedTimeoutInMinutes": 480,
        "encryptionKey": "arn:aws:kms:us-east-2:123456789012:alias/aws/s3",
        "tags": [{"key": "team", "value": "web"}, {"key": "app", "value": "site"}],
        "created": ts(1700000000), "lastModified": ts(1700003600),
    })
}

/// `web-build` and `api-build`, over two pages.
fn projects(body: &[u8]) -> Value {
    if contains(body, "p2") {
        json!({"projects": ["api-build"]})
    } else {
        json!({"projects": ["web-build"], "nextToken": "p2"})
    }
}

fn batch(body: &[u8]) -> Value {
    let found: Vec<Value> = ["web-build", "api-build"]
        .iter()
        .filter(|name| contains(body, name))
        .map(|name| project(name))
        .collect();
    json!({"projects": found, "projectsNotFound": []})
}

fn builds() -> Value {
    json!({"builds": [
        {"id": "web-build:b1", "buildNumber": 41, "buildStatus": "SUCCEEDED", "sourceVersion": "main",
         "resolvedSourceVersion": "1a2b3c", "initiator": "GitHub-Hookshot",
         "startTime": ts(1700000000), "endTime": ts(1700000125), "currentPhase": "COMPLETED",
         "arn": "arn:aws:codebuild:us-east-2:123456789012:build/web-build:b1"},
        {"id": "web-build:b2", "buildNumber": 42, "buildStatus": "IN_PROGRESS", "sourceVersion": "main",
         "initiator": "codepipeline/web", "startTime": ts(1700003600), "currentPhase": "BUILD"},
    ]})
}

fn denied(operation: &str) -> (u16, Value) {
    (
        400,
        json!({"__type": "com.amazonaws.codebuild#AccessDeniedException",
               "message": format!("User is not authorized to perform: codebuild:{operation}")}),
    )
}

fn answer(operation: &str, body: &[u8]) -> (u16, Value) {
    match operation {
        "ListProjects" => (200, projects(body)),
        "BatchGetProjects" => (200, batch(body)),
        // Newest first.
        "ListBuildsForProject" => (200, json!({"ids": ["web-build:b2", "web-build:b1"]})),
        "BatchGetBuilds" => (200, builds()),
        "ListBuildBatchesForProject" => (200, json!({"ids": ["web-build:x1"]})),
        "BatchGetBuildBatches" => (
            200,
            json!({"buildBatches": [{
                "id": "web-build:x1", "buildBatchNumber": 3, "buildBatchStatus": "FAILED",
                "sourceVersion": "main", "initiator": "alice", "currentPhase": "COMPLETED",
                "startTime": ts(1700000000), "endTime": ts(1700000300),
            }]}),
        ),
        other => denied(other),
    }
}

/// Each call's operation and request body, in order.
type Calls = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// A client in us-east-2 that answers each operation with `respond`.
fn client(respond: fn(&str, &[u8]) -> (u16, Value)) -> (CodeBuildClient, Calls) {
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
    (CodeBuildClient::new(config), seen)
}

fn expected_web() -> Project {
    Project {
        name: "web-build".into(),
        arn: WEB.into(),
        description: "Builds the site".into(),
        source_type: "GITHUB".into(),
        location: "https://github.com/acme/web.git".into(),
        source_version: "main".into(),
        image: "aws/codebuild/standard:7.0".into(),
        compute_type: "BUILD_GENERAL1_SMALL".into(),
        environment_type: "LINUX_CONTAINER".into(),
        service_role: "arn:aws:iam::123456789012:role/codebuild".into(),
        timeout_minutes: Some(60),
        queued_timeout_minutes: Some(480),
        artifacts_type: "NO_ARTIFACTS".into(),
        encryption_key: "arn:aws:kms:us-east-2:123456789012:alias/aws/s3".into(),
        created: "2023-11-14 22:13:20 (UTC)".into(),
        modified: "2023-11-14 23:13:20 (UTC)".into(),
        tags: vec![("app".into(), "site".into()), ("team".into(), "web".into())],
        config: ProjectConfig {
            secondary_sources: vec!["assets: S3 acme-assets/site.zip".into()],
            secondary_source_versions: vec!["assets: v3".into()],
            buildspec_inline: true,
            git_clone_depth: Some(1),
            git_submodules: Some(true),
            report_build_status: Some(true),
            insecure_ssl: Some(false),
            secondary_artifacts: vec!["site: S3 acme-out".into()],
            cache_type: "LOCAL".into(),
            cache_modes: vec!["LOCAL_DOCKER_LAYER_CACHE".into()],
            badge_enabled: Some(true),
            badge_url: "https://badge.example/web".into(),
            privileged: Some(true),
            image_pull_credentials: "CODEBUILD".into(),
            concurrent_build_limit: Some(2),
            cloudwatch_logs: "ENABLED".into(),
            log_group: "/codebuild/web".into(),
            s3_logs: "DISABLED".into(),
            vpc_id: "vpc-1".into(),
            subnets: vec!["subnet-1".into(), "subnet-2".into()],
            security_groups: vec!["sg-1".into()],
            ..Default::default()
        },
        webhook: Some(Webhook {
            payload_url: "https://codebuild.us-east-2.amazonaws.com/webhooks".into(),
            build_type: "BUILD".into(),
            status: "ACTIVE".into(),
            filter_groups: vec![
                vec![
                    WebhookFilter {
                        filter_type: "EVENT".into(),
                        pattern: "PUSH".into(),
                        exclude: false,
                    },
                    WebhookFilter {
                        filter_type: "HEAD_REF".into(),
                        pattern: "^refs/heads/main$".into(),
                        exclude: false,
                    },
                ],
                vec![WebhookFilter {
                    filter_type: "FILE_PATH".into(),
                    pattern: "docs/".into(),
                    exclude: true,
                }],
            ],
            ..Default::default()
        }),
    }
}

#[tokio::test]
async fn projects_are_every_page_read_in_batches_by_name() {
    let (codebuild, seen) = client(answer);
    let projects = codebuild.list_projects().await.unwrap();
    let names: Vec<&str> = projects.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["api-build", "web-build"]);
    assert_eq!(projects[1], expected_web());
    let seen = seen.lock().unwrap().clone();
    let operations: Vec<&str> = seen.iter().map(|(op, _)| op.as_str()).collect();
    assert_eq!(
        operations,
        ["ListProjects", "ListProjects", "BatchGetProjects"],
        "one batch"
    );
    let text = format!("{projects:?}");
    assert!(!text.contains("hunter2"), "never an environment variable");
    assert!(!text.contains("hunter3"), "never a webhook secret");
    assert!(!text.contains("in-line"), "never an inline buildspec");
}

/// The page of the project `name`, then the own read of each of its tabs.
async fn with_tabs(codebuild: &CodeBuildClient, name: &str) -> ProjectDetail {
    let mut detail = codebuild.project_details(name).await.unwrap();
    detail.set_builds(codebuild.builds_page(name, None).await);
    detail.set_batches(codebuild.batches_page(name, None).await);
    detail
}

#[tokio::test]
async fn a_project_page_reads_the_project_and_each_tab_its_latest_builds_newest_first() {
    let (codebuild, seen) = client(answer);
    let detail = codebuild.project_details("web-build").await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the project alone");
    assert_eq!((&detail.builds, &detail.batches), (&None, &None));
    seen.lock().unwrap().clear();
    let detail = with_tabs(&codebuild, "web-build").await;
    assert_eq!(detail.project, expected_web());
    assert_eq!(
        detail.builds,
        Some(Ok(vec![
            ProjectBuild {
                id: "web-build:b2".into(),
                number: Some(42),
                status: "IN_PROGRESS".into(),
                source_version: "main".into(),
                initiator: "codepipeline/web".into(),
                started: "2023-11-14 23:13:20 (UTC)".into(),
                current_phase: "BUILD".into(),
                ..Default::default()
            },
            ProjectBuild {
                id: "web-build:b1".into(),
                number: Some(41),
                status: "SUCCEEDED".into(),
                source_version: "1a2b3c".into(),
                initiator: "GitHub-Hookshot".into(),
                started: "2023-11-14 22:13:20 (UTC)".into(),
                completed: "2023-11-14 22:15:25 (UTC)".into(),
                duration: Some(125),
                current_phase: "COMPLETED".into(),
                arn: "arn:aws:codebuild:us-east-2:123456789012:build/web-build:b1".into(),
            },
        ]))
    );
    let batches = detail.batches.clone().unwrap().unwrap();
    assert_eq!(
        batches,
        [crate::codebuild::ProjectBatch {
            id: "web-build:x1".into(),
            number: Some(3),
            status: "FAILED".into(),
            source_version: "main".into(),
            initiator: "alice".into(),
            started: "2023-11-14 22:13:20 (UTC)".into(),
            completed: "2023-11-14 22:18:20 (UTC)".into(),
            duration: Some(300),
            current_phase: "COMPLETED".into(),
            ..Default::default()
        }]
    );
    let seen = seen.lock().unwrap().clone();
    let mut operations: Vec<&str> = seen.iter().map(|(op, _)| op.as_str()).collect();
    operations.sort();
    assert_eq!(
        operations,
        [
            "BatchGetBuildBatches",
            "BatchGetBuilds",
            "BatchGetProjects",
            "ListBuildBatchesForProject",
            "ListBuildsForProject"
        ],
        "never a start, a log or a report"
    );
    let list = seen
        .iter()
        .find(|(op, _)| op == "ListBuildsForProject")
        .unwrap();
    assert!(contains(&list.1, "DESCENDING"), "newest first");
}

#[tokio::test]
async fn a_build_page_reads_the_build_with_its_phases_artifacts_and_logs() {
    let (codebuild, seen) = client(|operation, _| match operation {
        "BatchGetBuilds" => (
            200,
            json!({"builds": [{
                "id": "web-build:b1", "arn": "arn:aws:codebuild:us-east-2:123456789012:build/web-build:b1",
                "buildNumber": 41, "buildStatus": "FAILED", "projectName": "web-build", "buildComplete": true,
                "sourceVersion": "main", "resolvedSourceVersion": "1a2b3c", "initiator": "alice",
                "startTime": ts(1700000000), "endTime": ts(1700000125), "currentPhase": "COMPLETED",
                "source": {"type": "GITHUB", "location": "https://github.com/acme/web.git"},
                "environment": {"type": "LINUX_CONTAINER", "image": "aws/codebuild/standard:7.0",
                                "computeType": "BUILD_GENERAL1_SMALL",
                                "environmentVariables": [{"name": "TOKEN", "value": "hunter2"}]},
                "phases": [
                    {"phaseType": "SUBMITTED", "phaseStatus": "SUCCEEDED", "startTime": ts(1700000000),
                     "endTime": ts(1700000001), "durationInSeconds": 1},
                    {"phaseType": "BUILD", "phaseStatus": "FAILED", "startTime": ts(1700000001),
                     "endTime": ts(1700000120),
                     "contexts": [{"statusCode": "COMMAND_EXECUTION_ERROR", "message": "exit status 2"}]},
                ],
                "artifacts": {"location": "arn:aws:s3:::acme-out/site.zip", "sha256sum": "abc"},
                "secondaryArtifacts": [{"location": "arn:aws:s3:::acme-out/docs.zip", "artifactIdentifier": "docs"}],
                "reportArns": ["arn:aws:codebuild:us-east-2:123456789012:report/web-tests:r1"],
                "logs": {"groupName": "/aws/codebuild/web-build", "streamName": "b1",
                         "deepLink": "https://console.aws.amazon.com/cloudwatch/home?region=us-east-2#logEvent:group=/aws/codebuild/web-build;stream=b1"},
            }]}),
        ),
        "BatchGetReports" => (
            200,
            json!({"reports": [{
                "arn": "arn:aws:codebuild:us-east-2:123456789012:report/web-tests:r1",
                "name": "web-tests:r1", "type": "TEST", "status": "FAILED",
                "reportGroupArn": "arn:aws:codebuild:us-east-2:123456789012:report-group/web-tests",
                "created": ts(1700000120),
                "testSummary": {"total": 10, "durationInNanoSeconds": 250000000,
                                "statusCounts": {"SUCCEEDED": 8, "FAILED": 2}},
            }]}),
        ),
        other => denied(other),
    });
    let page = codebuild.build_details("web-build:b1").await.unwrap();
    let reports = page.reports.unwrap();
    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert_eq!(
        (
            report.kind.as_str(),
            report.status.as_str(),
            report.total,
            report.passed,
            report.failed
        ),
        ("TEST", "FAILED", Some(10), Some(8), Some(2))
    );
    assert_eq!(report.duration_ms, Some(250));
    let detail = page.build;
    assert_eq!(detail.build.status, "FAILED");
    assert_eq!(detail.build.duration, Some(125));
    assert_eq!(detail.requested_version, "main");
    assert_eq!(detail.build.source_version, "1a2b3c");
    assert!(detail.complete);
    let phases: Vec<_> = detail
        .phases
        .iter()
        .map(|p| {
            (
                p.name.as_str(),
                p.status.as_str(),
                p.duration,
                p.context.as_str(),
            )
        })
        .collect();
    assert_eq!(
        phases,
        [
            ("SUBMITTED", "SUCCEEDED", Some(1), ""),
            ("BUILD", "FAILED", Some(119), "exit status 2"),
        ],
        "a phase without its duration takes it from its times"
    );
    let artifacts: Vec<_> = detail
        .artifacts
        .iter()
        .map(|a| {
            (
                a.identifier.as_str(),
                a.location.as_str(),
                a.sha256.as_str(),
            )
        })
        .collect();
    assert_eq!(
        artifacts,
        [
            ("", "arn:aws:s3:::acme-out/site.zip", "abc"),
            ("docs", "arn:aws:s3:::acme-out/docs.zip", ""),
        ]
    );
    assert_eq!(
        (detail.log_group.as_str(), detail.log_stream.as_str()),
        ("/aws/codebuild/web-build", "b1")
    );
    assert!(detail.log_link.contains("logEvent"));
    assert!(!format!("{detail:?}").contains("hunter2"));
    let seen = seen.lock().unwrap().clone();
    let operations: Vec<&str> = seen.iter().map(|(op, _)| op.as_str()).collect();
    assert_eq!(
        operations,
        ["BatchGetBuilds", "BatchGetReports"],
        "never a log or a test case"
    );

    let (codebuild, _) = client(|operation, _| match operation {
        "BatchGetBuilds" => (
            200,
            json!({"builds": [], "buildsNotFound": ["web-build:gone"]}),
        ),
        other => denied(other),
    });
    let error = codebuild.build_details("web-build:gone").await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "CodeBuild build not found or not accessible: web-build:gone"
    );
}

#[tokio::test]
async fn a_failed_build_read_keeps_the_page_and_a_missing_project_fails_it() {
    let (codebuild, _) = client(|operation, body| match operation {
        "ListBuildsForProject" => denied(operation),
        _ => answer(operation, body),
    });
    let detail = with_tabs(&codebuild, "web-build").await;
    assert_eq!(detail.project.name, "web-build", "the rest stays");
    let error = detail.builds.unwrap().unwrap_err();
    assert!(
        error.starts_with("CodeBuild ListBuildsForProject"),
        "{error}"
    );
    assert!(error.contains("not authorized"), "{error}");

    let (codebuild, _) = client(answer);
    let error = codebuild.project_details("gone").await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "CodeBuild project not found or not accessible: gone"
    );

    let (codebuild, _) = client(|operation, _| denied(operation));
    let error = codebuild.list_projects().await.unwrap_err().to_string();
    assert!(error.starts_with("CodeBuild ListProjects"), "{error}");
}

fn ids(count: usize) -> Vec<String> {
    (0..count).map(|i| format!("web-build:b{i}")).collect()
}

#[test]
fn a_page_of_ids_shows_a_window_of_it_and_the_token_continues_inside_or_after() {
    use crate::codebuild::{split_token, window, BUILDS};
    let ids = ids(60);
    let (first, next) = window(&ids, None, Some("api-2"), 0);
    assert_eq!(first, ids[..BUILDS]);
    assert_eq!(next.as_deref(), Some("25:"), "the rest of this API page");
    let (api, skip) = split_token(next);
    let (second, next) = window(&ids, api.as_deref(), Some("api-2"), skip);
    assert_eq!(second, ids[BUILDS..2 * BUILDS]);
    assert_eq!(next.as_deref(), Some("50:"));
    let (api, skip) = split_token(next);
    let (third, next) = window(&ids, api.as_deref(), Some("api-2"), skip);
    assert_eq!(third, ids[50..]);
    assert_eq!(next.as_deref(), Some("0:api-2"), "then the API's next page");
    let (api, skip) = split_token(next);
    assert_eq!((api.as_deref(), skip), (Some("api-2"), 0));
    let (_, last) = window(&ids[..3], api.as_deref(), None, 0);
    assert_eq!(last, None, "no page remains");
}

#[tokio::test]
async fn a_page_of_builds_continues_from_the_token_and_returns_the_next() {
    let (codebuild, seen) = client(|operation, _| match operation {
        "ListBuildsForProject" => (
            200,
            json!({"ids": ["web-build:b2", "web-build:b1"], "nextToken": "api-3"}),
        ),
        other => answer(other, &[]),
    });
    let (rows, next) = codebuild
        .builds_page("web-build", Some("0:api-2".into()))
        .await
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(next.as_deref(), Some("0:api-3"));
    let seen = seen.lock().unwrap().clone();
    let list = seen
        .iter()
        .find(|(op, _)| op == "ListBuildsForProject")
        .unwrap();
    assert!(contains(&list.1, "api-2"), "the token goes to the API");
    assert!(!contains(&list.1, "0:api"), "not the offset");
}
