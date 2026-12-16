use anyhow::Result;

/// ECR Public is a global service only available in us-east-1.
pub const ECR_PUBLIC_REGION: &str = "us-east-1";

#[derive(Clone, Debug)]
pub struct AwsConfig {
    pub region: String,
    pub account_id: String,
    pub role_arn: String,
    pub region_auto_detected: bool,
    /// Resolved SDK config — reused by all client factories to avoid re-running credential chain.
    sdk_config: aws_config::SdkConfig,
}

impl AwsConfig {
    pub async fn new(region: Option<String>) -> Result<Self> {
        Self::new_with_timeout(region, std::time::Duration::from_secs(10)).await
    }

    pub async fn new_with_timeout(
        region: Option<String>,
        timeout: std::time::Duration,
    ) -> Result<Self> {
        // Check for region early to avoid IMDS timeout
        if region.is_none()
            && std::env::var("AWS_REGION").is_err()
            && std::env::var("AWS_DEFAULT_REGION").is_err()
        {
            return Err(anyhow::anyhow!("Missing Region"));
        }

        let mut config_loader = aws_config::defaults(aws_config::BehaviorVersion::latest());

        // Use profile from AWS_PROFILE env var if set
        let profile_to_use = std::env::var("AWS_PROFILE").ok();
        if let Some(ref profile) = profile_to_use {
            if !profile.is_empty() {
                tracing::info!("Using AWS profile: {}", profile);
                config_loader = config_loader.profile_name(profile);
            }
        }

        if let Some(r) = &region {
            config_loader = config_loader.region(aws_config::Region::new(r.clone()));
        }

        // Load config once — stored and reused for all client factories.
        let sdk_config = tokio::time::timeout(timeout, config_loader.load())
            .await
            .map_err(|_| anyhow::anyhow!("Timeout loading AWS config"))?;

        // Double-check region is set
        if sdk_config.region().is_none() {
            return Err(anyhow::anyhow!("Missing Region"));
        }

        // Try to get identity with timeout
        let (account_id, role_arn) =
            match tokio::time::timeout(timeout, Self::try_get_identity(&sdk_config)).await {
                Ok(Ok((acc, role))) => {
                    tracing::info!("Loaded identity: account={}, role={}", acc, role);
                    (acc, role)
                }
                Ok(Err(e)) => {
                    tracing::error!("Failed to get identity: {}", e);
                    return Err(e);
                }
                Err(_) => return Err(anyhow::anyhow!("Timeout getting AWS identity")),
            };

        let (region_str, auto_detected) = match sdk_config.region() {
            Some(r) => (r.as_ref().to_string(), false),
            None => {
                let fastest = Self::find_fastest_region().await?;
                (fastest, true)
            }
        };

        Ok(Self {
            region: region_str,
            account_id,
            role_arn,
            region_auto_detected: auto_detected,
            sdk_config,
        })
    }

    async fn try_get_identity(config: &aws_config::SdkConfig) -> Result<(String, String)> {
        let sts_client = aws_sdk_sts::Client::new(config);
        let identity = sts_client.get_caller_identity().send().await?;
        let account_id = identity.account().unwrap_or("").to_string();
        let role_arn = identity.arn().unwrap_or("").to_string();
        Ok((account_id, role_arn))
    }

    async fn find_fastest_region() -> Result<String> {
        use std::time::Instant;

        let regions = [
            "us-east-1",
            "us-east-2",
            "us-west-1",
            "us-west-2",
            "af-south-1",
            "ap-east-1",
            "ap-south-1",
            "ap-south-2",
            "ap-northeast-1",
            "ap-northeast-2",
            "ap-northeast-3",
            "ap-southeast-1",
            "ap-southeast-2",
            "ap-southeast-3",
            "ap-southeast-4",
            "ca-central-1",
            "ca-west-1",
            "eu-central-1",
            "eu-central-2",
            "eu-west-1",
            "eu-west-2",
            "eu-west-3",
            "eu-north-1",
            "eu-south-1",
            "eu-south-2",
            "il-central-1",
            "me-central-1",
            "me-south-1",
            "sa-east-1",
        ];

        let mut tasks = Vec::new();

        for &region in &regions {
            let region_name = region.to_string();
            tasks.push(tokio::spawn(async move {
                let config = aws_config::defaults(aws_config::BehaviorVersion::latest())
                    .region(aws_config::Region::new(region_name.clone()))
                    .load()
                    .await;
                let s3 = aws_sdk_s3::Client::new(&config);
                let start = Instant::now();
                match tokio::time::timeout(
                    std::time::Duration::from_secs(2),
                    s3.list_buckets().send(),
                )
                .await
                {
                    Ok(Ok(_)) => Some((region_name, start.elapsed())),
                    _ => Some((region_name, std::time::Duration::from_secs(9999))),
                }
            }));
        }

        let results = futures::future::join_all(tasks).await;
        let mut latencies: Vec<(String, std::time::Duration)> = results
            .into_iter()
            .filter_map(|r| r.ok().flatten())
            .collect();

        latencies.sort_by_key(|(_, d)| *d);

        latencies
            .first()
            .map(|(r, _)| r.clone())
            .ok_or_else(|| anyhow::anyhow!("Could not determine fastest region"))
    }

    /// The same sign-in in another Region: the credentials, account and role
    /// carry over, so no request is made. Every client built from the result
    /// calls `region`.
    pub fn in_region(&self, region: &str) -> Self {
        Self {
            region: region.to_string(),
            account_id: self.account_id.clone(),
            role_arn: self.role_arn.clone(),
            region_auto_detected: false,
            sdk_config: self
                .sdk_config
                .to_builder()
                .region(aws_config::Region::new(region.to_string()))
                .build(),
        }
    }

    pub fn dummy(region: Option<String>) -> Self {
        // Build a minimal SdkConfig with just the region — no credential resolution.
        let region_str = region.unwrap_or_default();
        let sdk_config = aws_config::SdkConfig::builder()
            .behavior_version(aws_config::BehaviorVersion::latest())
            .region(aws_config::Region::new(region_str.clone()))
            .build();
        Self {
            region: region_str,
            account_id: "".to_string(),
            role_arn: "".to_string(),
            region_auto_detected: false,
            sdk_config,
        }
    }

    /// Test-only constructor: build an `AwsConfig` from a pre-built `SdkConfig`
    /// (e.g. with a mock HTTP client) and a region/account. The `sdk_config`
    /// replaces the one from `dummy`, allowing tests outside this module to
    /// inject mock transport.
    #[cfg(test)]
    pub(crate) fn from_sdk_config(
        sdk_config: aws_config::SdkConfig,
        region: &str,
        account_id: &str,
    ) -> Self {
        Self {
            region: region.to_string(),
            account_id: account_id.to_string(),
            role_arn: String::new(),
            region_auto_detected: false,
            sdk_config,
        }
    }

    pub async fn get_account_for_profile(profile: &str, region: &str) -> Result<String> {
        let config = aws_config::defaults(aws_config::BehaviorVersion::latest())
            .profile_name(profile)
            .region(aws_config::Region::new(region.to_string()))
            .load()
            .await;

        let sts_client = aws_sdk_sts::Client::new(&config);
        let identity = sts_client.get_caller_identity().send().await?;
        Ok(identity.account().unwrap_or("").to_string())
    }

    // ── Client factories ──────────────────────────────────────────────────────
    // All factories reuse self.sdk_config — credentials are already resolved,
    // so these are instantaneous (no network calls).

    pub fn acm_client(&self) -> aws_sdk_acm::Client {
        aws_sdk_acm::Client::new(&self.sdk_config)
    }

    pub fn s3_client(&self) -> aws_sdk_s3::Client {
        aws_sdk_s3::Client::new(&self.sdk_config)
    }

    /// The same credentials and identity, pointed at another Region.
    pub fn for_region(&self, region: &str) -> Self {
        Self {
            region: region.to_string(),
            account_id: self.account_id.clone(),
            role_arn: self.role_arn.clone(),
            region_auto_detected: false,
            sdk_config: self
                .sdk_config
                .to_builder()
                .region(aws_config::Region::new(region.to_string()))
                .build(),
        }
    }

    pub async fn s3_client_with_region(&self, region: &str) -> aws_sdk_s3::Client {
        // Needs a different region — build a new config with the same credentials.
        let config = self
            .sdk_config
            .to_builder()
            .region(aws_config::Region::new(region.to_string()))
            .build();
        aws_sdk_s3::Client::new(&config)
    }

    pub fn cloudformation_client(&self) -> aws_sdk_cloudformation::Client {
        aws_sdk_cloudformation::Client::new(&self.sdk_config)
    }

    pub fn cloudtrail_client(&self) -> aws_sdk_cloudtrail::Client {
        aws_sdk_cloudtrail::Client::new(&self.sdk_config)
    }

    pub fn lambda_client(&self) -> aws_sdk_lambda::Client {
        aws_sdk_lambda::Client::new(&self.sdk_config)
    }

    pub fn iam_client(&self) -> aws_sdk_iam::Client {
        aws_sdk_iam::Client::new(&self.sdk_config)
    }

    pub fn ecr_client(&self) -> aws_sdk_ecr::Client {
        aws_sdk_ecr::Client::new(&self.sdk_config)
    }

    pub fn kms_client(&self) -> aws_sdk_kms::Client {
        aws_sdk_kms::Client::new(&self.sdk_config)
    }

    pub fn efs_client(&self) -> aws_sdk_efs::Client {
        aws_sdk_efs::Client::new(&self.sdk_config)
    }

    pub fn dynamodb_client(&self) -> aws_sdk_dynamodb::Client {
        aws_sdk_dynamodb::Client::new(&self.sdk_config)
    }

    pub fn resource_explorer_client(&self) -> aws_sdk_resourceexplorer2::Client {
        aws_sdk_resourceexplorer2::Client::new(&self.sdk_config)
    }

    pub fn schemas_client(&self) -> aws_sdk_schemas::Client {
        aws_sdk_schemas::Client::new(&self.sdk_config)
    }

    pub fn eventbridge_client(&self) -> aws_sdk_eventbridge::Client {
        aws_sdk_eventbridge::Client::new(&self.sdk_config)
    }

    pub fn elbv2_client(&self) -> aws_sdk_elasticloadbalancingv2::Client {
        aws_sdk_elasticloadbalancingv2::Client::new(&self.sdk_config)
    }

    pub fn rds_client(&self) -> aws_sdk_rds::Client {
        aws_sdk_rds::Client::new(&self.sdk_config)
    }

    pub fn dms_client(&self) -> aws_sdk_databasemigration::Client {
        aws_sdk_databasemigration::Client::new(&self.sdk_config)
    }

    pub fn fsx_client(&self) -> aws_sdk_fsx::Client {
        aws_sdk_fsx::Client::new(&self.sdk_config)
    }

    pub fn ecr_public_client(&self) -> aws_sdk_ecrpublic::Client {
        // ECR Public is a global service only available in us-east-1.
        // Reuse stored credentials but override region.
        let config = aws_config::SdkConfig::builder()
            .behavior_version(aws_config::BehaviorVersion::latest())
            .region(aws_config::Region::new(ECR_PUBLIC_REGION))
            .credentials_provider(
                self.sdk_config
                    .credentials_provider()
                    .expect("credentials must be set")
                    .clone(),
            )
            .build();
        aws_sdk_ecrpublic::Client::new(&config)
    }

    pub fn cloudwatch_client(&self) -> aws_sdk_cloudwatch::Client {
        aws_sdk_cloudwatch::Client::new(&self.sdk_config)
    }

    pub fn sqs_client(&self) -> aws_sdk_sqs::Client {
        aws_sdk_sqs::Client::new(&self.sdk_config)
    }

    pub fn sns_client(&self) -> aws_sdk_sns::Client {
        aws_sdk_sns::Client::new(&self.sdk_config)
    }

    pub fn ssm_client(&self) -> aws_sdk_ssm::Client {
        aws_sdk_ssm::Client::new(&self.sdk_config)
    }

    pub fn autoscaling_client(&self) -> aws_sdk_autoscaling::Client {
        aws_sdk_autoscaling::Client::new(&self.sdk_config)
    }

    pub fn codebuild_client(&self) -> aws_sdk_codebuild::Client {
        aws_sdk_codebuild::Client::new(&self.sdk_config)
    }

    pub fn codepipeline_client(&self) -> aws_sdk_codepipeline::Client {
        aws_sdk_codepipeline::Client::new(&self.sdk_config)
    }

    pub fn cognito_client(&self) -> aws_sdk_cognitoidentityprovider::Client {
        aws_sdk_cognitoidentityprovider::Client::new(&self.sdk_config)
    }

    pub fn firehose_client(&self) -> aws_sdk_firehose::Client {
        aws_sdk_firehose::Client::new(&self.sdk_config)
    }

    pub fn kinesis_client(&self) -> aws_sdk_kinesis::Client {
        aws_sdk_kinesis::Client::new(&self.sdk_config)
    }

    pub fn elasticache_client(&self) -> aws_sdk_elasticache::Client {
        aws_sdk_elasticache::Client::new(&self.sdk_config)
    }

    pub fn athena_client(&self) -> aws_sdk_athena::Client {
        aws_sdk_athena::Client::new(&self.sdk_config)
    }

    pub fn guardduty_client(&self) -> aws_sdk_guardduty::Client {
        aws_sdk_guardduty::Client::new(&self.sdk_config)
    }

    pub fn securityhub_client(&self) -> aws_sdk_securityhub::Client {
        aws_sdk_securityhub::Client::new(&self.sdk_config)
    }

    pub fn glue_client(&self) -> aws_sdk_glue::Client {
        aws_sdk_glue::Client::new(&self.sdk_config)
    }

    pub fn redshift_client(&self) -> aws_sdk_redshift::Client {
        aws_sdk_redshift::Client::new(&self.sdk_config)
    }

    pub fn sagemaker_client(&self) -> aws_sdk_sagemaker::Client {
        aws_sdk_sagemaker::Client::new(&self.sdk_config)
    }

    pub fn sesv2_client(&self) -> aws_sdk_sesv2::Client {
        aws_sdk_sesv2::Client::new(&self.sdk_config)
    }

    /// Organizations answers in one Region of each partition.
    pub fn organizations_client(&self) -> aws_sdk_organizations::Client {
        let home = crate::organizations::home_region(&self.region);
        let config = aws_sdk_organizations::config::Builder::from(&self.sdk_config)
            .region(aws_config::Region::new(home))
            .build();
        aws_sdk_organizations::Client::from_conf(config)
    }

    pub fn emr_client(&self) -> aws_sdk_emr::Client {
        aws_sdk_emr::Client::new(&self.sdk_config)
    }

    pub fn apprunner_client(&self) -> aws_sdk_apprunner::Client {
        aws_sdk_apprunner::Client::new(&self.sdk_config)
    }

    pub fn appsync_client(&self) -> aws_sdk_appsync::Client {
        aws_sdk_appsync::Client::new(&self.sdk_config)
    }

    pub fn kafka_client(&self) -> aws_sdk_kafka::Client {
        aws_sdk_kafka::Client::new(&self.sdk_config)
    }

    pub fn mq_client(&self) -> aws_sdk_mq::Client {
        aws_sdk_mq::Client::new(&self.sdk_config)
    }

    pub fn batch_client(&self) -> aws_sdk_batch::Client {
        aws_sdk_batch::Client::new(&self.sdk_config)
    }

    pub fn codecommit_client(&self) -> aws_sdk_codecommit::Client {
        aws_sdk_codecommit::Client::new(&self.sdk_config)
    }

    pub fn codedeploy_client(&self) -> aws_sdk_codedeploy::Client {
        aws_sdk_codedeploy::Client::new(&self.sdk_config)
    }

    pub fn codeartifact_client(&self) -> aws_sdk_codeartifact::Client {
        aws_sdk_codeartifact::Client::new(&self.sdk_config)
    }

    pub fn codeconnections_client(&self) -> aws_sdk_codeconnections::Client {
        aws_sdk_codeconnections::Client::new(&self.sdk_config)
    }

    pub fn opensearch_client(&self) -> aws_sdk_opensearch::Client {
        aws_sdk_opensearch::Client::new(&self.sdk_config)
    }

    pub fn wafv2_client(&self) -> aws_sdk_wafv2::Client {
        aws_sdk_wafv2::Client::new(&self.sdk_config)
    }

    /// WAF for CloudFront answers only in us-east-1.
    pub fn wafv2_global_client(&self) -> aws_sdk_wafv2::Client {
        let config = aws_sdk_wafv2::config::Builder::from(&self.sdk_config)
            .region(aws_config::Region::new("us-east-1"))
            .build();
        aws_sdk_wafv2::Client::from_conf(config)
    }

    /// CloudFront is global: the SDK picks the partition's endpoint.
    pub fn cloudfront_client(&self) -> aws_sdk_cloudfront::Client {
        aws_sdk_cloudfront::Client::new(&self.sdk_config)
    }

    pub fn secretsmanager_client(&self) -> aws_sdk_secretsmanager::Client {
        aws_sdk_secretsmanager::Client::new(&self.sdk_config)
    }

    pub fn sfn_client(&self) -> aws_sdk_sfn::Client {
        aws_sdk_sfn::Client::new(&self.sdk_config)
    }

    pub fn cloudwatch_logs_client(&self) -> aws_sdk_cloudwatchlogs::Client {
        aws_sdk_cloudwatchlogs::Client::new(&self.sdk_config)
    }

    pub fn pipes_client(&self) -> aws_sdk_pipes::Client {
        aws_sdk_pipes::Client::new(&self.sdk_config)
    }

    pub fn ec2_client(&self) -> aws_sdk_ec2::Client {
        aws_sdk_ec2::Client::new(&self.sdk_config)
    }

    pub fn apigateway_client(&self) -> aws_sdk_apigateway::Client {
        aws_sdk_apigateway::Client::new(&self.sdk_config)
    }

    pub fn apigatewayv2_client(&self) -> aws_sdk_apigatewayv2::Client {
        aws_sdk_apigatewayv2::Client::new(&self.sdk_config)
    }

    pub fn bedrock_client(&self) -> aws_sdk_bedrock::Client {
        aws_sdk_bedrock::Client::new(&self.sdk_config)
    }

    pub fn ecs_client(&self) -> aws_sdk_ecs::Client {
        aws_sdk_ecs::Client::new(&self.sdk_config)
    }

    pub fn eks_client(&self) -> aws_sdk_eks::Client {
        aws_sdk_eks::Client::new(&self.sdk_config)
    }

    /// Route 53 is global: the SDK sends every Region to its global endpoint.
    pub fn route53_client(&self) -> aws_sdk_route53::Client {
        aws_sdk_route53::Client::new(&self.sdk_config)
    }

    /// AWS Config of the Region.
    pub fn configservice_client(&self) -> aws_sdk_config::Client {
        aws_sdk_config::Client::new(&self.sdk_config)
    }

    pub fn alarms_client(&self) -> aws_sdk_cloudwatch::Client {
        aws_sdk_cloudwatch::Client::new(&self.sdk_config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dummy_config_with_region() {
        let region = "us-west-2";
        let config = AwsConfig::dummy(Some(region.to_string()));
        assert_eq!(config.region, region);
        assert_eq!(config.account_id, "");
        assert!(!config.region_auto_detected);
    }

    #[test]
    fn test_dummy_config_without_region() {
        let config = AwsConfig::dummy(None);
        assert_eq!(config.region, "");
        assert_eq!(config.account_id, "");
        assert!(!config.region_auto_detected);
    }

    #[test]
    fn in_region_keeps_the_sign_in_and_moves_every_client() {
        use aws_sdk_sts::config::{Credentials, SharedCredentialsProvider};
        let credentials = Credentials::new("a", "b", None, None, "test");
        let sdk_config = aws_config::SdkConfig::builder()
            .behavior_version(aws_config::BehaviorVersion::latest())
            .region(aws_config::Region::new("us-east-1"))
            .credentials_provider(SharedCredentialsProvider::new(credentials))
            .build();
        let mut config = AwsConfig::from_sdk_config(sdk_config, "us-east-1", "123456789012");
        config.role_arn = "arn:aws:iam::123456789012:role/Admin".into();
        let moved = config.in_region("eu-west-1");
        assert_eq!(moved.region, "eu-west-1");
        assert_eq!(moved.account_id, "123456789012");
        assert_eq!(moved.role_arn, config.role_arn);
        assert_eq!(
            moved.sdk_config.region().map(|r| r.as_ref()),
            Some("eu-west-1")
        );
        assert!(moved.sdk_config.credentials_provider().is_some());
        assert_eq!(
            moved.ec2_client().config().region().map(|r| r.as_ref()),
            Some("eu-west-1")
        );
        // The original is untouched.
        assert_eq!(config.region, "us-east-1");
        assert_eq!(
            config.ec2_client().config().region().map(|r| r.as_ref()),
            Some("us-east-1")
        );
    }

    #[tokio::test]
    async fn test_new_fails_without_credentials() {
        // Clear AWS env vars to simulate no credentials
        std::env::remove_var("AWS_ACCESS_KEY_ID");
        std::env::remove_var("AWS_SECRET_ACCESS_KEY");
        std::env::remove_var("AWS_SESSION_TOKEN");
        std::env::set_var("AWS_PROFILE", "nonexistent-profile-test");

        let result = AwsConfig::new(Some("us-east-1".to_string())).await;

        // Should fail with credentials error before attempting region detection
        assert!(result.is_err());
        let err_str = format!("{}", result.unwrap_err());
        // Can be credentials error or dispatch failure (both indicate auth issues)
        assert!(
            err_str.contains("credentials")
                || err_str.contains("profile")
                || err_str.contains("dispatch"),
            "Expected auth error, got: {}",
            err_str
        );
    }

    #[tokio::test]
    async fn test_timeout_is_configurable() {
        std::env::remove_var("AWS_ACCESS_KEY_ID");
        std::env::remove_var("AWS_SECRET_ACCESS_KEY");
        std::env::set_var("AWS_PROFILE", "nonexistent-profile-test");

        // Test with very short timeout
        let result = AwsConfig::new_with_timeout(
            Some("us-east-1".to_string()),
            std::time::Duration::from_millis(100),
        )
        .await;

        assert!(result.is_err());
    }

    #[test]
    fn test_dummy_config_preserves_values() {
        let region = "eu-west-1";
        let config = AwsConfig::dummy(Some(region.to_string()));
        assert_eq!(config.region, region);
        assert_eq!(config.account_id, "");
        assert_eq!(config.role_arn, "");
        assert!(!config.region_auto_detected);
    }

    #[test]
    fn test_ecr_public_region_is_us_east_1() {
        // ECR Public is a global service — must always use us-east-1 regardless of user region.
        assert_eq!(ECR_PUBLIC_REGION, "us-east-1");
    }

    #[test]
    fn test_client_factories_are_sync() {
        // All client factories (except s3_client_with_region) must be sync —
        // they should not do any async work after credentials are resolved.
        let config = AwsConfig::dummy(Some("us-east-1".to_string()));
        let _ = config.s3_client();
        let _ = config.ecr_client();
        let _ = config.cloudwatch_client();
        let _ = config.lambda_client();
        let _ = config.iam_client();
        let _ = config.sqs_client();
        let _ = config.ec2_client();
    }
}

#[cfg(test)]
mod pagination_tests {
    use super::*;
    use crate::dynamodb::DynamoDbClient;
    use crate::rds::{InventoryOptions, RdsClient};
    use crate::VpcClient;
    use aws_smithy_http_client::test_util::{ReplayEvent, StaticReplayClient};
    use aws_smithy_types::body::SdkBody;

    fn replay(uri: &str, request: String, status: u16, response: String) -> ReplayEvent {
        ReplayEvent::new(
            http::Request::builder()
                .method("POST")
                .uri(uri)
                .body(SdkBody::from(request))
                .unwrap(),
            http::Response::builder()
                .status(status)
                .body(SdkBody::from(response))
                .unwrap(),
        )
    }

    fn config(http_client: &StaticReplayClient) -> AwsConfig {
        let sdk_config = aws_config::SdkConfig::builder()
            .behavior_version(aws_config::BehaviorVersion::latest())
            .region(aws_config::Region::new("us-east-1"))
            .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
                aws_sdk_iam::config::Credentials::new(
                    "test-key",
                    "test-secret",
                    None,
                    None,
                    "test",
                ),
            ))
            .retry_config(aws_config::retry::RetryConfig::disabled())
            .http_client(http_client.clone())
            .build();
        AwsConfig {
            sdk_config,
            ..AwsConfig::dummy(Some("us-east-1".to_string()))
        }
    }

    #[tokio::test]
    async fn s3_buckets_read_paginated_with_their_regions() {
        use aws_smithy_http_client::test_util::infallible_client_fn;
        use std::sync::{Arc, Mutex};
        let queries = Arc::new(Mutex::new(Vec::new()));
        let capture = queries.clone();
        let http = infallible_client_fn(move |request| {
            assert_eq!(request.method(), http::Method::GET);
            let query = request.uri().query().unwrap_or_default().to_string();
            let body = if query.contains("continuation-token=page-2") {
                "<ListAllMyBucketsResult><Buckets>\
                 <Bucket><Name>gamma</Name><CreationDate>2024-03-01T00:00:00.000Z</CreationDate></Bucket>\
                 </Buckets></ListAllMyBucketsResult>"
            } else {
                "<ListAllMyBucketsResult><Buckets>\
                 <Bucket><Name>alpha</Name><CreationDate>2024-01-01T00:00:00.000Z</CreationDate><BucketRegion>us-east-2</BucketRegion></Bucket>\
                 <Bucket><Name>beta</Name><CreationDate>2024-02-01T00:00:00.000Z</CreationDate><BucketRegion>eu-west-1</BucketRegion></Bucket>\
                 </Buckets><ContinuationToken>page-2</ContinuationToken></ListAllMyBucketsResult>"
            };
            capture.lock().unwrap().push(query);
            http::Response::builder()
                .status(200)
                .body(body.as_bytes().to_vec())
                .unwrap()
        });
        let mut config = config(&StaticReplayClient::new(vec![]));
        config.sdk_config = config.sdk_config.to_builder().http_client(http).build();
        let buckets = crate::S3Client::new(config).list_buckets().await.unwrap();
        let rows: Vec<_> = buckets
            .iter()
            .map(|(name, region, _)| (name.as_str(), region.as_str()))
            .collect();
        // A bucket the API returns without a Region keeps none.
        assert_eq!(
            rows,
            [("alpha", "us-east-2"), ("beta", "eu-west-1"), ("gamma", "")]
        );
        let queries = queries.lock().unwrap();
        assert_eq!(queries.len(), 2, "the continuation is followed");
        // Only a paginated ListBuckets returns BucketRegion.
        for query in queries.iter() {
            assert!(query.contains("max-buckets=10000"), "{query}");
        }
        assert!(!queries[0].contains("continuation-token"));
    }

    #[tokio::test]
    async fn s3_object_preview_uses_bounded_range_in_the_bucket_region_and_handles_empty_objects() {
        use aws_smithy_http_client::test_util::infallible_client_fn;
        use std::sync::{Arc, Mutex};
        let calls = Arc::new(Mutex::new(Vec::new()));
        let capture = calls.clone();
        let http = infallible_client_fn(move |request| {
            assert_eq!(
                request.uri().host(),
                Some("fixture-bucket.s3.us-west-2.amazonaws.com")
            );
            capture.lock().unwrap().push((
                request.method().to_string(),
                request.uri().path().to_string(),
            ));
            if request.method() == http::Method::HEAD {
                assert_eq!(request.uri().path(), "/empty.txt");
                return http::Response::builder()
                    .status(200)
                    .header("content-length", "0")
                    .header("content-type", "text/plain")
                    .body(vec![])
                    .unwrap();
            }
            assert_eq!(
                request.headers()["range"],
                format!("bytes=0-{}", crate::s3::object::PREVIEW_LIMIT)
            );
            if request.uri().path() == "/empty.txt" {
                http::Response::builder()
                    .status(416)
                    .body(b"<Error><Code>InvalidRange</Code></Error>".to_vec())
                    .unwrap()
            } else {
                assert_eq!(request.uri().path(), "/prefix/hello%20world.json");
                http::Response::builder()
                    .status(206)
                    .header("content-type", "application/json")
                    .body(br#"{"enabled":true}"#.to_vec())
                    .unwrap()
            }
        });
        let mut config = config(&StaticReplayClient::new(vec![]));
        config.sdk_config = config.sdk_config.to_builder().http_client(http).build();
        let client = crate::S3Client::new(config);
        let preview = client
            .preview_object("fixture-bucket", "us-west-2", "prefix/hello world.json")
            .await
            .unwrap();
        assert_eq!(preview.format, crate::s3::object::TextFormat::Json);
        assert!(preview.text.contains("\"enabled\": true"));
        assert!(!preview.truncated);
        let empty = client
            .preview_object("fixture-bucket", "us-west-2", "empty.txt")
            .await
            .unwrap();
        assert!(empty.text.is_empty());
        assert_eq!(calls.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn s3_object_download_preserves_binary_bytes_and_existing_files_without_more_requests() {
        use aws_smithy_http_client::test_util::infallible_client_fn;
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let capture = calls.clone();
        let http = infallible_client_fn(move |request| {
            capture.fetch_add(1, Ordering::Relaxed);
            assert_eq!(request.method(), http::Method::GET);
            assert_eq!(request.uri().path(), "/prefix/object.bin");
            assert!(request.headers().get("range").is_none());
            http::Response::builder()
                .status(200)
                .header("content-length", "5")
                .body(vec![0, 1, 2, 254, 255])
                .unwrap()
        });
        let mut config = config(&StaticReplayClient::new(vec![]));
        config.sdk_config = config.sdk_config.to_builder().http_client(http).build();
        let client = crate::S3Client::new(config);
        let directory = std::env::temp_dir().join(format!(
            "rusticity-s3-wire-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        let path = client
            .download_object(
                "fixture-bucket",
                "us-east-1",
                "prefix/object.bin",
                &directory,
            )
            .await
            .unwrap();
        assert_eq!(path, directory.join("object.bin"));
        assert_eq!(std::fs::read(&path).unwrap(), [0, 1, 2, 254, 255]);
        assert!(client
            .download_object(
                "fixture-bucket",
                "us-east-1",
                "prefix/object.bin",
                &directory
            )
            .await
            .is_err());
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn linked_log_group_lookup_requests_exact_identifier_and_keeps_metadata() {
        let name = "/aws/lambda/GrantFn";
        let uri = "https://logs.us-east-1.amazonaws.com/";
        let request = serde_json::json!({"logGroupIdentifiers": [name]}).to_string();
        let http = StaticReplayClient::new(vec![replay(uri, request, 200,
            r#"{"logGroups":[{"logGroupName":"/aws/lambda/GrantFn","storedBytes":13529,"retentionInDays":30,"creationTime":1700000000000,"logGroupClass":"STANDARD","arn":"arn:aws:logs:us-east-1:123456789012:log-group:/aws/lambda/GrantFn:*","logGroupArn":"arn:aws:logs:us-east-1:123456789012:log-group:/aws/lambda/GrantFn","deletionProtectionEnabled":true}]}"#.into())]);
        let client = crate::CloudWatchClient::new(config(&http)).await.unwrap();
        let row = client.get_log_group(name).await.unwrap().unwrap();
        assert_eq!(row.name, name);
        assert_eq!(row.stored_bytes, Some(13529));
        assert_eq!(row.retention_days, Some(30));
        assert_eq!(row.log_class.as_deref(), Some("STANDARD"));
        assert!(row.creation_time.is_some());
        assert!(row.arn.as_deref().unwrap().ends_with(":*"));
        assert!(row.log_group_arn.as_deref().unwrap().ends_with(name));
        assert_eq!(row.deletion_protection_enabled, Some(true));
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn linked_log_group_lookup_does_not_accept_neighbors_or_hide_access_errors() {
        for (status, response) in [
            (200, r#"{"logGroups":[]}"#),
            (
                200,
                r#"{"logGroups":[{"logGroupName":"/aws/lambda/GrantFn-old"}]}"#,
            ),
            (
                400,
                r#"{"__type":"AccessDeniedException","message":"denied"}"#,
            ),
        ] {
            let http = StaticReplayClient::new(vec![replay(
                "https://logs.us-east-1.amazonaws.com/",
                r#"{"logGroupIdentifiers":["/aws/lambda/GrantFn"]}"#.into(),
                status,
                response.into(),
            )]);
            let client = crate::CloudWatchClient::new(config(&http)).await.unwrap();
            let result = client.get_log_group("/aws/lambda/GrantFn").await;
            if status == 200 {
                assert!(result.unwrap().is_none());
            } else {
                assert!(result.is_err());
            }
            http.assert_requests_match(&[]);
        }
        let http = StaticReplayClient::new(vec![]);
        let client = crate::CloudWatchClient::new(config(&http)).await.unwrap();
        assert!(client.get_log_group("").await.is_err());
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn metric_reader_callers_keep_service_specific_requests_and_propagate_errors() {
        use aws_smithy_http_client::test_util::infallible_client_fn;
        use std::sync::{Arc, Mutex};
        let requests = Arc::new(Mutex::new(Vec::new()));
        let capture = requests.clone();
        let http = infallible_client_fn(move |request| {
            capture
                .lock()
                .unwrap()
                .push(request.body().bytes().unwrap().to_vec());
            // CloudWatch's CBOR response: an empty map represents no datapoints.
            http::Response::builder()
                .status(200)
                .body(vec![0xa0u8])
                .unwrap()
        });
        let mut config = config(&StaticReplayClient::new(vec![]));
        config.sdk_config = config.sdk_config.to_builder().http_client(http).build();
        let lambda = crate::LambdaClient::new(config.clone());
        let ec2 = crate::Ec2Client::new(config.clone());
        let sqs = crate::SqsClient::new(config.clone());
        macro_rules! check {
            ($call:expr, $namespace:literal, $name:literal, $stat:literal) => {{
                assert!($call.await.unwrap().is_empty());
                let guard = requests.lock().unwrap();
                let body = guard.last().unwrap();
                for token in [$namespace, $name, $stat] {
                    assert!(
                        body.windows(token.len()).any(|b| b == token.as_bytes()),
                        "Missing {token}"
                    );
                }
            }};
        }
        check!(
            lambda.get_invocations_metric("fn", Some("fn:alias")),
            "AWS/Lambda",
            "Invocations",
            "Sum"
        );
        assert!(requests.lock().unwrap()[0]
            .windows(8)
            .any(|b| b == b"fn:alias"));
        check!(
            lambda.get_duration_metric("fn", aws_sdk_cloudwatch::types::Statistic::Minimum),
            "AWS/Lambda",
            "Duration",
            "Minimum"
        );
        check!(
            lambda.get_errors_metric("fn"),
            "AWS/Lambda",
            "Errors",
            "Sum"
        );
        check!(
            lambda.get_throttles_metric("fn"),
            "AWS/Lambda",
            "Throttles",
            "Sum"
        );
        check!(
            lambda.get_concurrent_executions_metric("fn"),
            "AWS/Lambda",
            "ConcurrentExecutions",
            "Maximum"
        );
        check!(
            lambda.get_recursive_invocations_dropped_metric("fn"),
            "AWS/Lambda",
            "RecursiveInvocationsDropped",
            "Sum"
        );
        check!(
            lambda.get_async_event_age_metric("fn", aws_sdk_cloudwatch::types::Statistic::Maximum),
            "AWS/Lambda",
            "AsyncEventAge",
            "Maximum"
        );
        check!(
            lambda.get_async_events_received_metric("fn"),
            "AWS/Lambda",
            "AsyncEventsReceived",
            "Sum"
        );
        check!(
            lambda.get_async_events_dropped_metric("fn"),
            "AWS/Lambda",
            "AsyncEventsDropped",
            "Sum"
        );
        check!(
            lambda.get_destination_delivery_failures_metric("fn"),
            "AWS/Lambda",
            "DestinationDeliveryFailures",
            "Sum"
        );
        check!(
            lambda.get_dead_letter_errors_metric("fn"),
            "AWS/Lambda",
            "DeadLetterErrors",
            "Sum"
        );
        check!(
            lambda.get_iterator_age_metric("fn"),
            "AWS/Lambda",
            "IteratorAge",
            "Maximum"
        );
        check!(
            ec2.get_cpu_metrics("i-test"),
            "AWS/EC2",
            "CPUUtilization",
            "Average"
        );
        check!(
            ec2.get_network_in_metrics("i-test"),
            "AWS/EC2",
            "NetworkIn",
            "Average"
        );
        check!(
            ec2.get_network_out_metrics("i-test"),
            "AWS/EC2",
            "NetworkOut",
            "Average"
        );
        check!(
            ec2.get_network_packets_in_metrics("i-test"),
            "AWS/EC2",
            "NetworkPacketsIn",
            "Average"
        );
        check!(
            ec2.get_network_packets_out_metrics("i-test"),
            "AWS/EC2",
            "NetworkPacketsOut",
            "Average"
        );
        check!(
            ec2.get_metadata_no_token_metrics("i-test"),
            "AWS/EC2",
            "MetadataNoToken",
            "Average"
        );
        check!(
            sqs.get_queue_metrics("queue"),
            "AWS/SQS",
            "ApproximateAgeOfOldestMessage",
            "Maximum"
        );
        check!(
            sqs.get_queue_delayed_metrics("queue"),
            "AWS/SQS",
            "ApproximateNumberOfMessagesDelayed",
            "Average"
        );
        check!(
            sqs.get_queue_not_visible_metrics("queue"),
            "AWS/SQS",
            "ApproximateNumberOfMessagesNotVisible",
            "Average"
        );
        check!(
            sqs.get_queue_visible_metrics("queue"),
            "AWS/SQS",
            "ApproximateNumberOfMessagesVisible",
            "Average"
        );
        check!(
            sqs.get_queue_empty_receives_metrics("queue"),
            "AWS/SQS",
            "NumberOfEmptyReceives",
            "Sum"
        );
        check!(
            sqs.get_queue_messages_deleted_metrics("queue"),
            "AWS/SQS",
            "NumberOfMessagesDeleted",
            "Sum"
        );
        check!(
            sqs.get_queue_messages_received_metrics("queue"),
            "AWS/SQS",
            "NumberOfMessagesReceived",
            "Sum"
        );
        check!(
            sqs.get_queue_messages_sent_metrics("queue"),
            "AWS/SQS",
            "NumberOfMessagesSent",
            "Sum"
        );
        check!(
            sqs.get_queue_sent_message_size_metrics("queue"),
            "AWS/SQS",
            "SentMessageSize",
            "Average"
        );
        let alarms = crate::AlarmsClient::new(config.clone());
        check!(
            alarms.get_metric_statistics(crate::MetricStatsRequest {
                namespace: "Custom/Test",
                metric_name: "Samples",
                statistic: "SampleCount",
                period: 120,
                dimensions: &[("Key".into(), "Value".into())],
                start_time: chrono::DateTime::from_timestamp(100, 0).unwrap(),
                end_time: chrono::DateTime::from_timestamp(1000, 0).unwrap(),
            }),
            "Custom/Test",
            "Samples",
            "SampleCount"
        );
        assert_eq!(requests.lock().unwrap().len(), 28);
        config.sdk_config = config
            .sdk_config
            .to_builder()
            .http_client(infallible_client_fn(|_| {
                http::Response::builder()
                    .status(403)
                    .body(vec![0xa0u8])
                    .unwrap()
            }))
            .build();
        assert!(crate::LambdaClient::new(config)
            .get_errors_metric("fn")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn vpc_full_properties_paginate_related_inventories_and_survive_denied_reads() {
        use aws_smithy_http_client::test_util::infallible_client_fn;
        use std::sync::{Arc, Mutex};
        for deny_routes in [false, true] {
            let requests = Arc::new(Mutex::new(Vec::new()));
            let captured = requests.clone();
            // Dispatch by operation: related inventories are fetched concurrently.
            let http = infallible_client_fn(move |request| {
                let body = std::str::from_utf8(request.body().bytes().unwrap())
                    .unwrap()
                    .to_string();
                captured.lock().unwrap().push(body.clone());
                let (status, response) = if body.contains("Action=DescribeVpcs&") {
                    (200, "<DescribeVpcsResponse><vpcSet><item><vpcId>vpc-test</vpcId><state>available</state></item></vpcSet></DescribeVpcsResponse>")
                } else if body.contains("Action=DescribeRouteTables&") {
                    assert!(body.contains("association.main"));
                    assert!(body.contains("true"));
                    if deny_routes {
                        (403, "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>")
                    } else if body.contains("NextToken=route2") {
                        (200, "<DescribeRouteTablesResponse><routeTableSet><item><vpcId>vpc-test</vpcId><routeTableId>rtb-main</routeTableId><associationSet><item><main>true</main></item></associationSet></item></routeTableSet></DescribeRouteTablesResponse>")
                    } else {
                        (200, "<DescribeRouteTablesResponse><routeTableSet/><nextToken>route2</nextToken></DescribeRouteTablesResponse>")
                    }
                } else if body.contains("Action=DescribeNetworkAcls&") {
                    assert!(body.contains("default"));
                    assert!(body.contains("true"));
                    if body.contains("NextToken=acl2") {
                        (200, "<DescribeNetworkAclsResponse><networkAclSet><item><vpcId>vpc-test</vpcId><networkAclId>acl-main</networkAclId><default>true</default></item></networkAclSet></DescribeNetworkAclsResponse>")
                    } else {
                        (200, "<DescribeNetworkAclsResponse><networkAclSet/><nextToken>acl2</nextToken></DescribeNetworkAclsResponse>")
                    }
                } else {
                    panic!("Unexpected operation: {body}");
                };
                http::Response::builder()
                    .status(status)
                    .body(response)
                    .unwrap()
            });
            let mut config = config(&StaticReplayClient::new(vec![]));
            config.sdk_config = config.sdk_config.to_builder().http_client(http).build();
            let rows = VpcClient::new(config)
                .list_vpcs_with_properties()
                .await
                .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].vpc_id, "vpc-test");
            assert_eq!(
                rows[0].main_route_table,
                if deny_routes {
                    "Unavailable"
                } else {
                    "rtb-main"
                }
            );
            assert_eq!(rows[0].main_network_acl, "acl-main");
            assert_eq!(
                requests.lock().unwrap().len(),
                if deny_routes { 4 } else { 5 }
            );
        }
    }

    #[tokio::test]
    async fn vpc_inventory_follows_tokens_and_preserves_owner_metadata() {
        let uri = "https://ec2.us-east-1.amazonaws.com/";
        let request = "Action=DescribeVpcs&Version=2016-11-15";
        let http = StaticReplayClient::new(vec![
            replay(uri, request.into(), 200,
                "<DescribeVpcsResponse><vpcSet><item><vpcId>vpc-002</vpcId><state>available</state>\
                <cidrBlock>172.31.0.0/16</cidrBlock><ownerId>123456789012</ownerId><isDefault>true</isDefault>\
                <instanceTenancy>default</instanceTenancy><tagSet><item><key>Name</key><value>default-vpc</value></item></tagSet>\
                </item></vpcSet><nextToken>page2</nextToken></DescribeVpcsResponse>".into()),
            replay(uri, format!("{request}&NextToken=page2"), 200,
                "<DescribeVpcsResponse><vpcSet><item><vpcId>vpc-001</vpcId><state>pending</state>\
                <ownerId>999999999999</ownerId><isDefault>false</isDefault></item></vpcSet></DescribeVpcsResponse>".into()),
        ]);
        let rows = VpcClient::new(config(&http)).list_vpcs().await.unwrap();
        assert_eq!(
            rows.iter().map(|v| v.vpc_id.as_str()).collect::<Vec<_>>(),
            ["vpc-001", "vpc-002"]
        );
        assert_eq!(
            rows[0].arn,
            "arn:aws:ec2:us-east-1:999999999999:vpc/vpc-001"
        );
        assert_eq!(rows[1].name, "default-vpc");
        assert_eq!(rows[1].is_default, Some(true));
        assert_eq!(rows[1].ipv4_cidrs, "172.31.0.0/16");
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn vpc_inventory_empty_and_duplicate_tokens_terminate() {
        let uri = "https://ec2.us-east-1.amazonaws.com/";
        let request = "Action=DescribeVpcs&Version=2016-11-15";
        for repeated in [false, true] {
            let response = format!(
                "<DescribeVpcsResponse><vpcSet/>{}</DescribeVpcsResponse>",
                if repeated {
                    "<nextToken>same</nextToken>"
                } else {
                    ""
                }
            );
            let mut events = vec![replay(uri, request.into(), 200, response.clone())];
            if repeated {
                events.push(replay(
                    uri,
                    format!("{request}&NextToken=same"),
                    200,
                    response,
                ));
            }
            let http = StaticReplayClient::new(events);
            assert!(VpcClient::new(config(&http))
                .list_vpcs()
                .await
                .unwrap()
                .is_empty());
            http.assert_requests_match(&[]);
        }
    }

    #[tokio::test]
    async fn vpc_inventory_does_not_report_success_on_failed_later_page() {
        let uri = "https://ec2.us-east-1.amazonaws.com/";
        let request = "Action=DescribeVpcs&Version=2016-11-15";
        let http = StaticReplayClient::new(vec![
            replay(uri, request.into(), 200, "<DescribeVpcsResponse><vpcSet><item><vpcId>vpc-first</vpcId></item></vpcSet><nextToken>page2</nextToken></DescribeVpcsResponse>".into()),
            replay(uri, format!("{request}&NextToken=page2"), 403, "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>".into()),
        ]);
        assert!(VpcClient::new(config(&http)).list_vpcs().await.is_err());
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn subnets_paginate_join_related_reads_and_survive_denied_ones() {
        use aws_smithy_http_client::test_util::infallible_client_fn;
        for deny_routes in [false, true] {
            let http = infallible_client_fn(move |request| {
                let body = std::str::from_utf8(request.body().bytes().unwrap())
                    .unwrap()
                    .to_string();
                let (status, response) = if body.contains("Action=DescribeSubnets&") {
                    if body.contains("NextToken=subnet2") {
                        (200, "<DescribeSubnetsResponse><subnetSet><item><subnetId>subnet-a</subnetId><vpcId>vpc-a</vpcId><ownerId>123456789012</ownerId><availabilityZone>us-east-1a</availabilityZone></item></subnetSet></DescribeSubnetsResponse>")
                    } else {
                        (200, "<DescribeSubnetsResponse><subnetSet><item><subnetId>subnet-b</subnetId><vpcId>vpc-a</vpcId><availableIpAddressCount>11</availableIpAddressCount></item></subnetSet><nextToken>subnet2</nextToken></DescribeSubnetsResponse>")
                    }
                } else if body.contains("Action=DescribeRouteTables&") {
                    if deny_routes {
                        (403, "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>")
                    } else {
                        (200, "<DescribeRouteTablesResponse><routeTableSet><item><vpcId>vpc-a</vpcId><routeTableId>rtb-main</routeTableId><associationSet><item><main>true</main></item></associationSet></item><item><vpcId>vpc-a</vpcId><routeTableId>rtb-a</routeTableId><associationSet><item><subnetId>subnet-a</subnetId></item></associationSet></item></routeTableSet></DescribeRouteTablesResponse>")
                    }
                } else if body.contains("Action=DescribeNetworkAcls&") {
                    (200, "<DescribeNetworkAclsResponse><networkAclSet><item><networkAclId>acl-a</networkAclId><associationSet><item><subnetId>subnet-a</subnetId></item><item><subnetId>subnet-b</subnetId></item></associationSet></item></networkAclSet></DescribeNetworkAclsResponse>")
                } else if body.contains("Action=DescribeAvailabilityZones&") {
                    if deny_routes {
                        (403, "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>")
                    } else {
                        (200, "<DescribeAvailabilityZonesResponse><availabilityZoneInfo><item><zoneName>us-east-1a</zoneName><networkBorderGroup>us-east-1</networkBorderGroup></item></availabilityZoneInfo></DescribeAvailabilityZonesResponse>")
                    }
                } else {
                    panic!("Unexpected operation: {body}");
                };
                http::Response::builder()
                    .status(status)
                    .body(response)
                    .unwrap()
            });
            let mut config = config(&StaticReplayClient::new(vec![]));
            config.sdk_config = config.sdk_config.to_builder().http_client(http).build();
            let rows = VpcClient::new(config).list_subnets().await.unwrap();
            let ids: Vec<_> = rows.iter().map(|s| s.subnet_id.as_str()).collect();
            assert_eq!(ids, ["subnet-a", "subnet-b"]);
            assert_eq!(rows[1].available_ipv4, Some(11));
            assert_eq!(
                rows[0].arn,
                "arn:aws:ec2:us-east-1:123456789012:subnet/subnet-a"
            );
            let routes: Vec<_> = rows.iter().map(|s| s.route_table.as_str()).collect();
            let groups: Vec<_> = rows
                .iter()
                .map(|s| s.network_border_group.as_str())
                .collect();
            if deny_routes {
                assert_eq!(routes, ["Unavailable", "Unavailable"]);
                assert_eq!(groups, ["Unavailable", "Unavailable"]);
            } else {
                assert_eq!(routes, ["rtb-a", "rtb-main"]);
                assert_eq!(groups, ["us-east-1", ""], "no zone, no group");
            }
            assert!(rows.iter().all(|s| s.network_acl == "acl-a"));
        }
    }

    #[tokio::test]
    async fn stack_resources_read_every_page_with_their_update_time() {
        let uri = "https://cloudformation.us-east-1.amazonaws.com/";
        let request = "Action=ListStackResources&Version=2010-05-15&StackName=orders-app";
        let page1 = "<ListStackResourcesResponse><ListStackResourcesResult><StackResourceSummaries><member><LogicalResourceId>Table</LogicalResourceId><PhysicalResourceId>orders</PhysicalResourceId><ResourceType>AWS::DynamoDB::Table</ResourceType><ResourceStatus>CREATE_COMPLETE</ResourceStatus><LastUpdatedTimestamp>2026-11-20T10:00:00Z</LastUpdatedTimestamp></member></StackResourceSummaries><NextToken>page2</NextToken></ListStackResourcesResult></ListStackResourcesResponse>";
        let page2 = "<ListStackResourcesResponse><ListStackResourcesResult><StackResourceSummaries><member><LogicalResourceId>Api</LogicalResourceId><PhysicalResourceId>orders-api</PhysicalResourceId><ResourceType>AWS::Lambda::Function</ResourceType><ResourceStatus>UPDATE_COMPLETE</ResourceStatus><LastUpdatedTimestamp>2026-11-21T08:30:00Z</LastUpdatedTimestamp></member></StackResourceSummaries></ListStackResourcesResult></ListStackResourcesResponse>";
        let http = StaticReplayClient::new(vec![
            replay(uri, request.into(), 200, page1.into()),
            replay(uri, format!("{request}&NextToken=page2"), 200, page2.into()),
        ]);
        let rows = crate::cfn::CloudFormationClient::new(config(&http))
            .get_stack_resources("orders-app")
            .await
            .unwrap();
        let ids: Vec<_> = rows.iter().map(|r| r.logical_id.as_str()).collect();
        assert_eq!(ids, ["Api", "Table"], "every page, by logical ID");
        assert_eq!(rows[0].last_updated, "2026-11-21 08:30:00 (UTC)");
        assert_eq!(rows[1].status, "CREATE_COMPLETE");
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn stack_details_keep_what_the_console_shows_and_the_policy_is_its_own_read() {
        let uri = "https://cloudformation.us-east-1.amazonaws.com/";
        let describe = "<DescribeStacksResponse><DescribeStacksResult><Stacks><member><StackName>orders-app</StackName><StackStatus>UPDATE_COMPLETE</StackStatus><DetailedStatus>CONFIGURATION_COMPLETE</DetailedStatus><DisableRollback>false</DisableRollback><TimeoutInMinutes>30</TimeoutInMinutes><Capabilities><member>CAPABILITY_IAM</member></Capabilities><RollbackConfiguration><MonitoringTimeInMinutes>5</MonitoringTimeInMinutes></RollbackConfiguration></member></Stacks></DescribeStacksResult></DescribeStacksResponse>";
        let policy = "<GetStackPolicyResponse><GetStackPolicyResult><StackPolicyBody>{}</StackPolicyBody></GetStackPolicyResult></GetStackPolicyResponse>";
        let http = StaticReplayClient::new(vec![
            replay(
                uri,
                "Action=DescribeStacks&Version=2010-05-15&StackName=orders-app".into(),
                200,
                describe.into(),
            ),
            replay(
                uri,
                "Action=GetStackPolicy&Version=2010-05-15&StackName=orders-app".into(),
                200,
                policy.into(),
            ),
        ]);
        let client = crate::cfn::CloudFormationClient::new(config(&http));
        let details = client.describe_stack("orders-app").await.unwrap();
        assert_eq!(details.detailed_status, "CONFIGURATION_COMPLETE");
        assert_eq!(details.capabilities, ["CAPABILITY_IAM"]);
        assert_eq!(details.timeout_in_minutes, Some(30));
        assert_eq!(details.disable_rollback, Some(false));
        assert_eq!(details.rollback_monitoring_time, "5");
        assert_eq!(client.get_stack_policy("orders-app").await.unwrap(), "{}");
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn a_template_summary_lists_resource_types_and_transforms() {
        let uri = "https://cloudformation.us-east-1.amazonaws.com/";
        let summary = "<GetTemplateSummaryResponse><GetTemplateSummaryResult><Version>2010-09-09</Version><ResourceTypes><member>AWS::S3::Bucket</member><member>AWS::Lambda::Function</member></ResourceTypes><DeclaredTransforms><member>AWS::Serverless-2016-10-31</member></DeclaredTransforms></GetTemplateSummaryResult></GetTemplateSummaryResponse>";
        let http = StaticReplayClient::new(vec![replay(
            uri,
            "Action=GetTemplateSummary&Version=2010-05-15&StackName=orders-app".into(),
            200,
            summary.into(),
        )]);
        let summary = crate::cfn::CloudFormationClient::new(config(&http))
            .get_template_summary("orders-app")
            .await
            .unwrap();
        assert_eq!(
            summary.resource_types,
            ["AWS::Lambda::Function", "AWS::S3::Bucket"]
        );
        assert_eq!(summary.transforms, ["AWS::Serverless-2016-10-31"]);
        assert_eq!(summary.version, "2010-09-09");
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn security_groups_paginate_and_fail_on_a_failed_later_page() {
        let uri = "https://ec2.us-east-1.amazonaws.com/";
        let request = "Action=DescribeSecurityGroups&Version=2016-11-15";
        let page1 = "<DescribeSecurityGroupsResponse><securityGroupInfo><item><groupId>sg-b</groupId><groupName>web</groupName><ipPermissions><item><ipProtocol>tcp</ipProtocol><fromPort>443</fromPort><toPort>443</toPort><ipRanges><item><cidrIp>0.0.0.0/0</cidrIp></item></ipRanges></item></ipPermissions></item></securityGroupInfo><nextToken>page2</nextToken></DescribeSecurityGroupsResponse>";
        let page2 = "<DescribeSecurityGroupsResponse><securityGroupInfo><item><groupId>sg-a</groupId><groupName>default</groupName></item></securityGroupInfo></DescribeSecurityGroupsResponse>";
        let http = StaticReplayClient::new(vec![
            replay(uri, request.into(), 200, page1.into()),
            replay(uri, format!("{request}&NextToken=page2"), 200, page2.into()),
        ]);
        let rows = VpcClient::new(config(&http))
            .list_security_groups()
            .await
            .unwrap();
        let ids: Vec<_> = rows.iter().map(|g| g.group_id.as_str()).collect();
        assert_eq!(ids, ["sg-a", "sg-b"]);
        assert_eq!((rows[1].inbound_rules, rows[1].outbound_rules), (1, 0));
        http.assert_requests_match(&[]);
        let http = StaticReplayClient::new(vec![
            replay(uri, request.into(), 200, page1.into()),
            replay(uri, format!("{request}&NextToken=page2"), 403, "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>denied</Message></Error></Errors></Response>".into()),
        ]);
        assert!(VpcClient::new(config(&http))
            .list_security_groups()
            .await
            .is_err());
    }

    #[tokio::test]
    async fn finder_indexed_search_streams_pages_and_filters_unsupported_resources() {
        use crate::finder::{search, SearchCache, SearchQuery, SearchUpdate};
        use std::sync::Arc;
        use tokio::sync::{mpsc, Mutex};
        let query = "rusticity* resourcetype:dynamodb:table region:us-east-1,global";
        let request = serde_json::json!({"QueryString": query, "MaxResults": 100});
        let mut next = request.clone();
        next["NextToken"] = "page2".into();
        let uri = "https://resource-explorer-2.us-east-1.amazonaws.com/Search";
        let http = StaticReplayClient::new(vec![
            replay(uri, request.to_string(), 200, serde_json::json!({
                "Resources": [{"Arn": "arn:aws:dynamodb:us-east-1:123456789012:table/rusticity-orders", "Region": "us-east-1",
                    "ResourceType": "dynamodb:table", "Service": "dynamodb", "OwningAccountId": "123456789012"}],
                "NextToken": "page2", "Count": {"Complete": false, "TotalResources": 1000}
            }).to_string()),
            replay(uri, next.to_string(), 200, serde_json::json!({
                "Resources": [
                    {"Arn": "arn:aws:dynamodb:us-east-1:123456789012:table/rusticity-events", "Region": "us-east-1", "ResourceType": "dynamodb:table", "OwningAccountId": "123456789012"},
                    {"Arn": "arn:aws:rds:us-east-1:123456789012:cluster/rusticity", "Region": "us-east-1", "ResourceType": "rds:cluster", "OwningAccountId": "123456789012"},
                    {"Arn": "arn:aws:dynamodb:us-east-1:999999999999:table/rusticity-other-account", "Region": "us-east-1", "ResourceType": "dynamodb:table", "OwningAccountId": "999999999999"}
                ], "Count": {"Complete": true, "TotalResources": 2}
            }).to_string()),
        ]);
        let mut config = config(&http);
        config.account_id = "123456789012".into();
        let (tx, mut rx) = mpsc::channel(8);
        search(
            config,
            SearchQuery::parse("@ddb rusticity").unwrap(),
            Arc::new(Mutex::new(SearchCache::default())),
            tx,
        )
        .await;
        let mut rows = Vec::new();
        let mut batches = 0;
        let mut finished = false;
        while let Some(update) = rx.recv().await {
            match update {
                SearchUpdate::Results(batch) => {
                    batches += 1;
                    rows.extend(batch);
                }
                SearchUpdate::Finished { limited } => {
                    assert!(limited);
                    finished = true;
                }
                SearchUpdate::Warning(warning) => panic!("Unexpected warning: {warning}"),
                _ => {}
            }
        }
        assert!(finished);
        assert_eq!(batches, 2);
        assert_eq!(
            rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["rusticity-orders", "rusticity-events"]
        );
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn finder_missing_view_falls_back_to_paginated_inventory_and_caches_it() {
        use crate::finder::{search, SearchCache, SearchQuery, SearchUpdate};
        use std::sync::Arc;
        use tokio::sync::{mpsc, Mutex};
        let request = serde_json::json!({"QueryString": "rusticity* resourcetype:dynamodb:table region:us-east-1,global", "MaxResults": 100});
        let http = StaticReplayClient::new(vec![
            replay("https://resource-explorer-2.us-east-1.amazonaws.com/Search", request.to_string(), 401, r#"{"message":"No default view"}"#.into()),
            replay("https://dynamodb.us-east-1.amazonaws.com/", "{}".into(), 200, r#"{"TableNames":["rusticity-orders"],"LastEvaluatedTableName":"rusticity-orders"}"#.into()),
            replay("https://dynamodb.us-east-1.amazonaws.com/", r#"{"ExclusiveStartTableName":"rusticity-orders"}"#.into(), 200, r#"{"TableNames":["rusticity-events","unrelated"]}"#.into()),
        ]);
        let cache = Arc::new(Mutex::new(SearchCache::default()));
        for _ in 0..2 {
            let (tx, mut rx) = mpsc::channel(8);
            search(
                config(&http),
                SearchQuery::parse("@dynamodb rusticity").unwrap(),
                cache.clone(),
                tx,
            )
            .await;
            let mut rows = Vec::new();
            while let Some(update) = rx.recv().await {
                if let SearchUpdate::Results(batch) = update {
                    rows.extend(batch);
                }
            }
            assert_eq!(rows.len(), 2);
        }
        // The second query uses cached inventory; neither provider makes another request.
        assert_eq!(http.actual_requests().count(), 3);
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn rds_optional_reads_are_gated_and_fail_without_hiding_inventory() {
        let uri = "https://rds.us-east-1.amazonaws.com/";
        let inventory = "<DescribeDBInstancesResponse><DescribeDBInstancesResult><DBInstances><DBInstance>\
            <DBInstanceIdentifier>orders</DBInstanceIdentifier><DBInstanceStatus>available</DBInstanceStatus>\
            <DBInstanceArn>arn:aws:rds:us-east-1:123456789012:db:orders</DBInstanceArn>\
            </DBInstance></DBInstances></DescribeDBInstancesResult></DescribeDBInstancesResponse>";
        let denied = "<ErrorResponse><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>denied</Message></Error></ErrorResponse>";
        for enabled in [false, true] {
            let mut events = vec![replay(
                uri,
                "Action=DescribeDBInstances&Version=2014-10-31".into(),
                200,
                inventory.into(),
            )];
            if enabled {
                events.push(replay(
                    uri,
                    "Action=DescribeDBRecommendations&Version=2014-10-31".into(),
                    403,
                    denied.into(),
                ));
                events.push(replay(
                    uri,
                    "Action=DescribePendingMaintenanceActions&Version=2014-10-31".into(),
                    403,
                    denied.into(),
                ));
                // CloudWatch uses a different wire protocol; an HTTP failure is enough
                // to verify the optional metric error path, not its serialization.
                events.push(replay(
                    "https://monitoring.us-east-1.amazonaws.com/",
                    String::new(),
                    403,
                    String::new(),
                ));
            }
            let http = StaticReplayClient::new(events);
            let rows = RdsClient::new(config(&http))
                .list_instances_with_options(InventoryOptions {
                    recommendations: enabled,
                    maintenance: enabled,
                    cpu: enabled,
                    current_activity: enabled,
                    ..Default::default()
                })
                .await
                .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].identifier, "orders");
            assert_eq!(rows[0].status, "available");
            let expected = if enabled { "Unavailable" } else { "" };
            assert_eq!(rows[0].recommendations, expected);
            assert_eq!(rows[0].maintenance, expected);
            assert_eq!(rows[0].cpu, expected);
            assert_eq!(rows[0].current_activity, expected);
            assert_eq!(http.actual_requests().count(), if enabled { 4 } else { 1 });
            if !enabled {
                http.assert_requests_match(&[]);
            }
        }
    }

    #[tokio::test]
    async fn rds_inventory_follows_markers_maps_fields_and_sorts_identifiers() {
        let uri = "https://rds.us-east-1.amazonaws.com/";
        let body = "Action=DescribeDBInstances&Version=2014-10-31";
        let http = StaticReplayClient::new(vec![
            replay(uri, body.into(), 200,
                "<DescribeDBInstancesResponse><DescribeDBInstancesResult><DBInstances><DBInstance>\
                <DBInstanceIdentifier>zeta</DBInstanceIdentifier><DBInstanceStatus>available</DBInstanceStatus>\
                <Engine>postgres</Engine><EngineVersion>17.6</EngineVersion><DBInstanceClass>db.t4g.micro</DBInstanceClass>\
                <AvailabilityZone>us-east-1a</AvailabilityZone><DBInstanceArn>arn:aws:rds:us-east-1:123456789012:db:zeta</DBInstanceArn>\
                <Endpoint><Address>zeta.example.invalid</Address><Port>5432</Port></Endpoint>\
                </DBInstance></DBInstances><Marker>page2</Marker></DescribeDBInstancesResult></DescribeDBInstancesResponse>".into()),
            replay(uri, format!("{body}&Marker=page2"), 200,
                "<DescribeDBInstancesResponse><DescribeDBInstancesResult><DBInstances><DBInstance>\
                <DBInstanceIdentifier>alpha</DBInstanceIdentifier><DBInstanceStatus>creating</DBInstanceStatus>\
                </DBInstance></DBInstances></DescribeDBInstancesResult></DescribeDBInstancesResponse>".into()),
        ]);
        let rows = RdsClient::new(config(&http))
            .list_instances()
            .await
            .unwrap();
        assert_eq!(
            rows.iter()
                .map(|i| i.identifier.as_str())
                .collect::<Vec<_>>(),
            ["alpha", "zeta"]
        );
        assert!(rows[0].endpoint.is_empty());
        assert_eq!(rows[1].endpoint, "zeta.example.invalid");
        assert_eq!(rows[1].port, Some(5432));
        assert_eq!(rows[1].engine_version, "17.6");
        assert_eq!(rows[1].region, "us-east-1");
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn rds_inventory_empty_and_repeated_markers_terminate() {
        let uri = "https://rds.us-east-1.amazonaws.com/";
        let body = "Action=DescribeDBInstances&Version=2014-10-31";
        for repeat in [false, true] {
            let response = format!(
                "<DescribeDBInstancesResponse><DescribeDBInstancesResult><DBInstances/>{}\
                </DescribeDBInstancesResult></DescribeDBInstancesResponse>",
                if repeat { "<Marker>same</Marker>" } else { "" }
            );
            let mut events = vec![replay(uri, body.into(), 200, response.clone())];
            if repeat {
                events.push(replay(uri, format!("{body}&Marker=same"), 200, response));
            }
            let http = StaticReplayClient::new(events);
            let rows = RdsClient::new(config(&http))
                .list_instances()
                .await
                .unwrap();
            assert!(rows.is_empty());
            http.assert_requests_match(&[]);
        }
    }

    #[tokio::test]
    async fn rds_inventory_propagates_later_page_failure_without_partial_success() {
        let uri = "https://rds.us-east-1.amazonaws.com/";
        let body = "Action=DescribeDBInstances&Version=2014-10-31";
        let http = StaticReplayClient::new(vec![
            replay(uri, body.into(), 200,
                "<DescribeDBInstancesResponse><DescribeDBInstancesResult><DBInstances><DBInstance>\
                <DBInstanceIdentifier>first</DBInstanceIdentifier></DBInstance></DBInstances><Marker>page2</Marker>\
                </DescribeDBInstancesResult></DescribeDBInstancesResponse>".into()),
            replay(uri, format!("{body}&Marker=page2"), 403,
                "<ErrorResponse><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>denied</Message></Error></ErrorResponse>".into()),
        ]);
        assert!(RdsClient::new(config(&http))
            .list_instances()
            .await
            .is_err());
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn dynamodb_scan_preserves_typed_cursor_and_requests_one_page_at_a_time() {
        let uri = "https://dynamodb.us-east-1.amazonaws.com/";
        let key = serde_json::json!({
            "pk": {"S": "customer"},
            "sk": {"N": "123456789012345678901234567890"},
            "binary": {"B": "AAEC/w=="},
        });
        let request = serde_json::json!({
            "TableName": "orders", "IndexName": "by-customer", "Limit": 100,
            "ProjectionExpression": "#p0, #p1",
            "ExpressionAttributeNames": {"#p0": "pk", "#p1": "sk"},
        });
        let mut next_request = request.clone();
        next_request["ExclusiveStartKey"] = key.clone();
        let http = StaticReplayClient::new(vec![
            replay(
                uri,
                request.to_string(),
                200,
                serde_json::json!({
                    "Items": [{"pk": {"S": "first"}}], "LastEvaluatedKey": key,
                })
                .to_string(),
            ),
            replay(
                uri,
                next_request.to_string(),
                200,
                r#"{"Items": [], "LastEvaluatedKey": {}}"#.into(),
            ),
        ]);
        let client = DynamoDbClient::new(config(&http));
        let projection = vec!["pk".into(), "sk".into()];
        let page = client
            .scan_items("orders", Some("by-customer"), 100, Some(&projection), None)
            .await
            .unwrap();
        assert_eq!(http.actual_requests().count(), 1);
        assert_eq!(page.items[0].get("pk"), "first");
        let cursor = page.next_cursor.unwrap();
        assert_eq!(
            cursor["sk"].as_n().unwrap(),
            "123456789012345678901234567890"
        );
        assert_eq!(cursor["binary"].as_b().unwrap().as_ref(), &[0, 1, 2, 255]);
        let page = client
            .scan_items(
                "orders",
                Some("by-customer"),
                100,
                Some(&projection),
                Some(cursor),
            )
            .await
            .unwrap();
        assert!(page.items.is_empty());
        assert!(page.next_cursor.is_none());
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn dynamodb_query_continues_after_an_empty_page_without_changing_conditions() {
        let uri = "https://dynamodb.us-east-1.amazonaws.com/";
        let key = serde_json::json!({"customer_id": {"N": "42"}, "sk": {"S": "last"}});
        let request = serde_json::json!({
            "TableName": "orders", "IndexName": "by-customer", "Limit": 100,
            "KeyConditionExpression": "#pk = :pk",
            "ExpressionAttributeNames": {"#pk": "customer_id", "#p0": "customer_id", "#p1": "sk"},
            "ExpressionAttributeValues": {":pk": {"N": "42"}},
            "ProjectionExpression": "#p0, #p1",
        });
        let mut next_request = request.clone();
        next_request["ExclusiveStartKey"] = key.clone();
        let http = StaticReplayClient::new(vec![
            replay(
                uri,
                request.to_string(),
                200,
                serde_json::json!({"Items": [], "LastEvaluatedKey": key}).to_string(),
            ),
            replay(
                uri,
                next_request.to_string(),
                200,
                r#"{"Items": [{"customer_id": {"N": "42"}, "sk": {"S": "next"}}]}"#.into(),
            ),
        ]);
        let client = DynamoDbClient::new(config(&http));
        let projection = vec!["customer_id".into(), "sk".into()];
        let page = client
            .query_items(
                "orders",
                Some("by-customer"),
                "customer_id",
                "42",
                "N",
                100,
                Some(&projection),
                None,
            )
            .await
            .unwrap();
        assert!(page.items.is_empty());
        assert!(page.next_cursor.is_some());
        assert_eq!(http.actual_requests().count(), 1);
        let page = client
            .query_items(
                "orders",
                Some("by-customer"),
                "customer_id",
                "42",
                "N",
                100,
                Some(&projection),
                page.next_cursor,
            )
            .await
            .unwrap();
        assert_eq!(page.items[0].get("sk"), "next");
        assert!(page.next_cursor.is_none());
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn iam_paginators_follow_markers_and_collect_items() {
        for (operation, collection, name, id) in [
            ("ListUsers", "Users", "UserName", "UserId"),
            ("ListRoles", "Roles", "RoleName", "RoleId"),
            ("ListGroups", "Groups", "GroupName", "GroupId"),
        ] {
            let page = |item: &str, more: &str| {
                format!(
                    "<{operation}Response><{operation}Result><{collection}>\
                 <member><Path>/</Path><{name}>{item}</{name}><{id}>{item}</{id}>\
                 <Arn>arn:aws:iam::123456789012:test/{item}</Arn>\
                 <CreateDate>2026-01-01T00:00:00Z</CreateDate></member>\
                 </{collection}>{more}</{operation}Result></{operation}Response>"
                )
            };
            let body = format!("Action={operation}&Version=2010-05-08");
            let http = StaticReplayClient::new(vec![
                replay(
                    "https://iam.amazonaws.com/",
                    body.clone(),
                    200,
                    page(
                        "first",
                        "<IsTruncated>true</IsTruncated><Marker>page2</Marker>",
                    ),
                ),
                replay(
                    "https://iam.amazonaws.com/",
                    format!("{body}&Marker=page2"),
                    200,
                    page("second", "<IsTruncated>false</IsTruncated>"),
                ),
            ]);
            let client = crate::iam::IamClient::new(config(&http));
            let names: Vec<String> = match operation {
                "ListUsers" => client
                    .list_users()
                    .await
                    .unwrap()
                    .into_iter()
                    .map(|u| u.user_name)
                    .collect(),
                "ListRoles" => client
                    .list_roles()
                    .await
                    .unwrap()
                    .into_iter()
                    .map(|r| r.role_name)
                    .collect(),
                _ => client
                    .list_groups()
                    .await
                    .unwrap()
                    .into_iter()
                    .map(|g| g.group_name)
                    .collect(),
            };
            assert_eq!(names, ["first", "second"]);
            http.assert_requests_match(&[]);
        }
    }

    #[tokio::test]
    async fn iam_paginator_stops_on_duplicate_marker_even_for_empty_pages() {
        let response = "<ListUsersResponse><ListUsersResult><Users/>\
            <IsTruncated>true</IsTruncated><Marker>same</Marker>\
            </ListUsersResult></ListUsersResponse>";
        let body = "Action=ListUsers&Version=2010-05-08";
        let http = StaticReplayClient::new(vec![
            replay(
                "https://iam.amazonaws.com/",
                body.into(),
                200,
                response.into(),
            ),
            replay(
                "https://iam.amazonaws.com/",
                format!("{body}&Marker=same"),
                200,
                response.into(),
            ),
        ]);
        let client = crate::iam::IamClient::new(config(&http));
        assert!(client.list_users().await.unwrap().is_empty());
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn iam_paginator_propagates_errors() {
        let http = StaticReplayClient::new(vec![replay(
            "https://iam.amazonaws.com/",
            "Action=ListUsers&Version=2010-05-08".into(),
            403,
            "<ErrorResponse><Error><Type>Sender</Type><Code>AccessDenied</Code>\
             <Message>denied</Message></Error></ErrorResponse>"
                .into(),
        )]);
        let client = crate::iam::IamClient::new(config(&http));
        assert!(client
            .list_users()
            .await
            .unwrap_err()
            .starts_with("Failed to list users:"));
        http.assert_requests_match(&[]);
    }

    #[tokio::test]
    async fn log_stream_paginator_keeps_order_and_stops_at_existing_limit() {
        let page = |start: usize, token: &str| {
            serde_json::json!({
                "logStreams": (start..start + 50).map(|i| serde_json::json!({
                    "logStreamName": format!("stream-{i}"), "creationTime": 0,
                    "lastEventTimestamp": 1000
                })).collect::<Vec<_>>(),
                "nextToken": token,
            })
            .to_string()
        };
        let uri = "https://logs.us-east-1.amazonaws.com/";
        let http = StaticReplayClient::new(vec![
            replay(uri, r#"{"logGroupName":"group","orderBy":"LastEventTime","descending":true}"#.into(), 200, page(0, "page2")),
            replay(uri, r#"{"logGroupName":"group","orderBy":"LastEventTime","descending":true,"nextToken":"page2"}"#.into(), 200, page(50, "page3")),
        ]);
        let client = crate::cw::CloudWatchClient::new(config(&http))
            .await
            .unwrap();
        let streams = client.list_log_streams("group").await.unwrap();
        assert_eq!(streams.len(), 100);
        assert_eq!(streams[0].name, "stream-0");
        assert_eq!(streams[99].name, "stream-99");
        assert_eq!(streams[0].last_event_time.unwrap().timestamp(), 1);
        // A third request would fail the replay, even though page2 has a token.
        http.assert_requests_match(&[]);
    }
}
