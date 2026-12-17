use crate::config::AwsConfig;
use crate::sagemaker::Variant;
use crate::SageMakerClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const CHURN: &str = "arn:aws:sagemaker:us-east-2:123456789012:endpoint/churn";
const ROLE: &str = "arn:aws:iam::123456789012:role/sagemaker-exec";

fn endpoints(body: &str) -> String {
    if body.contains(r#""NextToken":"t2""#) {
        format!(
            r#"{{"Endpoints":[{{"EndpointName":"churn","EndpointArn":"{CHURN}","CreationTime":1700000000,
"LastModifiedTime":1700000600,"EndpointStatus":"InService"}}]}}"#
        )
    } else {
        r#"{"Endpoints":[{"EndpointName":"ab-test","EndpointArn":"arn:aws:sagemaker:us-east-2:123456789012:endpoint/ab-test",
"CreationTime":1700000000,"LastModifiedTime":1700000000,"EndpointStatus":"Failed"}],"NextToken":"t2"}"#
            .into()
    }
}

fn endpoint() -> String {
    format!(
        r#"{{"EndpointName":"churn","EndpointArn":"{CHURN}","EndpointConfigName":"churn-config",
"ProductionVariants":[
 {{"VariantName":"primary","DeployedImages":[{{"SpecifiedImage":"img:latest","ResolvedImage":"img@sha256:abc"}}],
  "CurrentWeight":0.9,"DesiredWeight":0.8,"CurrentInstanceCount":2,"DesiredInstanceCount":3,
  "ManagedInstanceScaling":{{"Status":"ENABLED","MinInstanceCount":1,"MaxInstanceCount":4}}}},
 {{"VariantName":"canary","CurrentWeight":0.1,"CurrentServerlessConfig":{{"MemorySizeInMB":4096,"MaxConcurrency":5}}}}
],
"DataCaptureConfig":{{"EnableCapture":true,"CaptureStatus":"Started","CurrentSamplingPercentage":20,"DestinationS3Uri":"s3://ml-capture/churn","KmsKeyId":"alias/capture"}},
"ShadowProductionVariants":[{{"VariantName":"shadow","CurrentWeight":1.0,"CurrentInstanceCount":1}}],
"EndpointStatus":"InService","CreationTime":1700000000,"LastModifiedTime":1700000600}}"#
    )
}

fn endpoint_config() -> String {
    format!(
        r#"{{"EndpointConfigName":"churn-config","EndpointConfigArn":"arn:aws:sagemaker:us-east-2:123456789012:endpoint-config/churn-config",
"ProductionVariants":[
 {{"VariantName":"primary","ModelName":"churn-xgb","InitialInstanceCount":2,"InitialVariantWeight":1.0,"InstanceType":"ml.m5.large","AcceleratorType":"ml.eia2.medium"}},
 {{"VariantName":"canary","ModelName":"churn-xgb-v2","ServerlessConfig":{{"MemorySizeInMB":4096,"MaxConcurrency":5}}}}
],
"KmsKeyId":"arn:aws:kms:us-east-2:123456789012:key/k1","ExecutionRoleArn":"{ROLE}","EnableNetworkIsolation":true,
"VpcConfig":{{"SecurityGroupIds":["sg-0ml"],"Subnets":["subnet-0a","subnet-0b"]}},
"ShadowProductionVariants":[{{"VariantName":"shadow","ModelName":"churn-xgb-v3","InitialInstanceCount":1,"InstanceType":"ml.m5.xlarge"}}],
"AsyncInferenceConfig":{{"ClientConfig":{{"MaxConcurrentInvocationsPerInstance":4}},"OutputConfig":{{"S3OutputPath":"s3://ml-async/out","S3FailurePath":"s3://ml-async/failed","NotificationConfig":{{"SuccessTopic":"arn:aws:sns:us-east-2:123456789012:ok","ErrorTopic":"arn:aws:sns:us-east-2:123456789012:bad"}}}}}},
"CreationTime":1700000000}}"#
    )
}

fn denied(operation: &str) -> (u16, String) {
    (
        400,
        format!(
            r#"{{"__type":"AccessDeniedException","Message":"User is not authorized to perform: sagemaker:{operation}"}}"#
        ),
    )
}

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "ListEndpoints" => (200, endpoints(body)),
        "DescribeEndpoint" => (200, endpoint()),
        "DescribeEndpointConfig" => (200, endpoint_config()),
        "ListTags" => (
            200,
            r#"{"Tags":[{"Key":"team","Value":"ml"},{"Key":"app","Value":"shop"}]}"#.into(),
        ),
        other => denied(other),
    }
}

type Respond = fn(&str, &str) -> (u16, String);

/// A client in us-east-2 that answers each operation and body with
/// `respond`; it records each call as `operation body`.
fn client(respond: Respond) -> (SageMakerClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("SageMaker."))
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "123456789012");
    (SageMakerClient::new(config), seen)
}

#[tokio::test]
async fn endpoints_are_every_page_by_name() {
    let (sagemaker, seen) = client(answer);
    let endpoints = sagemaker.list_endpoints().await.unwrap();
    let names: Vec<&str> = endpoints.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["ab-test", "churn"]);
    let churn = &endpoints[1];
    assert_eq!(churn.arn, CHURN);
    assert_eq!(churn.status, "InService");
    assert_eq!(churn.created, "2023-11-14 22:13:20 (UTC)");
    assert_eq!(churn.modified, "2023-11-14 22:23:20 (UTC)");
    assert_eq!(endpoints[0].status, "Failed");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
}

#[tokio::test]
async fn a_page_reads_its_variants_and_configuration_and_its_tab_the_tags() {
    let (sagemaker, seen) = client(answer);
    let detail = sagemaker.endpoint_details("churn").await.unwrap();
    assert_eq!(detail.tags, None, "read by its tab");
    assert!(!seen
        .lock()
        .unwrap()
        .iter()
        .any(|c| c.starts_with("ListTags")));
    assert_eq!(detail.endpoint.status, "InService");
    assert_eq!(detail.config_name, "churn-config");
    assert_eq!(detail.data_capture, Some(true));
    assert_eq!(detail.capture_destination, "s3://ml-capture/churn");
    assert_eq!(
        detail.variants,
        [
            Variant {
                name: "primary".into(),
                model: "churn-xgb".into(),
                instance_type: "ml.m5.large".into(),
                current_instances: Some(2),
                desired_instances: Some(3),
                weight: Some(0.9),
                desired_weight: Some(0.8),
                initial_instances: Some(2),
                initial_weight: Some(1.0),
                accelerator: "ml.eia2.medium".into(),
                scaling_status: "ENABLED".into(),
                scaling_min: Some(1),
                scaling_max: Some(4),
                image: "img@sha256:abc".into(),
                ..Default::default()
            },
            Variant {
                name: "canary".into(),
                model: "churn-xgb-v2".into(),
                weight: Some(0.1),
                serverless_memory: Some(4096),
                max_concurrency: Some(5),
                ..Default::default()
            },
        ]
    );
    let config = detail.config.clone().unwrap();
    assert_eq!(config.execution_role, ROLE);
    assert_eq!(config.kms_key, "arn:aws:kms:us-east-2:123456789012:key/k1");
    assert_eq!(config.network_isolation, Some(true));
    assert_eq!(config.subnets, ["subnet-0a", "subnet-0b"]);
    assert_eq!(config.security_groups, ["sg-0ml"]);
    assert_eq!(config.async_output, "s3://ml-async/out");
    assert_eq!(config.async_failure, "s3://ml-async/failed");
    assert_eq!(
        config.async_success_topic,
        "arn:aws:sns:us-east-2:123456789012:ok"
    );
    assert_eq!(
        config.async_error_topic,
        "arn:aws:sns:us-east-2:123456789012:bad"
    );
    assert_eq!(config.async_max_concurrent, Some(4));
    assert_eq!(config.created, "2023-11-14 22:13:20 (UTC)");
    assert_eq!(
        config.arn,
        "arn:aws:sagemaker:us-east-2:123456789012:endpoint-config/churn-config"
    );
    assert_eq!(detail.capture_sampling, Some(20));
    assert_eq!(detail.capture_status, "Started");
    assert_eq!(detail.capture_kms_key, "alias/capture");
    assert_eq!(
        detail.url,
        "https://runtime.sagemaker.us-east-2.amazonaws.com/endpoints/churn/invocations"
    );
    assert_eq!(detail.shadow_variants.len(), 1);
    assert_eq!(detail.shadow_variants[0].model, "churn-xgb-v3");
    assert_eq!(detail.shadow_variants[0].instance_type, "ml.m5.xlarge");
    let tags = vec![("app".into(), "shop".into()), ("team".into(), "ml".into())];
    assert_eq!(sagemaker.tags(&detail.endpoint.arn).await, Ok(tags));
    let seen = seen.lock().unwrap().clone();
    let read = seen
        .iter()
        .find(|c| c.starts_with("DescribeEndpointConfig"))
        .unwrap();
    assert!(read.contains("churn-config"), "{read}");
    assert!(
        seen.iter()
            .all(|c| c.starts_with("Describe") || c.starts_with("List")),
        "read-only, never an invoke: {seen:?}"
    );
}

#[tokio::test]
async fn failed_sections_keep_the_page_and_a_denied_read_fails_it() {
    let (sagemaker, _) = client(|operation, body| match operation {
        "DescribeEndpointConfig" | "ListTags" => denied(operation),
        _ => answer(operation, body),
    });
    let detail = sagemaker.endpoint_details("churn").await.unwrap();
    assert_eq!(detail.variants.len(), 2, "the variants stay");
    assert_eq!(
        detail.variants[0].model, "",
        "no model without its configuration"
    );
    assert_eq!(detail.variants[0].current_instances, Some(2));
    let error = detail.config.unwrap_err();
    assert!(
        error.starts_with("SageMaker DescribeEndpointConfig"),
        "{error}"
    );
    let error = sagemaker.tags(&detail.endpoint.arn).await.unwrap_err();
    assert!(error.starts_with("SageMaker ListTags"), "{error}");

    let (sagemaker, _) = client(|operation, _| denied(operation));
    let error = sagemaker.list_endpoints().await.unwrap_err().to_string();
    assert!(
        error.starts_with("SageMaker ListEndpoints") && error.contains("not authorized"),
        "{error}"
    );
    let error = sagemaker
        .endpoint_details("churn")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.starts_with("SageMaker DescribeEndpoint"), "{error}");

    let (sagemaker, _) = client(|operation, body| match operation {
        "DescribeEndpoint" => (200, "{}".into()),
        _ => answer(operation, body),
    });
    let error = sagemaker
        .endpoint_details("gone")
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("not found or not accessible: gone"),
        "{error}"
    );
}
