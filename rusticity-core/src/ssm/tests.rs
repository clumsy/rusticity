use crate::config::AwsConfig;
use crate::ssm::{SsmParameter, SsmParameterDetail};
use crate::SsmClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const DENIED: &str = r#"{"__type":"AccessDeniedException","message":"User is not authorized to perform: ssm:DescribeParameters"}"#;
const TAGS_DENIED: &str = r#"{"__type":"AccessDeniedException","message":"User is not authorized to perform: ssm:ListTagsForResource"}"#;

/// Two pages: the first names the second with its token.
const PAGE_1: &str = r#"{"Parameters":[{"Name":"/app/db/url",
 "ARN":"arn:aws:ssm:us-east-1:123456789012:parameter/app/db/url","Type":"String",
 "LastModifiedDate":1700000000.5,"LastModifiedUser":"arn:aws:iam::123456789012:user/alice",
 "Description":"Database URL","Version":3,"Tier":"Advanced","AllowedPattern":"^postgres://.*",
 "Policies":[{"PolicyText":"{\"Type\":\"Expiration\"}","PolicyType":"Expiration","PolicyStatus":"Pending"}],
 "DataType":"text"}],
 "NextToken":"t2"}"#;
const PAGE_2: &str = r#"{"Parameters":[{"Name":"/app/api/key",
 "ARN":"arn:aws:ssm:us-east-1:123456789012:parameter/app/api/key","Type":"SecureString",
 "KeyId":"alias/aws/ssm","LastModifiedDate":1700003600,
 "LastModifiedUser":"arn:aws:sts::123456789012:assumed-role/deploy/ci","Version":1,
 "Tier":"Advanced","Policies":[],"DataType":"text"},
 {"Name":"bare"}]}"#;

/// A filtered read: a first page with none, then the one parameter.
const EMPTY_PAGE: &str = r#"{"Parameters":[],"NextToken":"f2"}"#;
const FOUND_PAGE: &str = r#"{"Parameters":[{"Name":"/app/db/url",
 "ARN":"arn:aws:ssm:us-east-1:123456789012:parameter/app/db/url","Type":"String",
 "LastModifiedDate":1700000000.5,"LastModifiedUser":"arn:aws:iam::123456789012:user/alice",
 "Description":"Database URL","Version":3,"Tier":"Advanced","AllowedPattern":"^postgres://.*",
 "Policies":[{"PolicyText":"{\"Type\":\"Expiration\"}","PolicyType":"Expiration","PolicyStatus":"Pending"}],
 "DataType":"text"}]}"#;
const TAGS: &str = r#"{"TagList":[{"Key":"team","Value":"web"},{"Key":"env","Value":"prod"}]}"#;

type Respond = fn(&str, &str) -> (u16, &'static str);

/// A client in us-east-1 that answers each SSM request with
/// `respond(operation, body)`; it records each method, operation and body.
fn client(respond: Respond) -> (SsmClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock()
            .unwrap()
            .push(format!("{} {operation} {body}", request.method()));
        let (status, answer) = respond(&operation, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer)
            .unwrap()
    });
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    let client = SsmClient::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-1",
        "123456789012",
    ));
    (client, seen)
}

fn answer(operation: &str, body: &str) -> (u16, &'static str) {
    match operation {
        // The page of one name: an empty page first, as a filtered call may.
        "DescribeParameters" if body.contains("f2") => (200, FOUND_PAGE),
        "DescribeParameters" if body.contains("ParameterFilters") => (200, EMPTY_PAGE),
        "DescribeParameters" if body.contains("t2") => (200, PAGE_2),
        "DescribeParameters" => (200, PAGE_1),
        "ListTagsForResource" => (200, TAGS),
        _ => (
            400,
            r#"{"__type":"InvalidParameterException","message":"unexpected"}"#,
        ),
    }
}

/// The operations seen, in order.
fn operations(seen: &[String]) -> Vec<&str> {
    seen.iter()
        .map(|r| r.split(' ').nth(1).unwrap_or_default())
        .collect()
}

fn db_url() -> SsmParameter {
    SsmParameter {
        name: "/app/db/url".into(),
        arn: "arn:aws:ssm:us-east-1:123456789012:parameter/app/db/url".into(),
        parameter_type: "String".into(),
        tier: "Advanced".into(),
        data_type: "text".into(),
        description: "Database URL".into(),
        version: 3,
        last_modified: "2023-11-14 22:13:20 (UTC)".into(),
        last_modified_user: "arn:aws:iam::123456789012:user/alice".into(),
        key_id: String::new(),
        allowed_pattern: "^postgres://.*".into(),
        policies: vec![("Expiration".into(), "Pending".into())],
    }
}

#[tokio::test]
async fn every_page_of_parameters_reads_by_name_without_values() {
    let (ssm, seen) = client(answer);
    let parameters = ssm.list_parameters().await.unwrap();
    let names: Vec<_> = parameters.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["/app/api/key", "/app/db/url", "bare"], "by name");

    assert_eq!(parameters[1], db_url());
    let secure = &parameters[0];
    assert_eq!(secure.parameter_type, "SecureString");
    assert_eq!(secure.tier, "Advanced");
    assert_eq!(secure.key_id, "alias/aws/ssm");
    assert_eq!(secure.last_modified, "2023-11-14 23:13:20 (UTC)");
    assert!(secure.policies.is_empty());
    // A field the API did not return stays unread.
    assert_eq!(
        parameters[2],
        SsmParameter {
            name: "bare".into(),
            ..Default::default()
        }
    );

    // Only DescribeParameters, 50 a call, the second from the first's token.
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().all(|r| r.starts_with("POST ")), "{seen:?}");
    assert_eq!(
        operations(&seen),
        ["DescribeParameters", "DescribeParameters"],
        "never a value: {seen:?}"
    );
    assert!(
        seen.iter().all(|r| r.contains(r#""MaxResults":50"#)),
        "{seen:?}"
    );
    assert!(seen[1].contains(r#""NextToken":"t2""#), "{seen:?}");
}

#[tokio::test]
async fn a_denied_read_fails_the_list() {
    let (ssm, _) = client(|_, _| (400, DENIED));
    let error = ssm.list_parameters().await.unwrap_err().to_string();
    assert!(
        error.contains("DescribeParameters") && error.contains("not authorized"),
        "{error}"
    );
}

#[tokio::test]
async fn a_page_reads_the_one_name_then_its_tags_never_its_value() {
    let (ssm, seen) = client(answer);
    let detail = ssm.parameter_details("/app/db/url").await.unwrap();
    assert_eq!(
        detail,
        SsmParameterDetail {
            parameter: db_url(),
            tags: Ok(vec![
                ("env".into(), "prod".into()),
                ("team".into(), "web".into()),
            ]),
        },
        "by key"
    );
    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        operations(&seen),
        [
            "DescribeParameters",
            "DescribeParameters",
            "ListTagsForResource"
        ],
        "past the empty page, never a value: {seen:?}"
    );
    for describe in &seen[..2] {
        assert!(
            describe.contains(r#""Key":"Name""#)
                && describe.contains(r#""Option":"Equals""#)
                && describe.contains(r#""Values":["/app/db/url"]"#),
            "only that name: {describe}"
        );
    }
    assert!(
        seen[2].contains(r#""ResourceType":"Parameter""#)
            && seen[2].contains(r#""ResourceId":"/app/db/url""#),
        "{seen:?}"
    );
}

#[tokio::test]
async fn denied_tags_fail_only_the_tags() {
    let (ssm, _) = client(|operation, body| match operation {
        "ListTagsForResource" => (400, TAGS_DENIED),
        _ => answer(operation, body),
    });
    let detail = ssm.parameter_details("/app/db/url").await.unwrap();
    assert_eq!(detail.parameter, db_url());
    let error = detail.tags.unwrap_err();
    assert!(
        error.contains("ListTagsForResource") && error.contains("not authorized"),
        "{error}"
    );
}

#[tokio::test]
async fn a_name_no_longer_there_fails_the_page() {
    let (ssm, seen) = client(|operation, _| match operation {
        "DescribeParameters" => (200, r#"{"Parameters":[]}"#),
        _ => (200, TAGS),
    });
    let error = ssm
        .parameter_details("/gone")
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("not found") && error.contains("/gone"),
        "{error}"
    );
    let seen = seen.lock().unwrap().clone();
    assert_eq!(operations(&seen), ["DescribeParameters"], "{seen:?}");
}
