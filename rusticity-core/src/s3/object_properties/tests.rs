use crate::config::AwsConfig;
use crate::S3Client;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

type Answer = (u16, Vec<(&'static str, &'static str)>, &'static str);

/// A client that answers each request with `respond(method, query)` and
/// records `method query` of every call.
fn client(respond: fn(&str, &str) -> Answer) -> (S3Client, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let query = request.uri().query().unwrap_or_default().to_string();
        let method = request.method().to_string();
        log.lock().unwrap().push(format!("{method} {query}"));
        let (status, headers, body) = respond(&method, &query);
        let mut response = http::Response::builder().status(status);
        if !headers.iter().any(|(name, _)| *name == "content-type") {
            response = response.header("content-type", "application/xml");
        }
        for (name, value) in headers {
            response = response.header(name, value);
        }
        response.body(body).unwrap()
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

fn answer(method: &str, query: &str) -> Answer {
    match (method, query) {
        ("HEAD", _) => (
            200,
            vec![
                ("content-length", "2048"),
                ("content-type", "text/csv"),
                ("etag", "\"abc123\""),
                ("last-modified", "Tue, 14 Nov 2023 22:13:20 GMT"),
                ("x-amz-server-side-encryption", "aws:kms"),
                (
                    "x-amz-server-side-encryption-aws-kms-key-id",
                    "arn:aws:kms:us-east-1:123456789012:key/1",
                ),
                ("x-amz-server-side-encryption-bucket-key-enabled", "true"),
                ("x-amz-checksum-sha256", "c2hhMjU2"),
                ("x-amz-meta-owner", "data-team"),
                ("x-amz-version-id", "v2"),
                ("x-amz-object-lock-mode", "GOVERNANCE"),
                ("x-amz-object-lock-legal-hold", "ON"),
            ],
            "",
        ),
        ("GET", q) if q.starts_with("tagging") => (
            200,
            vec![],
            "<Tagging><TagSet><Tag><Key>team</Key><Value>web</Value></Tag><Tag><Key>Env</Key><Value>prod</Value></Tag></TagSet></Tagging>",
        ),
        ("GET", q) if q.starts_with("acl") => (
            200,
            vec![],
            "<AccessControlPolicy><Owner><ID>own</ID><DisplayName>alice</DisplayName></Owner><AccessControlList><Grant><Grantee xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"CanonicalUser\"><ID>own</ID></Grantee><Permission>FULL_CONTROL</Permission></Grant></AccessControlList></AccessControlPolicy>",
        ),
        ("GET", q) if q.starts_with("versions") => (
            200,
            vec![],
            "<ListVersionsResult><IsTruncated>false</IsTruncated><Version><Key>data/a.csv</Key><VersionId>v2</VersionId><IsLatest>true</IsLatest><LastModified>2023-11-14T22:13:20.000Z</LastModified><Size>2048</Size><StorageClass>STANDARD</StorageClass></Version><Version><Key>data/a.csv</Key><VersionId>v1</VersionId><IsLatest>false</IsLatest><LastModified>2023-11-13T22:13:20.000Z</LastModified><Size>1024</Size><StorageClass>STANDARD</StorageClass></Version><Version><Key>data/a.csv.bak</Key><VersionId>x</VersionId><IsLatest>true</IsLatest><LastModified>2023-11-15T22:13:20.000Z</LastModified><Size>1</Size></Version></ListVersionsResult>",
        ),
        _ => (
            403,
            vec![],
            "<Error><Code>AccessDenied</Code><Message>denied</Message></Error>",
        ),
    }
}

#[tokio::test]
async fn the_page_reads_head_tags_acl_and_the_versions_of_the_key_alone() {
    let (s3, seen) = client(answer);
    let p = s3
        .object_properties("web", "us-east-1", "data/a.csv")
        .await
        .unwrap();
    assert_eq!(p.region, "us-east-1");
    assert_eq!(p.size, Some(2048));
    assert_eq!(p.content_type, "text/csv");
    assert_eq!(p.etag, "abc123");
    assert_eq!(p.last_modified, "2023-11-14 22:13:20 (UTC)");
    assert_eq!(p.storage_class, "STANDARD");
    assert_eq!(p.encryption, "aws:kms");
    assert!(p.kms_key.ends_with("key/1"));
    assert_eq!(p.bucket_key, Some(true));
    assert_eq!(
        p.checksums,
        [("SHA-256".to_string(), "c2hhMjU2".to_string())]
    );
    assert_eq!(p.version_id, "v2");
    assert_eq!(
        (p.lock_mode.as_str(), p.legal_hold.as_str()),
        ("GOVERNANCE", "ON")
    );
    let kinds: Vec<_> = p
        .metadata
        .iter()
        .map(|m| (m.kind.as_str(), m.key.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("System defined", "Content-Type"),
            ("User defined", "x-amz-meta-owner")
        ]
    );
    assert_eq!(
        p.tags,
        Ok(vec![
            ("Env".to_string(), "prod".to_string()),
            ("team".to_string(), "web".to_string())
        ])
    );
    let acl = p.acl.unwrap();
    assert_eq!(acl.owner, "alice");
    assert_eq!(acl.grants[0].grantee, "Bucket owner (your AWS account)");
    let versions = p.versions.unwrap();
    let ids: Vec<_> = versions.iter().map(|v| v.version_id.as_str()).collect();
    assert_eq!(ids, ["v2", "v1"], "a longer key is no version of this one");
    assert!(versions[0].latest && !versions[1].latest);
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter().all(|c| c.starts_with("HEAD")
            || c.starts_with("GET tagging")
            || c.starts_with("GET acl")
            || c.starts_with("GET versions")),
        "never the body: {seen:?}"
    );
}

#[tokio::test]
async fn a_failed_section_keeps_the_page_and_a_failed_head_fails_it() {
    let (s3, _) = client(|method, query| match method {
        "HEAD" => answer(method, query),
        _ => answer("PUT", query),
    });
    let p = s3.object_properties("web", "us-east-1", "a").await.unwrap();
    assert!(p.tags.unwrap_err().contains("GetObjectTagging"));
    assert!(p.acl.is_err() && p.versions.is_err());
    assert_eq!(p.size, Some(2048));

    let (s3, _) = client(|_, _| answer("PUT", ""));
    let error = s3
        .object_properties("web", "us-east-1", "a")
        .await
        .unwrap_err();
    assert!(error.to_string().starts_with("S3 HeadObject"), "{error}");
}
