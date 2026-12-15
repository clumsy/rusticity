use super::*;
use crate::AwsConfig;
use aws_smithy_http_client::test_util::infallible_client_fn;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

type Requests = Arc<Mutex<Vec<(String, Value)>>>;

/// A client whose transport answers each call with `answer(target)` and
/// records the target and body of every request.
fn client(answer: fn(&str) -> (u16, Value)) -> (EcrClient, Requests) {
    let requests: Requests = Arc::new(Mutex::new(vec![]));
    let captured = requests.clone();
    let sdk = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_ecr::config::SharedCredentialsProvider::new(
            aws_sdk_ecr::config::Credentials::new("test", "test", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(infallible_client_fn(move |request| {
            let target = request.headers()["x-amz-target"]
                .to_str()
                .unwrap()
                .rsplit('.')
                .next()
                .unwrap()
                .to_string();
            let body = serde_json::from_slice(request.body().bytes().unwrap()).unwrap();
            let (status, response) = answer(&target);
            captured.lock().unwrap().push((target, body));
            http::Response::builder()
                .status(status)
                .header("content-type", "application/x-amz-json-1.1")
                .body(response.to_string().into_bytes())
                .unwrap()
        }))
        .build();
    (
        EcrClient::new(AwsConfig::from_sdk_config(sdk, "us-east-1", "123456789012")),
        requests,
    )
}

fn answer(target: &str) -> (u16, Value) {
    match target {
        "DescribeRepositories" => (
            200,
            json!({"repositories":[{
                "repositoryName":"web","repositoryArn":"arn:aws:ecr:us-east-1:123456789012:repository/web",
                "registryId":"123456789012","repositoryUri":"123456789012.dkr.ecr.us-east-1.amazonaws.com/web",
                "createdAt":1700000000,"imageTagMutability":"IMMUTABLE_WITH_EXCLUSION",
                "imageTagMutabilityExclusionFilters":[{"filterType":"WILDCARD","filter":"dev-*"}],
                "imageScanningConfiguration":{"scanOnPush":true},
                "encryptionConfiguration":{"encryptionType":"KMS","kmsKey":"arn:aws:kms:us-east-1:123456789012:key/k1"}
            }]}),
        ),
        "GetRepositoryPolicy" => (
            200,
            json!({"repositoryName":"web","policyText":
                r#"{"Version":"2012-10-17","Statement":[{"Sid":"pull","Effect":"Allow","Principal":{"AWS":["arn:aws:iam::111111111111:root"]},"Action":["ecr:GetDownloadUrlForLayer","ecr:BatchGetImage"]},{"Effect":"Deny","Principal":"*","Action":"ecr:*"}]}"#}),
        ),
        "GetLifecyclePolicy" => (
            200,
            json!({"repositoryName":"web","lifecyclePolicyText":
                r#"{"rules":[{"rulePriority":2,"description":"keep ten","selection":{"tagStatus":"tagged","tagPrefixList":["v"],"countType":"imageCountMoreThan","countNumber":10},"action":{"type":"expire"}},{"rulePriority":1,"description":"expire untagged","selection":{"tagStatus":"untagged","countType":"sinceImagePushed","countUnit":"days","countNumber":14},"action":{"type":"expire"}}]}"#}),
        ),
        "ListTagsForResource" => (
            200,
            json!({"tags":[{"Key":"team","Value":"web"},{"Key":"app","Value":"site"}]}),
        ),
        _ => (
            400,
            json!({"__type":"InvalidParameterException","message":"unexpected"}),
        ),
    }
}

#[tokio::test]
async fn the_repository_reads_as_field_and_value_rows() {
    let (ecr, seen) = client(answer);
    let rows = ecr.repository_details("web").await.unwrap().rows;
    let value = |field: &str| {
        rows.iter()
            .find(|r| r[0].1 == field)
            .map(|r| r[1].1.clone())
            .unwrap()
    };
    assert_eq!(value("Registry ID"), "123456789012");
    assert_eq!(value("Tag immutability"), "IMMUTABLE_WITH_EXCLUSION");
    assert_eq!(value("Tag immutability exclusions"), "WILDCARD: dev-*");
    assert_eq!(value("Scan on push"), "true");
    assert_eq!(value("Encryption type"), "KMS");
    assert_eq!(
        value("KMS key"),
        "arn:aws:kms:us-east-1:123456789012:key/k1"
    );
    assert_eq!(value("Created at"), "2023-11-14 22:13:20 (UTC)");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].1["repositoryNames"], json!(["web"]));
}

#[tokio::test]
async fn permissions_list_each_statement() {
    let (ecr, seen) = client(answer);
    let rows = ecr.repository_permissions("web").await.unwrap();
    assert_eq!(rows.len(), 2);
    let first = &rows[0];
    assert_eq!(
        [
            first.sid.as_str(),
            &first.effect,
            &first.principal,
            &first.action
        ],
        [
            "pull",
            "Allow",
            "AWS: arn:aws:iam::111111111111:root",
            "ecr:GetDownloadUrlForLayer, ecr:BatchGetImage"
        ]
    );
    assert_eq!(rows[1].principal, "*");
    assert_eq!(seen.lock().unwrap()[0].0, "GetRepositoryPolicy");
}

#[tokio::test]
async fn lifecycle_rules_read_by_priority() {
    let (ecr, _) = client(answer);
    let rows = ecr.repository_lifecycle("web").await.unwrap().rows;
    let got: Vec<(&str, &str)> = rows
        .iter()
        .map(|r| (r[0].1.as_str(), r[3].1.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("1", "sinceImagePushed 14 days"),
            ("2", "imageCountMoreThan 10")
        ]
    );
    assert_eq!(rows[0][2].1, "untagged");
    assert_eq!(rows[0][4].1, "expire");
}

#[tokio::test]
async fn tags_read_by_key() {
    let (ecr, seen) = client(answer);
    let rows = ecr
        .repository_tags("arn:aws:ecr:x:1:repository/web")
        .await
        .unwrap()
        .rows;
    let got: Vec<(&str, &str)> = rows
        .iter()
        .map(|r| (r[0].1.as_str(), r[1].1.as_str()))
        .collect();
    assert_eq!(got, [("app", "site"), ("team", "web")]);
    assert_eq!(
        seen.lock().unwrap()[0].1["resourceArn"],
        "arn:aws:ecr:x:1:repository/web"
    );
    assert!(ecr.repository_tags("").await.is_err());
}

#[tokio::test]
async fn no_policy_is_no_rows_and_other_errors_name_the_call() {
    let (ecr, _) = client(|target| match target {
        "GetRepositoryPolicy" => (
            400,
            json!({"__type":"RepositoryPolicyNotFoundException","message":"none"}),
        ),
        "GetLifecyclePolicy" => (
            400,
            json!({"__type":"LifecyclePolicyNotFoundException","message":"none"}),
        ),
        _ => (
            400,
            json!({"__type":"AccessDeniedException","message":"not authorized"}),
        ),
    });
    assert!(ecr.repository_permissions("web").await.unwrap().is_empty());
    assert!(ecr
        .repository_lifecycle("web")
        .await
        .unwrap()
        .rows
        .is_empty());
    let error = ecr.repository_tags("arn").await.unwrap_err().to_string();
    assert!(
        error.starts_with("ECR ListTagsForResource: AccessDeniedException"),
        "{error}"
    );
    let error = ecr.repository_details("web").await.unwrap_err().to_string();
    assert!(error.contains("not authorized"), "{error}");
}
