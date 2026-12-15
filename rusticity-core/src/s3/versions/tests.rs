use crate::config::AwsConfig;
use crate::S3Client;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

fn client(body: &'static str) -> (S3Client, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        log.lock()
            .unwrap()
            .push(request.uri().query().unwrap_or_default().to_string());
        http::Response::builder()
            .status(200)
            .header("content-type", "application/xml")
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
    (S3Client::new(config), seen)
}

#[tokio::test]
async fn a_folder_lists_its_versions_markers_and_subfolders() {
    let (s3, seen) = client(
        "<ListVersionsResult><IsTruncated>false</IsTruncated>\
<Version><Key>logs/a.txt</Key><VersionId>v1</VersionId><IsLatest>false</IsLatest><LastModified>2023-11-13T22:13:20.000Z</LastModified><Size>5</Size><StorageClass>STANDARD</StorageClass></Version>\
<Version><Key>logs/a.txt</Key><VersionId>v2</VersionId><IsLatest>true</IsLatest><LastModified>2023-11-14T22:13:20.000Z</LastModified><Size>7</Size><StorageClass>STANDARD</StorageClass></Version>\
<DeleteMarker><Key>logs/b.txt</Key><VersionId>d1</VersionId><IsLatest>true</IsLatest><LastModified>2023-11-14T22:13:20.000Z</LastModified></DeleteMarker>\
<CommonPrefixes><Prefix>logs/old/</Prefix></CommonPrefixes></ListVersionsResult>",
    );
    let listing = s3.list_versions("web", "us-east-1", "logs/").await.unwrap();
    let rows: Vec<_> = listing
        .entries
        .iter()
        .map(|e| {
            (
                e.key.as_str(),
                e.version_id.as_str(),
                e.folder,
                e.delete_marker,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("logs/old/", "", true, false),
            ("logs/a.txt", "v2", false, false),
            ("logs/a.txt", "v1", false, false),
            ("logs/b.txt", "d1", false, true),
        ]
    );
    assert!(!listing.truncated);
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].contains("delimiter=%2F") && seen[0].contains("prefix=logs%2F"),
        "{seen:?}"
    );
}
