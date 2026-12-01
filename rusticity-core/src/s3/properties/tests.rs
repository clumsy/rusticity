use crate::config::AwsConfig;
use crate::S3Client;
use aws_smithy_http_client::test_util::infallible_client_fn;

fn client(respond: fn(&str) -> (u16, &'static str)) -> S3Client {
    let http = infallible_client_fn(move |request| {
        let query = request.uri().query().unwrap_or_default().to_string();
        let (status, body) = respond(&query);
        http::Response::builder()
            .status(status)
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
    S3Client::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-1",
        "123456789012",
    ))
}

fn error(code: &str) -> &'static str {
    match code {
        "NoSuchTagSet" => "<Error><Code>NoSuchTagSet</Code><Message>none</Message></Error>",
        "Encryption" => "<Error><Code>ServerSideEncryptionConfigurationNotFoundError</Code><Message>none</Message></Error>",
        "Lock" => "<Error><Code>ObjectLockConfigurationNotFoundError</Code><Message>none</Message></Error>",
        "Website" => "<Error><Code>NoSuchWebsiteConfiguration</Code><Message>none</Message></Error>",
        _ => "<Error><Code>AccessDenied</Code><Message>denied</Message></Error>",
    }
}

#[tokio::test]
async fn every_section_comes_from_its_read() {
    let p = client(|query| match query {
        q if q.starts_with("tagging") => (200, "<Tagging><TagSet><Tag><Key>team</Key><Value>web</Value></Tag><Tag><Key>Stage</Key><Value>prod</Value></Tag></TagSet></Tagging>"),
        q if q.starts_with("encryption") => (200, "<ServerSideEncryptionConfiguration><Rule><ApplyServerSideEncryptionByDefault><SSEAlgorithm>aws:kms</SSEAlgorithm><KMSMasterKeyID>arn:aws:kms:us-east-1:123456789012:key/1</KMSMasterKeyID></ApplyServerSideEncryptionByDefault><BucketKeyEnabled>true</BucketKeyEnabled></Rule></ServerSideEncryptionConfiguration>"),
        q if q.starts_with("logging") => (200, "<BucketLoggingStatus><LoggingEnabled><TargetBucket>logs</TargetBucket><TargetPrefix>web/</TargetPrefix></LoggingEnabled></BucketLoggingStatus>"),
        q if q.starts_with("notification") => (200, "<NotificationConfiguration><EventBridgeConfiguration></EventBridgeConfiguration></NotificationConfiguration>"),
        q if q.starts_with("accelerate") => (200, "<AccelerateConfiguration><Status>Enabled</Status></AccelerateConfiguration>"),
        q if q.starts_with("object-lock") => (200, "<ObjectLockConfiguration><ObjectLockEnabled>Enabled</ObjectLockEnabled></ObjectLockConfiguration>"),
        q if q.starts_with("requestPayment") => (200, "<RequestPaymentConfiguration><Payer>Requester</Payer></RequestPaymentConfiguration>"),
        q if q.starts_with("website") => (200, "<WebsiteConfiguration><IndexDocument><Suffix>index.html</Suffix></IndexDocument></WebsiteConfiguration>"),
        q => panic!("unexpected {q}"),
    })
    .bucket_properties("web", "us-east-1")
    .await
    .unwrap();
    assert_eq!(p.region, "us-east-1");
    assert_eq!(p.arn, "arn:aws:s3:::web");
    assert_eq!(
        p.tags,
        Ok(vec![
            ("Stage".to_string(), "prod".to_string()),
            ("team".to_string(), "web".to_string()),
        ])
    );
    let e = p.encryption.unwrap().unwrap();
    assert_eq!(e.algorithm, "aws:kms");
    assert!(e.kms_key.ends_with("key/1"));
    assert_eq!(e.bucket_key, Some(true));
    assert_eq!(p.logging, Ok(Some("s3://logs/web/".into())));
    assert_eq!(p.eventbridge, Ok(true));
    assert_eq!(p.acceleration, Ok(Some("Enabled".into())));
    assert_eq!(p.object_lock, Ok(true));
    assert_eq!(p.requester_pays, Ok(true));
    assert_eq!(p.website, Ok(Some("index.html".into())));
}

#[tokio::test]
async fn a_configuration_the_bucket_lacks_reads_as_off() {
    let p = client(|query| match query {
        q if q.starts_with("tagging") => (404, error("NoSuchTagSet")),
        q if q.starts_with("encryption") => (404, error("Encryption")),
        q if q.starts_with("logging") => (200, "<BucketLoggingStatus></BucketLoggingStatus>"),
        q if q.starts_with("notification") => (
            200,
            "<NotificationConfiguration></NotificationConfiguration>",
        ),
        q if q.starts_with("accelerate") => {
            (200, "<AccelerateConfiguration></AccelerateConfiguration>")
        }
        q if q.starts_with("object-lock") => (404, error("Lock")),
        q if q.starts_with("requestPayment") => (
            200,
            "<RequestPaymentConfiguration><Payer>BucketOwner</Payer></RequestPaymentConfiguration>",
        ),
        q if q.starts_with("website") => (404, error("Website")),
        q => panic!("unexpected {q}"),
    })
    .bucket_properties("plain", "us-east-1")
    .await
    .unwrap();
    assert_eq!(p.tags, Ok(vec![]));
    assert_eq!(p.encryption, Ok(None));
    assert_eq!(p.logging, Ok(None));
    assert_eq!(p.eventbridge, Ok(false));
    assert_eq!(p.acceleration, Ok(None));
    assert_eq!(p.object_lock, Ok(false));
    assert_eq!(p.requester_pays, Ok(false));
    assert_eq!(p.website, Ok(None));
}

#[tokio::test]
async fn a_denied_section_is_unavailable_and_the_rest_still_reads() {
    let p = client(|query| match query {
        q if q.starts_with("encryption") => (403, error("AccessDenied")),
        q if q.starts_with("tagging") => (200, "<Tagging><TagSet></TagSet></Tagging>"),
        _ => (403, error("AccessDenied")),
    })
    .bucket_properties("locked", "us-east-1")
    .await
    .unwrap();
    assert_eq!(p.tags, Ok(vec![]));
    assert!(p.encryption.unwrap_err().contains("AccessDenied"));
    assert!(p.website.is_err() && p.object_lock.is_err());
}
