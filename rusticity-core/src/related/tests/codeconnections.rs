//! Related resources of a CodeConnections connection: its host. The
//! service speaks RPC v2 CBOR.
use super::*;
use crate::test_cbor::cbor;
use serde_json::{json, Value};

const CONNECTION: &str = "arn:aws:codeconnections:us-east-1:123456789012:connection/aaaa-1111";
const HOST: &str = "arn:aws:codeconnections:us-east-1:123456789012:host/h-1";

type Respond = fn(&str) -> (u16, Value);

async fn discover_with(respond: Respond) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let uri = request.uri().to_string();
        let operation = uri
            .rsplit("/operation/")
            .next()
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(operation.clone());
        let (status, reply) = respond(&operation);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/cbor")
            .header("smithy-protocol", "rpc-v2-cbor")
            .body(cbor(reply))
            .unwrap()
    });
    let source = Resource::from_arn(CONNECTION).unwrap();
    assert_eq!(source.kind, ResourceKind::CodeConnection);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

fn answer(operation: &str) -> (u16, Value) {
    match operation {
        "GetConnection" => (
            200,
            json!({"Connection": {"ConnectionName": "web", "ConnectionArn": CONNECTION,
                                  "ProviderType": "GitHubEnterpriseServer", "HostArn": HOST}}),
        ),
        _ => (
            400,
            json!({"__type": "com.amazonaws.codeconnections#AccessDeniedException", "Message": "no"}),
        ),
    }
}

#[test]
fn connections_have_related_resources() {
    assert!(supported(ResourceKind::CodeConnection));
}

#[tokio::test]
async fn a_connection_names_its_host() {
    let (resources, warnings, seen) = discover_with(answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(found, [(ResourceKind::Reference, "host/h-1")]);
    assert_eq!(seen, ["GetConnection"], "read-only");
}

#[tokio::test]
async fn a_connection_without_a_host_has_nothing_and_an_unreadable_one_fails_the_search() {
    let (resources, warnings, _) = discover_with(|operation| match operation {
        "GetConnection" => (
            200,
            json!({"Connection": {"ConnectionName": "web", "ConnectionArn": CONNECTION,
                                  "ProviderType": "GitHub"}}),
        ),
        other => answer(other),
    })
    .await;
    assert!(resources.is_empty() && warnings.is_empty(), "{resources:?}");

    let (resources, warnings, _) = discover_with(|_| answer("Other")).await;
    assert!(resources.is_empty(), "{resources:?}");
    assert!(
        warnings.iter().any(|w| w.contains("GetConnection")),
        "{warnings:?}"
    );
}
