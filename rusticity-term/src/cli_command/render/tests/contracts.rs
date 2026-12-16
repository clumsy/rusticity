//! Opt-in executable AWS CLI contracts. Every invocation targets an explicit
//! loopback mock with dummy credentials. No AWS service is contacted.
use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// An ACM certificate ID, as the CLI checks the ARN it goes in.
const CERTIFICATE: &str = "12345678-1234-1234-1234-123456789012";

fn targets() -> Vec<Target> {
    let mut targets = view_targets();
    for kind in ResourceKind::ALL.into_iter().chain(ResourceKind::LINKED) {
        if kind == ResourceKind::Api {
            continue;
        }
        let id = match kind {
            ResourceKind::Instance => "i-0123456789abcdef0",
            ResourceKind::Vpc => "vpc-0123456789abcdef0",
            ResourceKind::Subnet => "subnet-0123456789abcdef0",
            ResourceKind::SecurityGroup => "sg-0123456789abcdef0",
            ResourceKind::RouteTable => "rtb-0123456789abcdef0",
            ResourceKind::InternetGateway => "igw-0123456789abcdef0",
            ResourceKind::VpcEndpoint => "vpce-0123456789abcdef0",
            ResourceKind::ElasticIp => "eipalloc-0123456789abcdef0",
            ResourceKind::NatGateway => "nat-0123456789abcdef0",
            ResourceKind::NetworkAcl => "acl-0123456789abcdef0",
            ResourceKind::Efs | ResourceKind::Fsx => "fs-0123456789abcdef0",
            ResourceKind::Key => "12345678-1234-1234-1234-123456789012",
            ResourceKind::LogGroup => "/aws/lambda/test",
            ResourceKind::HostedZone => "Z0123456789ABCDEFGHIJ",
            ResourceKind::Volume => "vol-0123456789abcdef0",
            ResourceKind::Image => "ami-0123456789abcdef0",
            ResourceKind::Snapshot => "snap-0123456789abcdef0",
            ResourceKind::CodeArtifactRepository => "acme/web",
            _ => "selected-resource",
        };
        let mut resource = resource(kind);
        resource.id = id.into();
        if kind == ResourceKind::Topic {
            resource.arn = "arn:aws:sns:us-east-1:123456789012:selected-resource".into();
        }
        if kind == ResourceKind::StateMachine {
            resource.arn =
                "arn:aws:states:us-east-1:123456789012:stateMachine:selected-resource".into();
            resource.id = resource.arn.clone();
        }
        if kind == ResourceKind::Execution {
            resource.arn = "arn:aws:states:us-east-1:123456789012:execution:orders:run-1".into();
            resource.id = resource.arn.clone();
        }
        if kind == ResourceKind::CodeConnection {
            resource.arn =
                "arn:aws:codeconnections:us-east-1:123456789012:connection/aaaa-1111".into();
            resource.id = resource.arn.clone();
        }
        if kind == ResourceKind::Secret {
            resource.arn =
                "arn:aws:secretsmanager:us-east-1:123456789012:secret:selected-resource-AbCdEf"
                    .into();
            resource.id = resource.arn.clone();
        }
        if kind == ResourceKind::IamPolicy {
            resource.arn = "arn:aws:iam::aws:policy/ReadOnlyAccess".into();
            resource.id = resource.arn.clone();
        }
        if kind == ResourceKind::Certificate {
            resource.arn = format!("arn:aws:acm:us-east-1:123456789012:certificate/{CERTIFICATE}");
            resource.id = CERTIFICATE.into();
        }
        if kind == ResourceKind::GuardDutyFinding {
            resource.arn = "arn:aws:guardduty:us-east-1:123456789012:detector/d1/finding/f1".into();
            resource.id = resource.arn.clone();
        }
        if kind == ResourceKind::EmrCluster {
            resource.id = "j-2AXXXXXXGAPLF".into();
        }
        if kind == ResourceKind::SecurityHubFinding {
            resource.arn = "arn:aws:securityhub:us-east-1:123456789012:subscription/aws-foundational-security-best-practices/v/1.0.0/EC2.1/finding/f1".into();
            resource.id = resource.arn.clone();
        }
        if kind == ResourceKind::LoadBalancer {
            resource.arn = "arn:aws:elasticloadbalancing:us-east-1:123456789012:loadbalancer/app/web/50dc6c495c0c9188".into();
            resource.id = resource.arn.clone();
        }
        if kind == ResourceKind::TargetGroup {
            resource.arn = "arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/web-tg/73e2d6bc24d8a067".into();
            resource.id = resource.arn.clone();
        }
        targets.push(Target::Resource(resource));
    }
    let mut topic = resource(ResourceKind::Topic);
    topic.arn = "arn:aws:sns:us-east-1:123456789012:selected-resource".into();
    targets.push(Target::TopicSubscriptions(topic));
    targets.push(Target::EcrImage {
        repository: "team/image".into(),
        digest: format!("sha256:{}", "a".repeat(64)),
    });
    targets.push(Target::S3Object {
        bucket: "test-bucket".into(),
        key: "test-object".into(),
        region: "us-east-1".into(),
    });
    for protocol in ["REST", "HTTP", "WEBSOCKET"] {
        targets.push(Target::Api {
            id: "abc123".into(),
            protocol: protocol.into(),
        });
    }
    targets
}

#[test]
fn every_command_uses_separate_global_json_argument_and_valid_json() {
    for target in targets() {
        let invocation = invocation(&target, context()).unwrap();
        let command = command(&target, context()).unwrap();
        assert_eq!(
            invocation.args,
            words(&command)[1..],
            "copy and execution must use identical arguments"
        );
        assert!(!command.contains("--cli-input-json="));
        assert!(input(&command).is_object());
    }
}

/// `input` as a JSON protocol request carries it: the CLI sends a time given
/// as RFC 3339 text, such as the `earlierTime` of a Config history, as epoch
/// seconds.
fn on_the_wire(input: &Value) -> Value {
    match input {
        Value::String(text) => chrono::DateTime::parse_from_rfc3339(text)
            .map_or_else(|_| input.clone(), |time| json!(time.timestamp())),
        Value::Array(values) => Value::Array(values.iter().map(on_the_wire).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| (key.clone(), on_the_wire(value)))
                .collect(),
        ),
        _ => input.clone(),
    }
}

/// `value` with the first letter of every key in lower case.
fn fold_keys(value: &Value) -> Value {
    match value {
        Value::Array(values) => Value::Array(values.iter().map(fold_keys).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| {
                    let mut chars = key.chars();
                    let first = chars.next().map(|c| c.to_lowercase().to_string());
                    (first.unwrap_or_default() + chars.as_str(), fold_keys(value))
                })
                .collect(),
        ),
        _ => value.clone(),
    }
}

#[test]
fn a_time_goes_on_the_wire_as_epoch_seconds_and_nothing_else_changes() {
    let input = json!({
        "resourceType": "AWS::CloudFormation::Stack",
        "earlierTime": "2026-09-20T01:05:00Z",
        "limit": 10,
        "ids": ["2026-09-20", "web"],
    });
    assert_eq!(
        on_the_wire(&input),
        json!({
            "resourceType": "AWS::CloudFormation::Stack",
            "earlierTime": 1789866300,
            "limit": 10,
            "ids": ["2026-09-20", "web"],
        })
    );
}

fn capture_request(command: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let argv = words(command);
    let mut child = Command::new("aws")
        .args(&argv[1..])
        .args([
            "--endpoint-url",
            &format!("http://{address}"),
            "--cli-connect-timeout",
            "2",
            "--cli-read-timeout",
            "2",
        ])
        .env("AWS_EC2_METADATA_DISABLED", "true")
        .env("AWS_CONFIG_FILE", "/dev/null")
        .env("AWS_SHARED_CREDENTIALS_FILE", "/dev/null")
        .env("AWS_ACCESS_KEY_ID", "test")
        .env("AWS_SECRET_ACCESS_KEY", "test")
        .env("AWS_DEFAULT_REGION", "us-east-1")
        .env("AWS_PAGER", "")
        .env("AWS_CLI_AUTO_PROMPT", "off")
        .env("AWS_MAX_ATTEMPTS", "1")
        .env("NO_PROXY", "127.0.0.1")
        .env_remove("AWS_PROFILE")
        .env_remove("AWS_SESSION_TOKEN")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("AWS CLI is required for this explicit contract test");
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => panic!("Mock listener: {error}"),
        }
        if child.try_wait().unwrap().is_some() {
            let output = child.wait_with_output().unwrap();
            panic!(
                "CLI rejected command before request: {command}\n{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("CLI did not reach mock endpoint: {command}");
        }
        thread::sleep(Duration::from_millis(10));
    };
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut request = Vec::new();
    loop {
        let mut buf = [0; 4096];
        let n = stream.read(&mut buf).unwrap();
        assert!(n > 0, "request closed early");
        request.extend_from_slice(&buf[..n]);
        if let Some(header_end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
            let header = String::from_utf8_lossy(&request[..header_end]);
            let length = header
                .lines()
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if request.len() >= header_end + 4 + length {
                break;
            }
        }
    }
    // A deliberate service error ends every protocol after request capture;
    // the test is about parser/serialization contracts, not mock business data.
    let body = "{\"__type\":\"ContractCheck\",\"message\":\"local fixture\"}";
    let reply = format!("HTTP/1.1 400 Bad Request\r\nContent-Type: application/x-amz-json-1.1\r\nx-amzn-ErrorType: ContractCheck\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
    stream.write_all(reply.as_bytes()).unwrap();
    drop(stream);
    let finish_deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > finish_deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("CLI did not finish after fixture response");
        }
        thread::sleep(Duration::from_millis(10));
    }
    let _ = child.wait_with_output().unwrap();
    let request = String::from_utf8(request).unwrap();
    assert!(request.to_lowercase().contains(&format!("host: {address}")));
    request
}

#[test]
#[ignore = "requires AWS CLI on PATH; localhost mock only, dummy credentials"]
fn installed_aws_cli_accepts_every_generated_command() {
    let version = Command::new("aws").arg("--version").output().unwrap();
    assert!(version.status.success());
    eprintln!("{}", String::from_utf8_lossy(&version.stdout).trim());
    for target in targets() {
        let command = command(
            &target,
            Context {
                profile: "",
                ..context()
            },
        )
        .unwrap();
        let request = capture_request(&command);
        let (_, body) = request.split_once("\r\n\r\n").unwrap();
        let expected = input(&command);
        // JSON protocol commands preserve the complete selected-resource input.
        // An empty body is a REST POST whose input is all in the URI.
        if body.starts_with('{') && body != "{}" {
            let sent = serde_json::from_str::<Value>(body).unwrap();
            let mut wire = on_the_wire(&expected);
            // GuardDuty is REST-JSON: the CLI takes its members in Pascal
            // case and sends them in camel case, and a member in the URI
            // path (the detector ID) is in the request line, not the body.
            // Every other service is compared exactly.
            if command.split_whitespace().nth(1) == Some("guardduty") {
                let line = urlencoding::decode(request.lines().next().unwrap()).unwrap();
                if let Some(members) = wire.as_object_mut() {
                    members.retain(|_, v| !v.as_str().is_some_and(|s| line.contains(s)));
                }
                assert_eq!(fold_keys(&sent), fold_keys(&wire), "{command}");
            } else {
                assert_eq!(sent, wire, "{command}");
            }
        } else {
            // Query/REST protocols encode identifiers in form parameters or URI.
            let decoded = urlencoding::decode(&request).unwrap();
            fn strings(value: &Value, result: &mut Vec<String>) {
                match value {
                    Value::String(s) => result.push(s.clone()),
                    Value::Array(a) => {
                        for v in a {
                            strings(v, result);
                        }
                    }
                    Value::Object(o) => {
                        for v in o.values() {
                            strings(v, result);
                        }
                    }
                    _ => {}
                }
            }
            let mut values = vec![];
            strings(&expected, &mut values);
            for value in values {
                assert!(
                    decoded.contains(&value),
                    "Missing literal {value:?} in request for {command}"
                );
            }
        }
        let argv = words(&command);
        eprintln!("PASS {} {}", argv[1], argv[2]);
    }
    for key in [
        "it's a file",
        "file:///does-not-exist",
        "fileb:///does-not-exist",
        "--profile=evil",
        "$(touch bad);echo test",
        "a,b=c",
        "[one,two]",
        "a\\b\"c",
        "資源",
    ] {
        let command = command(
            &Target::S3Object {
                bucket: "test-bucket".into(),
                key: key.into(),
                region: "us-east-1".into(),
            },
            Context {
                profile: "",
                ..context()
            },
        )
        .unwrap();
        let request = capture_request(&command);
        let path = request
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap();
        assert_eq!(
            urlencoding::decode(path).unwrap(),
            format!("/test-bucket/{key}")
        );
    }
}

fn view_targets() -> Vec<Target> {
    super::super::VIEW_OPERATIONS.iter().map(|&operation| {
        let input = match operation {
            "stepfunctions list-tags-for-resource" => json!({"resourceArn":"arn:aws:states:us-east-1:123456789012:stateMachine:orders"}),
            "stepfunctions describe-execution" | "stepfunctions get-execution-history" => json!({"executionArn":"arn:aws:states:us-east-1:123456789012:execution:orders:run-1"}),
            "stepfunctions list-executions"
            | "stepfunctions describe-state-machine"
            | "stepfunctions list-state-machine-aliases"
            | "stepfunctions list-state-machine-versions" => json!({"stateMachineArn":"arn:aws:states:us-east-1:123456789012:stateMachine:orders"}),
            "sns list-subscriptions-by-topic" | "sns get-topic-attributes" => json!({"TopicArn":"arn:aws:sns:us-east-1:123456789012:orders"}),
            "sns list-tags-for-resource" | "sns get-data-protection-policy" => json!({"ResourceArn":"arn:aws:sns:us-east-1:123456789012:orders"}),
            "sqs list-queue-tags" => json!({"QueueUrl":"https://sqs.us-east-1.amazonaws.com/123456789012/orders"}),
            "sqs list-message-move-tasks" => json!({"SourceArn":"arn:aws:sqs:us-east-1:123456789012:orders"}),
            "lambda list-event-source-mappings" => json!({"EventSourceArn":"arn:aws:sqs:us-east-1:123456789012:orders"}),
            "kms list-aliases" | "kms list-key-rotations" | "kms get-public-key" | "kms list-resource-tags" => json!({"KeyId":"arn:aws:kms:us-east-1:123456789012:key/12345678-1234-1234-1234-123456789012"}),
            "cloudwatch get-dashboard" => json!({"DashboardName":"web"}),
            "cloudwatch list-metrics" => json!({"Namespace":"AWS/EC2","MetricName":"CPUUtilization","Dimensions":[{"Name":"InstanceId","Value":"i-1"}]}),
            "events describe-event-bus" => json!({"Name":"orders"}),
            "events list-archives" => json!({"EventSourceArn":"arn:aws:events:us-east-1:123456789012:event-bus/orders"}),
            "events list-replays" => json!({}),
            "events list-rules" => json!({"EventBusName":"orders"}),
            "events describe-rule" => json!({"Name":"nightly","EventBusName":"orders"}),
            "events list-targets-by-rule" => json!({"Rule":"nightly","EventBusName":"orders"}),
            "events list-tags-for-resource" => json!({"ResourceARN":"arn:aws:events:us-east-1:123456789012:rule/orders/nightly"}),
            "rds describe-db-snapshots" => json!({"DBSnapshotIdentifier":"orders-2024"}),
            "rds describe-db-cluster-snapshots" => json!({"DBClusterSnapshotIdentifier":"rds:shop-2024"}),
            "rds list-tags-for-resource" => json!({"ResourceName":"arn:aws:rds:us-east-1:123456789012:db:orders"}),
            "secretsmanager describe-secret" | "secretsmanager list-secret-version-ids" => json!({"SecretId":"arn:aws:secretsmanager:us-east-1:123456789012:secret:prod/db-AbCdEf"}),
            "efs describe-access-points" | "efs describe-mount-targets" | "efs describe-lifecycle-configuration" => json!({"FileSystemId":"fs-0123456789abcdef0"}),
            "efs list-tags-for-resource" => json!({"ResourceId":"fs-0123456789abcdef0"}),
            "fsx describe-backups" | "fsx describe-data-repository-associations" | "fsx describe-storage-virtual-machines" | "fsx describe-volumes" => json!({"Filters":[{"Name":"file-system-id","Values":["fs-0123456789abcdef0"]}]}),
            "fsx list-tags-for-resource" => json!({"ResourceARN":"arn:aws:fsx:us-east-1:123456789012:file-system/fs-0123456789abcdef0"}),
            "ec2 describe-tags" => json!({"Filters":[{"Name":"resource-id","Values":["i-0123456789abcdef0"]}]}),
            "ec2 describe-security-groups" => json!({"GroupIds":["sg-0123456789abcdef0"]}),
            "ec2 describe-flow-logs" => json!({"Filter":[{"Name":"resource-id","Values":["subnet-0123456789abcdef0"]}]}),
            "ec2 get-subnet-cidr-reservations" => json!({"SubnetId":"subnet-0123456789abcdef0"}),
            "ec2 describe-vpc-endpoint-connection-notifications" => json!({"Filters":[{"Name":"vpc-endpoint-id","Values":["vpce-0123456789abcdef0"]}]}),
            "ec2 describe-transit-gateway-attachments" | "ec2 describe-transit-gateway-route-tables" => json!({"Filters":[{"Name":"transit-gateway-id","Values":["tgw-0123456789abcdef0"]}]}),
            "ec2 describe-vpn-gateways" => json!({"Filters":[{"Name":"attachment.vpc-id","Values":["vpc-0123456789abcdef0"]}]}),
            "elbv2 describe-rules" => json!({"ListenerArn":"arn:aws:elasticloadbalancing:us-east-1:123456789012:listener/app/web/50dc6c495c0c9188/f2f7dc8efc522ab2"}),
            "elbv2 describe-listeners" | "elbv2 describe-load-balancer-attributes" => json!({"LoadBalancerArn":"arn:aws:elasticloadbalancing:us-east-1:123456789012:loadbalancer/app/web/50dc6c495c0c9188"}),
            "elbv2 describe-target-health" | "elbv2 describe-target-group-attributes" => json!({"TargetGroupArn":"arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/web-tg/73e2d6bc24d8a067"}),
            "elbv2 describe-tags" => json!({"ResourceArns":["arn:aws:elasticloadbalancing:us-east-1:123456789012:loadbalancer/app/web/50dc6c495c0c9188"]}),
            "ec2 describe-instance-status" => json!({"InstanceIds":["i-0123456789abcdef0"],"IncludeAllInstances":true}),
            "ec2 describe-security-group-rules" | "ec2 describe-security-group-vpc-associations" => json!({"Filters":[{"Name":"group-id","Values":["sg-0123456789abcdef0"]}]}),
            "resource-explorer-2 search" => json!({"QueryString":"-tag:none service:ec2"}),
            "resource-explorer-2 list-resources" => json!({"Filters":{"FilterString":"service:ec2 -tag:none"},"ViewArn":"arn:aws:resource-explorer-2:us-east-1:123456789012:view/team/0a1b2c3d-4e5f-6789-abcd-ef0123456789"}),
            "ec2 describe-network-interfaces" | "ec2 describe-volumes" => json!({"Filters":[{"Name":"attachment.instance-id","Values":["i-0123456789abcdef0"]}]}),
            "s3api list-buckets" => json!({"MaxBuckets":10000}),
            "s3api list-objects-v2" | "s3api list-object-versions" => json!({"Bucket":"test-bucket","Prefix":"folder/","Delimiter":"/"}),
            "ecr get-repository-policy" | "ecr get-lifecycle-policy" => json!({"repositoryName":"team/repo"}),
            "ecr list-tags-for-resource" => json!({"resourceArn":"arn:aws:ecr:us-east-1:123456789012:repository/team/repo"}),
            "ecr describe-images" | "ecr-public describe-images" => json!({"repositoryName":"team/repo"}),
            "ecr list-image-referrers" => json!({"repositoryName":"team/repo","subjectId":{"imageDigest":format!("sha256:{}", "a".repeat(64))}}),
            "ecr describe-image-scan-findings" | "ecr describe-image-replication-status" | "ecr describe-image-signing-status" => json!({"repositoryName":"team/repo","imageId":{"imageDigest":format!("sha256:{}", "a".repeat(64))}}),
            "logs describe-log-streams" | "logs describe-metric-filters" | "logs describe-subscription-filters" => json!({"logGroupName":"/aws/demo"}),
            "logs get-log-events" => json!({"logGroupName":"/aws/demo","logStreamName":"stream","startFromHead":false}),
            "logs filter-log-events" => json!({"logGroupName":"/aws/demo","logStreamNames":["stream"],"filterPattern":"ERROR"}),
            "logs list-tags-for-resource" => json!({"resourceArn":"arn:aws:logs:us-east-1:123456789012:log-group:/aws/demo"}),
            "cloudwatch describe-alarm-history" => json!({"AlarmName":"test"}),
            "cloudwatch list-tags-for-resource" => json!({"ResourceARN":"arn:aws:cloudwatch:us-east-1:123456789012:alarm:test"}),
            "dynamodb describe-table" | "dynamodb list-backups" => json!({"TableName":"orders"}),
            "dynamodb scan" => json!({"TableName":"orders","Limit":100}),
            "dynamodb query" => json!({"TableName":"orders","KeyConditionExpression":"#pk = :pk","ExpressionAttributeNames":{"#pk":"id"},"ExpressionAttributeValues":{":pk":{"S":"literal key"}},"Limit":100}),
            "dynamodb list-exports" => json!({"TableArn":"arn:aws:dynamodb:us-east-1:123456789012:table/orders"}),
            "dynamodb list-tags-of-resource" => json!({"ResourceArn":"arn:aws:dynamodb:us-east-1:123456789012:table/orders"}),
            "lambda list-versions-by-function" | "lambda list-aliases" => json!({"FunctionName":"test-function"}),
            "cloudformation describe-stack-resources" | "cloudformation list-stack-resources" | "cloudformation describe-stack-events" | "cloudformation list-change-sets" => json!({"StackName":"test-stack"}),
            "iam list-groups-for-user" | "iam list-user-tags" => json!({"UserName":"user"}),
            "iam list-role-tags" => json!({"RoleName":"role"}),
            "iam get-group" => json!({"GroupName":"group"}),
            "lambda list-layers" => json!({}),
            "lambda list-layer-versions" => json!({"LayerName":"arn:aws:lambda:us-east-1:123456789012:layer:web"}),
            "lambda get-layer-version-policy" => json!({"LayerName":"arn:aws:lambda:us-east-1:123456789012:layer:web","VersionNumber":3}),
            "iam list-policies" => json!({"Scope":"All"}),
            "iam get-policy-version" => json!({"PolicyArn":"arn:aws:iam::123456789012:policy/deploy","VersionId":"v1"}),
            "iam get-policy" | "iam list-entities-for-policy" | "iam list-policy-tags" | "iam list-policy-versions" => json!({"PolicyArn":"arn:aws:iam::123456789012:policy/deploy"}),
            "ecs list-task-definitions" => json!({"status":"ACTIVE"}),
            "ecs describe-task-definition" => json!({"taskDefinition":"web:1","include":["TAGS"]}),
            "apigateway get-resources"
            | "apigateway get-stages"
            | "apigateway get-deployments"
            | "apigateway get-authorizers"
            | "apigateway get-models"
            | "apigateway get-gateway-responses" => json!({"restApiId":"abc123"}),
            "apigatewayv2 get-routes"
            | "apigatewayv2 get-stages"
            | "apigatewayv2 get-deployments"
            | "apigatewayv2 get-authorizers"
            | "apigatewayv2 get-integrations"
            | "apigatewayv2 get-models" => json!({"ApiId":"abc123"}),
            "bedrock get-foundation-model" => json!({"modelIdentifier":"amazon.titan-text-express-v1"}),
            "eks list-nodegroups" | "eks list-fargate-profiles" | "eks list-addons" | "eks list-access-entries" | "eks list-pod-identity-associations" | "eks list-insights" => json!({"clusterName":"web"}),
            "eks list-updates" | "eks describe-cluster" => json!({"name":"web"}),
            "ecs list-services" | "ecs list-tasks" | "ecs list-container-instances" => json!({"cluster":"web"}),
            "ecs describe-clusters" => json!({"clusters":["web"]}),
            "acm describe-certificate" | "acm list-tags-for-certificate" => json!({"CertificateArn":format!("arn:aws:acm:us-east-1:123456789012:certificate/{CERTIFICATE}")}),
            "ecs list-tags-for-resource" => json!({"resourceArn":"arn:aws:ecs:us-east-1:123456789012:cluster/web"}),
            "route53 list-resource-record-sets" => json!({"HostedZoneId":"Z0123456789ABCDEFGHIJ"}),
            "route53 list-tags-for-resource" => json!({"ResourceType":"hostedzone","ResourceId":"Z0123456789ABCDEFGHIJ"}),
            "cloudfront get-distribution" => json!({"Id":"EDFDVBD632BHDS5"}),
            "cloudfront list-invalidations" => json!({"DistributionId":"EDFDVBD632BHDS5"}),
            "cognito-idp list-resource-servers" => json!({"UserPoolId":"us-east-1_Web123","MaxResults":60}),
            "cognito-idp list-user-pools" => json!({"MaxResults":60}),
            "autoscaling describe-lifecycle-hooks"
            | "autoscaling describe-warm-pool"
            | "autoscaling describe-scaling-activities"
            | "autoscaling describe-instance-refreshes" => json!({"AutoScalingGroupName":"web"}),
            "ec2 describe-volume-status" => json!({"VolumeIds":["vol-0123456789abcdef0"]}),
            "ec2 describe-images" => json!({"Owners":["self"]}),
            "ec2 describe-image-attribute" => json!({"ImageId":"ami-0123456789abcdef0","Attribute":"launchPermission"}),
            "ec2 describe-snapshots" => json!({"OwnerIds":["self"]}),
            "ec2 describe-snapshot-attribute" => json!({"SnapshotId":"snap-0123456789abcdef0","Attribute":"createVolumePermission"}),
            "codepipeline get-pipeline" | "codepipeline get-pipeline-state" => json!({"name":"web"}),
            "codebuild batch-get-projects" => json!({"names":["web-build"]}),
            "wafv2 list-web-acls" => json!({"Scope":"REGIONAL"}),
            "wafv2 get-web-acl" => json!({"Name":"api-acl","Scope":"REGIONAL","Id":"a1b2c3d4-5678-90ab-cdef-EXAMPLE11111"}),
            "wafv2 list-resources-for-web-acl" => json!({"WebACLArn":"arn:aws:wafv2:us-east-1:123456789012:regional/webacl/api-acl/a1b2c3d4-5678-90ab-cdef-EXAMPLE11111","ResourceType":"APPLICATION_LOAD_BALANCER"}),
            "wafv2 get-logging-configuration" => json!({"ResourceArn":"arn:aws:wafv2:us-east-1:123456789012:regional/webacl/api-acl/a1b2c3d4-5678-90ab-cdef-EXAMPLE11111"}),
            "wafv2 list-tags-for-resource" => json!({"ResourceARN":"arn:aws:wafv2:us-east-1:123456789012:regional/webacl/api-acl/a1b2c3d4-5678-90ab-cdef-EXAMPLE11111"}),
            "cloudfront list-distributions-by-web-acl-id" => json!({"WebACLId":"arn:aws:wafv2:us-east-1:123456789012:global/webacl/site-acl/a1b2c3d4-5678-90ab-cdef-EXAMPLE22222"}),
            "firehose describe-delivery-stream" | "firehose list-tags-for-delivery-stream" => json!({"DeliveryStreamName":"orders-to-s3"}),
            "opensearch describe-domain"
            | "opensearch list-packages-for-domain"
            | "opensearch list-vpc-endpoints-for-domain" => json!({"DomainName":"logs"}),
            "athena get-work-group" | "athena list-query-executions" | "athena list-named-queries" => json!({"WorkGroup":"primary"}),
            "glue get-job" | "glue get-job-runs" => json!({"JobName":"nightly-etl"}),
            "redshift describe-logging-status" | "redshift describe-cluster-snapshots" => json!({"ClusterIdentifier":"warehouse"}),
            "redshift describe-data-shares-for-producer" => json!({"ProducerArn":"arn:aws:redshift:us-east-1:123456789012:namespace:ns-1"}),
            "sesv2 get-email-identity" => json!({"EmailIdentity":"example.com"}),
            "sesv2 get-configuration-set-event-destinations" => json!({"ConfigurationSetName":"default"}),
            "sagemaker describe-endpoint" => json!({"EndpointName":"churn"}),
            "sagemaker describe-cluster" | "sagemaker list-cluster-nodes" => json!({"ClusterName":"train"}),
            "deploy list-application-revisions" => json!({"applicationName":"web","sortBy":"lastUsedTime","sortOrder":"descending"}),
            "deploy get-application" => json!({"applicationName":"web"}),
            "deploy list-deployment-groups" | "deploy list-deployments" => json!({"applicationName":"web"}),
            "deploy list-tags-for-resource" => json!({"ResourceArn":"arn:aws:codedeploy:us-east-1:123456789012:application:web"}),
            "codeartifact describe-repository" => json!({"domain":"acme","repository":"web"}),
            "codeartifact list-packages" => json!({"domain":"acme","domainOwner":"123456789012","repository":"web"}),
            "codeartifact list-tags-for-resource" => json!({"resourceArn":"arn:aws:codeartifact:us-east-1:123456789012:repository/acme/web"}),
            "codeconnections get-connection" => json!({"ConnectionArn":"arn:aws:codeconnections:us-east-1:123456789012:connection/aaaa-1111"}),
            "codeconnections list-tags-for-resource" => json!({"ResourceArn":"arn:aws:codeconnections:us-east-1:123456789012:connection/aaaa-1111"}),
            "codecommit get-repository-triggers" | "codecommit list-associated-approval-rule-templates-for-repository" => json!({"repositoryName":"web"}),
            "batch describe-job-queues" => json!({"jobQueues":["work"]}),
            "batch describe-compute-environments" => json!({"computeEnvironments":["arn:aws:batch:us-east-1:123456789012:compute-environment/spot"]}),
            "batch list-jobs" => json!({"jobQueue":"work","jobStatus":"RUNNING"}),
            "batch describe-jobs" => json!({"jobs":["1a2b3c4d-5e6f-7a8b-9c0d-1e2f3a4b5c6d"]}),
            "codecommit get-repository" => json!({"repositoryName":"web"}),
            "guardduty list-findings" => json!({"DetectorId":"d1","FindingCriteria":{"Criterion":{"service.archived":{"Equals":["false"]}}},"SortCriteria":{"AttributeName":"updatedAt","OrderBy":"DESC"}}),
            "guardduty get-findings" => json!({"DetectorId":"d1","FindingIds":["f1"]}),
            "securityhub get-findings" => json!({"Filters":{"RecordState":[{"Value":"ACTIVE","Comparison":"EQUALS"}],"WorkflowStatus":[{"Value":"NEW","Comparison":"EQUALS"},{"Value":"NOTIFIED","Comparison":"EQUALS"}]},"SortCriteria":[{"Field":"UpdatedAt","SortOrder":"desc"}],"MaxResults":100}),
            "ssm describe-instance-associations-status" => json!({"InstanceId":"i-0123456789abcdef0"}),
            "ssm describe-instance-patch-states" => json!({"InstanceIds":["i-0123456789abcdef0"]}),
            "ssm list-command-invocations" => json!({"InstanceId":"i-0123456789abcdef0","MaxResults":25}),
            "ssm list-tags-for-resource" => json!({"ResourceType":"ManagedInstance","ResourceId":"mi-0123456789abcdef0"}),
            "codecommit list-branches" => json!({"repositoryName":"web"}),
            "codecommit list-pull-requests" => json!({"repositoryName":"web","pullRequestStatus":"OPEN"}),
            "codecommit list-tags-for-resource" => json!({"resourceArn":"arn:aws:codecommit:us-east-1:123456789012:web"}),
            "emr describe-cluster" | "emr list-instance-fleets" | "emr list-steps" => json!({"ClusterId":"j-2AXXXXXXGAPLF"}),
            "apprunner list-operations" | "apprunner describe-custom-domains" => json!({"ServiceArn":"arn:aws:apprunner:us-east-1:123456789012:service/web/abc123"}),
            "apprunner list-tags-for-resource" => json!({"ResourceArn":"arn:aws:apprunner:us-east-1:123456789012:service/web/abc123"}),
            "appsync list-data-sources" | "appsync list-functions" => json!({"apiId":"abc123"}),
            // An API ID is 26 characters; the ARN has a 70-character minimum.
            "appsync list-tags-for-resource" => json!({"resourceArn":"arn:aws:appsync:us-east-1:123456789012:apis/abcdefghijklmnopqrstuvwxyz"}),
            "kafka describe-cluster-v2" | "kafka list-nodes" | "kafka get-bootstrap-brokers" | "kafka list-cluster-operations-v2" => json!({"ClusterArn":"arn:aws:kafka:us-east-1:123456789012:cluster/web/abc-1"}),
            "kafka list-tags-for-resource" => json!({"ResourceArn":"arn:aws:kafka:us-east-1:123456789012:cluster/web/abc-1"}),
            "mq describe-broker" | "mq list-users" => json!({"BrokerId":"b-1234a5b6-78cd-901e-2fgh-3i45j6k178l9"}),
            "mq list-configuration-revisions" => json!({"ConfigurationId":"c-1234a5b6-78cd-901e-2fgh-3i45j6k178l9"}),
            "mq list-tags" => json!({"ResourceArn":"arn:aws:mq:us-east-1:123456789012:broker:web:b-1234a5b6-78cd-901e-2fgh-3i45j6k178l9"}),
            "organizations list-policies-for-target" => json!({"TargetId":"111111111111","Filter":"SERVICE_CONTROL_POLICY"}),
            "organizations list-tags-for-resource" => json!({"ResourceId":"111111111111"}),
            "sagemaker describe-endpoint-config" => json!({"EndpointConfigName":"churn-config"}),
            "sagemaker list-tags" => json!({"ResourceArn":"arn:aws:sagemaker:us-east-1:123456789012:endpoint/churn"}),
            "sesv2 list-tags-for-resource" => json!({"ResourceArn":"arn:aws:ses:us-east-1:123456789012:identity/example.com"}),
            "glue get-triggers" => json!({"DependentJobName":"nightly-etl"}),
            "glue get-tags" => json!({"ResourceArn":"arn:aws:glue:us-east-1:123456789012:job/nightly-etl"}),
            "athena batch-get-query-execution" => json!({"QueryExecutionIds":["a1b2c3d4-5678-90ab-cdef-EXAMPLE11111"]}),
            "athena list-tags-for-resource" => json!({"ResourceARN":"arn:aws:athena:us-east-1:123456789012:workgroup/primary"}),
            "opensearch describe-domains" => json!({"DomainNames":["logs"]}),
            "opensearch list-tags" => json!({"ARN":"arn:aws:es:us-east-1:123456789012:domain/logs"}),
            "codebuild list-builds-for-project" | "codebuild list-build-batches-for-project" => json!({"projectName":"web-build","sortOrder":"DESCENDING"}),
            "codebuild batch-get-builds" => json!({"ids":["web-build:1a2b3c4d-5e6f-7a8b-9c0d-1e2f3a4b5c6d"]}),
            "codebuild batch-get-reports" => json!({"reportArns":["arn:aws:codebuild:us-east-1:123456789012:report/web-tests:1a2b3c4d-5e6f-7a8b-9c0d-1e2f3a4b5c6d"]}),
            "codepipeline list-pipeline-executions" => json!({"pipelineName":"web","maxResults":25}),
            "codepipeline get-pipeline-execution" => json!({"pipelineName":"web","pipelineExecutionId":"a1b2c3d4-5678-90ab-cdef-EXAMPLE11111"}),
            "codepipeline list-action-executions" => json!({"pipelineName":"web","filter":{"pipelineExecutionId":"a1b2c3d4-5678-90ab-cdef-EXAMPLE11111"}}),
            "codepipeline list-tags-for-resource" => json!({"resourceArn":"arn:aws:codepipeline:us-east-1:123456789012:web"}),
            "kinesis describe-stream-summary" | "kinesis list-shards" | "kinesis list-stream-consumers" => json!({"StreamARN":"arn:aws:kinesis:us-east-1:123456789012:stream/orders"}),
            "kinesis list-tags-for-resource" | "kinesis get-resource-policy" => json!({"ResourceARN":"arn:aws:kinesis:us-east-1:123456789012:stream/orders"}),
            "cognito-idp describe-user-pool" | "cognito-idp list-user-pool-clients" | "cognito-idp list-groups" | "cognito-idp list-identity-providers" | "cognito-idp get-user-pool-mfa-config" => json!({"UserPoolId":"us-east-1_Web123"}),
            "elasticache describe-cache-clusters" => json!({"CacheClusterId":"sessions","ShowCacheNodeInfo":true}),
            "elasticache describe-cache-subnet-groups" => json!({"CacheSubnetGroupName":"private"}),
            "elasticache describe-snapshots" => json!({"ReplicationGroupId":"web"}),
            "elasticache describe-update-actions" => json!({"ReplicationGroupIds":["web"]}),
            "elasticache list-tags-for-resource" => json!({"ResourceName":"arn:aws:elasticache:us-east-1:123456789012:replicationgroup:web"}),
            "cloudfront list-tags-for-resource" => json!({"Resource":"arn:aws:cloudfront::123456789012:distribution/EDFDVBD632BHDS5"}),
            "configservice get-resource-config-history" => json!({"resourceType":"AWS::CloudFormation::Stack","resourceId":"arn:aws:cloudformation:us-east-1:123456789012:stack/web/0a1b2c3d-4e5f-6789-abcd-ef0123456789","earlierTime":"2026-09-20T01:05:00Z"}),
            "cloudtrail lookup-events" => json!({"LookupAttributes":[{"AttributeKey":"ResourceName","AttributeValue":"i-0123456789abcdef0"}]}),
            _ => json!({}),
        };
        Target::View { operation, input, region:None, scope:None }
    }).collect()
}
