//! CodeArtifact is REST-JSON: the mock answers by method and path.
use super::{ExternalConnection, Package, Repository};
use crate::config::AwsConfig;
use crate::CodeArtifactClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const ARN: &str = "arn:aws:codeartifact:us-east-2:123456789012:repository/acme/web";
const KEY: &str = "arn:aws:kms:us-east-2:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";

fn summary(domain: &str, name: &str, created: i64) -> String {
    format!(
        r#"{{"name":"{name}","administratorAccount":"123456789012","domainName":"{domain}","domainOwner":"123456789012",
"arn":"arn:aws:codeartifact:us-east-2:123456789012:repository/{domain}/{name}","description":"The {name} repo","createdTime":{created}}}"#
    )
}

fn denied(path: &str) -> (u16, String) {
    (403, format!(r#"{{"message":"not authorized: {path}"}}"#))
}

type Respond = fn(&str, &str, &str) -> (u16, String);

/// `(status, body)` by method, path and query.
fn answer(method: &str, path: &str, query: &str) -> (u16, String) {
    match (method, path) {
        ("POST", "/v1/repositories") if query.contains("next-token=t2") => (
            200,
            format!(
                r#"{{"repositories":[{}]}}"#,
                summary("acme", "api", 1700003600)
            ),
        ),
        ("POST", "/v1/repositories") => (
            200,
            format!(
                r#"{{"repositories":[{},{}],"nextToken":"t2"}}"#,
                summary("acme", "web", 1700000000),
                summary("aaa", "zed", 1700000000)
            ),
        ),
        ("GET", "/v1/repository") => (
            200,
            format!(
                r#"{{"repository":{{"name":"web","administratorAccount":"123456789012","domainName":"acme","domainOwner":"123456789012",
"arn":"{ARN}","description":"The public web repo","createdTime":1700000000,
"upstreams":[{{"repositoryName":"npm-store"}},{{"repositoryName":"shared"}}],
"externalConnections":[{{"externalConnectionName":"public:npmjs","packageFormat":"npm","status":"AVAILABLE"}}]}}}}"#
            ),
        ),
        ("POST", "/v1/packages") if query.contains("next-token=p2") => (
            200,
            r#"{"packages":[{"format":"maven","namespace":"org.acme","package":"core"}]}"#.into(),
        ),
        ("POST", "/v1/packages") => (
            200,
            r#"{"packages":[{"format":"npm","namespace":"acme","package":"widgets",
"originConfiguration":{"restrictions":{"publish":"ALLOW","upstream":"BLOCK"}}}],"nextToken":"p2"}"#
                .into(),
        ),
        ("POST", "/v1/tags") => (
            200,
            r#"{"tags":[{"key":"team","value":"web"},{"key":"app","value":"site"}]}"#.into(),
        ),
        ("GET", "/v1/domain") => (
            200,
            format!(
                r#"{{"domain":{{"name":"acme","owner":"123456789012","encryptionKey":"{KEY}","status":"Active"}}}}"#
            ),
        ),
        _ => denied(path),
    }
}

type Calls = Arc<Mutex<Vec<String>>>;

fn client(respond: Respond) -> (CodeArtifactClient, Calls) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let method = request.method().to_string();
        let path = request.uri().path().to_string();
        let query = request.uri().query().unwrap_or_default().to_string();
        log.lock().unwrap().push(format!("{method} {path}?{query}"));
        let (status, body) = respond(&method, &path, &query);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(body)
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
    (CodeArtifactClient::new(config), seen)
}

fn web() -> Repository {
    Repository {
        id: "acme/web".into(),
        name: "web".into(),
        domain: "acme".into(),
        domain_owner: "123456789012".into(),
        arn: ARN.into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn repositories_are_every_page_by_domain_then_name() {
    let (codeartifact, seen) = client(answer);
    let repositories = codeartifact.list_repositories().await.unwrap();
    let ids: Vec<&str> = repositories.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["aaa/zed", "acme/api", "acme/web"]);
    assert_eq!(
        repositories[2],
        Repository {
            id: "acme/web".into(),
            name: "web".into(),
            domain: "acme".into(),
            domain_owner: "123456789012".into(),
            description: "The web repo".into(),
            arn: ARN.into(),
            administrator_account: "123456789012".into(),
            created: "2023-11-14 22:13:20 (UTC)".into(),
        }
    );
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "every page: {seen:?}");
}

#[tokio::test]
async fn a_page_reads_upstreams_connections_packages_and_its_tab_the_tags() {
    let (codeartifact, seen) = client(answer);
    let mut detail = codeartifact.repository_details(&web()).await.unwrap();
    assert_eq!(detail.tags, None, "read by its tab");
    detail.tags = Some(codeartifact.tags(&web().arn).await);
    assert_eq!(detail.repository.description, "The public web repo");
    assert_eq!(detail.repository.id, "acme/web");
    assert_eq!(detail.upstreams, ["npm-store", "shared"]);
    let domain = detail.domain.unwrap();
    assert_eq!(domain.encryption_key, KEY);
    assert_eq!(domain.status, "Active");
    assert_eq!(
        detail.external_connections,
        [ExternalConnection {
            name: "public:npmjs".into(),
            format: "npm".into(),
            status: "AVAILABLE".into(),
        }]
    );
    assert_eq!(
        detail.packages,
        Ok(vec![
            Package {
                format: "maven".into(),
                namespace: "org.acme".into(),
                name: "core".into(),
                publish: String::new(),
                upstream: String::new(),
            },
            Package {
                format: "npm".into(),
                namespace: "acme".into(),
                name: "widgets".into(),
                publish: "ALLOW".into(),
                upstream: "BLOCK".into(),
            },
        ])
    );
    assert_eq!(
        detail.tags,
        Some(Ok(vec![
            ("app".into(), "site".into()),
            ("team".into(), "web".into())
        ]))
    );
    let seen = seen.lock().unwrap().clone();
    let describe = seen.iter().find(|c| c.contains("/v1/repository")).unwrap();
    assert!(
        describe.contains("domain=acme") && describe.contains("repository=web"),
        "{describe}"
    );
    assert!(
        seen.iter().all(|c| c.starts_with("GET")
            || c.contains("/v1/packages")
            || c.contains("/v1/tags")
            || c.contains("/v1/repositories")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn failed_sections_keep_the_page_and_a_failed_repository_fails_it() {
    let (codeartifact, _) = client(|method, path, query| match path {
        "/v1/packages" | "/v1/tags" | "/v1/domain" => denied(path),
        _ => answer(method, path, query),
    });
    let detail = codeartifact.repository_details(&web()).await.unwrap();
    assert_eq!(detail.upstreams.len(), 2, "the rest stays");
    assert!(detail
        .domain
        .unwrap_err()
        .starts_with("CodeArtifact DescribeDomain"));
    assert!(detail
        .packages
        .unwrap_err()
        .starts_with("CodeArtifact ListPackages"));
    assert!(codeartifact
        .tags(&web().arn)
        .await
        .unwrap_err()
        .starts_with("CodeArtifact ListTagsForResource"));

    let (codeartifact, _) = client(|_, path, _| denied(path));
    let error = codeartifact
        .list_repositories()
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("CodeArtifact ListRepositories"),
        "{error}"
    );
    let error = codeartifact
        .repository_details(&web())
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("CodeArtifact DescribeRepository"),
        "{error}"
    );

    let (codeartifact, _) = client(|method, path, query| match path {
        "/v1/repository" => (200, "{}".into()),
        _ => answer(method, path, query),
    });
    let error = codeartifact
        .repository_details(&web())
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("not found or not accessible: acme/web"),
        "{error}"
    );
}

#[tokio::test]
async fn references_are_the_domain_key_and_the_upstream_repositories() {
    let (codeartifact, _) = client(answer);
    let arns = codeartifact
        .references("acme", "123456789012", "web")
        .await
        .unwrap();
    assert_eq!(
        arns,
        [
            KEY,
            "arn:aws:codeartifact:us-east-2:123456789012:repository/acme/npm-store",
            "arn:aws:codeartifact:us-east-2:123456789012:repository/acme/shared",
        ]
    );
}
