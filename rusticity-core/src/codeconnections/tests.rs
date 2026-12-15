//! CodeConnections speaks RPC v2 CBOR: each reply is written here as JSON
//! and encoded with `crate::test_cbor`.
use super::Connection;
use crate::config::AwsConfig;
use crate::test_cbor::cbor;
use crate::CodeConnectionsClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

const GITHUB: &str = "arn:aws:codeconnections:us-east-2:123456789012:connection/aaaa-1111";
const HOST: &str = "arn:aws:codeconnections:us-east-2:123456789012:host/h-1";

fn contains(body: &[u8], text: &str) -> bool {
    body.windows(text.len()).any(|w| w == text.as_bytes())
}

fn github() -> Value {
    json!({"ConnectionName": "web", "ConnectionArn": GITHUB, "ProviderType": "GitHub",
           "OwnerAccountId": "123456789012", "ConnectionStatus": "AVAILABLE", "HostArn": HOST})
}

type Respond = fn(&str, &[u8]) -> (u16, Value);

fn denied(operation: &str) -> (u16, Value) {
    (
        400,
        json!({"__type": "com.amazonaws.codeconnections#AccessDeniedException",
               "Message": format!("not authorized: codeconnections:{operation}")}),
    )
}

fn answer(operation: &str, body: &[u8]) -> (u16, Value) {
    match operation {
        "ListConnections" if contains(body, "p2") => (
            200,
            json!({"Connections": [{"ConnectionName": "api",
                "ConnectionArn": "arn:aws:codeconnections:us-east-2:123456789012:connection/bbbb-2222",
                "ProviderType": "Bitbucket", "OwnerAccountId": "123456789012",
                "ConnectionStatus": "PENDING"}]}),
        ),
        "ListConnections" => (200, json!({"Connections": [github()], "NextToken": "p2"})),
        "GetConnection" => (200, json!({"Connection": github()})),
        "GetHost" => (
            200,
            json!({"Name": "ghes", "ProviderType": "GitHubEnterpriseServer",
                   "ProviderEndpoint": "https://git.example.com", "Status": "AVAILABLE"}),
        ),
        "ListTagsForResource" => (
            200,
            json!({"Tags": [{"Key": "team", "Value": "web"}, {"Key": "app", "Value": "site"}]}),
        ),
        other => denied(other),
    }
}

type Calls = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

fn client(respond: Respond) -> (CodeConnectionsClient, Calls) {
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
    (CodeConnectionsClient::new(config), seen)
}

#[tokio::test]
async fn connections_are_every_page_by_name_with_their_columns() {
    let (codeconnections, seen) = client(answer);
    let connections = codeconnections.list_connections().await.unwrap();
    let names: Vec<&str> = connections.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["api", "web"]);
    assert_eq!(
        connections[1],
        Connection {
            name: "web".into(),
            arn: GITHUB.into(),
            provider: "GitHub".into(),
            status: "AVAILABLE".into(),
            owner_account: "123456789012".into(),
            host_arn: HOST.into(),
        }
    );
    assert_eq!(connections[0].status, "PENDING");
    assert_eq!(seen.lock().unwrap().len(), 2, "every page");
}

#[tokio::test]
async fn a_page_reads_the_connection_and_its_tags() {
    let (codeconnections, seen) = client(answer);
    let detail = codeconnections.connection_details(GITHUB).await.unwrap();
    assert_eq!(detail.connection.name, "web");
    let host = detail.host.unwrap().unwrap();
    assert_eq!(
        (
            host.name.as_str(),
            host.endpoint.as_str(),
            host.status.as_str()
        ),
        ("ghes", "https://git.example.com", "AVAILABLE")
    );
    assert_eq!(
        detail.tags,
        Ok(vec![
            ("app".into(), "site".into()),
            ("team".into(), "web".into())
        ])
    );
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter()
            .all(|(op, _)| op.starts_with("Get") || op.starts_with("List")),
        "read-only: {seen:?}"
    );
    assert!(
        seen.iter()
            .filter(|(op, _)| op != "GetHost")
            .all(|(_, body)| contains(body, GITHUB)),
        "by its ARN"
    );
    let host = seen.iter().find(|(op, _)| op == "GetHost").unwrap();
    assert!(contains(&host.1, HOST), "the host by its ARN");
}

#[tokio::test]
async fn a_failed_tag_read_keeps_the_page_and_a_failed_connection_fails_it() {
    let (codeconnections, _) = client(|operation, body| match operation {
        "ListTagsForResource" => denied(operation),
        _ => answer(operation, body),
    });
    let detail = codeconnections.connection_details(GITHUB).await.unwrap();
    assert_eq!(detail.connection.provider, "GitHub");
    assert!(detail
        .tags
        .unwrap_err()
        .starts_with("CodeConnections ListTagsForResource"));

    let (codeconnections, _) = client(|operation, _| denied(operation));
    let error = codeconnections
        .list_connections()
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("CodeConnections ListConnections"),
        "{error}"
    );
    let error = codeconnections
        .connection_details(GITHUB)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("CodeConnections GetConnection"),
        "{error}"
    );

    let (codeconnections, _) = client(|operation, body| match operation {
        "GetConnection" => (200, json!({})),
        _ => answer(operation, body),
    });
    let error = codeconnections
        .connection_details("gone")
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("not found or not accessible: gone"),
        "{error}"
    );
}
