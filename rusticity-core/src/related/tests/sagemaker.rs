//! Related resources of a SageMaker endpoint: its configuration, models,
//! role, key, network, image repositories and buckets.
use super::*;

const ENDPOINT: &str = "arn:aws:sagemaker:us-east-1:123456789012:endpoint/churn";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";

type Respond = fn(&str) -> (u16, String);

async fn discover_with(respond: Respond) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(target.clone());
        let (status, answer) = respond(&target);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(ENDPOINT).unwrap();
    assert_eq!(source.kind, ResourceKind::SageMakerEndpoint);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

fn answer(target: &str) -> (u16, String) {
    match target {
        "SageMaker.DescribeEndpoint" => (
            200,
            format!(
                r#"{{"EndpointName":"churn","EndpointArn":"{ENDPOINT}","EndpointConfigName":"churn-config","EndpointStatus":"InService",
"ProductionVariants":[{{"VariantName":"primary","DeployedImages":[{{"ResolvedImage":"123456789012.dkr.ecr.us-east-1.amazonaws.com/xgboost@sha256:abc"}}]}}],
"DataCaptureConfig":{{"EnableCapture":true,"DestinationS3Uri":"s3://ml-capture/churn"}}}}"#
            ),
        ),
        "SageMaker.DescribeEndpointConfig" => (
            200,
            format!(
                r#"{{"EndpointConfigName":"churn-config","EndpointConfigArn":"arn:aws:sagemaker:us-east-1:123456789012:endpoint-config/churn-config",
"ProductionVariants":[{{"VariantName":"primary","ModelName":"Churn-XGB","InstanceType":"ml.m5.large"}}],
"KmsKeyId":"{KEY}","ExecutionRoleArn":"arn:aws:iam::123456789012:role/sagemaker-exec",
"VpcConfig":{{"SecurityGroupIds":["sg-0ml"],"Subnets":["subnet-0a"]}},
"AsyncInferenceConfig":{{"OutputConfig":{{"S3OutputPath":"s3://ml-async/out"}}}}}}"#
            ),
        ),
        "SageMaker.ListTags" => (200, r#"{"Tags":[]}"#.into()),
        _ => (
            400,
            r#"{"__type":"AccessDeniedException","Message":"not authorized"}"#.into(),
        ),
    }
}

#[test]
fn sagemaker_endpoints_have_related_resources() {
    assert!(supported(ResourceKind::SageMakerEndpoint));
}

#[tokio::test]
async fn an_endpoint_names_what_it_serves_and_uses_once_each() {
    let (resources, warnings, seen) = discover_with(answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
            (ResourceKind::Subnet, "subnet-0a"),
            (ResourceKind::SecurityGroup, "sg-0ml"),
            (ResourceKind::Reference, "endpoint-config/churn-config"),
            (ResourceKind::Role, "sagemaker-exec"),
            (ResourceKind::Bucket, "ml-async"),
            (ResourceKind::Reference, "model/churn-xgb"),
            (ResourceKind::Repository, "xgboost"),
            (ResourceKind::Bucket, "ml-capture"),
        ]
    );
    assert!(
        seen.iter()
            .all(|t| !t.contains("Invoke") && !t.contains("Update")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn an_unreadable_configuration_warns_and_keeps_the_rest() {
    let (resources, warnings, _) = discover_with(|target| match target {
        "SageMaker.DescribeEndpointConfig" => (
            400,
            r#"{"__type":"AccessDeniedException","Message":"not authorized"}"#.into(),
        ),
        _ => answer(target),
    })
    .await;
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("DescribeEndpointConfig")),
        "{warnings:?}"
    );
    let kinds: Vec<ResourceKind> = resources.iter().map(|r| r.kind).collect();
    assert_eq!(kinds, [ResourceKind::Repository, ResourceKind::Bucket]);
}
