use crate::config::AwsConfig;
use crate::EfsClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const RULES: &str = r#"{"LifecyclePolicies":[{"TransitionToIA":"AFTER_30_DAYS"},{"TransitionToArchive":"AFTER_90_DAYS"},{"TransitionToPrimaryStorageClass":"AFTER_1_ACCESS"}]}"#;
const BACKUP: &str = r#"{"BackupPolicy":{"Status":"ENABLED"}}"#;
const DENIED: &str = r#"{"ErrorCode":"AccessDenied","Message":"not authorized"}"#;

/// A client in us-east-1 answering by method and path; it records `GET path`.
fn client(respond: fn(&str) -> (u16, &'static str)) -> (EfsClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let path = request.uri().path().to_string();
        log.lock()
            .unwrap()
            .push(format!("{} {path}", request.method()));
        let (status, body) = respond(&path);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(body)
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-1", "123456789012");
    (EfsClient::new(config), seen)
}

fn answer(path: &str) -> (u16, &'static str) {
    if path.ends_with("/lifecycle-configuration") {
        (200, RULES)
    } else if path.ends_with("/backup-policy") {
        (200, BACKUP)
    } else {
        (404, DENIED)
    }
}

#[tokio::test]
async fn lifecycle_reads_the_rules_and_the_backup_status() {
    let (efs, seen) = client(answer);
    let lifecycle = efs.get_lifecycle("fs-1").await.unwrap();
    assert_eq!(lifecycle.transition_to_ia, "AFTER_30_DAYS");
    assert_eq!(lifecycle.transition_to_archive, "AFTER_90_DAYS");
    assert_eq!(lifecycle.transition_to_standard, "AFTER_1_ACCESS");
    assert_eq!(lifecycle.backup, Ok("ENABLED".into()));
    let mut seen = seen.lock().unwrap().clone();
    seen.sort();
    assert_eq!(
        seen,
        [
            "GET /2015-02-01/file-systems/fs-1/backup-policy",
            "GET /2015-02-01/file-systems/fs-1/lifecycle-configuration"
        ],
        "reads only"
    );
}

#[tokio::test]
async fn a_failed_backup_read_leaves_the_rules_and_a_failed_rules_read_fails() {
    let (efs, _) = client(|path| {
        if path.ends_with("/backup-policy") {
            (403, DENIED)
        } else {
            answer(path)
        }
    });
    let lifecycle = efs.get_lifecycle("fs-1").await.unwrap();
    assert_eq!(lifecycle.transition_to_ia, "AFTER_30_DAYS");
    let error = lifecycle.backup.unwrap_err();
    assert!(error.starts_with("EFS DescribeBackupPolicy"), "{error}");

    let (efs, _) = client(|path| {
        if path.ends_with("/lifecycle-configuration") {
            (403, DENIED)
        } else {
            answer(path)
        }
    });
    assert!(efs.get_lifecycle("fs-1").await.is_err());
}

#[tokio::test]
async fn no_lifecycle_rules_are_empty() {
    let (efs, _) = client(|path| {
        if path.ends_with("/lifecycle-configuration") {
            (200, r#"{"LifecyclePolicies":[]}"#)
        } else {
            answer(path)
        }
    });
    let lifecycle = efs.get_lifecycle("fs-1").await.unwrap();
    assert!(lifecycle.transition_to_ia.is_empty() && lifecycle.transition_to_standard.is_empty());
}
