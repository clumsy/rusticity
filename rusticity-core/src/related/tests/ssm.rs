//! Related resources of a Systems Manager parameter: the KMS key of a
//! SecureString parameter, by alias, key ID or key ARN. Never its value.
use super::*;

const NAME: &str = "/app/db/url";
const KEY_ARN: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";
const DENIED: &str = r#"{"__type":"AccessDeniedException","message":"User is not authorized to perform: kms:DescribeKey"}"#;

/// One parameter of `type_` whose metadata names `key`, if any.
fn parameters(type_: &str, key: Option<&str>) -> String {
    let key = key.map_or(String::new(), |k| format!(r#","KeyId":"{k}""#));
    format!(
        r#"{{"Parameters":[{{"Name":"{NAME}","Type":"{type_}","Version":2,"Tier":"Standard"{key}}}]}}"#
    )
}

/// Discover what the parameter names, answering DescribeParameters with
/// `parameters` and DescribeKey with `describe_key`; every call, in order.
async fn discover_with(
    parameters: String,
    describe_key: (u16, String),
) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let config = test_config(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap())
            .unwrap()
            .to_string();
        seen.lock().unwrap().push(format!("{target} {body}"));
        let (status, answer) = match target.as_str() {
            "AmazonSSM.DescribeParameters" => (200, parameters.clone()),
            "TrentService.DescribeKey" => describe_key.clone(),
            _ => (400, r#"{"__type":"UnexpectedCall"}"#.to_string()),
        };
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(&format!(
        "arn:aws:ssm:us-east-1:123456789012:parameter{NAME}"
    ))
    .unwrap();
    assert_eq!(source.kind, ResourceKind::Parameter);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let calls = calls.lock().unwrap().clone();
    (resources, warnings, calls)
}

fn described() -> (u16, String) {
    (
        200,
        format!(
            r#"{{"KeyMetadata":{{"KeyId":"1234abcd-12ab-34cd-56ef-1234567890ab","Arn":"{KEY_ARN}"}}}}"#
        ),
    )
}

fn targets(calls: &[String]) -> Vec<&str> {
    calls
        .iter()
        .map(|c| c.split(' ').next().unwrap_or_default())
        .collect()
}

#[test]
fn parameters_have_related_resources() {
    assert!(supported(ResourceKind::Parameter));
}

#[tokio::test]
async fn an_alias_opens_the_key_it_names_by_that_alias() {
    let (resources, warnings, calls) = discover_with(
        parameters("SecureString", Some("alias/aws/ssm")),
        described(),
    )
    .await;
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(resources.len(), 1, "{resources:?}");
    let key = &resources[0];
    assert_eq!(key.kind, ResourceKind::Key);
    assert_eq!(key.id, "1234abcd-12ab-34cd-56ef-1234567890ab");
    assert_eq!(key.arn, KEY_ARN);
    assert_eq!(key.name, "alias/aws/ssm");
    assert_eq!(
        targets(&calls),
        ["AmazonSSM.DescribeParameters", "TrentService.DescribeKey"],
        "never a value: {calls:?}"
    );
    assert!(
        calls[0].contains(r#""Values":["/app/db/url"]"#),
        "only that name: {calls:?}"
    );
    assert!(calls[1].contains(r#""KeyId":"alias/aws/ssm""#), "{calls:?}");
}

#[tokio::test]
async fn a_key_arn_needs_no_kms_call() {
    let (resources, _, calls) =
        discover_with(parameters("SecureString", Some(KEY_ARN)), described()).await;
    assert_eq!(resources.len(), 1);
    assert_eq!(resources[0].kind, ResourceKind::Key);
    assert_eq!(resources[0].arn, KEY_ARN);
    assert_eq!(targets(&calls), ["AmazonSSM.DescribeParameters"]);
}

#[tokio::test]
async fn a_plain_parameter_names_nothing() {
    let (resources, warnings, calls) = discover_with(parameters("String", None), described()).await;
    assert!(resources.is_empty() && warnings.is_empty());
    assert_eq!(targets(&calls), ["AmazonSSM.DescribeParameters"]);
}

#[tokio::test]
async fn a_key_that_cannot_be_read_says_why() {
    let (resources, warnings, _) = discover_with(
        parameters("SecureString", Some("alias/team")),
        (400, DENIED.to_string()),
    )
    .await;
    assert!(resources.is_empty());
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("DescribeKey") && w.contains("not authorized")),
        "{warnings:?}"
    );
}
