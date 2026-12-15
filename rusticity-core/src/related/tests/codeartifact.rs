//! Related resources of a CodeArtifact repository: the KMS key of its
//! domain and its upstream repositories. CodeArtifact is REST-JSON.
use super::*;

const WEB: &str = "arn:aws:codeartifact:us-east-1:123456789012:repository/acme/web";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";

type Respond = fn(&str, &str) -> (u16, String);

async fn discover_with(respond: Respond) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let method = request.method().to_string();
        let path = request.uri().path().to_string();
        let query = request.uri().query().unwrap_or_default().to_string();
        log.lock().unwrap().push(format!("{method} {path}?{query}"));
        let (status, answer) = respond(&path, &query);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(WEB).unwrap();
    assert_eq!(source.kind, ResourceKind::CodeArtifactRepository);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

fn answer(path: &str, _query: &str) -> (u16, String) {
    match path {
        "/v1/repository" => (
            200,
            format!(
                r#"{{"repository":{{"name":"web","domainName":"acme","domainOwner":"123456789012","arn":"{WEB}",
"upstreams":[{{"repositoryName":"npm-store"}},{{"repositoryName":"shared"}}]}}}}"#
            ),
        ),
        "/v1/domain" => (
            200,
            format!(
                r#"{{"domain":{{"name":"acme","owner":"123456789012","encryptionKey":"{KEY}"}}}}"#
            ),
        ),
        _ => (403, r#"{"message":"not authorized"}"#.into()),
    }
}

#[test]
fn repositories_have_related_resources() {
    assert!(supported(ResourceKind::CodeArtifactRepository));
}

#[tokio::test]
async fn a_repository_names_its_domain_key_and_upstreams_once_each() {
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
            (ResourceKind::CodeArtifactRepository, "acme/npm-store"),
            (ResourceKind::CodeArtifactRepository, "acme/shared"),
        ]
    );
    let describe = seen.iter().find(|c| c.contains("/v1/repository")).unwrap();
    assert!(
        describe.contains("domain=acme") && describe.contains("domain-owner=123456789012"),
        "{describe}"
    );
    assert!(
        seen.iter().all(|c| c.starts_with("GET")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn an_unreadable_domain_fails_the_search() {
    let (resources, warnings, _) = discover_with(|path, query| match path {
        "/v1/domain" => (403, r#"{"message":"not authorized"}"#.into()),
        _ => answer(path, query),
    })
    .await;
    assert!(resources.is_empty(), "{resources:?}");
    assert!(
        warnings.iter().any(|w| w.contains("DescribeDomain")),
        "{warnings:?}"
    );
}
