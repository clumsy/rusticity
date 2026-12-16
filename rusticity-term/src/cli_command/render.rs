//! Pure command formatting. No process execution, AWS calls, or credential reads.
use rusticity_core::finder::{Resource, ResourceKind};
use rusticity_core::waf::scope_of;
use serde_json::{json, Value};

#[derive(Debug)]
pub(super) enum Target {
    /// A fixed read-only API for the current collection, never a selected row.
    View {
        operation: &'static str,
        input: Value,
        region: Option<String>,
        scope: Option<Resource>,
    },
    Resource(Resource),
    TopicSubscriptions(Resource),
    EcrImage {
        repository: String,
        digest: String,
    },
    S3Object {
        bucket: String,
        key: String,
        region: String,
    },
    Api {
        id: String,
        protocol: String,
    },
}
#[derive(Clone, Copy)]
pub(super) struct Context<'a> {
    pub profile: &'a str,
    pub region: &'a str,
    pub account_id: &'a str,
}

pub(super) fn command(target: &Target, context: Context<'_>) -> Result<String, String> {
    invocation(target, context).map(|invocation| invocation.display)
}

pub(super) fn invocation(
    target: &Target,
    context: Context<'_>,
) -> Result<super::Invocation, String> {
    validate("Profile", context.profile, false)?;
    validate("Region", context.region, false)?;
    validate("Account", context.account_id, false)?;
    let (operation, input, region) = match target {
        Target::View {
            operation,
            input,
            region,
            scope,
        } => {
            if !VIEW_OPERATIONS.contains(operation) {
                return Err("This view has no allowlisted read-only CLI operation".into());
            }
            if !input.is_object() {
                return Err("View command input must be a JSON object".into());
            }
            validate_json(input)?;
            if let Some(parent) = scope {
                resource_command(parent, context)?;
            }
            // IAM, Route 53 and CloudFront are global: their calls name no
            // Region.
            let selected_region = if ["iam ", "route53 ", "cloudfront "]
                .iter()
                .any(|service| operation.starts_with(service))
            {
                None
            } else if operation.starts_with("ecr-public ") {
                Some("us-east-1".into())
            } else {
                Some(regional(region.as_deref().unwrap_or(context.region))?)
            };
            for key in [
                "stateMachineArn",
                "TopicArn",
                "ResourceArn",
                "resourceArn",
                "resourceARN",
                "KeyId",
                "StackName",
                "FunctionName",
                "ResourceARN",
                "SourceArn",
                "EventSourceArn",
            ] {
                if let Some(value) = input.get(key).and_then(Value::as_str) {
                    validate(key, value, true)?;
                    if value.starts_with("arn:") {
                        validate_parent_arn(value, context, selected_region.as_deref())?;
                    }
                }
            }
            (*operation, input.clone(), selected_region)
        }
        Target::Resource(resource) => resource_command(resource, context)?,
        Target::TopicSubscriptions(resource) => {
            if resource.kind != ResourceKind::Topic {
                return Err("Expected an SNS topic".into());
            }
            let (_, input, region) = resource_command(resource, context)?;
            ("sns list-subscriptions-by-topic", input, region)
        }
        Target::EcrImage { repository, digest } => {
            validate("Repository", repository, true)?;
            validate("Image digest", digest, true)?;
            (
                "ecr describe-images",
                json!({"repositoryName":repository,"imageIds":[{"imageDigest":digest}]}),
                Some(regional(context.region)?),
            )
        }
        Target::S3Object {
            bucket,
            key,
            region,
        } => {
            validate("Bucket", bucket, true)?;
            validate("Object key", key, true)?;
            let region = if region.is_empty() || region == "global" {
                context.region
            } else {
                region
            };
            (
                "s3api head-object",
                json!({"Bucket":bucket,"Key":key}),
                Some(regional(region)?),
            )
        }
        Target::Api { id, protocol } => {
            validate("API ID", id, true)?;
            let (op, input) = match protocol.to_ascii_uppercase().as_str() {
                "REST" => ("apigateway get-rest-api", json!({"restApiId":id})),
                "HTTP" | "WEBSOCKET" => ("apigatewayv2 get-api", json!({"ApiId":id})),
                _ => {
                    return Err(
                        "API protocol is unknown; select a REST, HTTP or WebSocket API".into(),
                    )
                }
            };
            (op, input, Some(regional(context.region)?))
        }
    };
    // All resource parameters travel INSIDE JSON. AWS CLI parameter-file and
    // shorthand expansion therefore cannot reinterpret a literal object key or
    // identifier beginning with file://, fileb://, [, a dash, or a comma.
    // This global option MUST be a separate argv pair: CLI v2's required-
    // argument parser does not recognize --cli-input-json=... as supplying
    // the operation's required parameters.
    let mut args: Vec<String> = operation.split_whitespace().map(str::to_owned).collect();
    let mut text = match flag_only(operation, &input)? {
        // One checked flag, written as one argv entry.
        Some(flag) => {
            args.push(flag.clone());
            format!("aws {operation} {flag}")
        }
        None => {
            args.extend(["--cli-input-json".into(), input.to_string()]);
            format!(
                "aws {operation} --cli-input-json {}",
                shell_quote(&input.to_string())
            )
        }
    };
    if let Some(region) = region {
        text.push_str(&format!(" --region={}", shell_quote(&region)));
        args.push(format!("--region={region}"));
    }
    if !context.profile.is_empty() {
        text.push_str(&format!(" --profile={}", shell_quote(context.profile)));
        args.push(format!("--profile={}", context.profile));
    }
    Ok(super::Invocation {
        args,
        display: text,
    })
}

/// The flag of an operation the AWS CLI writes by hand, which takes its
/// argument as a flag and not as `--cli-input-json`: `emr describe-cluster`
/// takes `--cluster-id`. Its value is checked to be a cluster ID (`j-` then
/// letters and digits), so nothing in it can read as a flag, a file or
/// shorthand. None for every other operation.
fn flag_only(operation: &str, input: &Value) -> Result<Option<String>, String> {
    if operation != "emr describe-cluster" {
        return Ok(None);
    }
    let id = input["ClusterId"].as_str().unwrap_or_default();
    let valid = id
        .strip_prefix("j-")
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric()));
    if !valid {
        return Err("An EMR cluster ID is `j-` then letters and digits".into());
    }
    Ok(Some(format!("--cluster-id={id}")))
}

// Only these fixed collection reads may pass the view-command boundary.
const VIEW_OPERATIONS: &[&str] = &[
    "sqs list-queues",
    "sqs list-queue-tags",
    "sqs list-message-move-tasks",
    "lambda list-event-source-mappings",
    "stepfunctions list-state-machines",
    "stepfunctions list-executions",
    "stepfunctions describe-state-machine",
    "stepfunctions list-state-machine-aliases",
    "stepfunctions list-state-machine-versions",
    "stepfunctions list-tags-for-resource",
    "stepfunctions describe-execution",
    "stepfunctions get-execution-history",
    "sns list-topics",
    "sns list-subscriptions-by-topic",
    "sns get-topic-attributes",
    "sns get-data-protection-policy",
    "sns list-tags-for-resource",
    "secretsmanager list-secrets",
    "secretsmanager describe-secret",
    "secretsmanager list-secret-version-ids",
    "cloudwatch list-dashboards",
    "cloudwatch get-dashboard",
    "cloudwatch list-metrics",
    "ssm describe-parameters",
    "ssm describe-instance-information",
    "ssm describe-instance-associations-status",
    "ssm describe-instance-patch-states",
    "ssm list-command-invocations",
    "ssm list-tags-for-resource",
    "autoscaling describe-auto-scaling-groups",
    "autoscaling describe-lifecycle-hooks",
    "autoscaling describe-warm-pool",
    "autoscaling describe-scaling-activities",
    "autoscaling describe-instance-refreshes",
    "elasticache describe-cache-clusters",
    "elasticache describe-replication-groups",
    "elasticache describe-cache-subnet-groups",
    "elasticache describe-snapshots",
    "elasticache describe-update-actions",
    "elasticache list-tags-for-resource",
    "wafv2 list-web-acls",
    "wafv2 get-web-acl",
    "wafv2 list-resources-for-web-acl",
    "wafv2 list-tags-for-resource",
    "wafv2 get-logging-configuration",
    "cloudfront list-distributions-by-web-acl-id",
    "codeartifact list-repositories",
    "codeartifact describe-repository",
    "codeartifact list-packages",
    "codeartifact list-tags-for-resource",
    "codeconnections list-connections",
    "codeconnections get-connection",
    "codeconnections list-tags-for-resource",
    "batch describe-job-queues",
    "batch describe-compute-environments",
    "batch list-jobs",
    "batch describe-jobs",
    "codecommit list-repositories",
    "codecommit get-repository",
    "codecommit list-branches",
    "codecommit list-pull-requests",
    "codecommit get-repository-triggers",
    "codecommit list-associated-approval-rule-templates-for-repository",
    "codecommit list-tags-for-resource",
    "emr list-clusters",
    "emr describe-cluster",
    "emr list-instance-fleets",
    "emr list-steps",
    "apprunner list-services",
    "apprunner list-operations",
    "apprunner describe-custom-domains",
    "apprunner list-tags-for-resource",
    "appsync list-graphql-apis",
    "appsync list-data-sources",
    "appsync list-functions",
    "appsync list-tags-for-resource",
    "kafka list-clusters-v2",
    "kafka describe-cluster-v2",
    "kafka list-nodes",
    "kafka get-bootstrap-brokers",
    "kafka list-cluster-operations-v2",
    "kafka list-tags-for-resource",
    "mq list-brokers",
    "mq describe-broker",
    "mq list-users",
    "mq list-configuration-revisions",
    "mq list-tags",
    "guardduty list-detectors",
    "guardduty list-findings",
    "guardduty get-findings",
    "securityhub get-findings",
    "deploy get-application",
    "deploy list-applications",
    "deploy list-deployment-groups",
    "deploy list-deployments",
    "deploy list-application-revisions",
    "deploy list-tags-for-resource",
    "organizations list-accounts",
    "organizations list-policies-for-target",
    "organizations list-tags-for-resource",
    "sagemaker list-clusters",
    "sagemaker describe-cluster",
    "sagemaker list-cluster-nodes",
    "sagemaker list-endpoints",
    "sagemaker describe-endpoint",
    "sagemaker describe-endpoint-config",
    "sagemaker list-tags",
    "sesv2 list-email-identities",
    "sesv2 get-email-identity",
    "sesv2 list-tags-for-resource",
    "sesv2 get-configuration-set-event-destinations",
    "redshift describe-clusters",
    "redshift describe-logging-status",
    "redshift describe-cluster-snapshots",
    "redshift describe-data-shares-for-producer",
    "glue get-jobs",
    "glue get-job",
    "glue get-job-runs",
    "glue get-triggers",
    "glue get-tags",
    "athena list-work-groups",
    "athena get-work-group",
    "athena list-query-executions",
    "athena list-named-queries",
    "athena batch-get-query-execution",
    "athena list-tags-for-resource",
    "opensearch list-domain-names",
    "opensearch describe-domain",
    "opensearch describe-domains",
    "opensearch list-tags",
    "opensearch list-packages-for-domain",
    "opensearch list-vpc-endpoints-for-domain",
    "firehose list-delivery-streams",
    "firehose describe-delivery-stream",
    "firehose list-tags-for-delivery-stream",
    "codebuild list-projects",
    "codebuild batch-get-projects",
    "codebuild list-builds-for-project",
    "codebuild batch-get-builds",
    "codebuild batch-get-reports",
    "codebuild list-build-batches-for-project",
    "codepipeline list-pipelines",
    "codepipeline get-pipeline",
    "codepipeline get-pipeline-state",
    "codepipeline list-pipeline-executions",
    "codepipeline list-tags-for-resource",
    "codepipeline get-pipeline-execution",
    "codepipeline list-action-executions",
    "kinesis list-streams",
    "kinesis describe-stream-summary",
    "kinesis list-shards",
    "kinesis list-stream-consumers",
    "kinesis get-resource-policy",
    "kinesis list-tags-for-resource",
    "cognito-idp list-user-pools",
    "cognito-idp describe-user-pool",
    "cognito-idp list-user-pool-clients",
    "cognito-idp list-groups",
    "cognito-idp list-identity-providers",
    "cognito-idp list-resource-servers",
    "cognito-idp get-user-pool-mfa-config",
    "cloudfront list-distributions",
    "cloudfront get-distribution",
    "cloudfront list-invalidations",
    "cloudfront list-tags-for-resource",
    "acm list-certificates",
    "acm describe-certificate",
    "acm list-tags-for-certificate",
    "events list-event-buses",
    "events list-rules",
    "events describe-event-bus",
    "events list-archives",
    "events list-replays",
    "events describe-rule",
    "events list-targets-by-rule",
    "events list-tags-for-resource",
    "rds describe-db-instances",
    "rds describe-db-snapshots",
    "rds describe-db-cluster-snapshots",
    "rds list-tags-for-resource",
    "ec2 describe-vpcs",
    "ec2 describe-subnets",
    "resource-explorer-2 search",
    "resource-explorer-2 list-resources",
    "ec2 describe-instances",
    "ec2 describe-instance-status",
    "ec2 describe-security-group-rules",
    "ec2 describe-network-interfaces",
    "ec2 describe-volumes",
    "ec2 describe-volume-status",
    "ec2 describe-images",
    "ec2 describe-image-attribute",
    "ec2 describe-snapshots",
    "ec2 describe-snapshot-attribute",
    "ec2 describe-tags",
    "ec2 describe-security-groups",
    "ec2 describe-route-tables",
    "ec2 describe-network-acls",
    "ec2 describe-internet-gateways",
    "ec2 describe-vpc-endpoints",
    "ec2 describe-transit-gateways",
    "ec2 describe-transit-gateway-attachments",
    "ec2 describe-transit-gateway-route-tables",
    "ec2 describe-addresses",
    "ec2 describe-flow-logs",
    "ec2 get-subnet-cidr-reservations",
    "ec2 describe-vpn-gateways",
    "ec2 describe-security-group-vpc-associations",
    "ec2 describe-vpc-endpoint-connection-notifications",
    "bedrock list-foundation-models",
    "bedrock get-foundation-model",
    "ecs list-clusters",
    "ecs list-services",
    "ecs list-tasks",
    "ecs describe-clusters",
    "ecs list-container-instances",
    "ecs list-tags-for-resource",
    "eks list-clusters",
    "eks list-nodegroups",
    "eks list-fargate-profiles",
    "eks list-addons",
    "eks list-access-entries",
    "eks list-pod-identity-associations",
    "eks list-insights",
    "eks list-updates",
    "eks describe-cluster",
    "route53 list-hosted-zones",
    "route53 list-resource-record-sets",
    "route53 list-tags-for-resource",
    "configservice get-resource-config-history",
    "ec2 describe-nat-gateways",
    "elbv2 describe-load-balancers",
    "elbv2 describe-listeners",
    "elbv2 describe-rules",
    "elbv2 describe-target-groups",
    "elbv2 describe-load-balancer-attributes",
    "elbv2 describe-target-group-attributes",
    "elbv2 describe-target-health",
    "elbv2 describe-tags",
    "kms list-keys",
    "kms list-aliases",
    "kms list-key-rotations",
    "kms get-public-key",
    "kms list-resource-tags",
    "efs describe-file-systems",
    "efs describe-access-points",
    "efs describe-mount-targets",
    "efs list-tags-for-resource",
    "efs describe-lifecycle-configuration",
    "fsx describe-file-systems",
    "fsx describe-backups",
    "fsx describe-data-repository-associations",
    "fsx describe-storage-virtual-machines",
    "fsx describe-volumes",
    "fsx list-tags-for-resource",
    "s3api list-buckets",
    "s3api list-objects-v2",
    "s3api list-object-versions",
    "ecr describe-repositories",
    "ecr-public describe-repositories",
    "ecr describe-images",
    "ecr get-repository-policy",
    "ecr get-lifecycle-policy",
    "ecr list-tags-for-resource",
    "ecr-public describe-images",
    "ecr describe-image-scan-findings",
    "ecr list-image-referrers",
    "ecr describe-image-replication-status",
    "ecr describe-image-signing-status",
    "logs describe-log-groups",
    "logs describe-log-streams",
    "logs describe-metric-filters",
    "logs describe-subscription-filters",
    "logs get-log-events",
    "logs list-tags-for-resource",
    "cloudwatch describe-alarms",
    "cloudwatch describe-alarm-history",
    "cloudwatch list-tags-for-resource",
    "cloudtrail lookup-events",
    "dynamodb list-tables",
    "dynamodb describe-table",
    "dynamodb scan",
    "dynamodb query",
    "dynamodb list-backups",
    "dynamodb list-exports",
    "dynamodb list-tags-of-resource",
    "lambda list-functions",
    "lambda list-versions-by-function",
    "lambda list-aliases",
    "cloudformation describe-stacks",
    "cloudformation describe-stack-resources",
    "cloudformation describe-stack-events",
    "cloudformation list-change-sets",
    "iam list-users",
    "iam list-roles",
    "iam list-groups",
    "iam list-groups-for-user",
    "iam list-user-tags",
    "iam list-role-tags",
    "iam get-group",
    "iam list-policies",
    "iam get-policy",
    "iam get-policy-version",
    "iam list-entities-for-policy",
    "iam list-policy-tags",
    "iam list-policy-versions",
    "lambda list-layers",
    "lambda list-layer-versions",
    "lambda get-layer-version-policy",
    "ecs list-task-definitions",
    "ecs describe-task-definition",
    "apigateway get-resources",
    "apigatewayv2 get-routes",
    "apigateway get-stages",
    "apigateway get-deployments",
    "apigateway get-authorizers",
    "apigateway get-models",
    "apigateway get-gateway-responses",
    "apigatewayv2 get-stages",
    "apigatewayv2 get-deployments",
    "apigatewayv2 get-authorizers",
    "apigatewayv2 get-integrations",
    "apigatewayv2 get-models",
];

fn validate_json(value: &Value) -> Result<(), String> {
    match value {
        Value::String(text) => validate("View parameter", text, false),
        Value::Array(values) => values.iter().try_for_each(validate_json),
        Value::Object(values) => values.iter().try_for_each(|(key, value)| {
            validate("View parameter name", key, false)?;
            validate_json(value)
        }),
        _ => Ok(()),
    }
}

fn validate_parent_arn(
    arn: &str,
    context: Context<'_>,
    region: Option<&str>,
) -> Result<(), String> {
    let parts: Vec<_> = arn.splitn(6, ':').collect();
    if parts.len() != 6 || parts[1].is_empty() || parts[2].is_empty() || parts[5].is_empty() {
        return Err("Parent ARN is malformed".into());
    }
    if !parts[4].is_empty() && !context.account_id.is_empty() && parts[4] != context.account_id {
        return Err("Parent belongs to another account; switch profiles first".into());
    }
    if !parts[3].is_empty() && region.is_some_and(|region| region != parts[3]) {
        return Err("Parent is in another Region; switch regions first".into());
    }
    Ok(())
}

fn resource_command(
    resource: &Resource,
    context: Context<'_>,
) -> Result<(&'static str, Value, Option<String>), String> {
    use ResourceKind::*;
    if resource.kind == Reference {
        return Err("This resource type has no supported read-only CLI command".into());
    }
    if resource.kind == Api {
        return Err(
            "Open this API's service view first so its REST/HTTP/WebSocket protocol is known"
                .into(),
        );
    }
    validate("Resource ID", &resource.id, true)?;
    validate("Resource ARN", &resource.arn, false)?;
    validate("Resource Region", &resource.region, false)?;
    let global = matches!(
        resource.kind,
        User | Role | Group | HostedZone | Distribution
    );
    let mut arn_region = "";
    let mut owner = "";
    if !resource.arn.is_empty() {
        let parts: Vec<_> = resource.arn.splitn(6, ':').collect();
        if parts.len() != 6
            || parts[0] != "arn"
            || parts[1].is_empty()
            || parts[2].is_empty()
            || parts[5].is_empty()
        {
            return Err("Resource ARN is malformed".into());
        }
        owner = parts[4];
        // An AWS managed policy names the account `aws`: it is in every one.
        if resource.kind == IamPolicy && owner == "aws" {
            owner = "";
        }
        arn_region = parts[3];
        if !owner.is_empty() && !context.account_id.is_empty() && owner != context.account_id {
            return Err(
                "Resource belongs to another account; switch profiles before copying its command"
                    .into(),
            );
        }
    }
    let cloudfront_acl =
        resource.kind == WebAcl && scope_of(&resource.arn) == rusticity_core::waf::CLOUDFRONT;
    let region = if global {
        None
    } else if resource.kind == PublicRepository || cloudfront_acl {
        Some("us-east-1".into())
    } else if resource.kind == Bucket {
        Some(regional(
            if resource.region.is_empty() || resource.region == "global" {
                context.region
            } else {
                &resource.region
            },
        )?)
    } else {
        for region in [resource.region.as_str(), arn_region] {
            if !region.is_empty() && !context.region.is_empty() && region != context.region {
                return Err(
                    "Resource is in another Region; switch regions before copying its command"
                        .into(),
                );
            }
        }
        let region = if !resource.region.is_empty() {
            resource.region.as_str()
        } else if !arn_region.is_empty() {
            arn_region
        } else {
            context.region
        };
        Some(regional(region)?)
    };
    let id = resource.id.as_str();
    let arn_or_id = if resource.arn.is_empty() {
        id
    } else {
        &resource.arn
    };
    let (operation, input) = match resource.kind {
        Instance => ("ec2 describe-instances", json!({"InstanceIds":[id]})),
        Vpc => ("ec2 describe-vpcs", json!({"VpcIds":[id]})),
        Subnet => ("ec2 describe-subnets", json!({"SubnetIds":[id]})),
        SecurityGroup => ("ec2 describe-security-groups", json!({"GroupIds":[id]})),
        RouteTable => ("ec2 describe-route-tables", json!({"RouteTableIds":[id]})),
        InternetGateway => (
            "ec2 describe-internet-gateways",
            json!({"InternetGatewayIds":[id]}),
        ),
        VpcEndpoint => ("ec2 describe-vpc-endpoints", json!({"VpcEndpointIds":[id]})),
        ElasticIp => ("ec2 describe-addresses", json!({"AllocationIds":[id]})),
        EksCluster => ("eks describe-cluster", json!({"name":id})),
        EcsCluster => ("ecs describe-clusters", json!({"clusters":[id]})),
        HostedZone => ("route53 get-hosted-zone", json!({"Id":id})),
        Distribution => ("cloudfront get-distribution", json!({"Id":id})),
        AutoScalingGroup => (
            "autoscaling describe-auto-scaling-groups",
            json!({"AutoScalingGroupNames":[id]}),
        ),
        UserPool => ("cognito-idp describe-user-pool", json!({"UserPoolId":id})),
        DeliveryStream => (
            "firehose describe-delivery-stream",
            json!({"DeliveryStreamName":id}),
        ),
        OpenSearchDomain => ("opensearch describe-domain", json!({"DomainName":id})),
        Workgroup => ("athena get-work-group", json!({"WorkGroup":id})),
        GlueJob => ("glue get-job", json!({"JobName":id})),
        RedshiftCluster => (
            "redshift describe-clusters",
            json!({"ClusterIdentifier":id}),
        ),
        SesIdentity => ("sesv2 get-email-identity", json!({"EmailIdentity":id})),
        SageMakerEndpoint => ("sagemaker describe-endpoint", json!({"EndpointName":id})),
        // The ID is the ARN, which SageMaker takes as the name.
        HyperPodCluster => ("sagemaker describe-cluster", json!({"ClusterName":id})),
        WebAcl => (
            "wafv2 get-web-acl",
            json!({"Name":resource.name,"Scope":scope_of(&resource.arn),"Id":id}),
        ),
        BuildProject => ("codebuild batch-get-projects", json!({"names":[id]})),
        Volume => ("ec2 describe-volumes", json!({"VolumeIds":[id]})),
        Image => ("ec2 describe-images", json!({"ImageIds":[id]})),
        Snapshot => ("ec2 describe-snapshots", json!({"SnapshotIds":[id]})),
        Pipeline => ("codepipeline get-pipeline", json!({"name":id})),
        CodeDeployApplication => ("deploy get-application", json!({"applicationName":id})),
        MskCluster => ("kafka describe-cluster-v2", json!({"ClusterArn":id})),
        EcsTaskDefinition => {
            let task_definition = if resource.arn.is_empty() {
                id
            } else {
                resource.arn.as_str()
            };
            (
                "ecs describe-task-definition",
                json!({"taskDefinition":task_definition,"include":["TAGS"]}),
            )
        }
        AppSyncApi => ("appsync get-graphql-api", json!({"apiId":id})),
        LambdaLayer => ("lambda list-layer-versions", json!({"LayerName":id})),
        AppRunnerService => ("apprunner describe-service", json!({"ServiceArn":id})),
        CloudWatchDashboard => ("cloudwatch get-dashboard", json!({"DashboardName":id})),
        MqBroker => ("mq describe-broker", json!({"BrokerId":id})),
        RdsSnapshot => {
            if resource.arn.contains(":cluster-snapshot:") {
                (
                    "rds describe-db-cluster-snapshots",
                    json!({"DBClusterSnapshotIdentifier":id}),
                )
            } else {
                (
                    "rds describe-db-snapshots",
                    json!({"DBSnapshotIdentifier":id}),
                )
            }
        }
        EmrCluster => ("emr describe-cluster", json!({"ClusterId":id})),
        ManagedNode => (
            "ssm describe-instance-information",
            json!({"Filters":[{"Key":"InstanceIds","Values":[id]}]}),
        ),
        // The ID is `domain/name`.
        CodeArtifactRepository => {
            let (domain, name) = id.split_once('/').unwrap_or_default();
            (
                "codeartifact describe-repository",
                json!({"domain":domain,"repository":name}),
            )
        }
        // The ID is the ARN.
        CodeConnection => (
            "codeconnections get-connection",
            json!({"ConnectionArn":id}),
        ),
        CodeCommitRepository => ("codecommit get-repository", json!({"repositoryName":id})),
        BatchJobQueue => ("batch describe-job-queues", json!({"jobQueues":[id]})),
        BatchJob => ("batch describe-jobs", json!({"jobs":[id]})),
        // The ID is the full finding ID, an ARN.
        SecurityHubFinding => (
            "securityhub get-findings",
            json!({"Filters":{"Id":[{"Value":id,"Comparison":"EQUALS"}]},"MaxResults":1}),
        ),
        // The ID is the ARN, which holds the detector and the finding.
        GuardDutyFinding => {
            let Some((detector, finding)) = rusticity_core::guardduty::parse_arn(id) else {
                return Err("A full GuardDuty finding ARN is required".into());
            };
            (
                "guardduty get-findings",
                json!({"DetectorId":detector,"FindingIds":[finding]}),
            )
        }
        DataStream => ("kinesis describe-stream-summary", json!({"StreamName":id})),
        // A cluster ARN names a cluster outside a replication group.
        Cache if resource.arn.contains(":cluster:") => (
            "elasticache describe-cache-clusters",
            json!({"CacheClusterId":id,"ShowCacheNodeInfo":true}),
        ),
        Cache => (
            "elasticache describe-replication-groups",
            json!({"ReplicationGroupId":id}),
        ),
        // The metadata of the one name; never a command that reads a value.
        Parameter => (
            "ssm describe-parameters",
            json!({"ParameterFilters":[{"Key":"Name","Option":"Equals","Values":[id]}]}),
        ),
        NatGateway => ("ec2 describe-nat-gateways", json!({"NatGatewayIds":[id]})),
        NetworkAcl => ("ec2 describe-network-acls", json!({"NetworkAclIds":[id]})),
        TransitGateway => (
            "ec2 describe-transit-gateways",
            json!({"TransitGatewayIds":[id]}),
        ),
        Table => ("dynamodb describe-table", json!({"TableName":id})),
        User => ("iam get-user", json!({"UserName":id})),
        Role => ("iam get-role", json!({"RoleName":id})),
        IamPolicy => ("iam get-policy", json!({"PolicyArn":id})),
        Group => ("iam get-group", json!({"GroupName":id})),
        Repository => ("ecr describe-repositories", json!({"repositoryNames":[id]})),
        PublicRepository => (
            "ecr-public describe-repositories",
            json!({"repositoryNames":[id]}),
        ),
        Efs => ("efs describe-file-systems", json!({"FileSystemId":id})),
        Fsx => ("fsx describe-file-systems", json!({"FileSystemIds":[id]})),
        Stack => (
            "cloudformation describe-stacks",
            json!({"StackName":arn_or_id}),
        ),
        Alarm => (
            "cloudwatch describe-alarms",
            json!({"AlarmNames":[id],"AlarmTypes":["MetricAlarm","CompositeAlarm"]}),
        ),
        LogGroup => (
            "logs describe-log-groups",
            json!({"logGroupIdentifiers":[arn_or_id.strip_suffix(":*").unwrap_or(arn_or_id)]}),
        ),
        Key => ("kms describe-key", json!({"KeyId":arn_or_id})),
        Function => (
            "lambda get-function-configuration",
            json!({"FunctionName":arn_or_id}),
        ),
        Database => (
            "rds describe-db-instances",
            json!({"DBInstanceIdentifier":id}),
        ),
        Bucket => ("s3api get-bucket-location", json!({"Bucket":id})),
        StateMachine => {
            if resource.arn.is_empty()
                || Resource::from_arn(&resource.arn).is_none_or(|r| r.kind != StateMachine)
            {
                return Err("A full Step Functions state machine ARN is required".into());
            }
            (
                "stepfunctions list-executions",
                json!({"stateMachineArn":resource.arn}),
            )
        }
        // The one execution, never a start, a stop or a redrive.
        Execution => {
            if resource.arn.is_empty()
                || Resource::from_arn(&resource.arn).is_none_or(|r| r.kind != Execution)
            {
                return Err("A full Step Functions execution ARN is required".into());
            }
            (
                "stepfunctions describe-execution",
                json!({"executionArn":resource.arn}),
            )
        }
        // The metadata of the one certificate; never its body or key.
        Certificate => {
            if resource.arn.is_empty() {
                return Err("A full ACM certificate ARN is required".into());
            }
            (
                "acm describe-certificate",
                json!({"CertificateArn":resource.arn}),
            )
        }
        // The ID is the ARN, which the ELB API takes.
        TargetGroup => {
            if Resource::from_arn(id).is_none_or(|r| r.kind != TargetGroup) {
                return Err("A full target group ARN is required".into());
            }
            (
                "elbv2 describe-target-groups",
                json!({"TargetGroupArns":[id]}),
            )
        }
        // The ID is the ARN, which the ELB API takes.
        LoadBalancer => {
            if Resource::from_arn(id).is_none_or(|r| r.kind != LoadBalancer) {
                return Err("A full load balancer ARN is required".into());
            }
            (
                "elbv2 describe-load-balancers",
                json!({"LoadBalancerArns":[id]}),
            )
        }
        Secret => {
            if resource.arn.is_empty()
                || Resource::from_arn(&resource.arn).is_none_or(|r| r.kind != Secret)
            {
                return Err(
                    "Secret metadata requires the full Secrets Manager ARN; refresh the inventory"
                        .into(),
                );
            }
            (
                "secretsmanager describe-secret",
                json!({"SecretId":resource.arn}),
            )
        }
        Topic => {
            if resource.arn.is_empty() || rusticity_core::SnsTopic::from_arn(&resource.arn).is_err()
            {
                return Err("SNS topic requires a valid full ARN; refresh its inventory".into());
            }
            ("sns get-topic-attributes", json!({"TopicArn":resource.arn}))
        }
        Queue => {
            let mut input = json!({"QueueName":id});
            if !owner.is_empty() {
                input["QueueOwnerAWSAccountId"] = json!(owner);
            }
            ("sqs get-queue-url", input)
        }
        Api | Reference => unreachable!("unsupported types rejected before dispatch"),
    };
    Ok((operation, input, region))
}
fn regional(region: &str) -> Result<String, String> {
    validate("Region", region, true)?;
    if region == "global" {
        return Err("A regional command needs a concrete AWS Region".into());
    }
    Ok(region.into())
}
fn validate(field: &str, value: &str, required: bool) -> Result<(), String> {
    if required && value.is_empty() {
        return Err(format!(
            "{field} is missing; select a resource or refresh the view"
        ));
    }
    if value.chars().any(char::is_control) {
        return Err(format!(
            "{field} contains a control character; no command copied"
        ));
    }
    Ok(())
}
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests;
