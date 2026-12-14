//! Related resources of an Athena workgroup: its result bucket, key and
//! execution role.
use super::*;

const WORKGROUP: &str = "arn:aws:athena:us-east-1:123456789012:workgroup/primary";

async fn discover_with(respond: fn(&str) -> (u16, String)) -> (Vec<Resource>, Vec<String>) {
    let config = test_config(move |request| {
        let uri = request.uri().to_string();
        let (status, answer) = respond(&uri);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(WORKGROUP).unwrap();
    assert_eq!(source.kind, ResourceKind::Workgroup);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    (resources, warnings)
}

fn workgroup(uri: &str) -> (u16, String) {
    assert!(
        uri.contains("/workgroups/primary"),
        "read-only, one read: {uri}"
    );
    (
        200,
        r#"{"WorkGroup":{"Name":"primary","State":"ENABLED",
"Configuration":{"ResultConfiguration":{"OutputLocation":"s3://athena-results/primary/",
 "EncryptionConfiguration":{"EncryptionOption":"SSE_KMS","KmsKey":"arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab"}},
 "ExecutionRole":"arn:aws:iam::123456789012:role/athena-spark"}}}"#
            .into(),
    )
}

#[test]
fn athena_workgroups_have_related_resources() {
    assert!(supported(ResourceKind::Workgroup));
}

#[tokio::test]
async fn a_workgroup_names_its_key_result_bucket_and_role() {
    let (resources, warnings) = discover_with(workgroup).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> =
        resources.iter().map(|r| (r.kind, r.id.as_str())).collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
            (ResourceKind::Bucket, "athena-results"),
            (ResourceKind::Role, "athena-spark"),
        ]
    );
}

#[tokio::test]
async fn a_workgroup_with_no_settings_names_nothing_and_a_gone_one_warns() {
    let (resources, warnings) = discover_with(|_| {
        (
            200,
            r#"{"WorkGroup":{"Name":"primary","State":"ENABLED"}}"#.into(),
        )
    })
    .await;
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(resources.is_empty(), "{resources:?}");

    let (resources, warnings) = discover_with(|_| {
        (
            400,
            r#"{"__type":"InvalidRequestException","Message":"WorkGroup is not found."}"#.into(),
        )
    })
    .await;
    assert!(resources.is_empty());
    assert!(
        warnings.iter().any(|w| w.contains("GetWorkGroup")),
        "{warnings:?}"
    );
}
