use super::{AppService, CustomDomain, Operation};
use crate::config::AwsConfig;
use crate::AppRunnerClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const ARN: &str = "arn:aws:apprunner:us-east-2:999999999999:service/web/abc123";
const IMAGE_ARN: &str = "arn:aws:apprunner:us-east-2:999999999999:service/api/def456";

fn web() -> String {
    format!(
        r#"{{"ServiceName":"web","ServiceId":"abc123","ServiceArn":"{ARN}","ServiceUrl":"abc123.us-east-2.awsapprunner.com",
"CreatedAt":1700000000,"UpdatedAt":1700003600,"Status":"RUNNING",
"SourceConfiguration":{{"AutoDeploymentsEnabled":true,
"AuthenticationConfiguration":{{"ConnectionArn":"arn:aws:apprunner:us-east-2:999999999999:connection/gh/c1"}},
"CodeRepository":{{"RepositoryUrl":"https://github.com/acme/web","SourceCodeVersion":{{"Type":"BRANCH","Value":"main"}},
"SourceDirectory":"app",
"CodeConfiguration":{{"ConfigurationSource":"API","CodeConfigurationValues":{{"Runtime":"PYTHON_3","BuildCommand":"pip install -r requirements.txt",
"StartCommand":"python app.py","Port":"8080","RuntimeEnvironmentVariables":{{"STAGE":"prod","API_URL":"super-secret-value"}},
"RuntimeEnvironmentSecrets":{{"DB_PASSWORD":"arn:aws:secretsmanager:us-east-2:999999999999:secret:db-AbCdEf"}}}}}}}}}},
"InstanceConfiguration":{{"Cpu":"1024","Memory":"2048","InstanceRoleArn":"arn:aws:iam::999999999999:role/web-instance"}},
"EncryptionConfiguration":{{"KmsKey":"arn:aws:kms:us-east-2:999999999999:key/k-1"}},
"HealthCheckConfiguration":{{"Protocol":"HTTP","Path":"/health","Interval":5,"Timeout":2,"HealthyThreshold":1,"UnhealthyThreshold":5}},
"AutoScalingConfigurationSummary":{{"AutoScalingConfigurationArn":"arn:aws:apprunner:us-east-2:999999999999:autoscalingconfiguration/default/1/x",
"AutoScalingConfigurationName":"DefaultConfiguration","AutoScalingConfigurationRevision":1}},
"NetworkConfiguration":{{"EgressConfiguration":{{"EgressType":"VPC","VpcConnectorArn":"arn:aws:apprunner:us-east-2:999999999999:vpcconnector/vc/1/y"}},
"IngressConfiguration":{{"IsPubliclyAccessible":true}},"IpAddressType":"IPV4"}},
"ObservabilityConfiguration":{{"ObservabilityEnabled":true,"ObservabilityConfigurationArn":"arn:aws:apprunner:us-east-2:999999999999:observabilityconfiguration/o/1/z"}}}}"#
    )
}

fn api() -> String {
    format!(
        r#"{{"ServiceName":"api","ServiceId":"def456","ServiceArn":"{IMAGE_ARN}","ServiceUrl":"def456.us-east-2.awsapprunner.com",
"CreatedAt":1700000100,"UpdatedAt":1700000200,"Status":"PAUSED",
"SourceConfiguration":{{"AutoDeploymentsEnabled":false,"AuthenticationConfiguration":{{"AccessRoleArn":"arn:aws:iam::999999999999:role/ecr-access"}},
"ImageRepository":{{"ImageIdentifier":"999999999999.dkr.ecr.us-east-2.amazonaws.com/api:latest","ImageRepositoryType":"ECR",
"ImageConfiguration":{{"Port":"80","StartCommand":"serve"}}}}}}}}"#
    )
}

fn denied() -> (u16, String) {
    (
        403,
        r#"{"__type":"AccessDeniedException","message":"not allowed"}"#.into(),
    )
}

fn answer(target: &str, body: &str) -> (u16, String) {
    match target {
        "AppRunner.ListServices" if body.contains("t2") => (
            200,
            r#"{"ServiceSummaryList":[{"ServiceName":"api","ServiceId":"def456","ServiceArn":"arn:aws:apprunner:us-east-2:999999999999:service/api/def456",
"ServiceUrl":"def456.us-east-2.awsapprunner.com","CreatedAt":1700000100,"UpdatedAt":1700000200,"Status":"PAUSED"}]}"#
                .into(),
        ),
        "AppRunner.ListServices" => (
            200,
            format!(
                r#"{{"ServiceSummaryList":[{{"ServiceName":"web","ServiceId":"abc123","ServiceArn":"{ARN}",
"ServiceUrl":"abc123.us-east-2.awsapprunner.com","CreatedAt":1700000000,"UpdatedAt":1700003600,"Status":"RUNNING"}}],"NextToken":"t2"}}"#
            ),
        ),
        "AppRunner.DescribeService" if body.contains("api") => {
            (200, format!(r#"{{"Service":{}}}"#, api()))
        }
        "AppRunner.DescribeService" => (200, format!(r#"{{"Service":{}}}"#, web())),
        "AppRunner.ListOperations" if body.contains("o2") => (
            200,
            r#"{"OperationSummaryList":[{"Id":"op-1","Type":"CREATE_SERVICE","Status":"SUCCEEDED","StartedAt":1700000000,"EndedAt":1700000300}]}"#
                .into(),
        ),
        "AppRunner.ListOperations" => (
            200,
            r#"{"OperationSummaryList":[{"Id":"op-2","Type":"START_DEPLOYMENT","Status":"IN_PROGRESS","StartedAt":1700003600}],"NextToken":"o2"}"#
                .into(),
        ),
        "AppRunner.DescribeCustomDomains" => (
            200,
            format!(
                r#"{{"DNSTarget":"abc123.us-east-2.awsapprunner.com","ServiceArn":"{ARN}","CustomDomains":[
{{"DomainName":"www.example.com","EnableWWWSubdomain":false,"Status":"PENDING_CERTIFICATE_DNS_VALIDATION",
"CertificateValidationRecords":[{{"Name":"_a.example.com","Type":"CNAME","Value":"_secret.acm-validations.aws","Status":"PENDING_VALIDATION"}}]}},
{{"DomainName":"example.com","EnableWWWSubdomain":true,"Status":"ACTIVE"}}]}}"#
            ),
        ),
        "AppRunner.ListTagsForResource" => (
            200,
            r#"{"Tags":[{"Key":"team","Value":"web"},{"Key":"env","Value":"prod"}]}"#.into(),
        ),
        _ => denied(),
    }
}

type Respond = fn(&str, &str) -> (u16, String);

fn client(respond: Respond) -> (AppRunnerClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock()
            .unwrap()
            .push(format!("{} {target}", request.method()));
        let (status, answer) = respond(&target, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amzn-errortype", "AccessDeniedException")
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
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "999999999999");
    (AppRunnerClient::new(config), seen)
}

#[tokio::test]
async fn services_are_every_page_by_name() {
    let (apprunner, seen) = client(answer);
    let services = apprunner.list_services().await.unwrap();
    assert_eq!(
        services,
        [
            AppService {
                name: "api".into(),
                id: "def456".into(),
                arn: IMAGE_ARN.into(),
                status: "PAUSED".into(),
                domain: "def456.us-east-2.awsapprunner.com".into(),
                created: "2023-11-14 22:15:00 (UTC)".into(),
                updated: "2023-11-14 22:16:40 (UTC)".into(),
            },
            AppService {
                name: "web".into(),
                id: "abc123".into(),
                arn: ARN.into(),
                status: "RUNNING".into(),
                domain: "abc123.us-east-2.awsapprunner.com".into(),
                created: "2023-11-14 22:13:20 (UTC)".into(),
                updated: "2023-11-14 23:13:20 (UTC)".into(),
            },
        ]
    );
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_page_reads_the_service_and_each_tab_reads_on_its_own() {
    let (apprunner, seen) = client(answer);
    let d = apprunner.service_details(ARN).await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the service alone");
    assert_eq!((&d.operations, &d.domains, &d.tags), (&None, &None, &None));
    assert_eq!(d.service.name, "web");
    assert_eq!(d.source_type, "Code");
    assert_eq!(d.repository, "https://github.com/acme/web");
    assert_eq!(d.branch, "main");
    assert_eq!(d.source_directory, "app");
    assert_eq!(d.runtime, "PYTHON_3");
    assert_eq!(d.start_command, "python app.py");
    assert_eq!(d.port, "8080");
    assert_eq!(d.auto_deployments, Some(true));
    assert_eq!((d.cpu.as_str(), d.memory.as_str()), ("1024", "2048"));
    assert_eq!(
        d.instance_role,
        "arn:aws:iam::999999999999:role/web-instance"
    );
    assert_eq!(d.health_protocol, "HTTP");
    assert_eq!(d.health_path, "/health");
    assert_eq!(d.health_interval, Some(5));
    assert_eq!(d.unhealthy_threshold, Some(5));
    assert_eq!(d.auto_scaling_name, "DefaultConfiguration");
    assert_eq!(d.auto_scaling_revision, Some(1));
    assert_eq!(d.egress_type, "VPC");
    assert!(d.vpc_connector.ends_with("vpcconnector/vc/1/y"));
    assert_eq!(d.publicly_accessible, Some(true));
    assert_eq!(d.observability, Some(true));
    assert_eq!(d.kms_key, "arn:aws:kms:us-east-2:999999999999:key/k-1");
    assert!(d.connection_arn.ends_with("connection/gh/c1"));
    assert_eq!(d.environment_variables, ["API_URL", "STAGE"], "names only");
    assert_eq!(d.environment_secrets, ["DB_PASSWORD"], "names only");
    assert!(
        !format!("{d:?}").contains("super-secret-value"),
        "no variable value is kept"
    );
    let operations = apprunner.operations(ARN).await.unwrap();
    assert_eq!(
        operations[1],
        Operation {
            id: "op-1".into(),
            operation_type: "CREATE_SERVICE".into(),
            status: "SUCCEEDED".into(),
            started: "2023-11-14 22:13:20 (UTC)".into(),
            ended: "2023-11-14 22:18:20 (UTC)".into(),
        }
    );
    assert_eq!(operations[0].id, "op-2", "newest first");
    assert_eq!(
        apprunner.custom_domains(ARN).await.unwrap(),
        [
            CustomDomain {
                domain: "example.com".into(),
                status: "ACTIVE".into(),
                validation_records: vec![],
            },
            CustomDomain {
                domain: "www.example.com".into(),
                status: "PENDING_CERTIFICATE_DNS_VALIDATION".into(),
                validation_records: vec!["_a.example.com".into()],
            },
        ],
        "record names only"
    );
    assert_eq!(
        apprunner.tags(ARN).await.unwrap(),
        [
            ("env".to_string(), "prod".to_string()),
            ("team".to_string(), "web".to_string())
        ]
    );
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter().all(|c| {
            let operation = c.rsplit('.').next().unwrap_or_default();
            [
                "DescribeService",
                "ListOperations",
                "DescribeCustomDomains",
                "ListTagsForResource",
            ]
            .contains(&operation)
        }),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn an_image_service_names_its_image_and_access_role() {
    let (apprunner, _) = client(answer);
    let d = apprunner.service_details(IMAGE_ARN).await.unwrap();
    assert_eq!(d.source_type, "Image");
    assert_eq!(
        d.repository,
        "999999999999.dkr.ecr.us-east-2.amazonaws.com/api:latest"
    );
    assert_eq!(d.image_repository_type, "ECR");
    assert_eq!(d.runtime, "");
    assert_eq!(d.branch, "");
    assert_eq!(d.port, "80");
    assert_eq!(d.auto_deployments, Some(false));
    assert!(d.access_role.ends_with("role/ecr-access"));
    assert_eq!(d.connection_arn, "");
    assert_eq!(d.publicly_accessible, None);
}

#[tokio::test]
async fn failed_sections_keep_the_page_and_a_failed_service_fails_it() {
    let (apprunner, _) = client(|target, body| match target {
        "AppRunner.ListOperations"
        | "AppRunner.DescribeCustomDomains"
        | "AppRunner.ListTagsForResource" => denied(),
        _ => answer(target, body),
    });
    let d = apprunner.service_details(ARN).await.unwrap();
    assert_eq!(d.service.name, "web");
    assert!(apprunner
        .operations(ARN)
        .await
        .unwrap_err()
        .starts_with("App Runner ListOperations"));
    assert!(apprunner
        .custom_domains(ARN)
        .await
        .unwrap_err()
        .starts_with("App Runner DescribeCustomDomains"));
    assert!(apprunner
        .tags(ARN)
        .await
        .unwrap_err()
        .starts_with("App Runner ListTagsForResource"));

    let (apprunner, _) = client(|_, _| denied());
    let error = apprunner.list_services().await.unwrap_err().to_string();
    assert!(error.starts_with("App Runner ListServices"), "{error}");
    let error = apprunner
        .service_details(ARN)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.starts_with("App Runner DescribeService"), "{error}");
}

#[tokio::test]
async fn references_are_what_the_service_runs_with_by_arn_and_only_describe() {
    let (client, seen) = client(answer);
    let code = client.references(ARN).await.unwrap();
    assert_eq!(
        code,
        [
            "arn:aws:apprunner:us-east-2:999999999999:connection/gh/c1",
            "arn:aws:iam::999999999999:role/web-instance",
            "arn:aws:apprunner:us-east-2:999999999999:vpcconnector/vc/1/y",
            "arn:aws:kms:us-east-2:999999999999:key/k-1",
        ]
    );
    let image = client.references(IMAGE_ARN).await.unwrap();
    assert_eq!(
        image,
        [
            "arn:aws:ecr:us-east-2:999999999999:repository/api",
            "arn:aws:iam::999999999999:role/ecr-access",
        ]
    );
    let seen = seen.lock().unwrap();
    assert!(
        seen.iter().all(|t| t == "POST AppRunner.DescribeService"),
        "{seen:?}"
    );
}

#[test]
fn only_a_private_ecr_image_names_a_repository() {
    let config = AwsConfig::dummy(Some("us-east-2".into()));
    let repo = |image: &str| crate::arn::ecr_repository(&config, image);
    assert_eq!(
        repo("999999999999.dkr.ecr.eu-west-1.amazonaws.com/team/api@sha256:abc").as_deref(),
        Some("arn:aws:ecr:eu-west-1:999999999999:repository/team/api")
    );
    assert_eq!(repo("public.ecr.aws/nginx/nginx:latest"), None);
    assert_eq!(repo("nginx"), None);
}
