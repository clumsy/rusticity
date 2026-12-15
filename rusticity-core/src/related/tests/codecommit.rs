//! Related resources of a CodeCommit repository: its KMS key and the
//! topics and functions its triggers call.
use super::*;

const WEB: &str = "arn:aws:codecommit:us-east-1:123456789012:web";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";
const TOPIC: &str = "arn:aws:sns:us-east-1:123456789012:pushes";
const FUNCTION: &str = "arn:aws:lambda:us-east-1:123456789012:function:notify";

type Respond = fn(&str, &str) -> (u16, String);

async fn discover_with(respond: Respond) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("CodeCommit_20150413."))
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(format!("{target} {body}"));
        let (status, answer) = respond(&target, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(WEB).unwrap();
    assert_eq!(source.kind, ResourceKind::CodeCommitRepository);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

fn answer(target: &str, _body: &str) -> (u16, String) {
    match target {
        "GetRepository" => (
            200,
            format!(
                r#"{{"repositoryMetadata":{{"repositoryName":"web","repositoryId":"id-web","Arn":"{WEB}","kmsKeyId":"{KEY}"}}}}"#
            ),
        ),
        "GetRepositoryTriggers" => (
            200,
            format!(
                r#"{{"configurationId":"c","triggers":[
{{"name":"notify","destinationArn":"{TOPIC}","events":["all"]}},
{{"name":"hook","destinationArn":"{FUNCTION}","events":["all"]}},
{{"name":"again","destinationArn":"{TOPIC}","events":["all"]}}]}}"#
            ),
        ),
        _ => (
            400,
            r#"{"__type":"AccessDeniedException","message":"not authorized"}"#.into(),
        ),
    }
}

#[test]
fn repositories_have_related_resources() {
    assert!(supported(ResourceKind::CodeCommitRepository));
}

#[tokio::test]
async fn a_repository_names_its_key_and_what_its_triggers_call_once_each() {
    let (resources, warnings, seen) = discover_with(answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
            (ResourceKind::Topic, "pushes"),
            (ResourceKind::Function, "notify"),
        ]
    );
    assert!(
        seen.iter().all(|c| c.starts_with("Get")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn the_aws_managed_key_is_no_resource_and_a_denied_read_fails_the_search() {
    let (resources, warnings, _) = discover_with(|target, body| match target {
        "GetRepository" => (
            200,
            r#"{"repositoryMetadata":{"repositoryName":"web","kmsKeyId":"alias/aws/codecommit"}}"#
                .into(),
        ),
        _ => answer(target, body),
    })
    .await;
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(resources.len(), 2, "{resources:?}");

    let (resources, warnings, _) = discover_with(|target, body| match target {
        "GetRepositoryTriggers" => (
            400,
            r#"{"__type":"AccessDeniedException","message":"not authorized"}"#.into(),
        ),
        _ => answer(target, body),
    })
    .await;
    assert!(resources.is_empty(), "{resources:?}");
    assert!(
        warnings.iter().any(|w| w.contains("GetRepositoryTriggers")),
        "{warnings:?}"
    );
}
