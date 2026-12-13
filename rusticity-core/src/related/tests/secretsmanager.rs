//! Related resources of a secret: the KMS key that encrypts it, by alias,
//! key ID or key ARN, and its rotation function. Never its value.
use super::*;

const SECRET: &str = "arn:aws:secretsmanager:us-east-1:123456789012:secret:prod/db-AbCdEf";
const KEY_ARN: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";
const ROTATION: &str = "arn:aws:lambda:us-east-1:123456789012:function:rotate-db";

/// Discover what the secret uses, DescribeSecret returning `secret`; every
/// call as `target body`.
async fn discover_with(secret: String) -> (Vec<Resource>, Vec<String>, Vec<String>) {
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
        let described = format!(r#"{{"KeyMetadata":{{"KeyId":"1234","Arn":"{KEY_ARN}"}}}}"#);
        let (status, answer) = match target.as_str() {
            "secretsmanager.DescribeSecret" => (200, secret.clone()),
            "TrentService.DescribeKey" => (200, described),
            _ => (400, r#"{"__type":"UnexpectedCall"}"#.to_string()),
        };
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(SECRET).unwrap();
    assert_eq!(source.kind, ResourceKind::Secret);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let calls = calls.lock().unwrap().clone();
    (resources, warnings, calls)
}

fn targets(calls: &[String]) -> Vec<&str> {
    calls
        .iter()
        .map(|c| c.split(' ').next().unwrap_or_default())
        .collect()
}

#[test]
fn secrets_have_related_resources() {
    assert!(supported(ResourceKind::Secret));
}

#[tokio::test]
async fn a_secret_names_its_key_by_alias_and_its_rotation_function() {
    let secret = format!(
        r#"{{"ARN":"{SECRET}","Name":"prod/db","KmsKeyId":"alias/app","RotationEnabled":true,"RotationLambdaARN":"{ROTATION}"}}"#
    );
    let (resources, warnings, calls) = discover_with(secret).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.id.as_str(), r.name.as_str()))
        .collect();
    let key_id = "1234abcd-12ab-34cd-56ef-1234567890ab";
    assert_eq!(
        found,
        [
            (ResourceKind::Key, key_id, "alias/app"),
            (ResourceKind::Function, "rotate-db", "rotate-db"),
        ]
    );
    assert_eq!(
        targets(&calls),
        ["secretsmanager.DescribeSecret", "TrentService.DescribeKey"],
        "never GetSecretValue"
    );
    assert!(calls[0].contains(SECRET), "by its full ARN: {calls:?}");
    assert!(calls[1].contains("alias/app"), "{calls:?}");
}

#[tokio::test]
async fn a_secret_with_no_key_of_its_own_uses_the_secrets_manager_key() {
    let secret = format!(r#"{{"ARN":"{SECRET}","Name":"prod/db"}}"#);
    let (resources, _, calls) = discover_with(secret).await;
    assert_eq!(resources.len(), 1, "no rotation function");
    assert_eq!(resources[0].kind, ResourceKind::Key);
    assert_eq!(resources[0].name, "alias/aws/secretsmanager");
    assert!(calls[1].contains("alias/aws/secretsmanager"), "{calls:?}");
}

#[tokio::test]
async fn a_key_arn_needs_no_describe_key() {
    let secret = format!(r#"{{"ARN":"{SECRET}","KmsKeyId":"{KEY_ARN}"}}"#);
    let (resources, _, calls) = discover_with(secret).await;
    assert_eq!(targets(&calls), ["secretsmanager.DescribeSecret"]);
    assert_eq!(resources[0].arn, KEY_ARN);
}
