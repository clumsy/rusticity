//! Every list with a pagination control in its filter line pages with Left
//! and Right once that control has focus (`i`, then Tab until it does),
//! exactly as the keymap maps Left to PageUp and Right to PageDown there.
use crate::{
    app::{App, Service},
    keymap::{handle_key, Action, Mode},
    table::TableState,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Three pages at the default page size of 50.
const ROWS: usize = 120;
const PAGE: usize = 50;

fn fill<T: Default>(table: &mut TableState<T>) {
    table.items = (0..ROWS).map(|_| T::default()).collect();
}

pub(crate) type Seed = fn(&mut App);
pub(crate) type Selected = fn(&App) -> usize;

/// Every list in the service picker with a way to fill it with rows.
pub(crate) fn cases() -> Vec<(Service, Seed, Selected)> {
    vec![
        (
            Service::AcmCertificates,
            |a| fill(&mut a.acm_state.list.rows),
            |a| a.acm_state.list.rows.selected,
        ),
        (
            Service::ApiGatewayApis,
            |a| fill(&mut a.apig_state.list.rows),
            |a| a.apig_state.list.rows.selected,
        ),
        (
            Service::EventBridgeEventBuses,
            |a| fill(&mut a.eventbridge_state.buses.rows),
            |a| a.eventbridge_state.buses.rows.selected,
        ),
        (
            Service::CloudWatchLogGroups,
            |a| {
                a.log_groups_state.log_groups.items = (0..ROWS)
                    .map(|i| rusticity_core::LogGroup {
                        name: format!("/group/{i:03}"),
                        creation_time: None,
                        stored_bytes: None,
                        retention_days: None,
                        log_class: None,
                        arn: None,
                        log_group_arn: None,
                        deletion_protection_enabled: None,
                        kms_key_id: None,
                        metric_filter_count: None,
                        ..Default::default()
                    })
                    .collect()
            },
            |a| a.log_groups_state.log_groups.selected,
        ),
        (
            Service::CloudWatchAlarms,
            |a| fill(&mut a.alarms_state.table),
            |a| a.alarms_state.table.selected,
        ),
        (
            Service::CloudTrailEvents,
            |a| fill(&mut a.cloudtrail_state.table),
            |a| a.cloudtrail_state.table.selected,
        ),
        (
            Service::CloudFormationStacks,
            |a| fill(&mut a.cfn_state.table),
            |a| a.cfn_state.table.selected,
        ),
        (
            Service::Ec2Instances,
            |a| fill(&mut a.ec2_state.table),
            |a| a.ec2_state.table.selected,
        ),
        (
            Service::Ec2LoadBalancers,
            |a| fill(&mut a.load_balancers_state.list.rows),
            |a| a.load_balancers_state.list.rows.selected,
        ),
        (
            Service::Ec2TargetGroups,
            |a| fill(&mut a.target_groups_state.list.rows),
            |a| a.target_groups_state.list.rows.selected,
        ),
        (
            Service::EcrRepositories,
            |a| fill(&mut a.ecr_state.repositories),
            |a| a.ecr_state.repositories.selected,
        ),
        (
            Service::IamUsers,
            |a| fill(&mut a.iam_state.users),
            |a| a.iam_state.users.selected,
        ),
        (
            Service::IamRoles,
            |a| fill(&mut a.iam_state.roles),
            |a| a.iam_state.roles.selected,
        ),
        (
            Service::IamUserGroups,
            |a| fill(&mut a.iam_state.groups),
            |a| a.iam_state.groups.selected,
        ),
        (
            Service::KmsKeys,
            |a| {
                fill(&mut a.kms_state.keys);
                // Rows of the tab on screen.
                let manager = match a.kms_state.tab {
                    crate::ui::kms::Tab::AwsManaged => "Aws",
                    crate::ui::kms::Tab::CustomerManaged => "Customer",
                };
                for key in &mut a.kms_state.keys.items {
                    key.key_manager = manager.into();
                }
            },
            |a| a.kms_state.keys.selected,
        ),
        (
            Service::EfsFileSystems,
            |a| fill(&mut a.efs_state.file_systems),
            |a| a.efs_state.file_systems.selected,
        ),
        (
            Service::FsxFileSystems,
            |a| fill(&mut a.fsx_state.file_systems),
            |a| a.fsx_state.file_systems.selected,
        ),
        (
            Service::DynamoDbTables,
            |a| fill(&mut a.dynamodb_state.tables),
            |a| a.dynamodb_state.tables.selected,
        ),
        (
            Service::LambdaFunctions,
            |a| fill(&mut a.lambda_state.table),
            |a| a.lambda_state.table.selected,
        ),
        (
            Service::LambdaApplications,
            |a| fill(&mut a.lambda_application_state.table),
            |a| a.lambda_application_state.table.selected,
        ),
        (
            Service::RdsInstances,
            |a| fill(&mut a.rds_state.instances),
            |a| a.rds_state.instances.selected,
        ),
        (
            Service::ResourceExplorerResources,
            |a| fill(&mut a.resource_explorer_state.list.rows),
            |a| a.resource_explorer_state.list.rows.selected,
        ),
        (
            Service::S3Buckets,
            |a| fill(&mut a.s3_state.buckets),
            // The bucket list moves its own row cursor.
            |a| a.s3_state.selected_row,
        ),
        (
            Service::SecretsManagerSecrets,
            |a| fill(&mut a.secretsmanager_state.secrets),
            |a| a.secretsmanager_state.secrets.selected,
        ),
        (
            Service::StepFunctionsStateMachines,
            |a| fill(&mut a.stepfunctions_state.machines),
            |a| a.stepfunctions_state.machines.selected,
        ),
        (
            Service::SnsTopics,
            |a| fill(&mut a.sns_state.topics),
            |a| a.sns_state.topics.selected,
        ),
        (
            Service::SqsQueues,
            |a| fill(&mut a.sqs_state.queues),
            |a| a.sqs_state.queues.selected,
        ),
        (
            Service::VpcVpcs,
            |a| fill(&mut a.vpc_state.vpcs),
            |a| a.vpc_state.vpcs.selected,
        ),
        (
            Service::VpcSubnets,
            |a| fill(&mut a.subnets_state.list.rows),
            |a| a.subnets_state.list.rows.selected,
        ),
        (
            Service::VpcRouteTables,
            |a| fill(&mut a.route_tables_state.list.rows),
            |a| a.route_tables_state.list.rows.selected,
        ),
        (
            Service::VpcInternetGateways,
            |a| fill(&mut a.internet_gateways_state.list.rows),
            |a| a.internet_gateways_state.list.rows.selected,
        ),
        (
            Service::VpcEndpoints,
            |a| fill(&mut a.vpc_endpoints_state.list.rows),
            |a| a.vpc_endpoints_state.list.rows.selected,
        ),
        (
            Service::VpcTransitGateways,
            |a| fill(&mut a.transit_gateways_state.list.rows),
            |a| a.transit_gateways_state.list.rows.selected,
        ),
        (
            Service::SsmParameters,
            |a| fill(&mut a.ssm_state.list.rows),
            |a| a.ssm_state.list.rows.selected,
        ),
        (
            Service::CloudFrontDistributions,
            |a| fill(&mut a.cloudfront_state.list.rows),
            |a| a.cloudfront_state.list.rows.selected,
        ),
        (
            Service::CodeConnectionsConnections,
            |a| fill(&mut a.codeconnections_state.list.rows),
            |a| a.codeconnections_state.list.rows.selected,
        ),
        (
            Service::CodeArtifactRepositories,
            |a| fill(&mut a.codeartifact_state.list.rows),
            |a| a.codeartifact_state.list.rows.selected,
        ),
        (
            Service::CodeDeployApplications,
            |a| fill(&mut a.codedeploy_state.list.rows),
            |a| a.codedeploy_state.list.rows.selected,
        ),
        (
            Service::CodeCommitRepositories,
            |a| fill(&mut a.codecommit_state.list.rows),
            |a| a.codecommit_state.list.rows.selected,
        ),
        (
            Service::AppSyncApis,
            |a| fill(&mut a.appsync_state.list.rows),
            |a| a.appsync_state.list.rows.selected,
        ),
        (
            Service::MskClusters,
            |a| fill(&mut a.msk_state.list.rows),
            |a| a.msk_state.list.rows.selected,
        ),
        (
            Service::AppRunnerServices,
            |a| fill(&mut a.apprunner_state.list.rows),
            |a| a.apprunner_state.list.rows.selected,
        ),
        (
            Service::MqBrokers,
            |a| fill(&mut a.mq_state.list.rows),
            |a| a.mq_state.list.rows.selected,
        ),
        (
            Service::EmrClusters,
            |a| fill(&mut a.emr_state.list.rows),
            |a| a.emr_state.list.rows.selected,
        ),
        (
            Service::BatchJobQueues,
            |a| fill(&mut a.batch_state.list.rows),
            |a| a.batch_state.list.rows.selected,
        ),
        (
            Service::IamPolicies,
            |a| fill(&mut a.iam_policies_state.list.rows),
            |a| a.iam_policies_state.list.rows.selected,
        ),
        (
            Service::LambdaLayers,
            |a| fill(&mut a.lambda_layers_state.list.rows),
            |a| a.lambda_layers_state.list.rows.selected,
        ),
        (
            Service::EcsTaskDefinitions,
            |a| fill(&mut a.ecs_task_definitions_state.list.rows),
            |a| a.ecs_task_definitions_state.list.rows.selected,
        ),
        (
            Service::GuardDutyFindings,
            |a| fill(&mut a.guardduty_state.list.rows),
            |a| a.guardduty_state.list.rows.selected,
        ),
        (
            Service::SecurityHubFindings,
            |a| fill(&mut a.securityhub_state.list.rows),
            |a| a.securityhub_state.list.rows.selected,
        ),
        (
            Service::SsmManagedNodes,
            |a| fill(&mut a.ssm_nodes_state.list.rows),
            |a| a.ssm_nodes_state.list.rows.selected,
        ),
        (
            Service::CloudWatchDashboards,
            |a| fill(&mut a.cw_dashboards_state.list.rows),
            |a| a.cw_dashboards_state.list.rows.selected,
        ),
        (
            Service::CloudWatchMetrics,
            |a| fill(&mut a.cw_metrics_state.list.rows),
            |a| a.cw_metrics_state.list.rows.selected,
        ),
        (
            Service::OrganizationsAccounts,
            |a| fill(&mut a.organizations_state.list.rows),
            |a| a.organizations_state.list.rows.selected,
        ),
        (
            Service::HyperPodClusters,
            |a| fill(&mut a.hyperpod_state.list.rows),
            |a| a.hyperpod_state.list.rows.selected,
        ),
        (
            Service::SageMakerEndpoints,
            |a| fill(&mut a.sagemaker_state.list.rows),
            |a| a.sagemaker_state.list.rows.selected,
        ),
        (
            Service::SesIdentities,
            |a| fill(&mut a.ses_state.list.rows),
            |a| a.ses_state.list.rows.selected,
        ),
        (
            Service::RedshiftClusters,
            |a| fill(&mut a.redshift_state.list.rows),
            |a| a.redshift_state.list.rows.selected,
        ),
        (
            Service::GlueJobs,
            |a| fill(&mut a.glue_state.list.rows),
            |a| a.glue_state.list.rows.selected,
        ),
        (
            Service::AthenaWorkgroups,
            |a| fill(&mut a.athena_state.list.rows),
            |a| a.athena_state.list.rows.selected,
        ),
        (
            Service::OpenSearchDomains,
            |a| fill(&mut a.opensearch_state.list.rows),
            |a| a.opensearch_state.list.rows.selected,
        ),
        (
            Service::WafWebAcls,
            |a| fill(&mut a.waf_state.list.rows),
            |a| a.waf_state.list.rows.selected,
        ),
        (
            Service::FirehoseStreams,
            |a| fill(&mut a.firehose_state.list.rows),
            |a| a.firehose_state.list.rows.selected,
        ),
        (
            Service::CodeBuildProjects,
            |a| fill(&mut a.codebuild_state.list.rows),
            |a| a.codebuild_state.list.rows.selected,
        ),
        (
            Service::Ec2Volumes,
            |a| fill(&mut a.ebs_state.list.rows),
            |a| a.ebs_state.list.rows.selected,
        ),
        (
            Service::Ec2Images,
            |a| fill(&mut a.ami_state.list.rows),
            |a| a.ami_state.list.rows.selected,
        ),
        (
            Service::Ec2Snapshots,
            |a| fill(&mut a.snapshots_state.list.rows),
            |a| a.snapshots_state.list.rows.selected,
        ),
        (
            Service::RdsSnapshots,
            |a| fill(&mut a.rds_snapshots_state.list.rows),
            |a| a.rds_snapshots_state.list.rows.selected,
        ),
        (
            Service::CodePipelinePipelines,
            |a| fill(&mut a.codepipeline_state.list.rows),
            |a| a.codepipeline_state.list.rows.selected,
        ),
        (
            Service::KinesisDataStreams,
            |a| fill(&mut a.kinesis_state.list.rows),
            |a| a.kinesis_state.list.rows.selected,
        ),
        (
            Service::CognitoUserPools,
            |a| fill(&mut a.cognito_state.list.rows),
            |a| a.cognito_state.list.rows.selected,
        ),
        (
            Service::ElastiCacheCaches,
            |a| fill(&mut a.elasticache_state.list.rows),
            |a| a.elasticache_state.list.rows.selected,
        ),
        (
            Service::Ec2AutoScalingGroups,
            |a| fill(&mut a.autoscaling_state.list.rows),
            |a| a.autoscaling_state.list.rows.selected,
        ),
        (
            Service::VpcElasticIps,
            |a| fill(&mut a.elastic_ips_state.list.rows),
            |a| a.elastic_ips_state.list.rows.selected,
        ),
        (
            Service::BedrockFoundationModels,
            |a| fill(&mut a.bedrock_state.list.rows),
            |a| a.bedrock_state.list.rows.selected,
        ),
        (
            Service::EcsClusters,
            |a| fill(&mut a.ecs_state.list.rows),
            |a| a.ecs_state.list.rows.selected,
        ),
        (
            Service::EksClusters,
            |a| fill(&mut a.eks_state.list.rows),
            |a| a.eks_state.list.rows.selected,
        ),
        (
            Service::Route53HostedZones,
            |a| fill(&mut a.route53_state.list.rows),
            |a| a.route53_state.list.rows.selected,
        ),
        (
            Service::VpcNatGateways,
            |a| fill(&mut a.nat_gateways_state.list.rows),
            |a| a.nat_gateways_state.list.rows.selected,
        ),
        (
            Service::VpcNetworkAcls,
            |a| fill(&mut a.network_acls_state.list.rows),
            |a| a.network_acls_state.list.rows.selected,
        ),
        (
            Service::VpcSecurityGroups,
            |a| fill(&mut a.security_groups_state.list.rows),
            |a| a.security_groups_state.list.rows.selected,
        ),
    ]
}

/// The list of `service` on screen with its rows from `seed`.
pub(super) fn opened(service: Service, seed: Seed) -> App {
    let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
    app.current_service = service;
    app.service_selected = true;
    app.mode = Mode::Normal;
    seed(&mut app);
    app
}

fn press(app: &mut App, code: KeyCode) {
    let action = handle_key(KeyEvent::new(code, KeyModifiers::NONE), app.mode)
        .unwrap_or_else(|| panic!("{code:?} is bound in {:?}", app.mode));
    app.handle_action(action);
}

/// `i`, `filter` typed, then Tab until Right moves a whole page; Left moves
/// it back.
pub(super) fn pages_with_arrows(
    service: Service,
    seed: Seed,
    selected: Selected,
    filter: &str,
) -> Result<(), String> {
    let mut app = opened(service, seed);
    app.handle_action(Action::StartFilter);
    if app.mode != Mode::FilterInput {
        return Err(format!("`i` left the mode at {:?}", app.mode));
    }
    for c in filter.chars() {
        press(&mut app, KeyCode::Char(c));
    }
    for _ in 0..6 {
        press(&mut app, KeyCode::Tab);
        let before = selected(&app);
        press(&mut app, KeyCode::Right);
        let after = selected(&app);
        if after == before + PAGE {
            press(&mut app, KeyCode::Left);
            return match selected(&app) {
                back if back == before => Ok(()),
                back => Err(format!("Left went to row {back}, not back to {before}")),
            };
        }
        if after != before {
            // Not the pagination control: put the cursor back.
            press(&mut app, KeyCode::Left);
        }
    }
    Err("Right never moved a whole page".into())
}

#[test]
fn left_and_right_page_every_list_from_its_pagination_control() {
    let failures: Vec<String> = cases()
        .into_iter()
        .filter_map(|(service, seed, selected)| {
            pages_with_arrows(service, seed, selected, "")
                .err()
                .map(|why| format!("{}: {why}", service.name()))
        })
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn every_service_picker_list_is_covered() {
    let cases = cases();
    let covered: Vec<&str> = cases.iter().map(|(s, _, _)| s.name()).collect();
    let app = App::new_without_client("test".into(), Some("us-east-1".into()));
    for name in &app.service_picker.services {
        // Logs Insights has a query, not a paged list.
        if *name == "CloudWatch › Logs Insights" {
            continue;
        }
        assert!(covered.contains(name), "{name} has no pagination case");
    }
}
