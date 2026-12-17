use super::{Api, DataSource, Function};
use crate::config::AwsConfig;
use crate::AppSyncClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const WEB: &str = "arn:aws:appsync:us-east-2:999999999999:apis/abc123";

fn web() -> String {
    format!(
        r#"{{"name":"web","apiId":"abc123","arn":"{WEB}","authenticationType":"API_KEY","apiType":"GRAPHQL","visibility":"GLOBAL",
"uris":{{"GRAPHQL":"https://abc.appsync-api.us-east-2.amazonaws.com/graphql","REALTIME":"wss://abc.appsync-realtime-api.us-east-2.amazonaws.com/graphql"}},
"tags":{{"team":"web","env":"prod"}},"xrayEnabled":true,"wafWebAclArn":"arn:aws:wafv2:us-east-2:999999999999:regional/webacl/acl/w-1",
"logConfig":{{"fieldLogLevel":"ERROR","cloudWatchLogsRoleArn":"arn:aws:iam::999999999999:role/log","excludeVerboseContent":true}},
"additionalAuthenticationProviders":[
{{"authenticationType":"AMAZON_COGNITO_USER_POOLS","userPoolConfig":{{"userPoolId":"us-east-2_Pool","awsRegion":"us-east-2","defaultAction":"ALLOW"}}}},
{{"authenticationType":"AWS_LAMBDA","lambdaAuthorizerConfig":{{"authorizerUri":"arn:aws:lambda:us-east-2:999999999999:function:auth"}}}}],
"owner":"999999999999","introspectionConfig":"DISABLED","queryDepthLimit":5,"resolverCountLimit":0}}"#
    )
}

fn merged() -> String {
    r#"{"name":"all","apiId":"def456","authenticationType":"AWS_IAM","apiType":"MERGED","visibility":"PRIVATE"}"#.into()
}

fn denied() -> (u16, String) {
    (
        403,
        r#"{"__type":"AccessDeniedException","message":"not allowed"}"#.into(),
    )
}

fn answer(method: &str, path: &str, query: &str) -> (u16, String) {
    match (method, path) {
        ("GET", "/v1/apis") if query.contains("t2") => {
            (200, format!(r#"{{"graphqlApis":[{}]}}"#, merged()))
        }
        ("GET", "/v1/apis") => (
            200,
            format!(r#"{{"graphqlApis":[{}],"nextToken":"t2"}}"#, web()),
        ),
        ("GET", "/v1/apis/abc123") => (200, format!(r#"{{"graphqlApi":{}}}"#, web())),
        ("GET", "/v1/apis/abc123/datasources") if query.contains("d2") => (
            200,
            r#"{"dataSources":[{"name":"Posts","type":"AMAZON_DYNAMODB","serviceRoleArn":"arn:aws:iam::999999999999:role/ddb",
"dynamodbConfig":{"tableName":"posts","awsRegion":"us-east-2"}}]}"#
                .into(),
        ),
        ("GET", "/v1/apis/abc123/datasources") => (
            200,
            r#"{"dataSources":[
{"name":"Fn","type":"AWS_LAMBDA","lambdaConfig":{"lambdaFunctionArn":"arn:aws:lambda:us-east-2:999999999999:function:f"}},
{"name":"Db","type":"RELATIONAL_DATABASE","relationalDatabaseConfig":{"relationalDatabaseSourceType":"RDS_HTTP_ENDPOINT",
"rdsHttpEndpointConfig":{"awsRegion":"us-east-2","dbClusterIdentifier":"aurora","awsSecretStoreArn":"arn:aws:secretsmanager:us-east-2:999999999999:secret:s"}}},
{"name":"Web","type":"HTTP","httpConfig":{"endpoint":"https://example.com"}},
{"name":"Nothing","type":"NONE"}],"nextToken":"d2"}"#
                .into(),
        ),
        ("GET", "/v1/apis/abc123/functions") => (
            200,
            r#"{"functions":[{"name":"b","dataSourceName":"Fn","runtime":{"name":"APPSYNC_JS","runtimeVersion":"1.0.0"}},
{"name":"a","dataSourceName":"Db"}]}"#
                .into(),
        ),
        _ => denied(),
    }
}

type Respond = fn(&str, &str, &str) -> (u16, String);

fn client(respond: Respond) -> (AppSyncClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let uri = request.uri().clone();
        let method = request.method().to_string();
        let path = uri.path().to_string();
        let query = uri.query().unwrap_or_default().to_string();
        log.lock().unwrap().push(format!("{method} {path}?{query}"));
        let (status, answer) = respond(&method, &path, &query);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .header("x-amzn-errortype", "AccessDeniedException")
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "999999999999");
    (AppSyncClient::new(config), seen)
}

#[tokio::test]
async fn apis_are_every_page_by_name() {
    let (appsync, seen) = client(answer);
    let apis = appsync.list_apis().await.unwrap();
    assert_eq!(
        apis,
        [
            Api {
                name: "all".into(),
                id: "def456".into(),
                arn: String::new(),
                api_type: "MERGED".into(),
                authentication: "AWS_IAM".into(),
                visibility: "PRIVATE".into(),
            },
            Api {
                name: "web".into(),
                id: "abc123".into(),
                arn: WEB.into(),
                api_type: "GRAPHQL".into(),
                authentication: "API_KEY".into(),
                visibility: "GLOBAL".into(),
            },
        ]
    );
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_page_reads_the_api_and_each_tab_reads_on_its_own() {
    let (appsync, seen) = client(answer);
    let d = appsync.api_details("abc123").await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the API alone");
    assert_eq!((&d.data_sources, &d.functions), (&None, &None));
    assert_eq!(d.api.name, "web");
    assert_eq!(
        d.graphql_endpoint,
        "https://abc.appsync-api.us-east-2.amazonaws.com/graphql"
    );
    assert!(d.realtime_endpoint.starts_with("wss://"));
    assert_eq!(
        d.additional_authentication,
        ["AMAZON_COGNITO_USER_POOLS", "AWS_LAMBDA"]
    );
    assert_eq!(d.log_level, "ERROR");
    assert_eq!(d.exclude_verbose_content, Some(true));
    assert_eq!(d.xray, Some(true));
    assert_eq!(d.introspection, "DISABLED");
    assert_eq!(d.query_depth_limit, Some(5));
    assert_eq!(d.resolver_count_limit, None, "zero is not set");
    assert_eq!(
        d.user_pools,
        ["arn:aws:cognito-idp:us-east-2:999999999999:userpool/us-east-2_Pool"]
    );
    assert_eq!(
        d.authorizers,
        ["arn:aws:lambda:us-east-2:999999999999:function:auth"]
    );
    assert_eq!(
        d.tags,
        [
            ("env".to_string(), "prod".to_string()),
            ("team".to_string(), "web".to_string())
        ]
    );
    let sources = appsync.data_sources("abc123").await.unwrap();
    let names: Vec<_> = sources.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        ["Db", "Fn", "Nothing", "Posts", "Web"],
        "every page, by name"
    );
    assert_eq!(
        sources[0],
        DataSource {
            name: "Db".into(),
            source_type: "RELATIONAL_DATABASE".into(),
            resource: "aurora".into(),
            resource_arn: "arn:aws:rds:us-east-2:999999999999:cluster:aurora".into(),
            ..Default::default()
        }
    );
    assert_eq!(
        sources[3].resource_arn,
        "arn:aws:dynamodb:us-east-2:999999999999:table/posts"
    );
    assert_eq!(
        sources[3].service_role,
        "arn:aws:iam::999999999999:role/ddb"
    );
    assert_eq!(sources[4].resource, "https://example.com");
    assert_eq!(sources[4].resource_arn, "");
    assert_eq!(
        appsync.functions("abc123").await.unwrap(),
        [
            Function {
                name: "a".into(),
                data_source: "Db".into(),
                runtime: String::new()
            },
            Function {
                name: "b".into(),
                data_source: "Fn".into(),
                runtime: "APPSYNC_JS 1.0.0".into()
            },
        ]
    );
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter().all(|c| c.starts_with("GET ")),
        "read-only: {seen:?}"
    );
    assert!(
        seen.iter()
            .all(|c| !c.contains("apikeys") && !c.contains("schema")),
        "no key or schema: {seen:?}"
    );
}

#[tokio::test]
async fn a_failed_tab_read_fails_on_its_own() {
    let (appsync, _) = client(|m, p, q| {
        if p.ends_with("/functions") {
            denied()
        } else {
            answer(m, p, q)
        }
    });
    let d = appsync.api_details("abc123").await.unwrap();
    assert_eq!(d.api.name, "web", "the page stays");
    assert!(appsync
        .functions("abc123")
        .await
        .unwrap_err()
        .contains("ListFunctions"));
    assert_eq!(appsync.data_sources("abc123").await.unwrap().len(), 5);
}

#[tokio::test]
async fn a_missing_api_is_an_error() {
    let (appsync, _) = client(|_, _, _| denied());
    let e = appsync.api_details("nope").await.unwrap_err().to_string();
    assert!(e.contains("GetGraphqlApi"), "{e}");
}

#[tokio::test]
async fn references_are_arns_of_what_the_api_uses() {
    let (appsync, _) = client(answer);
    let (_, arns) = appsync.references("abc123").await.unwrap();
    for expected in [
        "arn:aws:wafv2:us-east-2:999999999999:regional/webacl/acl/w-1",
        "arn:aws:iam::999999999999:role/log",
        "arn:aws:iam::999999999999:role/ddb",
        "arn:aws:lambda:us-east-2:999999999999:function:f",
        "arn:aws:lambda:us-east-2:999999999999:function:auth",
        "arn:aws:dynamodb:us-east-2:999999999999:table/posts",
        "arn:aws:rds:us-east-2:999999999999:cluster:aurora",
        "arn:aws:cognito-idp:us-east-2:999999999999:userpool/us-east-2_Pool",
    ] {
        assert!(arns.iter().any(|a| a == expected), "{expected}: {arns:?}");
    }
    assert!(arns.iter().all(|a| a.starts_with("arn:")), "{arns:?}");
}
