use super::{Branch, PullRequest, Repository, RepositoryDetail};
use crate::config::AwsConfig;
use crate::CodeCommitClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const ARN: &str = "arn:aws:codecommit:us-east-2:999999999999:web";

fn web() -> String {
    format!(
        r#"{{"accountId":"999999999999","repositoryId":"id-web","repositoryName":"web","repositoryDescription":"The site",
"defaultBranch":"main","lastModifiedDate":1700000600,"creationDate":1700000000,
"cloneUrlHttp":"https://git-codecommit.us-east-2.amazonaws.com/v1/repos/web",
"cloneUrlSsh":"ssh://git-codecommit.us-east-2.amazonaws.com/v1/repos/web","Arn":"{ARN}","kmsKeyId":"alias/aws/codecommit"}}"#
    )
}

fn denied(operation: &str) -> (u16, String) {
    (
        400,
        format!(
            r#"{{"__type":"AccessDeniedException","message":"not allowed: codecommit:{operation}"}}"#
        ),
    )
}

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "ListRepositories" if body.contains("t2") => (
            200,
            r#"{"repositories":[{"repositoryName":"api","repositoryId":"id-api"}]}"#.into(),
        ),
        "ListRepositories" => (
            200,
            r#"{"repositories":[{"repositoryName":"web","repositoryId":"id-web"}],"nextToken":"t2"}"#
                .into(),
        ),
        "BatchGetRepositories" => (
            200,
            format!(
                r#"{{"repositories":[{},{{"repositoryName":"api","repositoryId":"id-api"}}]}}"#,
                web()
            ),
        ),
        "GetRepository" => (200, format!(r#"{{"repositoryMetadata":{}}}"#, web())),
        "ListBranches" => (200, r#"{"branches":["main","dev"]}"#.into()),
        "GetBranch" if body.contains("dev") => (
            200,
            r#"{"branch":{"branchName":"dev","commitId":"bbb222"}}"#.into(),
        ),
        "GetBranch" => (
            200,
            r#"{"branch":{"branchName":"main","commitId":"aaa111"}}"#.into(),
        ),
        "ListPullRequests" => (200, r#"{"pullRequestIds":["7","12"]}"#.into()),
        "GetPullRequest" => {
            let id = if body.contains('7') { "7" } else { "12" };
            (
                200,
                format!(
                    r#"{{"pullRequest":{{"pullRequestId":"{id}","title":"Fix {id}","pullRequestStatus":"OPEN",
"authorArn":"arn:aws:iam::999999999999:user/alex","creationDate":1700000000,"lastActivityDate":1700000600,
"pullRequestTargets":[{{"repositoryName":"web","sourceReference":"refs/heads/dev","destinationReference":"refs/heads/main"}}]}}}}"#
                ),
            )
        }
        "GetRepositoryTriggers" => (
            200,
            r#"{"configurationId":"c","triggers":[{"name":"notify","destinationArn":"arn:aws:sns:us-east-2:999999999999:pushes","customData":"x","branches":["main"],"events":["all"]},{"name":"all","destinationArn":"arn:aws:lambda:us-east-2:999999999999:function:hook","events":["updateReference","createReference"]}]}"#.into(),
        ),
        "ListAssociatedApprovalRuleTemplatesForRepository" => (
            200,
            r#"{"approvalRuleTemplateNames":["two-reviewers","one-reviewer"]}"#.into(),
        ),
        "ListTagsForResource" => (200, r#"{"tags":{"team":"web","env":"prod"}}"#.into()),
        other => denied(other),
    }
}

type Respond = fn(&str, &str) -> (u16, String);

fn client(respond: Respond) -> (CodeCommitClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("CodeCommit_20150413."))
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
        .region(aws_config::Region::new("us-east-2"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "999999999999");
    (CodeCommitClient::new(config), seen)
}

#[tokio::test]
async fn repositories_are_every_page_by_name_with_their_columns() {
    let (codecommit, seen) = client(answer);
    let repositories = codecommit.list_repositories().await.unwrap();
    let names: Vec<&str> = repositories.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["api", "web"]);
    assert_eq!(
        repositories[1],
        Repository {
            name: "web".into(),
            id: "id-web".into(),
            arn: ARN.into(),
            description: "The site".into(),
            default_branch: "main".into(),
            last_modified: "2023-11-14 22:23:20 (UTC)".into(),
            created: "2023-11-14 22:13:20 (UTC)".into(),
            clone_url_http: "https://git-codecommit.us-east-2.amazonaws.com/v1/repos/web".into(),
            clone_url_ssh: "ssh://git-codecommit.us-east-2.amazonaws.com/v1/repos/web".into(),
            kms_key_id: "alias/aws/codecommit".into(),
        }
    );
    let seen = seen.lock().unwrap().clone();
    let lists = seen
        .iter()
        .filter(|c| c.starts_with("ListRepositories"))
        .count();
    let batches = seen.iter().filter(|c| c.starts_with("BatchGet")).count();
    assert_eq!((lists, batches), (2, 1), "{seen:?}");
}

/// The page of the repository `name`, then the own read of each of its
/// tabs.
async fn with_tabs(codecommit: &CodeCommitClient, name: &str) -> RepositoryDetail {
    let mut detail = codecommit.repository_details(name).await.unwrap();
    detail.pull_requests = Some(codecommit.pull_requests(name).await);
    detail.triggers = Some(codecommit.triggers(name).await);
    detail.approval_templates = Some(codecommit.approval_templates(name).await);
    detail.tags = Some(codecommit.tags(&detail.repository.arn).await);
    detail
}

#[tokio::test]
async fn a_page_reads_branches_and_each_tab_its_open_pull_requests_and_tags() {
    let (codecommit, seen) = client(answer);
    let detail = codecommit.repository_details("web").await.unwrap();
    assert_eq!(
        (&detail.pull_requests, &detail.triggers, &detail.tags),
        (&None, &None, &None),
        "each read by its tab"
    );
    let detail = with_tabs(&codecommit, "web").await;
    assert_eq!(detail.repository.arn, ARN);
    assert_eq!(
        detail.branches,
        Ok(vec![
            Branch {
                name: "dev".into(),
                commit_id: "bbb222".into(),
                default: false
            },
            Branch {
                name: "main".into(),
                commit_id: "aaa111".into(),
                default: true
            },
        ])
    );
    let pull_requests = detail.pull_requests.unwrap().unwrap();
    let ids: Vec<&str> = pull_requests.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["12", "7"], "newest first");
    assert_eq!(
        pull_requests[1],
        PullRequest {
            id: "7".into(),
            title: "Fix 7".into(),
            status: "OPEN".into(),
            author_arn: "arn:aws:iam::999999999999:user/alex".into(),
            created: "2023-11-14 22:13:20 (UTC)".into(),
            last_activity: "2023-11-14 22:23:20 (UTC)".into(),
            source: "refs/heads/dev".into(),
            destination: "refs/heads/main".into(),
        }
    );
    let triggers = detail.triggers.unwrap().unwrap();
    assert_eq!(
        triggers[0],
        super::Trigger {
            name: "notify".into(),
            destination: "arn:aws:sns:us-east-2:999999999999:pushes".into(),
            custom_data: "x".into(),
            branches: vec!["main".into()],
            events: vec!["all".into()],
        }
    );
    assert_eq!(triggers[1].events, ["updateReference", "createReference"]);
    assert_eq!(
        detail.approval_templates,
        Some(Ok(vec!["one-reviewer".into(), "two-reviewers".into()])),
        "by name"
    );
    assert_eq!(
        detail.tags,
        Some(Ok(vec![
            ("env".into(), "prod".into()),
            ("team".into(), "web".into())
        ]))
    );
    let seen = seen.lock().unwrap().clone();
    let list = seen
        .iter()
        .find(|c| c.starts_with("ListPullRequests"))
        .unwrap();
    assert!(list.contains("OPEN"), "{list}");
    assert!(
        seen.iter().all(|c| {
            let op = c.split(' ').next().unwrap();
            op.starts_with("Get") || op.starts_with("List")
        }),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn failed_sections_keep_the_page_and_a_failed_repository_fails_it() {
    let (codecommit, _) = client(|operation, body| match operation {
        "ListBranches" | "ListTagsForResource" => denied(operation),
        "GetPullRequest" => denied(operation),
        _ => answer(operation, body),
    });
    let detail = with_tabs(&codecommit, "web").await;
    assert_eq!(detail.repository.name, "web");
    assert!(detail
        .branches
        .unwrap_err()
        .starts_with("CodeCommit ListBranches"));
    assert!(detail
        .pull_requests
        .unwrap()
        .unwrap_err()
        .starts_with("CodeCommit GetPullRequest"));
    assert!(detail
        .tags
        .unwrap()
        .unwrap_err()
        .starts_with("CodeCommit ListTagsForResource"));

    let (codecommit, _) = client(|operation, _| denied(operation));
    let error = codecommit
        .list_repositories()
        .await
        .unwrap_err()
        .to_string();
    assert!(error.starts_with("CodeCommit ListRepositories"), "{error}");
    let error = codecommit
        .repository_details("web")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.starts_with("CodeCommit GetRepository"), "{error}");

    let (codecommit, _) = client(|operation, body| match operation {
        "GetRepository" => (200, "{}".into()),
        _ => answer(operation, body),
    });
    let error = codecommit.repository("gone").await.unwrap_err().to_string();
    assert!(
        error.contains("not found or not accessible: gone"),
        "{error}"
    );
}
