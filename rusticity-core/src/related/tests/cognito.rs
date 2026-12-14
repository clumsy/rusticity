//! Related resources of a user pool: its Lambda triggers, the KMS key of
//! its custom senders, its SMS role, SES identity and group roles.
use super::*;

const POOL: &str = "arn:aws:cognito-idp:us-east-1:123456789012:userpool/us-east-1_Web123";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";
const SIGN_UP: &str = "arn:aws:lambda:us-east-1:123456789012:function:pre-sign-up";
const TOKEN: &str = "arn:aws:lambda:us-east-1:123456789012:function:pre-token";
const SMS_ROLE: &str = "arn:aws:iam::123456789012:role/cognito-sms";
const SES: &str = "arn:aws:ses:us-east-1:123456789012:identity/example.com";
const ADMINS: &str = "arn:aws:iam::123456789012:role/admins";

fn pool() -> String {
    format!(
        r#"{{"UserPool":{{"Id":"us-east-1_Web123","Name":"web","Arn":"{POOL}",
"LambdaConfig":{{"PreSignUp":"{SIGN_UP}","PreTokenGeneration":"{TOKEN}",
"PreTokenGenerationConfig":{{"LambdaVersion":"V2_0","LambdaArn":"{TOKEN}"}},"KMSKeyID":"{KEY}"}},
"SmsConfiguration":{{"SnsCallerArn":"{SMS_ROLE}"}},
"EmailConfiguration":{{"SourceArn":"{SES}","EmailSendingAccount":"DEVELOPER"}}}}}}"#
    )
}

fn groups() -> String {
    format!(
        r#"{{"Groups":[{{"GroupName":"admins","RoleArn":"{ADMINS}"}},{{"GroupName":"readers"}},{{"GroupName":"ops","RoleArn":"{ADMINS}"}}]}}"#
    )
}

/// Discover what the pool uses, `respond` answering each operation; every
/// call as `operation body`.
async fn discover_with(
    respond: fn(&str) -> (u16, String),
) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let config = test_config(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("AWSCognitoIdentityProviderService."))
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap())
            .unwrap()
            .to_string();
        seen.lock().unwrap().push(format!("{operation} {body}"));
        let (status, answer) = respond(&operation);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(POOL).unwrap();
    assert_eq!(source.kind, ResourceKind::UserPool);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let calls = calls.lock().unwrap().clone();
    (resources, warnings, calls)
}

fn denied(operation: &str) -> String {
    format!(
        r#"{{"__type":"NotAuthorizedException","message":"not authorized: cognito-idp:{operation}"}}"#
    )
}

fn answer(operation: &str) -> (u16, String) {
    match operation {
        "DescribeUserPool" => (200, pool()),
        "ListGroups" => (200, groups()),
        other => (400, denied(other)),
    }
}

#[test]
fn user_pools_have_related_resources() {
    assert!(supported(ResourceKind::UserPool));
}

#[tokio::test]
async fn a_pool_names_its_triggers_key_roles_and_identity_once_each() {
    let (resources, warnings, calls) = discover_with(answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> =
        resources.iter().map(|r| (r.kind, r.arn.as_str())).collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Key, KEY),
            (ResourceKind::Function, SIGN_UP),
            (ResourceKind::Function, TOKEN),
            (ResourceKind::Role, SMS_ROLE),
            (ResourceKind::SesIdentity, SES),
            (ResourceKind::Role, ADMINS),
        ],
        "a trigger or role used twice shows once"
    );
    let mut operations: Vec<&str> = calls
        .iter()
        .map(|c| c.split(' ').next().unwrap_or_default())
        .collect();
    operations.sort();
    assert_eq!(
        operations,
        ["DescribeUserPool", "ListGroups"],
        "never a user or client"
    );
    assert!(
        calls.iter().all(|c| c.contains("us-east-1_Web123")),
        "{calls:?}"
    );
}

#[tokio::test]
async fn a_pool_that_is_gone_or_denied_warns() {
    let (resources, warnings, _) = discover_with(|operation| match operation {
        "DescribeUserPool" => (200, "{}".into()),
        other => answer(other),
    })
    .await;
    assert!(resources.is_empty());
    assert!(
        warnings.iter().any(|w| w.contains("not found")),
        "{warnings:?}"
    );

    let (_, warnings, _) = discover_with(|operation| match operation {
        "ListGroups" => (400, denied(operation)),
        other => answer(other),
    })
    .await;
    assert!(
        warnings.iter().any(|w| w.contains("ListGroups")),
        "{warnings:?}"
    );
}
