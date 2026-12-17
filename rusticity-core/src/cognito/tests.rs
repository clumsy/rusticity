use crate::cognito::{
    AppClient, IdentityProvider, MfaMethod, PoolGroup, ResourceServer, UserPool, UserPoolDetail,
};
use crate::config::AwsConfig;
use crate::CognitoClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const POOL_ARN: &str = "arn:aws:cognito-idp:us-east-2:123456789012:userpool/us-east-2_Web123";

/// `web` and `admin`, over two pages.
fn pools(body: &str) -> String {
    if body.contains(r#""NextToken":"p2""#) {
        r#"{"UserPools":[{"Id":"us-east-2_Adm456","Name":"admin","CreationDate":1700000000,"LastModifiedDate":1700003600}]}"#.into()
    } else {
        r#"{"UserPools":[{"Id":"us-east-2_Web123","Name":"web","CreationDate":1700000000,"LastModifiedDate":1700007200}],"NextToken":"p2"}"#.into()
    }
}

fn pool() -> String {
    format!(
        r#"{{"UserPool":{{"Id":"us-east-2_Web123","Name":"web","Arn":"{POOL_ARN}",
"CreationDate":1700000000,"LastModifiedDate":1700007200,"UserPoolTier":"ESSENTIALS",
"EstimatedNumberOfUsers":42,"MfaConfiguration":"OPTIONAL","DeletionProtection":"ACTIVE",
"UsernameAttributes":["email"],"AutoVerifiedAttributes":["email"],"Domain":"web-login",
"UsernameConfiguration":{{"CaseSensitive":false}},
"SchemaAttributes":[{{"Name":"email","Required":true}},{{"Name":"custom:team","Required":false}}],
"AdminCreateUserConfig":{{"AllowAdminCreateUserOnly":false}},
"AccountRecoverySetting":{{"RecoveryMechanisms":[{{"Priority":2,"Name":"verified_phone_number"}},{{"Priority":1,"Name":"verified_email"}}]}},
"EmailConfiguration":{{"EmailSendingAccount":"DEVELOPER","From":"no-reply@example.com"}},
"UserPoolAddOns":{{"AdvancedSecurityMode":"AUDIT"}},
"LambdaConfig":{{"PreSignUp":"arn:aws:lambda:us-east-2:123456789012:function:gate"}},
"Policies":{{"PasswordPolicy":{{"MinimumLength":12,"RequireNumbers":true,"TemporaryPasswordValidityDays":7}}}},
"UserPoolTags":{{"team":"web","app":"site"}}}}}}"#
    )
}

/// Two clients, the second page holding `admin`.
fn clients(body: &str) -> String {
    if body.contains(r#""NextToken":"c2""#) {
        r#"{"UserPoolClients":[{"ClientId":"2abc","ClientName":"admin","UserPoolId":"us-east-2_Web123"}]}"#.into()
    } else {
        r#"{"UserPoolClients":[{"ClientId":"1abc","ClientName":"web-app","UserPoolId":"us-east-2_Web123"}],"NextToken":"c2"}"#.into()
    }
}

fn groups() -> String {
    r#"{"Groups":[
{"GroupName":"readers","CreationDate":1700000000,"LastModifiedDate":1700000000},
{"GroupName":"admins","Description":"Admins","Precedence":1,"RoleArn":"arn:aws:iam::123456789012:role/admins","CreationDate":1700000000,"LastModifiedDate":1700003600},
{"GroupName":"editors","Precedence":5,"CreationDate":1700000000,"LastModifiedDate":1700000000}]}"#
        .into()
}

fn denied(operation: &str) -> String {
    format!(
        r#"{{"__type":"NotAuthorizedException","message":"User is not authorized to perform: cognito-idp:{operation}"}}"#
    )
}

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "ListUserPools" => (200, pools(body)),
        "DescribeUserPool" => (200, pool()),
        "ListUserPoolClients" => (200, clients(body)),
        "ListGroups" => (200, groups()),
        "ListIdentityProviders" => (
            200,
            r#"{"Providers":[{"ProviderName":"Google","ProviderType":"Google","CreationDate":1700000000,"LastModifiedDate":1700003600},{"ProviderName":"Corp","ProviderType":"SAML","CreationDate":1700000000,"LastModifiedDate":1700000000}]}"#.into(),
        ),
        "ListResourceServers" => (
            200,
            r#"{"ResourceServers":[{"UserPoolId":"us-east-2_Web123","Identifier":"https://api","Name":"api","Scopes":[{"ScopeName":"read","ScopeDescription":"r"},{"ScopeName":"write","ScopeDescription":"w"}]}]}"#.into(),
        ),
        "GetUserPoolMfaConfig" => (
            200,
            r#"{"MfaConfiguration":"OPTIONAL","SoftwareTokenMfaConfiguration":{"Enabled":true},"SmsMfaConfiguration":{"SmsAuthenticationMessage":"{####}"}}"#.into(),
        ),
        other => (400, denied(other)),
    }
}

/// A client in us-east-2 that answers each operation and body with
/// `respond`; it records each call as `operation body`.
fn client(
    account: &str,
    respond: fn(&str, &str) -> (u16, String),
) -> (CognitoClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("AWSCognitoIdentityProviderService."))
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", account);
    (CognitoClient::new(config), seen)
}

#[tokio::test]
async fn pools_are_every_page_by_name_with_their_arn() {
    let (cognito, seen) = client("123456789012", answer);
    let pools = cognito.list_user_pools().await.unwrap();
    assert_eq!(
        pools,
        [
            UserPool {
                id: "us-east-2_Adm456".into(),
                name: "admin".into(),
                arn: "arn:aws:cognito-idp:us-east-2:123456789012:userpool/us-east-2_Adm456".into(),
                created: "2023-11-14 22:13:20 (UTC)".into(),
                last_modified: "2023-11-14 23:13:20 (UTC)".into(),
            },
            UserPool {
                id: "us-east-2_Web123".into(),
                name: "web".into(),
                arn: POOL_ARN.into(),
                created: "2023-11-14 22:13:20 (UTC)".into(),
                last_modified: "2023-11-15 00:13:20 (UTC)".into(),
            },
        ]
    );
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
    for call in &seen {
        assert!(call.starts_with("ListUserPools "), "{call}");
        assert!(call.contains(r#""MaxResults":60"#), "{call}");
    }

    let (cognito, _) = client("", answer);
    let pools = cognito.list_user_pools().await.unwrap();
    assert!(pools.iter().all(|p| p.arn.is_empty()), "no account, no ARN");
}

/// The page of the pool `id`, then the own read of each of its tabs.
async fn with_tabs(cognito: &CognitoClient, id: &str) -> UserPoolDetail {
    let mut detail = cognito.user_pool_details(id).await.unwrap();
    detail.clients = Some(cognito.clients(id).await);
    detail.groups = Some(cognito.groups(id).await);
    detail.identity_providers = Some(cognito.identity_providers(id).await);
    detail.resource_servers = Some(cognito.resource_servers(id).await);
    detail.mfa_methods = Some(cognito.mfa_methods(id).await);
    detail
}

#[tokio::test]
async fn a_pool_page_reads_the_pool_and_each_tab_its_clients_and_groups() {
    let (cognito, seen) = client("123456789012", answer);
    let detail = cognito.user_pool_details("us-east-2_Web123").await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the pool alone");
    assert_eq!((&detail.clients, &detail.groups), (&None, &None));
    seen.lock().unwrap().clear();
    let detail = with_tabs(&cognito, "us-east-2_Web123").await;
    assert_eq!(detail.pool.arn, POOL_ARN);
    assert_eq!(detail.pool.name, "web");
    assert_eq!(detail.tier, "ESSENTIALS");
    assert_eq!(detail.estimated_users, 42);
    assert_eq!(detail.mfa, "OPTIONAL");
    assert_eq!(detail.deletion_protection, "ACTIVE");
    assert_eq!(detail.sign_in, ["email"], "email in place of a user name");
    assert_eq!(detail.verified, ["email"]);
    assert_eq!(detail.domain, "web-login");
    assert_eq!(detail.min_password_length, Some(12));
    let providers = detail
        .identity_providers
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap();
    assert_eq!(
        providers
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["Corp", "Google"]
    );
    assert_eq!(providers[0].provider_type, "SAML");
    assert_eq!(
        detail.resource_servers.as_ref().unwrap().as_ref().unwrap(),
        &[ResourceServer {
            name: "api".into(),
            identifier: "https://api".into(),
            scopes: vec!["read".into(), "write".into()],
        }]
    );
    assert_eq!(
        detail.mfa_methods.as_ref().unwrap().as_ref().unwrap(),
        &[
            MfaMethod {
                name: "SMS message",
                enabled: true
            },
            MfaMethod {
                name: "Authenticator apps",
                enabled: true
            },
            MfaMethod {
                name: "Email message",
                enabled: false
            },
        ]
    );
    let _ = IdentityProvider::default();
    let s = &detail.settings;
    assert_eq!(s.case_sensitive, Some(false));
    assert_eq!(s.required_attributes, ["email"]);
    assert_eq!(s.custom_attributes, ["custom:team"]);
    assert_eq!(s.self_sign_up, Some(true));
    assert_eq!(s.require_numbers, Some(true));
    assert_eq!(s.temporary_password_days, Some(7));
    assert_eq!(s.recovery, ["verified_email", "verified_phone_number"]);
    assert_eq!(s.email_account, "DEVELOPER");
    assert_eq!(s.threat_protection, "AUDIT");
    assert_eq!(s.lambda_triggers.len(), 1);
    assert_eq!(s.device_challenge_on_new, None);
    let tags = vec![("app".into(), "site".into()), ("team".into(), "web".into())];
    assert_eq!(detail.tags, tags, "by key");
    assert_eq!(
        detail.clients,
        Some(Ok(vec![
            AppClient {
                name: "admin".into(),
                id: "2abc".into()
            },
            AppClient {
                name: "web-app".into(),
                id: "1abc".into()
            },
        ])),
        "every page, by name"
    );
    let groups = detail.groups.unwrap().unwrap();
    let names: Vec<_> = groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["admins", "editors", "readers"], "by precedence");
    assert_eq!(
        groups[0],
        PoolGroup {
            name: "admins".into(),
            description: "Admins".into(),
            precedence: Some(1),
            role_arn: "arn:aws:iam::123456789012:role/admins".into(),
            created: "2023-11-14 22:13:20 (UTC)".into(),
            last_modified: "2023-11-14 23:13:20 (UTC)".into(),
        }
    );
    let seen = seen.lock().unwrap().clone();
    let mut operations: Vec<&str> = seen
        .iter()
        .map(|c| c.split(' ').next().unwrap_or_default())
        .collect();
    operations.sort();
    assert_eq!(
        operations,
        [
            "DescribeUserPool",
            "GetUserPoolMfaConfig",
            "ListGroups",
            "ListIdentityProviders",
            "ListResourceServers",
            "ListUserPoolClients",
            "ListUserPoolClients"
        ],
        "never a user, a client secret or a token"
    );
    assert!(seen
        .iter()
        .all(|c| c.contains(r#""UserPoolId":"us-east-2_Web123""#)));
}

#[tokio::test]
async fn a_pool_without_sign_in_attributes_signs_in_by_user_name_and_aliases() {
    let (cognito, _) = client("123456789012", |operation, _| {
        match operation {
        "DescribeUserPool" => (
            200,
            r#"{"UserPool":{"Id":"us-east-2_Old","Name":"old","AliasAttributes":["preferred_username","email"]}}"#
                .into(),
        ),
        "ListUserPoolClients" => (200, r#"{"UserPoolClients":[]}"#.into()),
        "ListGroups" => (200, r#"{"Groups":[]}"#.into()),
        other => (400, denied(other)),
    }
    });
    let detail = cognito.user_pool_details("us-east-2_Old").await.unwrap();
    assert_eq!(detail.sign_in, ["username", "preferred_username", "email"]);
    assert_eq!(detail.tier, "", "not returned");
    assert_eq!(detail.min_password_length, None);
}

#[tokio::test]
async fn a_failed_clients_or_groups_read_keeps_the_rest_of_the_page() {
    let (cognito, _) = client("123456789012", |operation, body| match operation {
        "ListUserPoolClients" | "ListGroups" => (400, denied(operation)),
        _ => answer(operation, body),
    });
    let detail = with_tabs(&cognito, "us-east-2_Web123").await;
    assert_eq!(detail.pool.name, "web");
    let clients = detail.clients.unwrap().unwrap_err();
    assert!(
        clients.starts_with("Cognito ListUserPoolClients"),
        "{clients}"
    );
    let groups = detail.groups.unwrap().unwrap_err();
    assert!(groups.contains("not authorized"), "{groups}");
}

#[tokio::test]
async fn a_denied_or_missing_read_fails_and_says_why() {
    let (cognito, _) = client("123456789012", |operation, _| (400, denied(operation)));
    let error = cognito.list_user_pools().await.unwrap_err().to_string();
    let named = error.starts_with("Cognito ListUserPools");
    assert!(named && error.contains("not authorized"), "{error}");
    let error = cognito.user_pool_details("gone").await.unwrap_err();
    assert!(
        error.to_string().starts_with("Cognito DescribeUserPool"),
        "{error}"
    );

    let (cognito, _) = client("123456789012", |operation, body| match operation {
        "DescribeUserPool" => (200, "{}".into()),
        _ => answer(operation, body),
    });
    let error = cognito.user_pool_details("gone").await.unwrap_err();
    let gone = "Cognito user pool not found or not accessible: gone";
    assert_eq!(error.to_string(), gone);
}
