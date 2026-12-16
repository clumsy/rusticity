use super::{Resource, ResourceKind};
use crate::config::AwsConfig;
use crate::sns::SnsTopic;
use anyhow::Result;

// Per-source bound limits cache size and control-plane reads. UI reports partial results.
const INVENTORY_LIMIT: usize = 2000;

pub(super) async fn fetch(config: &AwsConfig, kind: ResourceKind) -> Result<(Vec<Resource>, bool)> {
    let mut rows = Vec::new();
    let region = config.region.as_str();
    // SDK item streams handle page tokens, including duplicate-token protection.
    macro_rules! collect {
        ($request:expr, $item:ident, $row:expr) => {{
            let mut stream = $request.into_paginator().items().send();
            while let Some(item) = stream.next().await {
                let $item = item?;
                rows.push($row);
                if rows.len() >= INVENTORY_LIMIT {
                    return Ok((rows, true));
                }
            }
        }};
    }
    match kind {
        ResourceKind::Vpc => collect!(
            config.ec2_client().describe_vpcs(),
            vpc,
            Resource::new(
                kind,
                vpc.vpc_id().unwrap_or_default(),
                vpc.tags()
                    .iter()
                    .find(|tag| tag.key() == Some("Name"))
                    .and_then(|tag| tag.value())
                    .unwrap_or_default(),
                region
            )
        ),
        ResourceKind::Table => collect!(
            config.dynamodb_client().list_tables(),
            table,
            Resource::new(kind, table.clone(), table, region)
        ),
        // Paginated, so each bucket comes with its Region; empty when the
        // API leaves it out, never a Region the bucket may not be in.
        ResourceKind::Bucket => collect!(
            config
                .s3_client()
                .list_buckets()
                .max_buckets(crate::s3::MAX_BUCKETS),
            bucket,
            Resource::new(
                kind,
                bucket.name().unwrap_or_default(),
                bucket.name().unwrap_or_default(),
                bucket.bucket_region().unwrap_or_default()
            )
        ),
        ResourceKind::Queue => collect!(
            config.sqs_client().list_queues().max_results(1000),
            url,
            Resource::new(
                kind,
                url.rsplit('/').next().unwrap_or_default(),
                &url,
                region
            )
        ),
        ResourceKind::Topic => collect!(config.sns_client().list_topics(), topic, {
            let topic = SnsTopic::from_arn(topic.topic_arn().unwrap_or_default())?;
            Resource {
                kind,
                id: topic.name.clone(),
                name: topic.name,
                region: topic.arn.split(':').nth(3).unwrap_or(region).into(),
                arn: topic.arn,
            }
        }),
        ResourceKind::StateMachine => {
            // Full ARN is the row id (so it opens exactly this machine); the
            // display name is the ARN's trailing `stateMachine:<name>` segment.
            // Request the max page size and stop at the bounded cache cap,
            // before fetching a further page.
            let mut pages = config
                .sfn_client()
                .list_state_machines()
                .max_results(1000)
                .into_paginator()
                .send();
            while let Some(page) = pages.next().await {
                let page = page?;
                for machine in page.state_machines() {
                    let arn = machine.state_machine_arn();
                    if arn.is_empty() {
                        anyhow::bail!("ListStateMachines returned a state machine without an ARN");
                    }
                    let (arn_region, arn_account, arn_name) =
                        crate::stepfunctions::parse_state_machine_arn(arn)?;
                    crate::stepfunctions::validate_scope(config, arn_region, arn_account)?;
                    let name = machine.name();
                    if name != arn_name {
                        anyhow::bail!(
                            "ListStateMachines returned a name inconsistent with its ARN"
                        );
                    }
                    if name.is_empty() {
                        anyhow::bail!("ListStateMachines returned a state machine without a name");
                    }
                    rows.push(Resource {
                        kind,
                        id: arn.into(),
                        name: name.into(),
                        arn: arn.into(),
                        region: arn.split(':').nth(3).unwrap_or(region).into(),
                    });
                    if rows.len() >= INVENTORY_LIMIT {
                        return Ok((rows, true));
                    }
                }
            }
        }
        ResourceKind::Secret => {
            // This SDK exposes a page paginator, not an item paginator. Stop
            // reading as soon as the finder's bounded cache is full.
            let mut pages = config
                .secretsmanager_client()
                .list_secrets()
                .max_results(100)
                .into_paginator()
                .send();
            while let Some(page) = pages.next().await {
                let page = page?;
                for secret in page.secret_list() {
                    let arn = secret.arn().filter(|arn| !arn.is_empty()).ok_or_else(|| {
                        anyhow::anyhow!("ListSecrets returned a secret without an ARN")
                    })?;
                    crate::secretsmanager::validate_secret_arn(arn)?;
                    let name = secret
                        .name()
                        .filter(|name| !name.is_empty())
                        .ok_or_else(|| {
                            anyhow::anyhow!("ListSecrets returned a secret without a name")
                        })?;
                    rows.push(Resource {
                        kind,
                        id: arn.into(),
                        name: name.into(),
                        arn: arn.into(),
                        region: arn.split(':').nth(3).unwrap_or(region).into(),
                    });
                    if rows.len() >= INVENTORY_LIMIT {
                        return Ok((rows, true));
                    }
                }
            }
        }
        ResourceKind::Database => collect!(
            config.rds_client().describe_db_instances(),
            db,
            Resource::new(
                kind,
                db.db_instance_identifier().unwrap_or_default(),
                db.db_instance_identifier().unwrap_or_default(),
                region
            )
        ),
        ResourceKind::Function => collect!(
            config.lambda_client().list_functions(),
            function,
            Resource::new(
                kind,
                function.function_name().unwrap_or_default(),
                function.function_name().unwrap_or_default(),
                region
            )
        ),
        ResourceKind::Stack => collect!(
            config.cloudformation_client().describe_stacks(),
            stack,
            Resource::new(
                kind,
                stack.stack_name().unwrap_or_default(),
                stack.stack_name().unwrap_or_default(),
                region
            )
        ),
        ResourceKind::LogGroup => collect!(
            config.cloudwatch_logs_client().describe_log_groups(),
            group,
            Resource::new(
                kind,
                group.log_group_name().unwrap_or_default(),
                group.log_group_name().unwrap_or_default(),
                region
            )
        ),
        ResourceKind::User => collect!(
            config.iam_client().list_users(),
            user,
            Resource::new(kind, user.user_name(), user.user_name(), "global")
        ),
        ResourceKind::Role => collect!(
            config.iam_client().list_roles(),
            role,
            Resource::new(kind, role.role_name(), role.role_name(), "global")
        ),
        ResourceKind::Group => collect!(
            config.iam_client().list_groups(),
            group,
            Resource::new(kind, group.group_name(), group.group_name(), "global")
        ),
        ResourceKind::Repository => collect!(
            config.ecr_client().describe_repositories(),
            repo,
            Resource::new(
                kind,
                repo.repository_name().unwrap_or_default(),
                repo.repository_name().unwrap_or_default(),
                region
            )
        ),
        ResourceKind::PublicRepository => collect!(
            config.ecr_public_client().describe_repositories(),
            repo,
            Resource::new(
                kind,
                repo.repository_name().unwrap_or_default(),
                repo.repository_name().unwrap_or_default(),
                "us-east-1"
            )
        ),
        ResourceKind::Efs => collect!(
            config.efs_client().describe_file_systems(),
            fs,
            Resource::new(
                kind,
                fs.file_system_id(),
                fs.name().unwrap_or(fs.file_system_id()),
                region
            )
        ),
        ResourceKind::Fsx => {
            let mut pages = config
                .fsx_client()
                .describe_file_systems()
                .into_paginator()
                .send();
            while let Some(page) = pages.next().await {
                for fs in page?.file_systems() {
                    rows.push(Resource::new(
                        kind,
                        fs.file_system_id().unwrap_or_default(),
                        fs.tags()
                            .iter()
                            .find(|t| t.key() == Some("Name"))
                            .and_then(|t| t.value())
                            .unwrap_or_default(),
                        region,
                    ));
                    if rows.len() >= INVENTORY_LIMIT {
                        return Ok((rows, true));
                    }
                }
            }
        }
        ResourceKind::Key => {
            collect!(
                config.kms_client().list_keys(),
                key,
                Resource::new(
                    kind,
                    key.key_id().unwrap_or_default(),
                    key.key_id().unwrap_or_default(),
                    region
                )
            );
            let mut aliases = config
                .kms_client()
                .list_aliases()
                .into_paginator()
                .items()
                .send();
            let mut count = 0;
            while let Some(alias) = aliases.next().await {
                let alias = alias?;
                if let Some(row) = rows
                    .iter_mut()
                    .find(|r| Some(r.id.as_str()) == alias.target_key_id())
                {
                    row.name.push(' ');
                    row.name.push_str(alias.alias_name().unwrap_or_default());
                }
                count += 1;
                if count >= INVENTORY_LIMIT {
                    return Ok((rows, true));
                }
            }
        }
        ResourceKind::Instance => {
            let mut pages = config
                .ec2_client()
                .describe_instances()
                .into_paginator()
                .send();
            while let Some(page) = pages.next().await {
                for instance in page?.reservations().iter().flat_map(|r| r.instances()) {
                    let name = instance
                        .tags()
                        .iter()
                        .find(|t| t.key() == Some("Name"))
                        .and_then(|t| t.value())
                        .unwrap_or_default();
                    rows.push(Resource::new(
                        kind,
                        instance.instance_id().unwrap_or_default(),
                        name,
                        region,
                    ));
                    if rows.len() >= INVENTORY_LIMIT {
                        return Ok((rows, true));
                    }
                }
            }
        }
        ResourceKind::Alarm => {
            use aws_sdk_cloudwatch::types::AlarmType;
            let mut pages = config
                .cloudwatch_client()
                .describe_alarms()
                .alarm_types(AlarmType::MetricAlarm)
                .alarm_types(AlarmType::CompositeAlarm)
                .into_paginator()
                .send();
            while let Some(page) = pages.next().await {
                let page = page?;
                for name in page
                    .metric_alarms()
                    .iter()
                    .filter_map(|a| a.alarm_name())
                    .chain(
                        page.composite_alarms()
                            .iter()
                            .filter_map(|a| a.alarm_name()),
                    )
                {
                    rows.push(Resource::new(kind, name, name, region));
                    if rows.len() >= INVENTORY_LIMIT {
                        return Ok((rows, true));
                    }
                }
            }
        }
        ResourceKind::Api => {
            collect!(
                config.apigateway_client().get_rest_apis(),
                api,
                Resource::new(
                    kind,
                    api.id().unwrap_or_default(),
                    api.name().unwrap_or_default(),
                    region
                )
            );
            // API Gateway v2 has no generated paginator.
            let mut token = None;
            loop {
                let page = config
                    .apigatewayv2_client()
                    .get_apis()
                    .set_next_token(token.clone())
                    .send()
                    .await?;
                for api in page.items() {
                    rows.push(Resource::new(
                        kind,
                        api.api_id().unwrap_or_default(),
                        api.name().unwrap_or_default(),
                        region,
                    ));
                    if rows.len() >= INVENTORY_LIMIT {
                        return Ok((rows, true));
                    }
                }
                let next = page.next_token().map(str::to_owned);
                if next.is_none() {
                    break;
                }
                if next == token {
                    return Ok((rows, true));
                }
                token = next;
            }
        }
        ResourceKind::Reference
        | ResourceKind::Subnet
        | ResourceKind::SecurityGroup
        | ResourceKind::RouteTable
        | ResourceKind::InternetGateway
        | ResourceKind::VpcEndpoint
        | ResourceKind::ElasticIp
        | ResourceKind::NatGateway
        | ResourceKind::NetworkAcl
        | ResourceKind::TransitGateway
        | ResourceKind::EksCluster
        | ResourceKind::EcsCluster
        | ResourceKind::HostedZone
        | ResourceKind::Parameter
        | ResourceKind::Certificate
        | ResourceKind::LoadBalancer
        | ResourceKind::Distribution
        | ResourceKind::TargetGroup
        | ResourceKind::AutoScalingGroup
        | ResourceKind::Cache
        | ResourceKind::UserPool
        | ResourceKind::DataStream
        | ResourceKind::Pipeline
        | ResourceKind::CodeCommitRepository
        | ResourceKind::IamPolicy
        | ResourceKind::GuardDutyFinding
        | ResourceKind::SecurityHubFinding
        | ResourceKind::CodeConnection
        | ResourceKind::BatchJobQueue
        | ResourceKind::BatchJob
        | ResourceKind::CodeArtifactRepository
        | ResourceKind::CodeDeployApplication
        | ResourceKind::MskCluster
        | ResourceKind::EcsTaskDefinition
        | ResourceKind::AppSyncApi
        | ResourceKind::LambdaLayer
        | ResourceKind::AppRunnerService
        | ResourceKind::CloudWatchDashboard
        | ResourceKind::MqBroker
        | ResourceKind::RdsSnapshot
        | ResourceKind::EmrCluster
        | ResourceKind::ManagedNode
        | ResourceKind::Volume
        | ResourceKind::Image
        | ResourceKind::Snapshot
        | ResourceKind::BuildProject
        | ResourceKind::DeliveryStream
        | ResourceKind::WebAcl
        | ResourceKind::OpenSearchDomain
        | ResourceKind::Workgroup
        | ResourceKind::GlueJob
        | ResourceKind::RedshiftCluster
        | ResourceKind::SesIdentity
        | ResourceKind::SageMakerEndpoint
        | ResourceKind::HyperPodCluster
        | ResourceKind::Execution => {
            // Not inventory-search kinds (outside `ALL`) — no rows.
        }
    }
    rows.retain(|r| !r.id.is_empty());
    Ok((rows, false))
}
