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
        "Public" => "<Error><Code>NoSuchPublicAccessBlockConfiguration</Code><Message>none</Message></Error>",
        "Policy" => "<Error><Code>NoSuchBucketPolicy</Code><Message>none</Message></Error>",
        "Ownership" => "<Error><Code>OwnershipControlsNotFoundError</Code><Message>none</Message></Error>",
        "Cors" => "<Error><Code>NoSuchCORSConfiguration</Code><Message>none</Message></Error>",
        "Lifecycle" => "<Error><Code>NoSuchLifecycleConfiguration</Code><Message>none</Message></Error>",
        "Replication" => "<Error><Code>ReplicationConfigurationNotFoundError</Code><Message>none</Message></Error>",
        "Metadata" => "<Error><Code>NoSuchMetadataConfiguration</Code><Message>none</Message></Error>",
        _ => "<Error><Code>AccessDenied</Code><Message>denied</Message></Error>",
    }
}

#[tokio::test]
async fn every_section_comes_from_its_read() {
    let p = client(|query| match query {
        q if q.starts_with("tagging") => (200, "<Tagging><TagSet><Tag><Key>team</Key><Value>web</Value></Tag><Tag><Key>Stage</Key><Value>prod</Value></Tag></TagSet></Tagging>"),
        q if q.starts_with("encryption") => (200, "<ServerSideEncryptionConfiguration><Rule><ApplyServerSideEncryptionByDefault><SSEAlgorithm>aws:kms</SSEAlgorithm><KMSMasterKeyID>arn:aws:kms:us-east-1:123456789012:key/1</KMSMasterKeyID></ApplyServerSideEncryptionByDefault><BucketKeyEnabled>true</BucketKeyEnabled></Rule></ServerSideEncryptionConfiguration>"),
        q if q.starts_with("logging") => (200, "<BucketLoggingStatus><LoggingEnabled><TargetBucket>logs</TargetBucket><TargetPrefix>web/</TargetPrefix></LoggingEnabled></BucketLoggingStatus>"),
        q if q.starts_with("notification") => (200, "<NotificationConfiguration><EventBridgeConfiguration></EventBridgeConfiguration><TopicConfiguration><Id>t1</Id><Topic>arn:aws:sns:us-east-1:123456789012:t</Topic><Event>s3:ObjectCreated:*</Event><Filter><S3Key><FilterRule><Name>prefix</Name><Value>in/</Value></FilterRule></S3Key></Filter></TopicConfiguration></NotificationConfiguration>"),
        q if q.starts_with("accelerate") => (200, "<AccelerateConfiguration><Status>Enabled</Status></AccelerateConfiguration>"),
        q if q.starts_with("object-lock") => (200, "<ObjectLockConfiguration><ObjectLockEnabled>Enabled</ObjectLockEnabled><Rule><DefaultRetention><Mode>GOVERNANCE</Mode><Days>30</Days></DefaultRetention></Rule></ObjectLockConfiguration>"),
        q if q.starts_with("requestPayment") => (200, "<RequestPaymentConfiguration><Payer>Requester</Payer></RequestPaymentConfiguration>"),
        q if q.starts_with("website") => (200, "<WebsiteConfiguration><IndexDocument><Suffix>index.html</Suffix></IndexDocument><ErrorDocument><Key>404.html</Key></ErrorDocument><RoutingRules><RoutingRule><Condition><KeyPrefixEquals>docs/</KeyPrefixEquals></Condition><Redirect><ReplaceKeyPrefixWith>documents/</ReplaceKeyPrefixWith></Redirect></RoutingRule></RoutingRules></WebsiteConfiguration>"),
        q if q.starts_with("versioning") => (200, "<VersioningConfiguration><Status>Enabled</Status><MfaDelete>Disabled</MfaDelete></VersioningConfiguration>"),
        q if q.starts_with("intelligent-tiering") => (200, "<ListBucketIntelligentTieringConfigurationsOutput><IsTruncated>false</IsTruncated><IntelligentTieringConfiguration><Id>archive</Id><Status>Enabled</Status><Filter><Prefix>logs/</Prefix></Filter><Tiering><Days>90</Days><AccessTier>ARCHIVE_ACCESS</AccessTier></Tiering><Tiering><Days>180</Days><AccessTier>DEEP_ARCHIVE_ACCESS</AccessTier></Tiering></IntelligentTieringConfiguration></ListBucketIntelligentTieringConfigurationsOutput>"),
        q if q.starts_with("publicAccessBlock") => (200, "<PublicAccessBlockConfiguration><BlockPublicAcls>true</BlockPublicAcls><IgnorePublicAcls>true</IgnorePublicAcls><BlockPublicPolicy>false</BlockPublicPolicy><RestrictPublicBuckets>false</RestrictPublicBuckets></PublicAccessBlockConfiguration>"),
        q if q.starts_with("policyStatus") => (200, "<PolicyStatus><IsPublic>true</IsPublic></PolicyStatus>"),
        q if q.starts_with("policy") => (200, "{\"Version\":\"2012-10-17\",\"Statement\":[]}"),
        q if q.starts_with("ownershipControls") => (200, "<OwnershipControls><Rule><ObjectOwnership>BucketOwnerEnforced</ObjectOwnership></Rule></OwnershipControls>"),
        q if q.starts_with("acl") => (200, "<AccessControlPolicy><Owner><ID>own</ID></Owner><AccessControlList><Grant><Grantee xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"CanonicalUser\"><ID>own</ID></Grantee><Permission>FULL_CONTROL</Permission></Grant><Grant><Grantee xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"Group\"><URI>http://acs.amazonaws.com/groups/global/AllUsers</URI></Grantee><Permission>READ</Permission></Grant></AccessControlList></AccessControlPolicy>"),
        q if q.starts_with("cors") => (200, "<CORSConfiguration><CORSRule><AllowedOrigin>*</AllowedOrigin><AllowedMethod>GET</AllowedMethod><MaxAgeSeconds>3000</MaxAgeSeconds></CORSRule></CORSConfiguration>"),
        q if q.starts_with("lifecycle") => (200, "<LifecycleConfiguration><Rule><ID>expire</ID><Status>Enabled</Status><Filter><Prefix>tmp/</Prefix></Filter><Transition><Days>30</Days><StorageClass>GLACIER</StorageClass></Transition><Expiration><Days>365</Days></Expiration><NoncurrentVersionExpiration><NoncurrentDays>7</NoncurrentDays></NoncurrentVersionExpiration><AbortIncompleteMultipartUpload><DaysAfterInitiation>3</DaysAfterInitiation></AbortIncompleteMultipartUpload></Rule></LifecycleConfiguration>"),
        q if q.starts_with("replication") => (200, "<ReplicationConfiguration><Role>r</Role><Rule><ID>copy</ID><Priority>1</Priority><Status>Enabled</Status><Filter></Filter><Destination><Bucket>arn:aws:s3:::backup</Bucket><StorageClass>STANDARD_IA</StorageClass><ReplicationTime><Status>Enabled</Status><Time><Minutes>15</Minutes></Time></ReplicationTime></Destination><SourceSelectionCriteria><ReplicaModifications><Status>Enabled</Status></ReplicaModifications></SourceSelectionCriteria></Rule></ReplicationConfiguration>"),
        q if q.starts_with("inventory") => (200, "<ListInventoryConfigurationsResult><InventoryConfiguration><Id>daily</Id><IsEnabled>true</IsEnabled><Destination><S3BucketDestination><Bucket>arn:aws:s3:::reports</Bucket><Format>CSV</Format><Prefix>inv</Prefix></S3BucketDestination></Destination><Schedule><Frequency>Daily</Frequency></Schedule><IncludedObjectVersions>All</IncludedObjectVersions></InventoryConfiguration><IsTruncated>false</IsTruncated></ListInventoryConfigurationsResult>"),
        q if q.starts_with("analytics") => (200, "<ListBucketAnalyticsConfigurationResult><IsTruncated>false</IsTruncated><AnalyticsConfiguration><Id>all</Id><Filter><Prefix>logs/</Prefix></Filter><StorageClassAnalysis><DataExport><OutputSchemaVersion>V_1</OutputSchemaVersion><Destination><S3BucketDestination><Format>CSV</Format><Bucket>arn:aws:s3:::reports</Bucket><Prefix>an</Prefix></S3BucketDestination></Destination></DataExport></StorageClassAnalysis></AnalyticsConfiguration></ListBucketAnalyticsConfigurationResult>"),
        q if q.starts_with("metrics") => (200, "<ListMetricsConfigurationsResult><IsTruncated>false</IsTruncated><MetricsConfiguration><Id>EntireBucket</Id></MetricsConfiguration></ListMetricsConfigurationsResult>"),
        q if q.starts_with("metadataConfiguration") => (200, "<GetBucketMetadataConfigurationResult><MetadataConfigurationResult><DestinationResult><TableBucketArn>arn:aws:s3tables:us-east-1:123456789012:bucket/aws-s3</TableBucketArn><TableBucketType>aws</TableBucketType></DestinationResult><JournalTableConfigurationResult><TableStatus>ACTIVE</TableStatus><TableName>journal</TableName><RecordExpiration><Expiration>ENABLED</Expiration><Days>30</Days></RecordExpiration></JournalTableConfigurationResult></MetadataConfigurationResult></GetBucketMetadataConfigurationResult>"),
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
    let n = p.notifications.unwrap();
    assert!(n.eventbridge);
    assert_eq!(n.rules.len(), 1);
    assert_eq!(n.rules[0].kind, "SNS topic");
    assert_eq!(n.rules[0].events, ["s3:ObjectCreated:*"]);
    assert_eq!(n.rules[0].filters, ["prefix: in/"]);
    assert_eq!(p.acceleration, Ok(Some("Enabled".into())));
    let lock = p.object_lock.unwrap();
    assert!(lock.enabled);
    assert_eq!(
        (lock.mode.as_str(), lock.days, lock.years),
        ("GOVERNANCE", Some(30), None)
    );
    let v = p.versioning.unwrap();
    assert_eq!(
        (v.status.as_deref(), v.mfa_delete.as_deref()),
        (Some("Enabled"), Some("Disabled"))
    );
    let tier = &p.tiering.unwrap()[0];
    assert_eq!(
        (
            tier.name.as_str(),
            tier.prefix.as_str(),
            tier.archive_days,
            tier.deep_archive_days
        ),
        ("archive", "logs/", Some(90), Some(180))
    );
    assert_eq!(p.requester_pays, Ok(true));
    let site = p.website.unwrap().unwrap();
    assert_eq!(
        (site.index.as_str(), site.error.as_str()),
        ("index.html", "404.html")
    );
    assert_eq!(site.rules, ["prefix docs/ -> documents/"]);

    let access = p.permissions.public_access.unwrap().unwrap();
    assert!(access.block_public_acls && !access.block_public_policy);
    assert_eq!(
        p.permissions.policy.unwrap().unwrap(),
        r#"{"Version":"2012-10-17","Statement":[]}"#
    );
    assert_eq!(
        p.permissions.ownership.unwrap().as_deref(),
        Some("BucketOwnerEnforced")
    );
    let acl = p.permissions.acl.unwrap();
    assert_eq!(acl[0].grantee, "Bucket owner (your AWS account)");
    assert_eq!(acl[1].grantee, "Everyone (public access)");
    assert_eq!(acl[1].permission, "READ");
    let cors = &p.permissions.cors.unwrap()[0];
    assert_eq!(
        (
            cors.origins.as_slice(),
            cors.methods.as_slice(),
            cors.max_age
        ),
        (&["*".to_string()][..], &["GET".to_string()][..], Some(3000))
    );

    let rule = &p.management.lifecycle.unwrap()[0];
    assert_eq!(rule.name, "expire");
    assert_eq!(rule.scope, "Filtered");
    assert_eq!(
        rule.current,
        [
            "Transition to GLACIER after 30 days",
            "Expire after 365 days"
        ]
    );
    assert_eq!(rule.noncurrent, ["Permanently delete after 7 days"]);
    assert_eq!(rule.abort_multipart_days, Some(3));
    let copy = &p.management.replication.unwrap()[0];
    assert_eq!(
        (
            copy.destination.as_str(),
            copy.priority,
            copy.scope.as_str()
        ),
        ("backup", Some(1), "Entire bucket")
    );
    assert_eq!(copy.storage_class, "STANDARD_IA");
    assert_eq!(copy.time_control, "Enabled");
    assert_eq!(copy.replica_modification_sync, "Enabled");
    let daily = &p.management.inventory.unwrap()[0];
    assert_eq!(daily.destination, "s3://reports/inv");
    assert_eq!(
        (daily.frequency.as_str(), daily.format.as_str()),
        ("Daily", "CSV")
    );
    assert_eq!(p.permissions.policy_status, Ok(Some(true)));
    let analytics = &p.metrics.analytics.unwrap()[0];
    assert_eq!(
        (analytics.scope.as_str(), analytics.export.as_str()),
        ("Prefix: logs/", "s3://reports/an")
    );
    let requests = &p.metrics.request_metrics.unwrap()[0];
    assert_eq!(
        (requests.name.as_str(), requests.scope.as_str()),
        ("EntireBucket", "Entire bucket")
    );
    let metadata = p.metadata.unwrap().unwrap();
    assert_eq!(metadata.tables[0].name, "journal");
    assert_eq!(metadata.tables[0].expires_after_days, Some(30));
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
        q if q.starts_with("versioning") => (200, "<VersioningConfiguration></VersioningConfiguration>"),
        q if q.starts_with("intelligent-tiering") => (200, "<ListBucketIntelligentTieringConfigurationsOutput><IsTruncated>false</IsTruncated></ListBucketIntelligentTieringConfigurationsOutput>"),
        q if q.starts_with("publicAccessBlock") => (404, error("Public")),
        q if q.starts_with("policyStatus") => (404, error("Policy")),
        q if q.starts_with("policy") => (404, error("Policy")),
        q if q.starts_with("ownershipControls") => (404, error("Ownership")),
        q if q.starts_with("acl") => (200, "<AccessControlPolicy><AccessControlList></AccessControlList></AccessControlPolicy>"),
        q if q.starts_with("cors") => (404, error("Cors")),
        q if q.starts_with("lifecycle") => (404, error("Lifecycle")),
        q if q.starts_with("replication") => (404, error("Replication")),
        q if q.starts_with("inventory") => (200, "<ListInventoryConfigurationsResult><IsTruncated>false</IsTruncated></ListInventoryConfigurationsResult>"),
        q if q.starts_with("analytics") => (200, "<ListBucketAnalyticsConfigurationResult><IsTruncated>false</IsTruncated></ListBucketAnalyticsConfigurationResult>"),
        q if q.starts_with("metrics") => (200, "<ListMetricsConfigurationsResult><IsTruncated>false</IsTruncated></ListMetricsConfigurationsResult>"),
        q if q.starts_with("metadataConfiguration") => (404, error("Metadata")),
        q => panic!("unexpected {q}"),
    })
    .bucket_properties("plain", "us-east-1")
    .await
    .unwrap();
    assert_eq!(p.tags, Ok(vec![]));
    assert_eq!(p.encryption, Ok(None));
    assert_eq!(p.logging, Ok(None));
    assert_eq!(p.notifications, Ok(Default::default()));
    assert_eq!(p.acceleration, Ok(None));
    assert_eq!(p.object_lock, Ok(Default::default()));
    assert_eq!(p.versioning, Ok(Default::default()));
    assert_eq!(p.tiering, Ok(vec![]));
    assert_eq!(p.permissions.public_access, Ok(None));
    assert_eq!(p.permissions.policy, Ok(None));
    assert_eq!(p.permissions.policy_status, Ok(None));
    assert_eq!(p.metrics.analytics, Ok(vec![]));
    assert_eq!(p.metrics.request_metrics, Ok(vec![]));
    assert_eq!(p.permissions.ownership, Ok(None));
    assert_eq!(p.permissions.acl, Ok(vec![]));
    assert_eq!(p.permissions.cors, Ok(vec![]));
    assert_eq!(p.management.lifecycle, Ok(vec![]));
    assert_eq!(p.management.replication, Ok(vec![]));
    assert_eq!(p.management.inventory, Ok(vec![]));
    assert_eq!(p.metadata, Ok(None));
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
