//! Per-tab ownership of mutable service view state.
//!
//! The app keeps exactly one live copy of each service's view state (the
//! `*_state` fields on [`App`]). Tabs make that a lie: two SNS tabs, or an SNS
//! tab opened while another SNS read is still in flight, must each see their own
//! rows, their own pending read and their own detail drill-down — independent
//! even when they point at the *same* service.
//!
//! [`TabRuntime`] resolves that by treating the live `*_state` fields as a
//! *window* onto whichever tab currently owns the screen. The other tabs' state
//! is parked in [`TabRuntime::snapshots`], keyed by the owning tab's stable
//! [`TabId`]. [`sync_active`] swaps the window: it parks the outgoing owner's
//! live state back into its snapshot and hydrates the incoming owner's state
//! into the live fields. [`poll`] temporarily hydrates every *background* owned
//! tab so its reads make progress, then restores the visible window untouched.
//!
//! Every tab also owns its AWS context ([`AwsContext`]: profile, Region,
//! account, role and clients). The bound tab's is `app.aws`; the others are
//! parked in [`TabRuntime::contexts`] and swapped in with their state, so each
//! tab reads, and background-polls, in its own Region. A new tab starts with a
//! copy of the context it was opened from, or the one [`open_next_tab_in`] set.
//!
//! What this module deliberately does NOT move:
//! * `tabs`, `current_tab`, `current_service`, pickers, sessions — global chrome.
//! * `cli_output::State` — it already keys its views by its own id, so it is
//!   independent without snapshotting; [`poll`] drives it once in the visible
//!   context instead.
//!
//! Only the managed services (SNS, Step Functions, KMS) participate in the
//! background read/hydrate cycle today; the third worker supplies their
//! `inventory::{poll,request,handle_action}` and `RootState::load_status`.
//! Every *other* service still gets a snapshot so its view state is
//! tab-independent, but its reads continue to run only while it is the visible
//! owner (main-owner context), matching pre-tab behaviour.

use crate::app::{App, Service, ViewMode};
use crate::async_read::{ReadScope, ReadStatus};
use crate::aws_context::AwsContext;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

/// Stable, monotonic identity for a tab. Cloned freely; equality is identity.
///
/// Two tabs on the same service have distinct ids, a reordered tab keeps its id,
/// and a closed tab's id is never reissued — so a background read can always be
/// matched to the exact tab that started it, regardless of the tab's current
/// index or title.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TabId(u64);

impl TabId {
    /// Allocate a fresh id. Never returns a value handed out before, even across
    /// tab close/reopen, because the counter only moves forward.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        TabId(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// The parked view state of one non-visible tab.
///
/// A snapshot owns the `*_state` value(s) that belong to the tab's service plus
/// the legacy [`ViewMode`] (CloudWatch and a few others still steer rendering
/// off `app.view_mode`). The three IAM services share one `IamState` field on
/// [`App`]; each gets its own variant so three IAM tabs stay independent, and
/// each carries a full `IamState`.
///
/// `CliOutput` has no variant: its state is self-keyed in `cli_output::State`.
enum Snapshot {
    ApiGatewayApis(Box<crate::app::ApigState>, ViewMode),
    CloudWatchLogGroups(Box<crate::app::CloudWatchLogGroupsState>, ViewMode),
    CloudWatchInsights(Box<crate::app::CloudWatchInsightsState>, ViewMode),
    CloudWatchAlarms(Box<crate::app::CloudWatchAlarmsState>, ViewMode),
    CloudTrailEvents(Box<crate::app::CloudTrailState>, ViewMode),
    RdsInstances(Box<crate::app::RdsState>, ViewMode),
    S3Buckets(Box<crate::app::S3State>, ViewMode),
    SnsTopics(Box<crate::app::SnsState>, ViewMode),
    SecretsManagerSecrets(Box<crate::app::SecretsManagerState>, ViewMode),
    AcmCertificates(Box<crate::app::AcmState>, ViewMode),
    EventBridgeEventBuses(Box<crate::eventbridge::State>, ViewMode),
    Ec2LoadBalancers(Box<crate::elb::load_balancers::State>, ViewMode),
    Ec2TargetGroups(Box<crate::elb::target_groups::State>, ViewMode),
    VpcSubnets(Box<crate::vpc::subnets::State>, ViewMode),
    VpcSecurityGroups(Box<crate::vpc::security_groups::State>, ViewMode),
    VpcRouteTables(Box<crate::vpc::route_tables::State>, ViewMode),
    VpcInternetGateways(Box<crate::vpc::internet_gateways::State>, ViewMode),
    VpcEndpoints(Box<crate::vpc::endpoints::State>, ViewMode),
    VpcTransitGateways(Box<crate::vpc::transit_gateways::State>, ViewMode),
    SsmParameters(Box<crate::ssm::State>, ViewMode),
    CloudFrontDistributions(Box<crate::cloudfront::State>, ViewMode),
    CodeConnectionsConnections(Box<crate::codeconnections::State>, ViewMode),
    CodeArtifactRepositories(Box<crate::codeartifact::State>, ViewMode),
    CodeDeployApplications(Box<crate::codedeploy::State>, ViewMode),
    CodeCommitRepositories(Box<crate::codecommit::State>, ViewMode),
    MskClusters(Box<crate::msk::State>, ViewMode),
    EmrClusters(Box<crate::emr::State>, ViewMode),
    MqBrokers(Box<crate::mq::State>, ViewMode),
    AppRunnerServices(Box<crate::apprunner::State>, ViewMode),
    AppSyncApis(Box<crate::appsync::State>, ViewMode),
    BatchJobQueues(Box<crate::batch::State>, ViewMode),
    IamPolicies(Box<crate::iam::policies::State>, ViewMode),
    LambdaLayers(Box<crate::lambda::layers::State>, ViewMode),
    EcsTaskDefinitions(Box<crate::ecs::task_definitions::State>, ViewMode),
    GuardDutyFindings(Box<crate::guardduty::State>, ViewMode),
    SecurityHubFindings(Box<crate::securityhub::State>, ViewMode),
    SsmManagedNodes(Box<crate::ssm::nodes::State>, ViewMode),
    CloudWatchDashboards(Box<crate::cw::dashboards::State>, ViewMode),
    CloudWatchMetrics(Box<crate::cw::metrics::State>, ViewMode),
    OrganizationsAccounts(Box<crate::organizations::State>, ViewMode),
    HyperPodClusters(Box<crate::hyperpod::State>, ViewMode),
    SageMakerEndpoints(Box<crate::sagemaker::State>, ViewMode),
    SesIdentities(Box<crate::ses::State>, ViewMode),
    RedshiftClusters(Box<crate::redshift::State>, ViewMode),
    GlueJobs(Box<crate::glue::State>, ViewMode),
    AthenaWorkgroups(Box<crate::athena::State>, ViewMode),
    OpenSearchDomains(Box<crate::opensearch::State>, ViewMode),
    WafWebAcls(Box<crate::waf::State>, ViewMode),
    FirehoseStreams(Box<crate::firehose::State>, ViewMode),
    CodeBuildProjects(Box<crate::codebuild::State>, ViewMode),
    Ec2Volumes(Box<crate::ebs::State>, ViewMode),
    Ec2Images(Box<crate::ami::State>, ViewMode),
    Ec2Snapshots(Box<crate::snapshots::State>, ViewMode),
    RdsSnapshots(Box<crate::rds::snapshots::State>, ViewMode),
    CodePipelinePipelines(Box<crate::codepipeline::State>, ViewMode),
    KinesisDataStreams(Box<crate::kinesis::State>, ViewMode),
    CognitoUserPools(Box<crate::cognito::State>, ViewMode),
    ElastiCacheCaches(Box<crate::elasticache::State>, ViewMode),
    Ec2AutoScalingGroups(Box<crate::autoscaling::State>, ViewMode),
    VpcElasticIps(Box<crate::vpc::elastic_ips::State>, ViewMode),
    BedrockFoundationModels(Box<crate::bedrock::State>, ViewMode),
    EcsClusters(Box<crate::ecs::State>, ViewMode),
    EksClusters(Box<crate::eks::State>, ViewMode),
    Route53HostedZones(Box<crate::route53::State>, ViewMode),
    ConfigTimeline(Box<crate::config_timeline::State>, ViewMode),
    VpcNatGateways(Box<crate::vpc::nat_gateways::State>, ViewMode),
    VpcNetworkAcls(Box<crate::vpc::network_acls::State>, ViewMode),
    ResourceExplorerResources(Box<crate::resource_explorer::State>, ViewMode),
    StepFunctionsStateMachines(Box<crate::ui::stepfunctions::State>, ViewMode),
    SqsQueues(Box<crate::app::SqsState>, ViewMode),
    VpcVpcs(Box<crate::app::VpcState>, ViewMode),
    Ec2Instances(Box<crate::app::Ec2State>, ViewMode),
    EcrRepositories(Box<crate::app::EcrState>, ViewMode),
    KmsKeys(Box<crate::app::KmsState>, ViewMode),
    EfsFileSystems(Box<crate::app::EfsState>, ViewMode),
    FsxFileSystems(Box<crate::app::FsxState>, ViewMode),
    DynamoDbTables(Box<crate::app::DynamoDbState>, ViewMode),
    LambdaFunctions(Box<crate::app::LambdaState>, ViewMode),
    LambdaApplications(Box<crate::app::LambdaApplicationState>, ViewMode),
    CloudFormationStacks(Box<crate::app::CfnState>, ViewMode),
    /// Aliased: all three IAM services snapshot their own `IamState`.
    IamUsers(Box<crate::app::IamState>, ViewMode),
    IamRoles(Box<crate::app::IamState>, ViewMode),
    IamUserGroups(Box<crate::app::IamState>, ViewMode),
}

impl Snapshot {
    /// Which service this parked state belongs to. Used to assert a snapshot is
    /// hydrated back into a tab of the matching service.
    fn service(&self) -> Service {
        match self {
            Snapshot::ApiGatewayApis(..) => Service::ApiGatewayApis,
            Snapshot::CloudWatchLogGroups(..) => Service::CloudWatchLogGroups,
            Snapshot::CloudWatchInsights(..) => Service::CloudWatchInsights,
            Snapshot::CloudWatchAlarms(..) => Service::CloudWatchAlarms,
            Snapshot::CloudTrailEvents(..) => Service::CloudTrailEvents,
            Snapshot::RdsInstances(..) => Service::RdsInstances,
            Snapshot::S3Buckets(..) => Service::S3Buckets,
            Snapshot::SnsTopics(..) => Service::SnsTopics,
            Snapshot::SecretsManagerSecrets(..) => Service::SecretsManagerSecrets,
            Snapshot::AcmCertificates(..) => Service::AcmCertificates,
            Snapshot::EventBridgeEventBuses(..) => Service::EventBridgeEventBuses,
            Snapshot::Ec2LoadBalancers(..) => Service::Ec2LoadBalancers,
            Snapshot::Ec2TargetGroups(..) => Service::Ec2TargetGroups,
            Snapshot::VpcSubnets(..) => Service::VpcSubnets,
            Snapshot::VpcSecurityGroups(..) => Service::VpcSecurityGroups,
            Snapshot::VpcRouteTables(..) => Service::VpcRouteTables,
            Snapshot::VpcInternetGateways(..) => Service::VpcInternetGateways,
            Snapshot::VpcEndpoints(..) => Service::VpcEndpoints,
            Snapshot::VpcTransitGateways(..) => Service::VpcTransitGateways,
            Snapshot::SsmParameters(..) => Service::SsmParameters,
            Snapshot::CloudFrontDistributions(..) => Service::CloudFrontDistributions,
            Snapshot::CodeConnectionsConnections(..) => Service::CodeConnectionsConnections,
            Snapshot::CodeArtifactRepositories(..) => Service::CodeArtifactRepositories,
            Snapshot::CodeDeployApplications(..) => Service::CodeDeployApplications,
            Snapshot::CodeCommitRepositories(..) => Service::CodeCommitRepositories,
            Snapshot::MskClusters(..) => Service::MskClusters,
            Snapshot::EmrClusters(..) => Service::EmrClusters,
            Snapshot::MqBrokers(..) => Service::MqBrokers,
            Snapshot::AppRunnerServices(..) => Service::AppRunnerServices,
            Snapshot::AppSyncApis(..) => Service::AppSyncApis,
            Snapshot::BatchJobQueues(..) => Service::BatchJobQueues,
            Snapshot::IamPolicies(..) => Service::IamPolicies,
            Snapshot::LambdaLayers(..) => Service::LambdaLayers,
            Snapshot::EcsTaskDefinitions(..) => Service::EcsTaskDefinitions,
            Snapshot::GuardDutyFindings(..) => Service::GuardDutyFindings,
            Snapshot::SecurityHubFindings(..) => Service::SecurityHubFindings,
            Snapshot::SsmManagedNodes(..) => Service::SsmManagedNodes,
            Snapshot::CloudWatchDashboards(..) => Service::CloudWatchDashboards,
            Snapshot::CloudWatchMetrics(..) => Service::CloudWatchMetrics,
            Snapshot::OrganizationsAccounts(..) => Service::OrganizationsAccounts,
            Snapshot::HyperPodClusters(..) => Service::HyperPodClusters,
            Snapshot::SageMakerEndpoints(..) => Service::SageMakerEndpoints,
            Snapshot::SesIdentities(..) => Service::SesIdentities,
            Snapshot::RedshiftClusters(..) => Service::RedshiftClusters,
            Snapshot::GlueJobs(..) => Service::GlueJobs,
            Snapshot::AthenaWorkgroups(..) => Service::AthenaWorkgroups,
            Snapshot::OpenSearchDomains(..) => Service::OpenSearchDomains,
            Snapshot::WafWebAcls(..) => Service::WafWebAcls,
            Snapshot::FirehoseStreams(..) => Service::FirehoseStreams,
            Snapshot::CodeBuildProjects(..) => Service::CodeBuildProjects,
            Snapshot::Ec2Volumes(..) => Service::Ec2Volumes,
            Snapshot::Ec2Images(..) => Service::Ec2Images,
            Snapshot::Ec2Snapshots(..) => Service::Ec2Snapshots,
            Snapshot::RdsSnapshots(..) => Service::RdsSnapshots,
            Snapshot::CodePipelinePipelines(..) => Service::CodePipelinePipelines,
            Snapshot::KinesisDataStreams(..) => Service::KinesisDataStreams,
            Snapshot::CognitoUserPools(..) => Service::CognitoUserPools,
            Snapshot::ElastiCacheCaches(..) => Service::ElastiCacheCaches,
            Snapshot::Ec2AutoScalingGroups(..) => Service::Ec2AutoScalingGroups,
            Snapshot::VpcElasticIps(..) => Service::VpcElasticIps,
            Snapshot::BedrockFoundationModels(..) => Service::BedrockFoundationModels,
            Snapshot::EcsClusters(..) => Service::EcsClusters,
            Snapshot::EksClusters(..) => Service::EksClusters,
            Snapshot::Route53HostedZones(..) => Service::Route53HostedZones,
            Snapshot::ConfigTimeline(..) => Service::ConfigTimeline,
            Snapshot::VpcNatGateways(..) => Service::VpcNatGateways,
            Snapshot::VpcNetworkAcls(..) => Service::VpcNetworkAcls,
            Snapshot::ResourceExplorerResources(..) => Service::ResourceExplorerResources,
            Snapshot::StepFunctionsStateMachines(..) => Service::StepFunctionsStateMachines,
            Snapshot::SqsQueues(..) => Service::SqsQueues,
            Snapshot::VpcVpcs(..) => Service::VpcVpcs,
            Snapshot::Ec2Instances(..) => Service::Ec2Instances,
            Snapshot::EcrRepositories(..) => Service::EcrRepositories,
            Snapshot::KmsKeys(..) => Service::KmsKeys,
            Snapshot::EfsFileSystems(..) => Service::EfsFileSystems,
            Snapshot::FsxFileSystems(..) => Service::FsxFileSystems,
            Snapshot::DynamoDbTables(..) => Service::DynamoDbTables,
            Snapshot::LambdaFunctions(..) => Service::LambdaFunctions,
            Snapshot::LambdaApplications(..) => Service::LambdaApplications,
            Snapshot::CloudFormationStacks(..) => Service::CloudFormationStacks,
            Snapshot::IamUsers(..) => Service::IamUsers,
            Snapshot::IamRoles(..) => Service::IamRoles,
            Snapshot::IamUserGroups(..) => Service::IamUserGroups,
        }
    }
}

/// Produce a snapshot by MOVING the live state for `service` out of `app`,
/// leaving a fresh/default value in its place. The live fields are never left
/// dangling: every arm swaps in the same empty state the constructors install.
fn take_live(app: &mut App, service: Service) -> Option<Snapshot> {
    let view_mode = app.view_mode;
    let snap = match service {
        Service::CliOutput(_) => return None,
        Service::ApiGatewayApis => {
            Snapshot::ApiGatewayApis(Box::new(std::mem::take(&mut app.apig_state)), view_mode)
        }
        Service::CloudWatchLogGroups => Snapshot::CloudWatchLogGroups(
            Box::new(std::mem::replace(
                &mut app.log_groups_state,
                crate::app::CloudWatchLogGroupsState::new(),
            )),
            view_mode,
        ),
        Service::CloudWatchInsights => Snapshot::CloudWatchInsights(
            Box::new(std::mem::replace(
                &mut app.insights_state,
                crate::app::CloudWatchInsightsState::new(),
            )),
            view_mode,
        ),
        Service::CloudWatchAlarms => Snapshot::CloudWatchAlarms(
            Box::new(std::mem::replace(
                &mut app.alarms_state,
                crate::app::CloudWatchAlarmsState::new(),
            )),
            view_mode,
        ),
        Service::CloudTrailEvents => Snapshot::CloudTrailEvents(
            Box::new(std::mem::take(&mut app.cloudtrail_state)),
            view_mode,
        ),
        Service::RdsInstances => {
            Snapshot::RdsInstances(Box::new(std::mem::take(&mut app.rds_state)), view_mode)
        }
        Service::S3Buckets => {
            Snapshot::S3Buckets(Box::new(std::mem::take(&mut app.s3_state)), view_mode)
        }
        Service::SnsTopics => {
            Snapshot::SnsTopics(Box::new(std::mem::take(&mut app.sns_state)), view_mode)
        }
        Service::AcmCertificates => {
            Snapshot::AcmCertificates(Box::new(std::mem::take(&mut app.acm_state)), view_mode)
        }
        Service::Ec2LoadBalancers => Snapshot::Ec2LoadBalancers(
            Box::new(std::mem::take(&mut app.load_balancers_state)),
            view_mode,
        ),
        Service::Ec2TargetGroups => Snapshot::Ec2TargetGroups(
            Box::new(std::mem::take(&mut app.target_groups_state)),
            view_mode,
        ),
        Service::VpcSubnets => {
            Snapshot::VpcSubnets(Box::new(std::mem::take(&mut app.subnets_state)), view_mode)
        }
        Service::VpcSecurityGroups => Snapshot::VpcSecurityGroups(
            Box::new(std::mem::take(&mut app.security_groups_state)),
            view_mode,
        ),
        Service::VpcRouteTables => Snapshot::VpcRouteTables(
            Box::new(std::mem::take(&mut app.route_tables_state)),
            view_mode,
        ),
        Service::VpcInternetGateways => Snapshot::VpcInternetGateways(
            Box::new(std::mem::take(&mut app.internet_gateways_state)),
            view_mode,
        ),
        Service::VpcEndpoints => Snapshot::VpcEndpoints(
            Box::new(std::mem::take(&mut app.vpc_endpoints_state)),
            view_mode,
        ),
        Service::VpcTransitGateways => Snapshot::VpcTransitGateways(
            Box::new(std::mem::take(&mut app.transit_gateways_state)),
            view_mode,
        ),
        Service::SsmParameters => {
            Snapshot::SsmParameters(Box::new(std::mem::take(&mut app.ssm_state)), view_mode)
        }
        Service::CloudFrontDistributions => Snapshot::CloudFrontDistributions(
            Box::new(std::mem::take(&mut app.cloudfront_state)),
            view_mode,
        ),
        Service::CodeConnectionsConnections => Snapshot::CodeConnectionsConnections(
            Box::new(std::mem::take(&mut app.codeconnections_state)),
            view_mode,
        ),
        Service::CodeArtifactRepositories => Snapshot::CodeArtifactRepositories(
            Box::new(std::mem::take(&mut app.codeartifact_state)),
            view_mode,
        ),
        Service::CodeDeployApplications => Snapshot::CodeDeployApplications(
            Box::new(std::mem::take(&mut app.codedeploy_state)),
            view_mode,
        ),
        Service::CodeCommitRepositories => Snapshot::CodeCommitRepositories(
            Box::new(std::mem::take(&mut app.codecommit_state)),
            view_mode,
        ),
        Service::MskClusters => {
            Snapshot::MskClusters(Box::new(std::mem::take(&mut app.msk_state)), view_mode)
        }
        Service::EmrClusters => {
            Snapshot::EmrClusters(Box::new(std::mem::take(&mut app.emr_state)), view_mode)
        }
        Service::MqBrokers => {
            Snapshot::MqBrokers(Box::new(std::mem::take(&mut app.mq_state)), view_mode)
        }
        Service::AppRunnerServices => Snapshot::AppRunnerServices(
            Box::new(std::mem::take(&mut app.apprunner_state)),
            view_mode,
        ),
        Service::AppSyncApis => {
            Snapshot::AppSyncApis(Box::new(std::mem::take(&mut app.appsync_state)), view_mode)
        }
        Service::BatchJobQueues => {
            Snapshot::BatchJobQueues(Box::new(std::mem::take(&mut app.batch_state)), view_mode)
        }
        Service::IamPolicies => Snapshot::IamPolicies(
            Box::new(std::mem::take(&mut app.iam_policies_state)),
            view_mode,
        ),
        Service::LambdaLayers => Snapshot::LambdaLayers(
            Box::new(std::mem::take(&mut app.lambda_layers_state)),
            view_mode,
        ),
        Service::EcsTaskDefinitions => Snapshot::EcsTaskDefinitions(
            Box::new(std::mem::take(&mut app.ecs_task_definitions_state)),
            view_mode,
        ),
        Service::GuardDutyFindings => Snapshot::GuardDutyFindings(
            Box::new(std::mem::take(&mut app.guardduty_state)),
            view_mode,
        ),
        Service::SecurityHubFindings => Snapshot::SecurityHubFindings(
            Box::new(std::mem::take(&mut app.securityhub_state)),
            view_mode,
        ),
        Service::SsmManagedNodes => Snapshot::SsmManagedNodes(
            Box::new(std::mem::take(&mut app.ssm_nodes_state)),
            view_mode,
        ),
        Service::CloudWatchDashboards => Snapshot::CloudWatchDashboards(
            Box::new(std::mem::take(&mut app.cw_dashboards_state)),
            view_mode,
        ),
        Service::CloudWatchMetrics => Snapshot::CloudWatchMetrics(
            Box::new(std::mem::take(&mut app.cw_metrics_state)),
            view_mode,
        ),
        Service::OrganizationsAccounts => Snapshot::OrganizationsAccounts(
            Box::new(std::mem::take(&mut app.organizations_state)),
            view_mode,
        ),
        Service::HyperPodClusters => {
            Snapshot::HyperPodClusters(Box::new(std::mem::take(&mut app.hyperpod_state)), view_mode)
        }
        Service::SageMakerEndpoints => Snapshot::SageMakerEndpoints(
            Box::new(std::mem::take(&mut app.sagemaker_state)),
            view_mode,
        ),
        Service::SesIdentities => {
            Snapshot::SesIdentities(Box::new(std::mem::take(&mut app.ses_state)), view_mode)
        }
        Service::RedshiftClusters => {
            Snapshot::RedshiftClusters(Box::new(std::mem::take(&mut app.redshift_state)), view_mode)
        }
        Service::GlueJobs => {
            Snapshot::GlueJobs(Box::new(std::mem::take(&mut app.glue_state)), view_mode)
        }
        Service::AthenaWorkgroups => {
            Snapshot::AthenaWorkgroups(Box::new(std::mem::take(&mut app.athena_state)), view_mode)
        }
        Service::OpenSearchDomains => Snapshot::OpenSearchDomains(
            Box::new(std::mem::take(&mut app.opensearch_state)),
            view_mode,
        ),
        Service::WafWebAcls => {
            Snapshot::WafWebAcls(Box::new(std::mem::take(&mut app.waf_state)), view_mode)
        }
        Service::FirehoseStreams => {
            Snapshot::FirehoseStreams(Box::new(std::mem::take(&mut app.firehose_state)), view_mode)
        }
        Service::CodeBuildProjects => Snapshot::CodeBuildProjects(
            Box::new(std::mem::take(&mut app.codebuild_state)),
            view_mode,
        ),
        Service::Ec2Volumes => {
            Snapshot::Ec2Volumes(Box::new(std::mem::take(&mut app.ebs_state)), view_mode)
        }
        Service::Ec2Images => {
            Snapshot::Ec2Images(Box::new(std::mem::take(&mut app.ami_state)), view_mode)
        }
        Service::Ec2Snapshots => Snapshot::Ec2Snapshots(
            Box::new(std::mem::take(&mut app.snapshots_state)),
            view_mode,
        ),
        Service::RdsSnapshots => Snapshot::RdsSnapshots(
            Box::new(std::mem::take(&mut app.rds_snapshots_state)),
            view_mode,
        ),
        Service::CodePipelinePipelines => Snapshot::CodePipelinePipelines(
            Box::new(std::mem::take(&mut app.codepipeline_state)),
            view_mode,
        ),
        Service::KinesisDataStreams => Snapshot::KinesisDataStreams(
            Box::new(std::mem::take(&mut app.kinesis_state)),
            view_mode,
        ),
        Service::CognitoUserPools => {
            Snapshot::CognitoUserPools(Box::new(std::mem::take(&mut app.cognito_state)), view_mode)
        }
        Service::ElastiCacheCaches => Snapshot::ElastiCacheCaches(
            Box::new(std::mem::take(&mut app.elasticache_state)),
            view_mode,
        ),
        Service::Ec2AutoScalingGroups => Snapshot::Ec2AutoScalingGroups(
            Box::new(std::mem::take(&mut app.autoscaling_state)),
            view_mode,
        ),
        Service::VpcElasticIps => Snapshot::VpcElasticIps(
            Box::new(std::mem::take(&mut app.elastic_ips_state)),
            view_mode,
        ),
        Service::BedrockFoundationModels => Snapshot::BedrockFoundationModels(
            Box::new(std::mem::take(&mut app.bedrock_state)),
            view_mode,
        ),
        Service::EcsClusters => {
            Snapshot::EcsClusters(Box::new(std::mem::take(&mut app.ecs_state)), view_mode)
        }
        Service::EksClusters => {
            Snapshot::EksClusters(Box::new(std::mem::take(&mut app.eks_state)), view_mode)
        }
        Service::Route53HostedZones => Snapshot::Route53HostedZones(
            Box::new(std::mem::take(&mut app.route53_state)),
            view_mode,
        ),
        Service::ConfigTimeline => Snapshot::ConfigTimeline(
            Box::new(std::mem::take(&mut app.config_timeline_state)),
            view_mode,
        ),
        Service::VpcNatGateways => Snapshot::VpcNatGateways(
            Box::new(std::mem::take(&mut app.nat_gateways_state)),
            view_mode,
        ),
        Service::VpcNetworkAcls => Snapshot::VpcNetworkAcls(
            Box::new(std::mem::take(&mut app.network_acls_state)),
            view_mode,
        ),
        Service::ResourceExplorerResources => Snapshot::ResourceExplorerResources(
            Box::new(std::mem::take(&mut app.resource_explorer_state)),
            view_mode,
        ),
        Service::EventBridgeEventBuses => Snapshot::EventBridgeEventBuses(
            Box::new(std::mem::take(&mut app.eventbridge_state)),
            view_mode,
        ),
        Service::SecretsManagerSecrets => Snapshot::SecretsManagerSecrets(
            Box::new(std::mem::take(&mut app.secretsmanager_state)),
            view_mode,
        ),
        Service::StepFunctionsStateMachines => Snapshot::StepFunctionsStateMachines(
            Box::new(std::mem::take(&mut app.stepfunctions_state)),
            view_mode,
        ),
        Service::SqsQueues => {
            Snapshot::SqsQueues(Box::new(std::mem::take(&mut app.sqs_state)), view_mode)
        }
        Service::VpcVpcs => {
            Snapshot::VpcVpcs(Box::new(std::mem::take(&mut app.vpc_state)), view_mode)
        }
        Service::Ec2Instances => {
            Snapshot::Ec2Instances(Box::new(std::mem::take(&mut app.ec2_state)), view_mode)
        }
        Service::EcrRepositories => {
            Snapshot::EcrRepositories(Box::new(std::mem::take(&mut app.ecr_state)), view_mode)
        }
        Service::KmsKeys => {
            Snapshot::KmsKeys(Box::new(std::mem::take(&mut app.kms_state)), view_mode)
        }
        Service::EfsFileSystems => {
            Snapshot::EfsFileSystems(Box::new(std::mem::take(&mut app.efs_state)), view_mode)
        }
        Service::FsxFileSystems => {
            Snapshot::FsxFileSystems(Box::new(std::mem::take(&mut app.fsx_state)), view_mode)
        }
        Service::DynamoDbTables => {
            Snapshot::DynamoDbTables(Box::new(std::mem::take(&mut app.dynamodb_state)), view_mode)
        }
        Service::LambdaFunctions => {
            Snapshot::LambdaFunctions(Box::new(std::mem::take(&mut app.lambda_state)), view_mode)
        }
        Service::LambdaApplications => Snapshot::LambdaApplications(
            Box::new(std::mem::take(&mut app.lambda_application_state)),
            view_mode,
        ),
        Service::CloudFormationStacks => {
            Snapshot::CloudFormationStacks(Box::new(std::mem::take(&mut app.cfn_state)), view_mode)
        }
        Service::IamUsers => {
            Snapshot::IamUsers(Box::new(std::mem::take(&mut app.iam_state)), view_mode)
        }
        Service::IamRoles => {
            Snapshot::IamRoles(Box::new(std::mem::take(&mut app.iam_state)), view_mode)
        }
        Service::IamUserGroups => {
            Snapshot::IamUserGroups(Box::new(std::mem::take(&mut app.iam_state)), view_mode)
        }
    };
    Some(snap)
}

/// Move a parked snapshot back into the live `*_state` fields, restoring the
/// legacy [`ViewMode`]. The inverse of [`take_live`].
fn hydrate(app: &mut App, snap: Snapshot) {
    match snap {
        Snapshot::ApiGatewayApis(s, vm) => {
            app.apig_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CloudWatchLogGroups(s, vm) => {
            app.log_groups_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CloudWatchInsights(s, vm) => {
            app.insights_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CloudWatchAlarms(s, vm) => {
            app.alarms_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CloudTrailEvents(s, vm) => {
            app.cloudtrail_state = *s;
            app.view_mode = vm;
        }
        Snapshot::RdsInstances(s, vm) => {
            app.rds_state = *s;
            app.view_mode = vm;
        }
        Snapshot::S3Buckets(s, vm) => {
            app.s3_state = *s;
            app.view_mode = vm;
        }
        Snapshot::SnsTopics(s, vm) => {
            app.sns_state = *s;
            app.view_mode = vm;
        }
        Snapshot::AcmCertificates(s, vm) => {
            app.acm_state = *s;
            app.view_mode = vm;
        }
        Snapshot::Ec2LoadBalancers(s, vm) => {
            app.load_balancers_state = *s;
            app.view_mode = vm;
        }
        Snapshot::Ec2TargetGroups(s, vm) => {
            app.target_groups_state = *s;
            app.view_mode = vm;
        }
        Snapshot::VpcSubnets(s, vm) => {
            app.subnets_state = *s;
            app.view_mode = vm;
        }
        Snapshot::VpcSecurityGroups(s, vm) => {
            app.security_groups_state = *s;
            app.view_mode = vm;
        }
        Snapshot::VpcRouteTables(s, vm) => {
            app.route_tables_state = *s;
            app.view_mode = vm;
        }
        Snapshot::VpcInternetGateways(s, vm) => {
            app.internet_gateways_state = *s;
            app.view_mode = vm;
        }
        Snapshot::VpcEndpoints(s, vm) => {
            app.vpc_endpoints_state = *s;
            app.view_mode = vm;
        }
        Snapshot::VpcTransitGateways(s, vm) => {
            app.transit_gateways_state = *s;
            app.view_mode = vm;
        }
        Snapshot::SsmParameters(s, vm) => {
            app.ssm_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CloudFrontDistributions(s, vm) => {
            app.cloudfront_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CodeConnectionsConnections(s, vm) => {
            app.codeconnections_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CodeArtifactRepositories(s, vm) => {
            app.codeartifact_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CodeDeployApplications(s, vm) => {
            app.codedeploy_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CodeCommitRepositories(s, vm) => {
            app.codecommit_state = *s;
            app.view_mode = vm;
        }
        Snapshot::MskClusters(s, vm) => {
            app.msk_state = *s;
            app.view_mode = vm;
        }
        Snapshot::EmrClusters(s, vm) => {
            app.emr_state = *s;
            app.view_mode = vm;
        }
        Snapshot::MqBrokers(s, vm) => {
            app.mq_state = *s;
            app.view_mode = vm;
        }
        Snapshot::AppRunnerServices(s, vm) => {
            app.apprunner_state = *s;
            app.view_mode = vm;
        }
        Snapshot::AppSyncApis(s, vm) => {
            app.appsync_state = *s;
            app.view_mode = vm;
        }
        Snapshot::BatchJobQueues(s, vm) => {
            app.batch_state = *s;
            app.view_mode = vm;
        }
        Snapshot::IamPolicies(s, vm) => {
            app.iam_policies_state = *s;
            app.view_mode = vm;
        }
        Snapshot::LambdaLayers(s, vm) => {
            app.lambda_layers_state = *s;
            app.view_mode = vm;
        }
        Snapshot::EcsTaskDefinitions(s, vm) => {
            app.ecs_task_definitions_state = *s;
            app.view_mode = vm;
        }
        Snapshot::GuardDutyFindings(s, vm) => {
            app.guardduty_state = *s;
            app.view_mode = vm;
        }
        Snapshot::SecurityHubFindings(s, vm) => {
            app.securityhub_state = *s;
            app.view_mode = vm;
        }
        Snapshot::SsmManagedNodes(s, vm) => {
            app.ssm_nodes_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CloudWatchDashboards(s, vm) => {
            app.cw_dashboards_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CloudWatchMetrics(s, vm) => {
            app.cw_metrics_state = *s;
            app.view_mode = vm;
        }
        Snapshot::OrganizationsAccounts(s, vm) => {
            app.organizations_state = *s;
            app.view_mode = vm;
        }
        Snapshot::HyperPodClusters(s, vm) => {
            app.hyperpod_state = *s;
            app.view_mode = vm;
        }
        Snapshot::SageMakerEndpoints(s, vm) => {
            app.sagemaker_state = *s;
            app.view_mode = vm;
        }
        Snapshot::SesIdentities(s, vm) => {
            app.ses_state = *s;
            app.view_mode = vm;
        }
        Snapshot::RedshiftClusters(s, vm) => {
            app.redshift_state = *s;
            app.view_mode = vm;
        }
        Snapshot::GlueJobs(s, vm) => {
            app.glue_state = *s;
            app.view_mode = vm;
        }
        Snapshot::AthenaWorkgroups(s, vm) => {
            app.athena_state = *s;
            app.view_mode = vm;
        }
        Snapshot::OpenSearchDomains(s, vm) => {
            app.opensearch_state = *s;
            app.view_mode = vm;
        }
        Snapshot::WafWebAcls(s, vm) => {
            app.waf_state = *s;
            app.view_mode = vm;
        }
        Snapshot::FirehoseStreams(s, vm) => {
            app.firehose_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CodeBuildProjects(s, vm) => {
            app.codebuild_state = *s;
            app.view_mode = vm;
        }
        Snapshot::Ec2Volumes(s, vm) => {
            app.ebs_state = *s;
            app.view_mode = vm;
        }
        Snapshot::Ec2Images(s, vm) => {
            app.ami_state = *s;
            app.view_mode = vm;
        }
        Snapshot::Ec2Snapshots(s, vm) => {
            app.snapshots_state = *s;
            app.view_mode = vm;
        }
        Snapshot::RdsSnapshots(s, vm) => {
            app.rds_snapshots_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CodePipelinePipelines(s, vm) => {
            app.codepipeline_state = *s;
            app.view_mode = vm;
        }
        Snapshot::KinesisDataStreams(s, vm) => {
            app.kinesis_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CognitoUserPools(s, vm) => {
            app.cognito_state = *s;
            app.view_mode = vm;
        }
        Snapshot::ElastiCacheCaches(s, vm) => {
            app.elasticache_state = *s;
            app.view_mode = vm;
        }
        Snapshot::Ec2AutoScalingGroups(s, vm) => {
            app.autoscaling_state = *s;
            app.view_mode = vm;
        }
        Snapshot::VpcElasticIps(s, vm) => {
            app.elastic_ips_state = *s;
            app.view_mode = vm;
        }
        Snapshot::BedrockFoundationModels(s, vm) => {
            app.bedrock_state = *s;
            app.view_mode = vm;
        }
        Snapshot::EcsClusters(s, vm) => {
            app.ecs_state = *s;
            app.view_mode = vm;
        }
        Snapshot::EksClusters(s, vm) => {
            app.eks_state = *s;
            app.view_mode = vm;
        }
        Snapshot::Route53HostedZones(s, vm) => {
            app.route53_state = *s;
            app.view_mode = vm;
        }
        Snapshot::ConfigTimeline(s, vm) => {
            app.config_timeline_state = *s;
            app.view_mode = vm;
        }
        Snapshot::VpcNatGateways(s, vm) => {
            app.nat_gateways_state = *s;
            app.view_mode = vm;
        }
        Snapshot::VpcNetworkAcls(s, vm) => {
            app.network_acls_state = *s;
            app.view_mode = vm;
        }
        Snapshot::ResourceExplorerResources(s, vm) => {
            app.resource_explorer_state = *s;
            app.view_mode = vm;
        }
        Snapshot::EventBridgeEventBuses(s, vm) => {
            app.eventbridge_state = *s;
            app.view_mode = vm;
        }
        Snapshot::SecretsManagerSecrets(s, vm) => {
            app.secretsmanager_state = *s;
            app.view_mode = vm;
        }
        Snapshot::StepFunctionsStateMachines(s, vm) => {
            app.stepfunctions_state = *s;
            app.view_mode = vm;
        }
        Snapshot::SqsQueues(s, vm) => {
            app.sqs_state = *s;
            app.view_mode = vm;
        }
        Snapshot::VpcVpcs(s, vm) => {
            app.vpc_state = *s;
            app.view_mode = vm;
        }
        Snapshot::Ec2Instances(s, vm) => {
            app.ec2_state = *s;
            app.view_mode = vm;
        }
        Snapshot::EcrRepositories(s, vm) => {
            app.ecr_state = *s;
            app.view_mode = vm;
        }
        Snapshot::KmsKeys(s, vm) => {
            app.kms_state = *s;
            app.view_mode = vm;
        }
        Snapshot::EfsFileSystems(s, vm) => {
            app.efs_state = *s;
            app.view_mode = vm;
        }
        Snapshot::FsxFileSystems(s, vm) => {
            app.fsx_state = *s;
            app.view_mode = vm;
        }
        Snapshot::DynamoDbTables(s, vm) => {
            app.dynamodb_state = *s;
            app.view_mode = vm;
        }
        Snapshot::LambdaFunctions(s, vm) => {
            app.lambda_state = *s;
            app.view_mode = vm;
        }
        Snapshot::LambdaApplications(s, vm) => {
            app.lambda_application_state = *s;
            app.view_mode = vm;
        }
        Snapshot::CloudFormationStacks(s, vm) => {
            app.cfn_state = *s;
            app.view_mode = vm;
        }
        Snapshot::IamUsers(s, vm) | Snapshot::IamRoles(s, vm) | Snapshot::IamUserGroups(s, vm) => {
            app.iam_state = *s;
            app.view_mode = vm;
        }
    }
}

/// Owns the parked state of every non-visible tab and tracks which tab's state
/// is currently in the live `*_state` window.
#[derive(Default)]
pub struct TabRuntime {
    /// Parked view state, keyed by the owning tab's stable id.
    snapshots: BTreeMap<TabId, Snapshot>,
    /// The AWS context of every open tab except the bound one, whose context
    /// is `app.aws`. A tab with no entry uses `app.aws`.
    contexts: BTreeMap<TabId, AwsContext>,
    /// The context the next new tab opens in, instead of a copy of the
    /// current one.
    next_tab: Option<AwsContext>,
    /// Tabs whose context changed while they were bound: their state was
    /// dropped and they read again once they are the owner.
    stale: BTreeSet<TabId>,
    /// The tab whose state currently occupies the live `*_state` fields, or
    /// `None` before the runtime has ever bound (a freshly constructed app).
    bound: Option<TabId>,
    bound_service: Option<Service>,
    /// The identity of `app.aws` at the last sync, to notice an in-place change.
    identity: Option<ReadScope>,
    /// When the read of each tab whose read failed was seen to fail: a failed
    /// read is a read too, and the header says when it was tried.
    failed_at: BTreeMap<TabId, chrono::DateTime<chrono::Utc>>,
}

impl TabRuntime {
    /// True before the runtime has adopted any tab's state. In this state the
    /// live `*_state` fields are whatever a constructor or a test fixture
    /// installed, and must be ADOPTED on first bind rather than overwritten.
    fn unbound(&self) -> bool {
        self.bound.is_none()
    }
}

/// The tab that owns the screen: the current tab, but only when its service
/// still matches `current_service` (they can diverge mid-transition). Returns
/// `None` for a CLI output tab (self-managed) or a detached/empty fixture.
fn active_owner(app: &App) -> Option<(TabId, Service)> {
    let tab = app.tabs.get(app.current_tab)?;
    if tab.service != app.current_service {
        return None;
    }
    Some((tab.id, tab.service))
}

/// Swap the live `*_state` window to the currently-active tab.
///
/// Call this both BEFORE and AFTER [`App::handle_action`], and immediately after
/// any code that changes `current_tab`/`current_service` (tab select, next/prev,
/// close, session replace) — before any per-service reset runs — so a reset
/// never mutates the previously-visible tab's parked state.
///
/// Behaviour:
/// * First call on an unbound runtime with a resolvable owner ADOPTS the live
///   state as that owner's (no snapshot exists yet; the fixture/ctor state is
///   kept, not replaced with an empty one).
/// * When the active owner is unchanged, this is a no-op.
/// * Otherwise it parks the outgoing owner's live state (if that tab is still
///   open) and hydrates the incoming owner's snapshot, creating a fresh empty
///   one the first time a tab is seen (so a brand-new managed tab starts blank
///   and will `inventory::request` on its first poll).
/// * A detached fixture (no tab, or `tab.service != current_service`) leaves the
///   live fields alone and does not fabricate an id — tests stay usable.
pub fn sync_active(app: &mut App) {
    sync_window(app);
    app.tab_runtime.identity = Some(ReadScope::from_context(&app.aws, ""));
}

fn sync_window(app: &mut App) {
    let identity = ReadScope::from_context(&app.aws, "");
    let changed = app
        .tab_runtime
        .identity
        .as_ref()
        .is_some_and(|saved| saved != &identity);
    purge_closed(app);
    if changed {
        // The bound tab's own context changed in place (its Region was
        // picked): only that tab starts over. Every other tab keeps its own
        // context and rows.
        reset_bound(app);
    }
    let Some((owner, service)) = active_owner(app) else {
        // Nothing owns the screen (empty fixture, CLI tab, or mid-transition
        // divergence). Leave the live window and binding untouched.
        return;
    };

    if app.tab_runtime.unbound() {
        // Adopt the pre-existing live state as this owner's, without disturbing
        // prepared fixture fields. Nothing owned `app.aws` yet, so a context
        // set for this tab replaces it.
        let runtime = &mut app.tab_runtime;
        if let Some(aws) = runtime
            .contexts
            .remove(&owner)
            .or_else(|| runtime.next_tab.take())
        {
            app.aws = aws;
        }
        app.tab_runtime.bound = Some(owner);
        app.tab_runtime.bound_service = Some(service);
        if is_managed(service) && live_status(app, service) == ReadStatus::Idle {
            request_fresh_managed(app, service);
        }
        return;
    }

    let previous = app.tab_runtime.bound;
    if previous == Some(owner) {
        if app.tab_runtime.stale.remove(&owner) {
            request_fresh_managed(app, service);
        }
        return; // Already the visible window.
    }

    // Park the outgoing owner's live state, but only if that tab is still open —
    // a closed tab's state was already dropped (and its reads aborted) by purge.
    let prev_open = previous.filter(|id| app.tabs.iter().any(|tab| tab.id == *id));
    if let Some(prev_id) = prev_open {
        // The service to park under is the one the live fields hold, which is
        // the previous owner's service. Find it from the tab list.
        if let Some(prev_service) = app
            .tabs
            .iter()
            .find(|tab| tab.id == prev_id && !matches!(tab.service, Service::CliOutput(_)))
            .map(|tab| tab.service)
        {
            if let Some(snap) = take_live(app, prev_service) {
                app.tab_runtime.snapshots.insert(prev_id, snap);
            }
        }
    }

    // Swap the AWS context: the incoming owner's own, or for a new tab the one
    // it was opened in (a copy of the outgoing tab's by default). A closed
    // outgoing tab's context is dropped.
    let runtime = &mut app.tab_runtime;
    let incoming = runtime
        .contexts
        .remove(&owner)
        .or_else(|| runtime.next_tab.take())
        .or_else(|| prev_open.map(|_| app.aws.duplicate()));
    if let Some(incoming) = incoming {
        let outgoing = std::mem::replace(&mut app.aws, incoming);
        if let Some(prev_id) = prev_open {
            app.tab_runtime.contexts.insert(prev_id, outgoing);
        }
    }

    // Hydrate the incoming owner.
    match app.tab_runtime.snapshots.remove(&owner) {
        Some(snap) => {
            // A tab seen before: restore exactly what it had. Switching back to a
            // loaded managed tab must NOT re-request — its rows (and any finished
            // read) come straight from the snapshot.
            debug_assert_eq!(
                snap.service(),
                service,
                "snapshot/service mismatch on hydrate"
            );
            hydrate(app, snap);
            if app.tab_runtime.stale.remove(&owner) {
                request_fresh_managed(app, service);
            }
        }
        None => {
            // A tab seen for the first time. Install a fresh default so it begins
            // blank: `take_live` leaves that default in the live fields (we drop
            // the snapshot it hands back). This also overwrites any stale state a
            // just-closed previous owner may have left behind when it was not
            // parked.
            if let Some(fresh) = take_live(app, service) {
                drop(fresh);
            }
            app.tab_runtime.stale.remove(&owner);
            // A brand-new managed tab kicks off its first inventory read exactly
            // once. Non-managed services keep their legacy open-time request path.
            request_fresh_managed(app, service);
        }
    }

    app.tab_runtime.bound = Some(owner);
    app.tab_runtime.bound_service = Some(service);
}

/// The bound tab's context changed: drop its rows and reads (it reads again
/// once it is the owner) and invalidate its CLI output.
fn reset_bound(app: &mut App) {
    let Some(id) = app.tab_runtime.bound else {
        return;
    };
    crate::cli_output::invalidate_context(app, id);
    if let Some(service) = app.tab_runtime.bound_service {
        drop(take_live(app, service));
        app.tab_runtime.stale.insert(id);
    }
}

/// The AWS context of `tab`: `app.aws` for the bound tab (and any tab never
/// bound), else its parked context.
pub(crate) fn context_of(app: &App, tab: TabId) -> &AwsContext {
    app.tab_runtime.contexts.get(&tab).unwrap_or(&app.aws)
}

/// Give `tab`, which is not the bound tab, its own context.
pub(crate) fn park_context(app: &mut App, tab: TabId, aws: AwsContext) {
    app.tab_runtime.contexts.insert(tab, aws);
}

/// The next new tab opens in `aws` instead of a copy of the current context.
pub(crate) fn open_next_tab_in(app: &mut App, aws: AwsContext) {
    app.tab_runtime.next_tab = Some(aws);
}

/// Move the current tab to `aws` (another Region of its sign-in). Only this
/// tab starts over; every other tab keeps its context and rows.
pub fn set_current_context(app: &mut App, aws: AwsContext) {
    app.aws = aws;
    sync_active(app);
}

/// Queue the first inventory read for a freshly-opened managed tab. Delegates to
/// the service's own `inventory::request` (third worker), which operates on the
/// now-live `*_state` fields. A no-op for non-managed services.
fn request_fresh_managed(app: &mut App, service: Service) {
    match service {
        Service::SnsTopics => crate::sns::inventory::request(app),
        Service::StepFunctionsStateMachines => crate::stepfunctions::inventory::request(app),
        Service::KmsKeys => crate::kms::inventory::request(app),
        Service::AcmCertificates => crate::acm::request(app),
        Service::RdsInstances => crate::rds::inventory::request(app),
        Service::VpcVpcs => crate::vpc::inventory::request(app),
        Service::Ec2Instances => crate::ec2::inventory::request(app),
        Service::SecretsManagerSecrets => crate::secretsmanager::inventory::request(app),
        Service::EventBridgeEventBuses => crate::eventbridge::request(app),
        Service::Ec2LoadBalancers => crate::elb::load_balancers::request(app),
        Service::Ec2TargetGroups => crate::elb::target_groups::request(app),
        Service::VpcSubnets => crate::vpc::subnets::request(app),
        Service::VpcSecurityGroups => crate::vpc::security_groups::request(app),
        Service::VpcRouteTables => crate::vpc::route_tables::request(app),
        Service::VpcInternetGateways => crate::vpc::internet_gateways::request(app),
        Service::VpcEndpoints => crate::vpc::endpoints::request(app),
        Service::VpcTransitGateways => crate::vpc::transit_gateways::request(app),
        Service::SsmParameters => crate::ssm::request(app),
        Service::CloudFrontDistributions => crate::cloudfront::request(app),
        Service::CodeConnectionsConnections => crate::codeconnections::request(app),
        Service::CodeArtifactRepositories => crate::codeartifact::request(app),
        Service::CodeDeployApplications => crate::codedeploy::request(app),
        Service::CodeCommitRepositories => crate::codecommit::request(app),
        Service::MskClusters => crate::msk::request(app),
        Service::EmrClusters => crate::emr::request(app),
        Service::MqBrokers => crate::mq::request(app),
        Service::AppRunnerServices => crate::apprunner::request(app),
        Service::AppSyncApis => crate::appsync::request(app),
        Service::BatchJobQueues => crate::batch::request(app),
        Service::IamPolicies => crate::iam::policies::request(app),
        Service::LambdaLayers => crate::lambda::layers::request(app),
        Service::EcsTaskDefinitions => crate::ecs::task_definitions::request(app),
        Service::GuardDutyFindings => crate::guardduty::request(app),
        Service::SecurityHubFindings => crate::securityhub::request(app),
        Service::SsmManagedNodes => crate::ssm::nodes::request(app),
        Service::CloudWatchDashboards => crate::cw::dashboards::request(app),
        Service::CloudWatchMetrics => crate::cw::metrics::request(app),
        Service::OrganizationsAccounts => crate::organizations::request(app),
        Service::HyperPodClusters => crate::hyperpod::request(app),
        Service::SageMakerEndpoints => crate::sagemaker::request(app),
        Service::SesIdentities => crate::ses::request(app),
        Service::RedshiftClusters => crate::redshift::request(app),
        Service::GlueJobs => crate::glue::request(app),
        Service::AthenaWorkgroups => crate::athena::request(app),
        Service::OpenSearchDomains => crate::opensearch::request(app),
        Service::WafWebAcls => crate::waf::request(app),
        Service::FirehoseStreams => crate::firehose::request(app),
        Service::CodeBuildProjects => crate::codebuild::request(app),
        Service::Ec2Volumes => crate::ebs::request(app),
        Service::Ec2Images => crate::ami::request(app),
        Service::Ec2Snapshots => crate::snapshots::request(app),
        Service::RdsSnapshots => crate::rds::snapshots::request(app),
        Service::CodePipelinePipelines => crate::codepipeline::request(app),
        Service::KinesisDataStreams => crate::kinesis::request(app),
        Service::CognitoUserPools => crate::cognito::request(app),
        Service::ElastiCacheCaches => crate::elasticache::request(app),
        Service::Ec2AutoScalingGroups => crate::autoscaling::request(app),
        Service::VpcElasticIps => crate::vpc::elastic_ips::request(app),
        Service::BedrockFoundationModels => crate::bedrock::request(app),
        Service::EcsClusters => crate::ecs::request(app),
        Service::EksClusters => crate::eks::request(app),
        Service::Route53HostedZones => crate::route53::request(app),
        Service::ConfigTimeline => crate::config_timeline::request(app),
        Service::VpcNatGateways => crate::vpc::nat_gateways::request(app),
        Service::VpcNetworkAcls => crate::vpc::network_acls::request(app),
        Service::ResourceExplorerResources => crate::resource_explorer::request(app),
        Service::SqsQueues => crate::sqs::inventory::request(app),
        Service::LambdaFunctions => crate::lambda::inventory::request(app),
        Service::LambdaApplications => crate::lambda::application_inventory::request(app),
        Service::DynamoDbTables => crate::dynamodb::inventory::request(app),
        Service::S3Buckets => crate::s3::inventory::request(app),
        Service::EcrRepositories => crate::ecr::inventory::request(app),
        Service::EfsFileSystems => crate::efs::inventory::request(app),
        Service::FsxFileSystems => crate::fsx::inventory::request(app),
        Service::CloudFormationStacks => crate::cfn::inventory::request(app),
        Service::CloudWatchLogGroups => crate::cw::log_group_inventory::request(app),
        Service::CloudWatchAlarms => crate::cw::alarm_inventory::request(app),
        Service::CloudTrailEvents => crate::cloudtrail::inventory::request(app),
        Service::ApiGatewayApis => crate::apig::inventory::request(app),
        Service::IamUsers | Service::IamRoles | Service::IamUserGroups => {
            crate::iam::inventory::request(app, service)
        }
        _ => {}
    }
}

/// Drop snapshots for tabs that no longer exist, aborting their owned reads
/// (dropping an `AsyncRead` aborts its task). Call after any tab removal.
///
/// Deliberately does NOT clear `bound`: if the closed tab was the bound owner,
/// leaving `bound` pointing at the (now-absent) id makes the next [`sync_active`]
/// treat the move as an ordinary switch — it finds the previous owner is no
/// longer open, so it does NOT park the live (orphaned) state, and instead
/// hydrates the incoming owner from its snapshot. Clearing `bound` here would
/// instead make `sync_active` ADOPT the orphaned live state as the new owner's,
/// which is wrong.
pub fn purge_closed(app: &mut App) {
    app.cli_output.retain_tabs(&app.tabs);
    let live: std::collections::BTreeSet<TabId> = app.tabs.iter().map(|tab| tab.id).collect();
    app.tab_runtime.snapshots.retain(|id, _| live.contains(id));
    app.tab_runtime.contexts.retain(|id, _| live.contains(id));
    app.tab_runtime.stale.retain(|id| live.contains(id));
    app.tab_runtime.failed_at.retain(|id, _| live.contains(id));
    if app.tab_runtime.bound.is_some_and(|id| !live.contains(&id)) {
        if let Some(service) = app.tab_runtime.bound_service.take() {
            drop(take_live(app, service));
        }
    }
}

/// Reset the runtime for a whole-tab-list replacement (loading a session). Every
/// new tab carries a brand-new id, so every parked snapshot is stale: drop them
/// all. `bound` is set to a throwaway id that matches no tab, which forces the
/// next [`sync_active`] down the ordinary switch path (fresh-hydrate + managed
/// request) rather than ADOPTING the stale live state as the new owner's.
pub fn reset_for_session_replace(app: &mut App) {
    if let Some(service) = app.tab_runtime.bound_service.take() {
        drop(take_live(app, service));
    }
    app.tab_runtime.snapshots.clear();
    app.tab_runtime.contexts.clear();
    app.tab_runtime.stale.clear();
    app.tab_runtime.failed_at.clear();
    app.tab_runtime.next_tab = None;
    app.tab_runtime.bound = Some(TabId::new());
}

/// Any owned managed tab (visible or background) with a busy read, or any busy
/// CLI output tab. Drives the main loop's "keep polling" decision.
/// True only for a newly-created identity, never a changed vector position.
pub fn opened_new_tab(app: &App, previous: &[crate::app::Tab]) -> bool {
    app.tabs
        .get(app.current_tab)
        .is_some_and(|current| previous.iter().all(|old| old.id != current.id))
}

/// Main must not re-run a legacy loader just because an existing tab regained
/// focus. Its owned snapshot already contains its current view/results.
pub fn restored_existing_tab(
    app: &App,
    previous: &[crate::app::Tab],
    previous_index: usize,
) -> bool {
    let Some(current) = app.tabs.get(app.current_tab) else {
        return false;
    };
    previous
        .get(previous_index)
        .is_some_and(|old| old.id != current.id)
        && previous.iter().any(|old| old.id == current.id)
}

pub fn has_background_work(app: &App) -> bool {
    if app.cli_output.busy() || crate::cw::log_group_search::busy(app) {
        return true;
    }
    // Visible managed tab.
    if let Some((_, service)) = active_owner(app) {
        if is_managed(service) && live_busy(app, service) {
            return true;
        }
    }
    // Parked managed tabs.
    app.tab_runtime.snapshots.values().any(snapshot_busy)
}

/// Whether a service participates in the background read/hydrate cycle.
fn is_managed(service: Service) -> bool {
    matches!(
        service,
        Service::SnsTopics
            | Service::StepFunctionsStateMachines
            | Service::KmsKeys
            | Service::SecretsManagerSecrets
            | Service::AcmCertificates
            | Service::EventBridgeEventBuses
            | Service::Ec2LoadBalancers
            | Service::Ec2TargetGroups
            | Service::VpcSubnets
            | Service::VpcSecurityGroups
            | Service::VpcRouteTables
            | Service::VpcInternetGateways
            | Service::VpcEndpoints
            | Service::VpcTransitGateways
            | Service::SsmParameters
            | Service::CloudFrontDistributions
            | Service::CodeConnectionsConnections
            | Service::CodeArtifactRepositories
            | Service::CodeDeployApplications
            | Service::CodeCommitRepositories
            | Service::MskClusters
            | Service::EmrClusters
            | Service::MqBrokers
            | Service::AppRunnerServices
            | Service::AppSyncApis
            | Service::BatchJobQueues
            | Service::IamPolicies
            | Service::LambdaLayers
            | Service::EcsTaskDefinitions
            | Service::GuardDutyFindings
            | Service::SecurityHubFindings
            | Service::SsmManagedNodes
            | Service::CloudWatchDashboards
            | Service::CloudWatchMetrics
            | Service::OrganizationsAccounts
            | Service::HyperPodClusters
            | Service::SageMakerEndpoints
            | Service::SesIdentities
            | Service::RedshiftClusters
            | Service::GlueJobs
            | Service::AthenaWorkgroups
            | Service::OpenSearchDomains
            | Service::WafWebAcls
            | Service::FirehoseStreams
            | Service::CodeBuildProjects
            | Service::Ec2Volumes
            | Service::Ec2Images
            | Service::Ec2Snapshots
            | Service::RdsSnapshots
            | Service::CodePipelinePipelines
            | Service::KinesisDataStreams
            | Service::CognitoUserPools
            | Service::ElastiCacheCaches
            | Service::Ec2AutoScalingGroups
            | Service::VpcElasticIps
            | Service::BedrockFoundationModels
            | Service::EcsClusters
            | Service::EksClusters
            | Service::Route53HostedZones
            | Service::ConfigTimeline
            | Service::VpcNatGateways
            | Service::VpcNetworkAcls
            | Service::ResourceExplorerResources
            | Service::RdsInstances
            | Service::VpcVpcs
            | Service::Ec2Instances
            | Service::SqsQueues
            | Service::LambdaFunctions
            | Service::LambdaApplications
            | Service::DynamoDbTables
            | Service::S3Buckets
            | Service::EcrRepositories
            | Service::EfsFileSystems
            | Service::FsxFileSystems
            | Service::CloudFormationStacks
            | Service::CloudWatchLogGroups
            | Service::CloudWatchAlarms
            | Service::CloudTrailEvents
            | Service::ApiGatewayApis
            | Service::IamUsers
            | Service::IamRoles
            | Service::IamUserGroups
    )
}

/// The read status the UI header should show for `tab`. For the visible owner it
/// reads the live state; for a parked managed tab it reads the snapshot. Legacy
/// services with no loading tracking report [`ReadStatus::Idle`] rather than a
/// fabricated `Ready`.
pub(crate) fn status_for(app: &App, tab: TabId) -> ReadStatus {
    if let Some(Service::CliOutput(id)) = app
        .tabs
        .iter()
        .find(|owner| owner.id == tab)
        .map(|owner| owner.service)
    {
        return app.cli_output.status_for(id);
    }
    if let Some((owner, service)) = active_owner(app) {
        if owner == tab {
            return live_status(app, service);
        }
    }
    match app.tab_runtime.snapshots.get(&tab) {
        Some(snap) => snapshot_status(snap),
        None => ReadStatus::Idle,
    }
}

/// Read status of the LIVE state for a managed service (the visible owner).
/// `RootState::load_status()` (third worker) chooses between the root-list and
/// the entered-detail status. Non-managed services have no loading tracking and
/// report [`ReadStatus::Idle`] — never a fabricated `Ready`.
fn live_status(app: &App, service: Service) -> ReadStatus {
    match service {
        Service::SnsTopics => app.sns_state.load_status(),
        Service::StepFunctionsStateMachines => app.stepfunctions_state.load_status(),
        Service::KmsKeys => app.kms_state.load_status(),
        Service::SecretsManagerSecrets => app.secretsmanager_state.load_status(),
        Service::AcmCertificates => app.acm_state.load_status(),
        Service::EventBridgeEventBuses => app.eventbridge_state.load_status(),
        Service::Ec2LoadBalancers => app.load_balancers_state.load_status(),
        Service::Ec2TargetGroups => app.target_groups_state.load_status(),
        Service::VpcSubnets => app.subnets_state.load_status(),
        Service::VpcSecurityGroups => app.security_groups_state.load_status(),
        Service::VpcRouteTables => app.route_tables_state.load_status(),
        Service::VpcInternetGateways => app.internet_gateways_state.load_status(),
        Service::VpcEndpoints => app.vpc_endpoints_state.load_status(),
        Service::VpcTransitGateways => app.transit_gateways_state.load_status(),
        Service::SsmParameters => app.ssm_state.load_status(),
        Service::CloudFrontDistributions => app.cloudfront_state.load_status(),
        Service::CodeConnectionsConnections => app.codeconnections_state.load_status(),
        Service::CodeArtifactRepositories => app.codeartifact_state.load_status(),
        Service::CodeDeployApplications => app.codedeploy_state.load_status(),
        Service::CodeCommitRepositories => app.codecommit_state.load_status(),
        Service::MskClusters => app.msk_state.load_status(),
        Service::EmrClusters => app.emr_state.load_status(),
        Service::MqBrokers => app.mq_state.load_status(),
        Service::AppRunnerServices => app.apprunner_state.load_status(),
        Service::AppSyncApis => app.appsync_state.load_status(),
        Service::BatchJobQueues => app.batch_state.load_status(),
        Service::IamPolicies => app.iam_policies_state.load_status(),
        Service::LambdaLayers => app.lambda_layers_state.load_status(),
        Service::EcsTaskDefinitions => app.ecs_task_definitions_state.load_status(),
        Service::GuardDutyFindings => app.guardduty_state.load_status(),
        Service::SecurityHubFindings => app.securityhub_state.load_status(),
        Service::SsmManagedNodes => app.ssm_nodes_state.load_status(),
        Service::CloudWatchDashboards => app.cw_dashboards_state.load_status(),
        Service::CloudWatchMetrics => app.cw_metrics_state.load_status(),
        Service::OrganizationsAccounts => app.organizations_state.load_status(),
        Service::HyperPodClusters => app.hyperpod_state.load_status(),
        Service::SageMakerEndpoints => app.sagemaker_state.load_status(),
        Service::SesIdentities => app.ses_state.load_status(),
        Service::RedshiftClusters => app.redshift_state.load_status(),
        Service::GlueJobs => app.glue_state.load_status(),
        Service::AthenaWorkgroups => app.athena_state.load_status(),
        Service::OpenSearchDomains => app.opensearch_state.load_status(),
        Service::WafWebAcls => app.waf_state.load_status(),
        Service::FirehoseStreams => app.firehose_state.load_status(),
        Service::CodeBuildProjects => app.codebuild_state.load_status(),
        Service::Ec2Volumes => app.ebs_state.load_status(),
        Service::Ec2Images => app.ami_state.load_status(),
        Service::Ec2Snapshots => app.snapshots_state.load_status(),
        Service::RdsSnapshots => app.rds_snapshots_state.load_status(),
        Service::CodePipelinePipelines => app.codepipeline_state.load_status(),
        Service::KinesisDataStreams => app.kinesis_state.load_status(),
        Service::CognitoUserPools => app.cognito_state.load_status(),
        Service::ElastiCacheCaches => app.elasticache_state.load_status(),
        Service::Ec2AutoScalingGroups => app.autoscaling_state.load_status(),
        Service::VpcElasticIps => app.elastic_ips_state.load_status(),
        Service::BedrockFoundationModels => app.bedrock_state.load_status(),
        Service::EcsClusters => app.ecs_state.load_status(),
        Service::EksClusters => app.eks_state.load_status(),
        Service::Route53HostedZones => app.route53_state.load_status(),
        Service::ConfigTimeline => app.config_timeline_state.load_status(),
        Service::VpcNatGateways => app.nat_gateways_state.load_status(),
        Service::VpcNetworkAcls => app.network_acls_state.load_status(),
        Service::ResourceExplorerResources => app.resource_explorer_state.load_status(),
        Service::VpcVpcs => app.vpc_state.load_status(),
        Service::Ec2Instances => app.ec2_state.load_status(),
        Service::RdsInstances => app.rds_state.load_status(),
        Service::SqsQueues => app.sqs_state.load_status(),
        Service::LambdaFunctions => app.lambda_state.load_status(),
        Service::LambdaApplications => app.lambda_application_state.load_status(),
        Service::DynamoDbTables => app.dynamodb_state.load_status(),
        Service::S3Buckets => app.s3_state.load_status(),
        Service::EcrRepositories => app.ecr_state.load_status(),
        Service::EfsFileSystems => app.efs_state.load_status(),
        Service::FsxFileSystems => app.fsx_state.load_status(),
        Service::CloudFormationStacks => app.cfn_state.load_status(),
        Service::CloudWatchLogGroups => app.log_groups_state.load_status(),
        Service::CloudWatchAlarms => app.alarms_state.load_status(),
        Service::ApiGatewayApis => app.apig_state.load_status(),
        Service::CloudTrailEvents => {
            let state = &app.cloudtrail_state;
            state.inventory.status(&state.table)
        }
        Service::IamUsers | Service::IamRoles | Service::IamUserGroups => {
            app.iam_state.load_status(service)
        }
        _ => ReadStatus::Idle,
    }
}

/// Read status of a PARKED managed snapshot. Mirrors [`live_status`] but reads
/// the boxed snapshot state.
fn snapshot_status(snap: &Snapshot) -> ReadStatus {
    match snap {
        Snapshot::SnsTopics(s, _) => s.load_status(),
        Snapshot::StepFunctionsStateMachines(s, _) => s.load_status(),
        Snapshot::KmsKeys(s, _) => s.load_status(),
        Snapshot::SecretsManagerSecrets(s, _) => s.load_status(),
        Snapshot::AcmCertificates(s, _) => s.load_status(),
        Snapshot::EventBridgeEventBuses(s, _) => s.load_status(),
        Snapshot::Ec2LoadBalancers(s, _) => s.load_status(),
        Snapshot::Ec2TargetGroups(s, _) => s.load_status(),
        Snapshot::VpcSubnets(s, _) => s.load_status(),
        Snapshot::VpcSecurityGroups(s, _) => s.load_status(),
        Snapshot::VpcRouteTables(s, _) => s.load_status(),
        Snapshot::VpcInternetGateways(s, _) => s.load_status(),
        Snapshot::VpcEndpoints(s, _) => s.load_status(),
        Snapshot::VpcTransitGateways(s, _) => s.load_status(),
        Snapshot::SsmParameters(s, _) => s.load_status(),
        Snapshot::CloudFrontDistributions(s, _) => s.load_status(),
        Snapshot::CodeConnectionsConnections(s, _) => s.load_status(),
        Snapshot::CodeArtifactRepositories(s, _) => s.load_status(),
        Snapshot::CodeDeployApplications(s, _) => s.load_status(),
        Snapshot::CodeCommitRepositories(s, _) => s.load_status(),
        Snapshot::MskClusters(s, _) => s.load_status(),
        Snapshot::EmrClusters(s, _) => s.load_status(),
        Snapshot::MqBrokers(s, _) => s.load_status(),
        Snapshot::AppRunnerServices(s, _) => s.load_status(),
        Snapshot::AppSyncApis(s, _) => s.load_status(),
        Snapshot::BatchJobQueues(s, _) => s.load_status(),
        Snapshot::IamPolicies(s, _) => s.load_status(),
        Snapshot::LambdaLayers(s, _) => s.load_status(),
        Snapshot::EcsTaskDefinitions(s, _) => s.load_status(),
        Snapshot::GuardDutyFindings(s, _) => s.load_status(),
        Snapshot::SecurityHubFindings(s, _) => s.load_status(),
        Snapshot::SsmManagedNodes(s, _) => s.load_status(),
        Snapshot::CloudWatchDashboards(s, _) => s.load_status(),
        Snapshot::CloudWatchMetrics(s, _) => s.load_status(),
        Snapshot::OrganizationsAccounts(s, _) => s.load_status(),
        Snapshot::HyperPodClusters(s, _) => s.load_status(),
        Snapshot::SageMakerEndpoints(s, _) => s.load_status(),
        Snapshot::SesIdentities(s, _) => s.load_status(),
        Snapshot::RedshiftClusters(s, _) => s.load_status(),
        Snapshot::GlueJobs(s, _) => s.load_status(),
        Snapshot::AthenaWorkgroups(s, _) => s.load_status(),
        Snapshot::OpenSearchDomains(s, _) => s.load_status(),
        Snapshot::WafWebAcls(s, _) => s.load_status(),
        Snapshot::FirehoseStreams(s, _) => s.load_status(),
        Snapshot::CodeBuildProjects(s, _) => s.load_status(),
        Snapshot::Ec2Volumes(s, _) => s.load_status(),
        Snapshot::Ec2Images(s, _) => s.load_status(),
        Snapshot::Ec2Snapshots(s, _) => s.load_status(),
        Snapshot::RdsSnapshots(s, _) => s.load_status(),
        Snapshot::CodePipelinePipelines(s, _) => s.load_status(),
        Snapshot::KinesisDataStreams(s, _) => s.load_status(),
        Snapshot::CognitoUserPools(s, _) => s.load_status(),
        Snapshot::ElastiCacheCaches(s, _) => s.load_status(),
        Snapshot::Ec2AutoScalingGroups(s, _) => s.load_status(),
        Snapshot::VpcElasticIps(s, _) => s.load_status(),
        Snapshot::BedrockFoundationModels(s, _) => s.load_status(),
        Snapshot::EcsClusters(s, _) => s.load_status(),
        Snapshot::EksClusters(s, _) => s.load_status(),
        Snapshot::Route53HostedZones(s, _) => s.load_status(),
        Snapshot::ConfigTimeline(s, _) => s.load_status(),
        Snapshot::VpcNatGateways(s, _) => s.load_status(),
        Snapshot::VpcNetworkAcls(s, _) => s.load_status(),
        Snapshot::ResourceExplorerResources(s, _) => s.load_status(),
        Snapshot::VpcVpcs(s, _) => s.load_status(),
        Snapshot::Ec2Instances(s, _) => s.load_status(),
        Snapshot::RdsInstances(s, _) => s.load_status(),
        Snapshot::SqsQueues(s, _) => s.load_status(),
        Snapshot::LambdaFunctions(s, _) => s.load_status(),
        Snapshot::LambdaApplications(s, _) => s.load_status(),
        Snapshot::DynamoDbTables(s, _) => s.load_status(),
        Snapshot::S3Buckets(s, _) => s.load_status(),
        Snapshot::EcrRepositories(s, _) => s.load_status(),
        Snapshot::EfsFileSystems(s, _) => s.load_status(),
        Snapshot::FsxFileSystems(s, _) => s.load_status(),
        Snapshot::CloudFormationStacks(s, _) => s.load_status(),
        Snapshot::CloudWatchLogGroups(s, _) => s.load_status(),
        Snapshot::CloudWatchAlarms(s, _) => s.load_status(),
        Snapshot::ApiGatewayApis(s, _) => s.load_status(),
        Snapshot::CloudTrailEvents(s, _) => s.inventory.status(&s.table),
        Snapshot::IamUsers(s, _) => s.load_status(Service::IamUsers),
        Snapshot::IamRoles(s, _) => s.load_status(Service::IamRoles),
        Snapshot::IamUserGroups(s, _) => s.load_status(Service::IamUserGroups),
        _ => ReadStatus::Idle,
    }
}

fn live_busy(app: &App, service: Service) -> bool {
    matches!(live_status(app, service), ReadStatus::Loading { .. })
}

fn snapshot_busy(snap: &Snapshot) -> bool {
    matches!(snapshot_status(snap), ReadStatus::Loading { .. })
}

/// Intercept a root-level Refresh/Retry for a managed service so the owning view
/// clears its rows BEFORE the next render, by delegating to the service's own
/// `inventory::handle_action` (third worker). Returns true when handled.
///
/// The outer [`App::handle_action`] wrapper may call this before `inner` so the
/// rows are cleared for the frame; the per-service action handlers still run for
/// everything this does not claim.
pub fn handle_action(app: &mut App, action: &crate::keymap::Action) -> bool {
    match app.current_service {
        Service::SnsTopics => crate::sns::inventory::handle_action(app, action),
        Service::StepFunctionsStateMachines => {
            crate::stepfunctions::inventory::handle_action(app, action)
        }
        Service::KmsKeys => crate::kms::inventory::handle_action(app, action),
        Service::RdsInstances => crate::rds::inventory::handle_action(app, action),
        Service::VpcVpcs => crate::vpc::inventory::handle_action(app, action),
        Service::Ec2Instances => crate::ec2::inventory::handle_action(app, action),
        Service::SecretsManagerSecrets => {
            crate::secretsmanager::inventory::handle_action(app, action)
        }
        Service::SqsQueues => {
            crate::sqs::detail::handle_action(app, action)
                || crate::sqs::inventory::handle_action(app, action)
        }
        Service::LambdaFunctions => {
            crate::lambda::detail::handle_action(app, action)
                || crate::lambda::inventory::handle_action(app, action)
        }
        Service::LambdaApplications => {
            crate::lambda::applications::handle_detail_action(app, action)
                || crate::lambda::application_inventory::handle_action(app, action)
        }
        Service::DynamoDbTables => crate::dynamodb::inventory::handle_action(app, action),
        Service::S3Buckets => {
            crate::s3::properties::handle_action(app, action)
                || crate::s3::tree::handle_action(app, action)
                || crate::s3::inventory::handle_action(app, action)
        }
        Service::EcrRepositories => crate::ecr::inventory::handle_action(app, action),
        Service::EfsFileSystems => {
            crate::efs::detail::handle_action(app, action)
                || crate::efs::inventory::handle_action(app, action)
        }
        Service::FsxFileSystems => {
            crate::fsx::backups::handle_action(app, action)
                || crate::fsx::inventory::handle_action(app, action)
        }
        Service::CloudFormationStacks => crate::cfn::inventory::handle_action(app, action),
        Service::CloudWatchLogGroups => crate::cw::log_group_inventory::handle_action(app, action),
        Service::CloudWatchAlarms => crate::cw::alarm_inventory::handle_action(app, action),
        Service::CloudTrailEvents => crate::cloudtrail::inventory::handle_action(app, action),
        Service::ApiGatewayApis => {
            crate::apig::detail::handle_action(app, action)
                || crate::apig::inventory::handle_action(app, action)
        }
        Service::IamUsers | Service::IamRoles | Service::IamUserGroups => {
            crate::iam::page::handle_action(app, action)
                || crate::iam::inventory::handle_action(app, action)
        }
        _ => false,
    }
}

/// Advance every owned tab's background reads, without disturbing the visible
/// window.
///
/// Order and invariants:
/// 1. Snapshot the visible UI context (indices/mode) so it is restored verbatim.
/// 2. Park the visible owner's live state into `snapshots` so the live `*_state`
///    fields are free and EVERY owned managed tab can be processed uniformly —
///    this is what makes polling a background tab safe: nothing overwrites the
///    visible owner's unsaved live data.
/// 3. For each managed owned tab (now all parked): hydrate it, point the cursor
///    at it so its read scope resolves it as owner, run its `inventory::poll`
///    (+ detail poll), and park it back with any progress. No draw happens.
/// 4. Restore the visible owner's state into the live fields and the saved
///    context, so the screen is byte-for-byte what it was.
/// 5. Poll `cli_output` ONCE in the restored visible context — CLI views key by
///    id, so they need no per-tab hydration.
///
/// On an AWS-context mismatch each service's own poll clears its data and drops
/// its jobs (it compares against the read's owner scope); a mere service/tab
/// focus change is NOT a context change and must never cancel a read.
///
/// Returns true if any poll reported a change (the caller should redraw).
pub async fn poll(app: &mut App) -> bool {
    sync_active(app);
    // (1) Preserve the visible context.
    let saved_tab = app.current_tab;
    let saved_service = app.current_service;
    let saved_view_mode = app.view_mode;
    let saved_service_selected = app.service_selected;
    let saved_mode = app.mode;

    let mut changed = false;

    // (2) Park the visible owner so the live fields are free. Remember it so we
    // can hydrate it back verbatim at the end.
    let visible_owner = active_owner(app);
    if let Some((id, service)) = visible_owner {
        if let Some(snap) = take_live(app, service) {
            app.tab_runtime.snapshots.insert(id, snap);
        }
    }

    // (3) Every managed owned tab, now uniformly parked. Collect ids first so we
    // are not iterating the map while mutating it.
    let managed: Vec<(TabId, Service)> = app
        .tab_runtime
        .snapshots
        .iter()
        .filter(|(_, snap)| is_managed(snap.service()))
        .map(|(id, snap)| (*id, snap.service()))
        .collect();

    for (id, service) in managed {
        let Some(snap) = app.tab_runtime.snapshots.remove(&id) else {
            continue;
        };
        hydrate(app, snap);
        point_context_at(app, id, service);
        // A parked tab reads in its own AWS context.
        let parked = match app.tab_runtime.contexts.get_mut(&id) {
            Some(context) => {
                std::mem::swap(&mut app.aws, context);
                true
            }
            None => false,
        };

        changed |= poll_managed(app, service).await;
        note_failure(app, id, service);

        if parked {
            if let Some(context) = app.tab_runtime.contexts.get_mut(&id) {
                std::mem::swap(&mut app.aws, context);
            }
        }
        if let Some(reparked) = take_live(app, service) {
            app.tab_runtime.snapshots.insert(id, reparked);
        }
    }

    // (4) Restore the visible owner's live state and the saved context.
    if let Some((id, service)) = visible_owner {
        if let Some(snap) = app.tab_runtime.snapshots.remove(&id) {
            debug_assert_eq!(snap.service(), service);
            hydrate(app, snap);
        }
    }
    app.current_tab = saved_tab;
    app.current_service = saved_service;
    app.view_mode = saved_view_mode;
    app.service_selected = saved_service_selected;
    app.mode = saved_mode;

    // (5) CLI output, once, in the original visible context, and the log
    // groups a visible Insights search offers.
    changed |= crate::cli_output::poll(app).await;
    changed |= crate::cw::log_group_search::poll(app).await;

    // Defensive: CLI poll must not have moved focus.
    app.current_tab = saved_tab;
    app.current_service = saved_service;
    app.view_mode = saved_view_mode;
    app.service_selected = saved_service_selected;
    app.mode = saved_mode;

    changed
}

/// Remember when the read of `id` failed, the first time it is seen
/// failed; forget it once the tab reads again.
fn note_failure(app: &mut App, id: TabId, service: Service) {
    if live_status(app, service) == ReadStatus::Failed {
        let failed = &mut app.tab_runtime.failed_at;
        failed.entry(id).or_insert_with(chrono::Utc::now);
    } else {
        app.tab_runtime.failed_at.remove(&id);
    }
}

/// When the view of `tab` was last read: the time of its data while that is
/// fresh, or when its read failed. None while it reads, or when there is no
/// time to show.
pub(crate) fn read_at_for(app: &App, tab: TabId) -> Option<chrono::DateTime<chrono::Utc>> {
    let status = status_for(app, tab);
    match status {
        ReadStatus::Failed => app.tab_runtime.failed_at.get(&tab).copied(),
        _ => status.read_at(),
    }
}

/// Point the global cursor fields at `id`/`service` so a read's scope resolves
/// this tab as its owner during a background poll. Finds the tab's current index
/// (identity is stable across reorders; the index is not).
fn point_context_at(app: &mut App, id: TabId, service: Service) {
    if let Some(index) = app.tabs.iter().position(|tab| tab.id == id) {
        app.current_tab = index;
    }
    app.current_service = service;
    app.service_selected = true;
}

/// Run a managed service's inventory poll plus its existing detail poll. The
/// third worker supplies `inventory::poll`; the detail poll is the service's
/// pre-existing one.
async fn poll_managed(app: &mut App, service: Service) -> bool {
    match service {
        Service::SnsTopics => {
            let inventory = crate::sns::inventory::poll(app).await;
            crate::sns::subscriptions::poll(app).await || inventory
        }
        Service::StepFunctionsStateMachines => {
            let inventory = crate::stepfunctions::inventory::poll(app).await;
            crate::stepfunctions::executions::poll(app).await || inventory
        }
        Service::KmsKeys => {
            let inventory = crate::kms::inventory::poll(app).await;
            crate::kms::detail::poll(app).await || inventory
        }
        Service::SecretsManagerSecrets => {
            let inventory = crate::secretsmanager::inventory::poll(app).await;
            crate::secretsmanager::detail::poll(app).await || inventory
        }
        Service::VpcVpcs => crate::vpc::inventory::poll(app).await,
        Service::Ec2Instances => {
            let inventory = crate::ec2::inventory::poll(app).await;
            crate::ec2::detail::poll(app).await || inventory
        }
        Service::AcmCertificates => crate::acm::poll(app).await,
        Service::EventBridgeEventBuses => crate::eventbridge::poll(app).await,
        Service::Ec2LoadBalancers => crate::elb::load_balancers::poll(app).await,
        Service::Ec2TargetGroups => crate::elb::target_groups::poll(app).await,
        Service::VpcSubnets => crate::vpc::subnets::poll(app).await,
        Service::VpcSecurityGroups => crate::vpc::security_groups::poll(app).await,
        Service::VpcRouteTables => crate::vpc::route_tables::poll(app).await,
        Service::VpcInternetGateways => crate::vpc::internet_gateways::poll(app).await,
        Service::VpcEndpoints => crate::vpc::endpoints::poll(app).await,
        Service::VpcTransitGateways => crate::vpc::transit_gateways::poll(app).await,
        Service::SsmParameters => crate::ssm::poll(app).await,
        Service::CloudFrontDistributions => crate::cloudfront::poll(app).await,
        Service::CodeConnectionsConnections => crate::codeconnections::poll(app).await,
        Service::CodeArtifactRepositories => crate::codeartifact::poll(app).await,
        Service::CodeDeployApplications => crate::codedeploy::poll(app).await,
        Service::CodeCommitRepositories => crate::codecommit::poll(app).await,
        Service::MskClusters => crate::msk::poll(app).await,
        Service::EmrClusters => crate::emr::poll(app).await,
        Service::MqBrokers => crate::mq::poll(app).await,
        Service::AppRunnerServices => crate::apprunner::poll(app).await,
        Service::AppSyncApis => crate::appsync::poll(app).await,
        Service::BatchJobQueues => crate::batch::poll(app).await,
        Service::IamPolicies => crate::iam::policies::poll(app).await,
        Service::LambdaLayers => crate::lambda::layers::poll(app).await,
        Service::EcsTaskDefinitions => crate::ecs::task_definitions::poll(app).await,
        Service::GuardDutyFindings => crate::guardduty::poll(app).await,
        Service::SecurityHubFindings => crate::securityhub::poll(app).await,
        Service::SsmManagedNodes => crate::ssm::nodes::poll(app).await,
        Service::CloudWatchDashboards => crate::cw::dashboards::poll(app).await,
        Service::CloudWatchMetrics => crate::cw::metrics::poll(app).await,
        Service::OrganizationsAccounts => crate::organizations::poll(app).await,
        Service::HyperPodClusters => crate::hyperpod::poll(app).await,
        Service::SageMakerEndpoints => crate::sagemaker::poll(app).await,
        Service::SesIdentities => crate::ses::poll(app).await,
        Service::RedshiftClusters => crate::redshift::poll(app).await,
        Service::GlueJobs => crate::glue::poll(app).await,
        Service::AthenaWorkgroups => crate::athena::poll(app).await,
        Service::OpenSearchDomains => crate::opensearch::poll(app).await,
        Service::WafWebAcls => crate::waf::poll(app).await,
        Service::FirehoseStreams => crate::firehose::poll(app).await,
        Service::CodeBuildProjects => crate::codebuild::poll(app).await,
        Service::Ec2Volumes => crate::ebs::poll(app).await,
        Service::Ec2Images => crate::ami::poll(app).await,
        Service::Ec2Snapshots => crate::snapshots::poll(app).await,
        Service::RdsSnapshots => crate::rds::snapshots::poll(app).await,
        Service::CodePipelinePipelines => crate::codepipeline::poll(app).await,
        Service::KinesisDataStreams => crate::kinesis::poll(app).await,
        Service::CognitoUserPools => crate::cognito::poll(app).await,
        Service::ElastiCacheCaches => crate::elasticache::poll(app).await,
        Service::Ec2AutoScalingGroups => crate::autoscaling::poll(app).await,
        Service::VpcElasticIps => crate::vpc::elastic_ips::poll(app).await,
        Service::BedrockFoundationModels => crate::bedrock::poll(app).await,
        Service::EcsClusters => crate::ecs::poll(app).await,
        Service::EksClusters => crate::eks::poll(app).await,
        Service::Route53HostedZones => crate::route53::poll(app).await,
        Service::ConfigTimeline => crate::config_timeline::poll(app).await,
        Service::VpcNatGateways => crate::vpc::nat_gateways::poll(app).await,
        Service::VpcNetworkAcls => crate::vpc::network_acls::poll(app).await,
        Service::ResourceExplorerResources => crate::resource_explorer::poll(app).await,
        Service::RdsInstances => {
            let inventory = crate::rds::inventory::poll(app).await;
            crate::rds::detail::poll(app).await || inventory
        }
        Service::SqsQueues => {
            let inventory = crate::sqs::inventory::poll(app).await;
            crate::sqs::detail::poll(app).await || inventory
        }
        Service::LambdaFunctions => {
            let inventory = crate::lambda::inventory::poll(app).await;
            crate::lambda::detail::poll(app).await || inventory
        }
        Service::LambdaApplications => crate::lambda::application_inventory::poll(app).await,
        Service::DynamoDbTables => crate::dynamodb::inventory::poll(app).await,
        Service::S3Buckets => {
            let inventory = crate::s3::inventory::poll(app).await;
            let properties = crate::s3::properties::poll(app).await;
            let page = crate::s3::object_page::poll(app).await;
            let versions = crate::s3::versions::poll(app).await;
            crate::s3::tree::poll(app).await || inventory || properties || page || versions
        }
        Service::EcrRepositories => crate::ecr::inventory::poll(app).await,
        Service::EfsFileSystems => {
            let inventory = crate::efs::inventory::poll(app).await;
            crate::efs::detail::poll(app).await || inventory
        }
        Service::FsxFileSystems => {
            let inventory = crate::fsx::inventory::poll(app).await;
            crate::fsx::backups::poll(app).await
                || crate::fsx::related::poll(app).await
                || inventory
        }
        Service::CloudFormationStacks => crate::cfn::inventory::poll(app).await,
        Service::CloudWatchLogGroups => {
            let inventory = crate::cw::log_group_inventory::poll(app).await;
            crate::cw::filters::poll(app).await || inventory
        }
        Service::CloudWatchAlarms => {
            let inventory = crate::cw::alarm_inventory::poll(app).await;
            crate::cw::alarm_tabs::poll(app).await || inventory
        }
        Service::CloudTrailEvents => crate::cloudtrail::inventory::poll(app).await,
        Service::ApiGatewayApis => crate::apig::inventory::poll(app).await,
        Service::IamUsers | Service::IamRoles | Service::IamUserGroups => {
            let inventory = crate::iam::inventory::poll(app).await;
            crate::iam::page::poll(app).await || inventory
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
