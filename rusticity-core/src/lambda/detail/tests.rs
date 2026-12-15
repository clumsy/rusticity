use crate::config::AwsConfig;
use crate::LambdaClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

const ARN: &str = "arn:aws:lambda:us-east-1:123456789012:function:orders";
const LAYER: &str = "arn:aws:lambda:us-east-1:123456789012:layer:shared:3";

fn client(respond: impl Fn(&str, &str) -> (u16, Value) + Send + Sync + 'static) -> LambdaClient {
    let http = infallible_client_fn(move |request| {
        let path = request.uri().path().to_string();
        let query = request.uri().query().unwrap_or_default().to_string();
        let (status, body) = respond(&path, &query);
        let mut reply = http::Response::builder()
            .status(status)
            .header("content-type", "application/json");
        if status >= 400 {
            reply = reply.header(
                "x-amzn-errortype",
                body["Type"].as_str().unwrap_or("ServiceException"),
            );
        }
        reply.body(body.to_string()).unwrap()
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
    LambdaClient::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-1",
        "123456789012",
    ))
}

fn configuration() -> Value {
    json!({
        "FunctionName": "orders",
        "FunctionArn": ARN,
        "Runtime": "python3.12",
        "Handler": "app.handler",
        "Description": "Order API",
        "PackageType": "Zip",
        "CodeSize": 2048,
        "CodeSha256": "abc=",
        "MemorySize": 256,
        "Timeout": 15,
        "EphemeralStorage": {"Size": 1024},
        "SnapStart": {"ApplyOn": "PublishedVersions", "OptimizationStatus": "On"},
        "KMSKeyArn": "arn:aws:kms:us-east-1:123456789012:key/1234",
        "RuntimeVersionConfig": {"RuntimeVersionArn": "arn:aws:lambda:us-east-1::runtime:abc"},
        "Architectures": ["arm64"],
        "LastModified": "2026-11-20T10:00:00.000+0000",
        "Layers": [{"Arn": LAYER, "CodeSize": 10}],
    })
}

fn not_found() -> (u16, Value) {
    (
        404,
        json!({"Type": "ResourceNotFoundException", "message": "not found"}),
    )
}

#[tokio::test]
async fn every_field_comes_from_its_read() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let detail = client(move |path, query| {
        seen.lock().unwrap().push(format!("{path}?{query}"));
        if path.ends_with("/configuration") {
            (200, configuration())
        } else if path.starts_with("/2017-03-31/tags/") {
            (
                200,
                json!({"Tags": {"aws:cloudformation:stack-name": "orders-app", "team": "x"}}),
            )
        } else if path.ends_with("/runtime-management-config") {
            (
                200,
                json!({"UpdateRuntimeOn": "FunctionUpdate", "FunctionArn": ARN}),
            )
        } else if path.starts_with("/2018-10-31/layers") {
            (
                200,
                json!({
                    "LayerVersionArn": LAYER,
                    "Version": 3,
                    "CompatibleRuntimes": ["python3.12", "python3.11"],
                    "CompatibleArchitectures": ["arm64"],
                }),
            )
        } else {
            panic!("unexpected {path}");
        }
    })
    .function_details("orders", ARN, Some("7"), false)
    .await
    .unwrap();
    assert_eq!(detail.handler, "app.handler");
    assert_eq!(detail.memory_mb, Some(256));
    assert_eq!(detail.ephemeral_storage_mb, Some(1024));
    assert_eq!(detail.snap_start, "PublishedVersions");
    assert!(detail.kms_key_arn.ends_with("key/1234"));
    assert!(detail.runtime_version_arn.ends_with("runtime:abc"));
    assert_eq!(detail.last_modified, "2026-11-20 10:00:00 (UTC)");
    assert_eq!(detail.application, Ok(Some("orders-app".into())));
    assert_eq!(detail.runtime_update, Ok(Some("Function update".into())));
    let layers = detail.layers.unwrap();
    assert_eq!(layers[0].compatible_runtimes, ["python3.12", "python3.11"]);
    assert_eq!(layers[0].compatible_architectures, ["arm64"]);
    assert_eq!(detail.function_url, None, "only an alias reads its URL");
    let calls = calls.lock().unwrap();
    assert!(
        calls
            .iter()
            .any(|c| c.ends_with("/configuration?Qualifier=7")),
        "{calls:?}"
    );
}

#[tokio::test]
async fn an_alias_reads_its_url_and_a_missing_url_is_none() {
    for (url, expected) in [
        (
            Some("https://abc.lambda-url.us-east-1.on.aws/"),
            Some("https://abc.lambda-url.us-east-1.on.aws/"),
        ),
        (None, None),
    ] {
        let detail = client(move |path, _| {
            if path.ends_with("/configuration") {
                let mut c = configuration();
                c["Layers"] = json!([]);
                (200, c)
            } else if path.ends_with("/url") {
                match url {
                    Some(url) => (
                        200,
                        json!({
                            "FunctionUrl": url,
                            "FunctionArn": ARN,
                            "AuthType": "AWS_IAM",
                            "CreationTime": "2026-01-01T00:00:00Z",
                            "LastModifiedTime": "2026-01-01T00:00:00Z",
                        }),
                    ),
                    None => not_found(),
                }
            } else if path.starts_with("/2017-03-31/tags/") {
                (200, json!({"Tags": {}}))
            } else {
                (200, json!({"UpdateRuntimeOn": "Auto"}))
            }
        })
        .function_details("orders", ARN, Some("live"), true)
        .await
        .unwrap();
        assert_eq!(detail.function_url, Some(Ok(expected.map(String::from))));
        assert_eq!(detail.application, Ok(None), "no stack tag, no application");
        assert_eq!(detail.layers, Ok(vec![]));
    }
}

#[tokio::test]
async fn a_failed_part_leaves_the_rest_and_a_failed_configuration_fails_the_read() {
    let detail = client(|path, _| {
        if path.ends_with("/configuration") {
            (200, configuration())
        } else {
            (
                403,
                json!({"Type": "AccessDeniedException", "message": "denied"}),
            )
        }
    })
    .function_details("orders", ARN, None, false)
    .await
    .unwrap();
    assert_eq!(detail.handler, "app.handler");
    assert!(detail.application.is_err());
    assert!(detail.runtime_update.is_err());
    assert!(detail.layers.is_err());

    let missing = client(|_, _| not_found())
        .function_details("orders", ARN, None, false)
        .await;
    assert!(missing.is_err());
}

#[tokio::test]
async fn a_container_image_has_no_runtime_update_mode() {
    let detail = client(|path, _| {
        if path.ends_with("/configuration") {
            (
                200,
                json!({"FunctionName": "img", "PackageType": "Image", "CodeSize": 0}),
            )
        } else if path.ends_with("/runtime-management-config") {
            panic!("an image has no managed runtime");
        } else {
            (200, json!({"Tags": {}}))
        }
    })
    .function_details("img", ARN, None, false)
    .await
    .unwrap();
    assert_eq!(detail.runtime_update, Ok(None));
    assert_eq!(detail.package_type, "Image");
    assert!(detail.handler.is_empty() && detail.runtime.is_empty());
}

#[tokio::test]
async fn the_function_reads_its_settings_and_extras_never_an_environment_value() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let detail = client(move |path, _| {
        seen.lock().unwrap().push(path.to_string());
        if path.ends_with("/configuration") {
            let mut c = configuration();
            c["Layers"] = json!([]);
            c["Role"] = json!("arn:aws:iam::123456789012:role/orders");
            c["State"] = json!("Active");
            c["LastUpdateStatus"] = json!("Successful");
            c["Environment"] = json!({"Variables": {"TOKEN": "hunter2", "A": "1"}});
            c["VpcConfig"] = json!({"VpcId": "vpc-1", "SubnetIds": ["subnet-1"], "SecurityGroupIds": ["sg-1"]});
            c["LoggingConfig"] = json!({"LogFormat": "JSON", "LogGroup": "/aws/lambda/orders"});
            c["TracingConfig"] = json!({"Mode": "Active"});
            (200, c)
        } else if path.ends_with("/concurrency") {
            (200, json!({"ReservedConcurrentExecutions": 5}))
        } else if path.ends_with("/event-invoke-config") {
            (
                200,
                json!({"MaximumRetryAttempts": 1, "MaximumEventAgeInSeconds": 3600,
                       "DestinationConfig": {"OnFailure": {"Destination": "arn:aws:sqs:us-east-1:123456789012:dlq"}}}),
            )
        } else if path.ends_with("/url") {
            not_found()
        } else if path.ends_with("/policy") {
            (
                200,
                json!({"Policy": r#"{"Version":"2012-10-17","Statement":[{"Sid":"s3","Effect":"Allow","Principal":{"Service":"s3.amazonaws.com"},"Action":"lambda:InvokeFunction","Condition":{"ArnLike":{"AWS:SourceArn":"arn:aws:s3:::b"}}}]}"#}),
            )
        } else if path.contains("provisioned-concurrency") {
            (
                200,
                json!({"ProvisionedConcurrencyConfigs": [{"FunctionArn": format!("{ARN}:live"), "RequestedProvisionedConcurrentExecutions": 2, "AvailableProvisionedConcurrentExecutions": 2, "AllocatedProvisionedConcurrentExecutions": 2, "Status": "READY"}]}),
            )
        } else if path.ends_with("/code-signing-config") && path.contains("functions") {
            (200, json!({"CodeSigningConfigArn": "arn:aws:lambda:us-east-1:123456789012:code-signing-config:csc-1", "FunctionName": "orders"}))
        } else if path.contains("/code-signing-configs/") {
            (
                200,
                json!({"CodeSigningConfig": {"CodeSigningConfigId": "csc-1", "CodeSigningConfigArn": "arn:aws:lambda:us-east-1:123456789012:code-signing-config:csc-1", "Description": "prod", "AllowedPublishers": {"SigningProfileVersionArns": ["arn:aws:signer:us-east-1:123456789012:/signing-profiles/p/1"]}, "CodeSigningPolicies": {"UntrustedArtifactOnDeployment": "Enforce"}, "LastModified": "2026-01-01T00:00:00.000+0000"}}),
            )
        } else if path.ends_with("/recursion-config") {
            (200, json!({"RecursiveLoop": "Terminate"}))
        } else if path.contains("event-source-mappings") {
            (
                200,
                json!({"EventSourceMappings": [{"EventSourceArn": "arn:aws:sqs:us-east-1:123456789012:in", "State": "Enabled", "BatchSize": 10}]}),
            )
        } else if path.starts_with("/2017-03-31/tags/") {
            (200, json!({"Tags": {}}))
        } else {
            (200, json!({"UpdateRuntimeOn": "Auto"}))
        }
    })
    .function_details("orders", ARN, None, false)
    .await
    .unwrap();
    let s = &detail.settings;
    assert_eq!(s.state, "Active");
    assert_eq!(s.last_update_status, "Successful");
    assert_eq!(s.role, "arn:aws:iam::123456789012:role/orders");
    assert_eq!(s.environment_keys, ["A", "TOKEN"]);
    assert_eq!(s.vpc_id, "vpc-1");
    assert_eq!(
        (s.log_format.as_str(), s.tracing_mode.as_str()),
        ("JSON", "Active")
    );
    assert!(!format!("{detail:?}").contains("hunter2"), "never a value");
    let extras = detail.extras.unwrap();
    assert_eq!(extras.reserved_concurrency, Ok(Some(5)));
    let invoke = extras.async_invoke.unwrap().unwrap();
    assert_eq!(invoke.maximum_retry_attempts, Some(1));
    assert_eq!(invoke.maximum_event_age_seconds, Some(3600));
    assert!(invoke.on_failure.ends_with(":dlq") && invoke.on_success.is_empty());
    assert_eq!(extras.function_url, Ok(None));
    let policy = extras.policy.unwrap();
    assert_eq!(policy.len(), 1);
    assert_eq!(
        (
            policy[0].sid.as_str(),
            policy[0].principal.as_str(),
            policy[0].action.as_str()
        ),
        ("s3", "Service: s3.amazonaws.com", "lambda:InvokeFunction")
    );
    assert!(policy[0].condition.contains("SourceArn"));
    let provisioned = extras.provisioned.unwrap();
    assert_eq!(
        (provisioned[0].allocated, provisioned[0].status.as_str()),
        (Some(2), "READY")
    );
    let signing = extras.code_signing.unwrap().unwrap();
    assert_eq!(signing.untrusted_artifact_policy, "Enforce");
    assert_eq!(signing.signing_profile_version_arns.len(), 1);
    assert_eq!(extras.recursion, Ok(Some("Terminate".to_string())));
    let triggers = extras.triggers.unwrap();
    assert_eq!(triggers.len(), 1);
    assert_eq!(
        (triggers[0].state.as_str(), triggers[0].batch_size),
        ("Enabled", Some(10))
    );
}
