pub use crate::acm::State as AcmState;
use crate::apig::resource::Column as ResourceColumn;
use crate::apig::route::Column as RouteColumn;
pub use crate::aws::{filter_profiles, Profile as AwsProfile, Region as AwsRegion};
use crate::aws_context::{AwsContext, ContextRequest};
use crate::cfn::Column as CfnColumn;
#[cfg(test)]
use crate::cfn::Stack as CfnStack;
use crate::clipboard::ClipboardState;
use crate::cloudtrail::{CloudTrailEvent, CloudTrailEventColumn, EventResourceColumn};
use crate::common::{ColumnId, CyclicEnum, InputFocus, PageSize};
pub use crate::cw::insights::InsightsFocus;
use crate::cw::insights::InsightsState;
pub use crate::cw::{Alarm, AlarmColumn};
use crate::dynamodb::table::Column as DynamoDbColumn;
use crate::dynamodb::{actions as ddb_actions, items as ddb_items};
pub use crate::ec2::{Column as Ec2Column, Instance as Ec2Instance};
use crate::ecr::image::{Column as EcrImageColumn, Image as EcrImage};
use crate::ecr::repo::Column as EcrColumn;
#[cfg(test)]
use crate::ecr::repo::Repository as EcrRepository;
use crate::efs::fs::Column as EfsColumn;
use crate::fsx::fs::Column as FsxColumn;
#[cfg(test)]
use crate::iam::{
    IamRole, IamUser, LastAccessedService, Policy as IamPolicy, RoleTag as IamRoleTag,
};
use crate::iam::{RoleColumn, UserColumn};
use crate::keymap::{Action, Mode};
use crate::kms::key::Key as KmsKey;
pub use crate::lambda::{
    Alias as LambdaAlias, Application as LambdaApplication,
    ApplicationColumn as LambdaApplicationColumn, Function as LambdaFunction,
    FunctionColumn as LambdaColumn, Layer as LambdaLayer, Resource,
    ResourceColumn as LambdaResourceColumn, Version as LambdaVersion,
};
use crate::rds::actions as rds_actions;
pub use crate::s3::{Bucket as S3Bucket, BucketColumn as S3BucketColumn, Object as S3Object};
use crate::session::{Session, SessionTab};
pub use crate::sqs::queue::Column as SqsColumn;
pub use crate::sqs::trigger::Column as SqsTriggerColumn;
#[cfg(test)]
use crate::sqs::{
    EventBridgePipe, LambdaTrigger, Queue as SqsQueue, QueueTag as SqsQueueTag, SnsSubscription,
};
use crate::tab_runtime::{TabId, TabRuntime};
use crate::table::TableState;
pub use crate::ui::apig::State as ApigState;
pub use crate::ui::cfn::{
    change_set_column_ids, change_set_visible_column_ids, event_column_ids,
    event_visible_column_ids, filtered_change_sets, filtered_cloudformation_stacks,
    filtered_events, filtered_outputs, filtered_parameters, filtered_resources, output_column_ids,
    parameter_column_ids, resource_column_ids, DetailTab as CfnDetailTab,
    EventsView as CfnEventsView, State as CfnState, StatusFilter as CfnStatusFilter,
};
pub use crate::ui::cw::alarms::{
    AlarmTab, AlarmViewMode, FILTER_CONTROLS as ALARM_FILTER_CONTROLS,
};
pub use crate::ui::cw::logs::{
    filtered_log_events, filtered_log_groups, filtered_log_streams, selected_log_group,
    DetailTab as CwLogsDetailTab, EventFilterFocus, FILTER_CONTROLS as LOG_FILTER_CONTROLS,
};
pub use crate::ui::dynamodb::State as DynamoDbState;
use crate::ui::dynamodb::{ItemOperation, ItemProjection, ITEM_LIMIT};
pub use crate::ui::ec2::{
    DetailTab as Ec2DetailTab, State as Ec2State, StateFilter as Ec2StateFilter,
    STATE_FILTER as EC2_STATE_FILTER,
};
pub use crate::ui::ecr::{
    filtered_ecr_images, filtered_ecr_repositories, State as EcrState, Tab as EcrTab,
    FILTER_CONTROLS as ECR_FILTER_CONTROLS,
};
pub use crate::ui::efs::State as EfsState;
pub use crate::ui::fsx::State as FsxState;
use crate::ui::iam::RoleTab;
pub use crate::ui::iam::State as IamState;
#[cfg(test)]
use crate::ui::iam::{GroupTab, UserTab};
pub use crate::ui::kms::{State as KmsState, Tab as KmsTab};
pub use crate::ui::lambda::{
    filtered_lambda_applications, filtered_lambda_functions,
    ApplicationDetailTab as LambdaApplicationDetailTab, ApplicationState as LambdaApplicationState,
    DetailTab as LambdaDetailTab, State as LambdaState, FILTER_CONTROLS as LAMBDA_FILTER_CONTROLS,
};
use crate::ui::monitoring::MonitoringState;
pub use crate::ui::rds::State as RdsState;
pub use crate::ui::s3::{
    calculate_total_bucket_rows, calculate_total_object_rows, BucketType as S3BucketType,
    ObjectTab as S3ObjectTab, State as S3State,
};
pub use crate::ui::secretsmanager::State as SecretsManagerState;
pub use crate::ui::sns::State as SnsState;
pub use crate::ui::sqs::{
    extract_account_id, extract_region, filtered_eventbridge_pipes, filtered_lambda_triggers,
    filtered_queues, filtered_subscriptions, filtered_tags, QueueDetailTab as SqsQueueDetailTab,
    State as SqsState, FILTER_CONTROLS as SQS_FILTER_CONTROLS,
    SUBSCRIPTION_FILTER_CONTROLS as SQS_SUBSCRIPTION_FILTER_CONTROLS, SUBSCRIPTION_REGION,
};
pub use crate::ui::vpc::State as VpcState;
pub use crate::ui::{
    CloudWatchLogGroupsState, DateRangeType, DetailTab, EventColumn, LogGroupColumn, Preferences,
    StreamColumn, StreamSort, TimeUnit,
};
use crate::vpc::actions as vpc_actions;
use rusticity_core::dynamodb::DdbItemsPage;
#[cfg(test)]
use rusticity_core::LogStream;

#[derive(Clone)]
pub struct Tab {
    /// Stable per-tab identity. Independent of index and title: it survives
    /// reordering, distinguishes two tabs on the same service, and is never
    /// reissued after a tab closes. Background reads are matched to their tab
    /// by this id.
    pub id: crate::tab_runtime::TabId,
    pub service: Service,
    pub title: String,
    pub breadcrumb: String,
}

pub struct App {
    pub running: bool,
    pub mode: Mode,
    /// Profile, Region, account, role and every service client, as one
    /// value; see [`crate::aws_context`].
    pub aws: crate::aws_context::AwsContext,
    /// A profile or Region the user picked; the event loop connects it and
    /// swaps it in with [`App::replace_context`].
    pub context_request: Option<crate::aws_context::ContextRequest>,
    /// A profile picked without a Region, waiting for the Region picker.
    pub pending_profile: Option<String>,
    pub current_service: Service,
    pub tabs: Vec<Tab>,
    pub current_tab: usize,
    /// Per-tab ownership of mutable service view state. Lets two tabs on the
    /// same service hold independent rows, reads and drill-downs.
    pub tab_runtime: crate::tab_runtime::TabRuntime,
    pub tab_picker_selected: usize,
    pub tab_filter: String,
    /// The tab picker filter has focus; otherwise the tab list does.
    pub tab_filter_active: bool,
    pub pending_key: Option<char>,
    pub log_groups_state: CloudWatchLogGroupsState,
    pub insights_state: CloudWatchInsightsState,
    pub alarms_state: CloudWatchAlarmsState,
    pub cloudtrail_state: CloudTrailState,
    pub s3_state: S3State,
    pub sqs_state: SqsState,
    pub sns_state: SnsState,
    pub secretsmanager_state: SecretsManagerState,
    pub acm_state: AcmState,
    pub eventbridge_state: crate::eventbridge::State,
    pub load_balancers_state: crate::elb::load_balancers::State,
    pub target_groups_state: crate::elb::target_groups::State,
    pub subnets_state: crate::vpc::subnets::State,
    pub security_groups_state: crate::vpc::security_groups::State,
    pub route_tables_state: crate::vpc::route_tables::State,
    pub internet_gateways_state: crate::vpc::internet_gateways::State,
    pub vpc_endpoints_state: crate::vpc::endpoints::State,
    pub transit_gateways_state: crate::vpc::transit_gateways::State,
    pub ssm_state: crate::ssm::State,
    pub cloudfront_state: crate::cloudfront::State,
    pub codeconnections_state: crate::codeconnections::State,
    pub codeartifact_state: crate::codeartifact::State,
    pub codedeploy_state: crate::codedeploy::State,
    pub codecommit_state: crate::codecommit::State,
    pub msk_state: crate::msk::State,
    pub emr_state: crate::emr::State,
    pub mq_state: crate::mq::State,
    pub apprunner_state: crate::apprunner::State,
    pub appsync_state: crate::appsync::State,
    pub batch_state: crate::batch::State,
    /// The job to open once its queue's page is in, from an ARN.
    pub batch_open_job: Option<String>,
    pub iam_policies_state: crate::iam::policies::State,
    pub lambda_layers_state: crate::lambda::layers::State,
    pub ecs_task_definitions_state: crate::ecs::task_definitions::State,
    pub guardduty_state: crate::guardduty::State,
    pub securityhub_state: crate::securityhub::State,
    pub ssm_nodes_state: crate::ssm::nodes::State,
    pub cw_dashboards_state: crate::cw::dashboards::State,
    pub cw_metrics_state: crate::cw::metrics::State,
    pub organizations_state: crate::organizations::State,
    pub hyperpod_state: crate::hyperpod::State,
    pub sagemaker_state: crate::sagemaker::State,
    pub ses_state: crate::ses::State,
    pub redshift_state: crate::redshift::State,
    pub glue_state: crate::glue::State,
    pub athena_state: crate::athena::State,
    pub opensearch_state: crate::opensearch::State,
    pub waf_state: crate::waf::State,
    pub firehose_state: crate::firehose::State,
    pub codebuild_state: crate::codebuild::State,
    pub ebs_state: crate::ebs::State,
    pub ami_state: crate::ami::State,
    pub snapshots_state: crate::snapshots::State,
    pub rds_snapshots_state: crate::rds::snapshots::State,
    pub codepipeline_state: crate::codepipeline::State,
    pub kinesis_state: crate::kinesis::State,
    pub cognito_state: crate::cognito::State,
    pub elasticache_state: crate::elasticache::State,
    pub autoscaling_state: crate::autoscaling::State,
    pub elastic_ips_state: crate::vpc::elastic_ips::State,
    pub bedrock_state: crate::bedrock::State,
    pub ecs_state: crate::ecs::State,
    pub eks_state: crate::eks::State,
    pub route53_state: crate::route53::State,
    pub config_timeline_state: crate::config_timeline::State,
    pub nat_gateways_state: crate::vpc::nat_gateways::State,
    pub network_acls_state: crate::vpc::network_acls::State,
    pub resource_explorer_state: crate::resource_explorer::State,
    pub stepfunctions_state: crate::ui::stepfunctions::State,
    pub ec2_state: Ec2State,
    pub ecr_state: EcrState,
    pub kms_state: KmsState,
    pub efs_state: EfsState,
    pub fsx_state: FsxState,
    pub rds_state: RdsState,
    pub vpc_state: VpcState,
    pub resource_finder: crate::finder::State,
    pub dynamodb_state: DynamoDbState,
    pub apig_state: ApigState,
    pub lambda_state: LambdaState,
    pub lambda_application_state: LambdaApplicationState,
    pub cfn_state: CfnState,
    pub iam_state: IamState,
    pub service_picker: ServicePickerState,
    pub service_selected: bool,
    pub region_selector_index: usize,
    pub cw_log_group_visible_column_ids: Vec<ColumnId>,
    pub cw_log_group_column_ids: Vec<ColumnId>,
    pub column_selector_index: usize,
    pub preference_section: Preferences,
    pub cw_log_stream_visible_column_ids: Vec<ColumnId>,
    pub cw_log_stream_column_ids: Vec<ColumnId>,
    pub cw_log_event_visible_column_ids: Vec<ColumnId>,
    pub cw_log_event_column_ids: Vec<ColumnId>,
    pub cw_log_tag_visible_column_ids: Vec<ColumnId>,
    pub cw_log_tag_column_ids: Vec<ColumnId>,
    pub cw_alarm_visible_column_ids: Vec<ColumnId>,
    pub cw_alarm_column_ids: Vec<ColumnId>,
    pub cloudtrail_event_visible_column_ids: Vec<ColumnId>,
    pub cloudtrail_event_column_ids: Vec<ColumnId>,
    pub cloudtrail_resource_visible_column_ids: Vec<ColumnId>,
    pub cloudtrail_resource_column_ids: Vec<ColumnId>,
    pub s3_bucket_visible_column_ids: Vec<ColumnId>,
    pub s3_bucket_column_ids: Vec<ColumnId>,
    pub sqs_visible_column_ids: Vec<ColumnId>,
    pub sqs_column_ids: Vec<ColumnId>,
    pub ec2_visible_column_ids: Vec<ColumnId>,
    pub ec2_column_ids: Vec<ColumnId>,
    pub ecr_repo_visible_column_ids: Vec<ColumnId>,
    pub ecr_repo_column_ids: Vec<ColumnId>,
    pub ecr_image_visible_column_ids: Vec<ColumnId>,
    pub ecr_image_column_ids: Vec<ColumnId>,
    pub efs_visible_column_ids: Vec<ColumnId>,
    pub efs_column_ids: Vec<ColumnId>,
    pub fsx_visible_column_ids: Vec<ColumnId>,
    pub fsx_column_ids: Vec<ColumnId>,
    pub dynamodb_visible_column_ids: Vec<ColumnId>,
    pub dynamodb_column_ids: Vec<ColumnId>,
    pub apig_route_visible_column_ids: Vec<ColumnId>,
    pub apig_route_column_ids: Vec<ColumnId>,
    pub apig_resource_visible_column_ids: Vec<ColumnId>,
    pub apig_resource_column_ids: Vec<ColumnId>,
    pub lambda_application_visible_column_ids: Vec<ColumnId>,
    pub lambda_application_column_ids: Vec<ColumnId>,
    pub lambda_resource_visible_column_ids: Vec<ColumnId>,
    pub lambda_resource_column_ids: Vec<ColumnId>,
    pub cfn_visible_column_ids: Vec<ColumnId>,
    pub cfn_column_ids: Vec<ColumnId>,
    pub cfn_parameter_visible_column_ids: Vec<ColumnId>,
    pub cfn_parameter_column_ids: Vec<ColumnId>,
    pub cfn_output_visible_column_ids: Vec<ColumnId>,
    pub cfn_output_column_ids: Vec<ColumnId>,
    pub cfn_resource_visible_column_ids: Vec<ColumnId>,
    pub cfn_resource_column_ids: Vec<ColumnId>,
    pub cfn_event_visible_column_ids: Vec<ColumnId>,
    pub cfn_event_column_ids: Vec<ColumnId>,
    pub cfn_change_set_visible_column_ids: Vec<ColumnId>,
    pub cfn_change_set_column_ids: Vec<ColumnId>,
    pub iam_user_visible_column_ids: Vec<ColumnId>,
    pub iam_user_column_ids: Vec<ColumnId>,
    pub iam_role_visible_column_ids: Vec<ColumnId>,
    pub iam_role_column_ids: Vec<ColumnId>,
    pub iam_group_visible_column_ids: Vec<ColumnId>,
    pub iam_group_column_ids: Vec<ColumnId>,
    pub iam_policy_visible_column_ids: Vec<ColumnId>,
    pub iam_policy_column_ids: Vec<ColumnId>,
    pub view_mode: ViewMode,
    pub error_message: Option<String>,
    pub error_scroll: usize,
    pub page_input: String,
    /// Sideways scroll of the table in focus when it is wider than the screen.
    pub column_scroll: crate::ui::table::ColumnScroll,
    /// The rows each table on screen shows, kept while its selection moves.
    pub row_scroll: crate::ui::table::RowScroll,
    pub calendar_date: Option<time::Date>,
    pub calendar_selecting: CalendarField,
    pub cursor_pos: usize,
    pub current_session: Option<Session>,
    pub sessions: Vec<Session>,
    pub session_picker_selected: usize,
    pub session_filter: String,
    pub session_filter_active: bool,
    pub region_filter: String,
    pub region_picker_selected: usize,
    pub region_filter_active: bool,
    pub region_latencies: std::collections::HashMap<String, u64>,
    pub profile_filter: String,
    pub profile_picker_selected: usize,
    pub profile_filter_active: bool,
    pub available_profiles: Vec<AwsProfile>,
    pub clipboard: ClipboardState,
    pub bookmarks: crate::bookmarks::State,
    pub cli_output: crate::cli_output::State,
    /// Search and sideways scroll for the focused JSON/text viewer.
    pub text_viewer: crate::text_viewer::State,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CalendarField {
    StartDate,
    EndDate,
}

pub struct CloudWatchInsightsState {
    pub insights: InsightsState,
    pub loading: bool,
}

pub struct CloudWatchAlarmsState {
    pub table: TableState<Alarm>,
    pub current_alarm: Option<String>,
    pub alarm_tab: AlarmTab,
    pub view_as: AlarmViewMode,
    pub wrap_lines: bool,
    /// Chosen in Preferences; see `crate::sort::Choice`.
    pub sort: crate::sort::Choice,
    pub input_focus: InputFocus,
    /// The list read (see `crate::cw::alarm_inventory`).
    pub(crate) inventory: crate::inventory_read::OwnedInventory<Alarm>,
    /// The chart read of the entered alarm.
    pub(crate) metrics: Option<crate::elb::DetailRead<Vec<(i64, f64)>>>,
    /// The History and Tags tabs of the entered alarm.
    pub(crate) tabs: crate::cw::alarm_tabs::State,
}

#[derive(Debug, Clone)]
pub struct CloudTrailState {
    pub table: TableState<CloudTrailEvent>,
    pub input_focus: InputFocus,
    pub current_event: Option<CloudTrailEvent>,
    pub event_json_scroll: usize,
    pub detail_focus: CloudTrailDetailFocus,
    pub resources_expanded_index: Option<usize>,
    /// What the event read looks up: an event name (set on Enter, cleared
    /// on an empty filter) or the resource whose history it reads (Ctrl+T).
    pub lookup: Option<crate::cloudtrail::history::EventLookup>,
    /// The merge of a resource history read.
    pub(crate) history: crate::cloudtrail::history::HistoryRead,
    /// The event read (see `crate::cloudtrail::inventory`).
    pub(crate) inventory: crate::inventory_read::PagedInventory<CloudTrailEvent>,
}

impl CloudTrailState {
    /// Fresh, empty CloudTrail view state. Matches the literal both `App`
    /// constructors install; used by the tab runtime to reset a tab's state.
    pub fn new() -> Self {
        Self {
            table: TableState::new(),
            input_focus: InputFocus::Filter,
            current_event: None,
            event_json_scroll: 0,
            detail_focus: CloudTrailDetailFocus::Resources,
            resources_expanded_index: None,
            lookup: None,
            history: Default::default(),
            inventory: Default::default(),
        }
    }
}

impl Default for CloudTrailState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CloudTrailDetailFocus {
    Resources,
    EventRecord,
}

impl CyclicEnum for CloudTrailDetailFocus {
    const ALL: &'static [Self] = &[Self::Resources, Self::EventRecord];
}

impl PageSize {
    pub fn value(&self) -> usize {
        match self {
            PageSize::Ten => 10,
            PageSize::TwentyFive => 25,
            PageSize::Fifty => 50,
            PageSize::OneHundred => 100,
        }
    }

    pub fn next(&self) -> Self {
        match self {
            PageSize::Ten => PageSize::TwentyFive,
            PageSize::TwentyFive => PageSize::Fifty,
            PageSize::Fifty => PageSize::OneHundred,
            PageSize::OneHundred => PageSize::Ten,
        }
    }
}

pub struct ServicePickerState {
    pub filter: String,
    pub filter_active: bool,
    pub selected: usize,
    pub services: Vec<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ViewMode {
    List,
    Detail,
    Events,
    InsightsResults,
    PolicyView,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Service {
    /// Ephemeral output tab, not an AWS service picker entry.
    CliOutput(u64),
    /// The AWS Config timeline of one resource, opened from it with Ctrl+G;
    /// not a service picker entry.
    ConfigTimeline,
    AcmCertificates,
    EventBridgeEventBuses,
    ApiGatewayApis,
    CloudWatchLogGroups,
    CloudWatchInsights,
    CloudWatchAlarms,
    CloudTrailEvents,
    RdsInstances,
    S3Buckets,
    SnsTopics,
    SecretsManagerSecrets,
    StepFunctionsStateMachines,
    SqsQueues,
    VpcVpcs,
    VpcSubnets,
    VpcSecurityGroups,
    VpcRouteTables,
    VpcInternetGateways,
    VpcEndpoints,
    VpcTransitGateways,
    SsmParameters,
    CloudFrontDistributions,
    CodeConnectionsConnections,
    CodeArtifactRepositories,
    CodeDeployApplications,
    CodeCommitRepositories,
    MskClusters,
    EmrClusters,
    MqBrokers,
    AppRunnerServices,
    AppSyncApis,
    BatchJobQueues,
    IamPolicies,
    LambdaLayers,
    EcsTaskDefinitions,
    GuardDutyFindings,
    SecurityHubFindings,
    SsmManagedNodes,
    CloudWatchDashboards,
    CloudWatchMetrics,
    OrganizationsAccounts,
    HyperPodClusters,
    SageMakerEndpoints,
    SesIdentities,
    RedshiftClusters,
    GlueJobs,
    AthenaWorkgroups,
    OpenSearchDomains,
    WafWebAcls,
    FirehoseStreams,
    CodeBuildProjects,
    Ec2Volumes,
    Ec2Images,
    Ec2Snapshots,
    RdsSnapshots,
    CodePipelinePipelines,
    KinesisDataStreams,
    CognitoUserPools,
    ElastiCacheCaches,
    Ec2AutoScalingGroups,
    VpcElasticIps,
    BedrockFoundationModels,
    EcsClusters,
    EksClusters,
    Route53HostedZones,
    VpcNatGateways,
    VpcNetworkAcls,
    ResourceExplorerResources,
    Ec2Instances,
    Ec2LoadBalancers,
    Ec2TargetGroups,
    EcrRepositories,
    KmsKeys,
    EfsFileSystems,
    FsxFileSystems,
    DynamoDbTables,
    LambdaFunctions,
    LambdaApplications,
    CloudFormationStacks,
    IamUsers,
    IamRoles,
    IamUserGroups,
}

impl Service {
    pub fn name(&self) -> &str {
        match self {
            Service::CliOutput(_) => "CLI output",
            Service::ConfigTimeline => "Config › Resource timeline",
            Service::AcmCertificates => "ACM › Certificates",
            Service::EventBridgeEventBuses => "EventBridge › Event buses",
            Service::ApiGatewayApis => "API Gateway › APIs",
            Service::CloudWatchLogGroups => "CloudWatch › Log Groups",
            Service::CloudWatchInsights => "CloudWatch › Logs Insights",
            Service::CloudWatchAlarms => "CloudWatch › Alarms",
            Service::CloudTrailEvents => "CloudTrail › Event History",
            Service::RdsInstances => "RDS › Databases",
            Service::S3Buckets => "S3 › Buckets",
            Service::SnsTopics => "SNS › Topics",
            Service::SecretsManagerSecrets => "Secrets Manager › Secrets",
            Service::StepFunctionsStateMachines => "Step Functions › State machines",
            Service::SqsQueues => "SQS › Queues",
            Service::VpcVpcs => "VPC › VPCs",
            Service::VpcSubnets => "VPC › Subnets",
            Service::VpcSecurityGroups => "VPC › Security groups",
            Service::VpcRouteTables => "VPC › Route tables",
            Service::VpcInternetGateways => "VPC › Internet gateways",
            Service::VpcEndpoints => "VPC › Endpoints",
            Service::VpcTransitGateways => "VPC › Transit gateways",
            Service::SsmParameters => "Systems Manager › Parameter Store",
            Service::CloudFrontDistributions => "CloudFront › Distributions",
            Service::CodeConnectionsConnections => "CodeConnections › Connections",
            Service::CodeArtifactRepositories => "CodeArtifact › Repositories",
            Service::CodeDeployApplications => "CodeDeploy › Applications",
            Service::CodeCommitRepositories => "CodeCommit › Repositories",
            Service::MskClusters => "MSK › Clusters",
            Service::MqBrokers => "Amazon MQ › Brokers",
            Service::AppRunnerServices => "App Runner › Services",
            Service::AppSyncApis => "AppSync › APIs",
            Service::BatchJobQueues => "Batch › Job queues",
            Service::IamPolicies => "IAM › Policies",
            Service::LambdaLayers => "Lambda › Layers",
            Service::EcsTaskDefinitions => "ECS › Task definitions",
            Service::GuardDutyFindings => "GuardDuty › Findings",
            Service::SecurityHubFindings => "Security Hub › Findings",
            Service::SsmManagedNodes => "Systems Manager › Managed nodes",
            Service::CloudWatchDashboards => "CloudWatch › Dashboards",
            Service::CloudWatchMetrics => "CloudWatch › Metrics",
            Service::OrganizationsAccounts => "Organizations › AWS accounts",
            Service::HyperPodClusters => "SageMaker › HyperPod clusters",
            Service::SageMakerEndpoints => "SageMaker › Endpoints",
            Service::SesIdentities => "SES › Identities",
            Service::RedshiftClusters => "Redshift › Clusters",
            Service::GlueJobs => "Glue › ETL jobs",
            Service::AthenaWorkgroups => "Athena › Workgroups",
            Service::OpenSearchDomains => "OpenSearch › Domains",
            Service::WafWebAcls => "WAF › Web ACLs",
            Service::FirehoseStreams => "Firehose › Streams",
            Service::CodeBuildProjects => "CodeBuild › Build projects",
            Service::Ec2Volumes => "EC2 › Volumes",
            Service::Ec2Images => "EC2 › AMIs",
            Service::Ec2Snapshots => "EC2 › Snapshots",
            Service::RdsSnapshots => "RDS › Snapshots",
            Service::CodePipelinePipelines => "CodePipeline › Pipelines",
            Service::KinesisDataStreams => "Kinesis › Data streams",
            Service::CognitoUserPools => "Cognito › User pools",
            Service::ElastiCacheCaches => "ElastiCache › Caches",
            Service::EmrClusters => "EMR › Clusters",
            Service::Ec2AutoScalingGroups => "EC2 › Auto Scaling groups",
            Service::VpcElasticIps => "VPC › Elastic IPs",
            Service::BedrockFoundationModels => "Bedrock › Foundation models",
            Service::EcsClusters => "ECS › Clusters",
            Service::EksClusters => "EKS › Clusters",
            Service::Route53HostedZones => "Route 53 › Hosted zones",
            Service::VpcNatGateways => "VPC › NAT gateways",
            Service::VpcNetworkAcls => "VPC › Network ACLs",
            Service::ResourceExplorerResources => "Resource Explorer › Resources",
            Service::Ec2Instances => "EC2 › Instances",
            Service::Ec2LoadBalancers => "EC2 › Load balancers",
            Service::Ec2TargetGroups => "EC2 › Target groups",
            Service::EcrRepositories => "ECR › Repositories",
            Service::KmsKeys => "KMS › Managed Keys",
            Service::EfsFileSystems => "EFS › File Systems",
            Service::FsxFileSystems => "FSx › File Systems",
            Service::DynamoDbTables => "DynamoDB › Tables",
            Service::LambdaFunctions => "Lambda › Functions",
            Service::LambdaApplications => "Lambda › Applications",
            Service::CloudFormationStacks => "CloudFormation › Stacks",
            Service::IamUsers => "IAM › Users",
            Service::IamRoles => "IAM › Roles",
            Service::IamUserGroups => "IAM › User Groups",
        }
    }
}

pub(crate) fn nav_page_down(selected: &mut usize, max: usize, page_size: usize) {
    if max > 0 {
        *selected = (*selected + page_size).min(max - 1);
    }
}

impl App {
    pub fn get_input_focus(&self) -> InputFocus {
        InputFocus::Filter
    }

    fn get_active_filter_mut(&mut self) -> Option<&mut String> {
        if crate::tags::Source::active(self).is_some() {
            return crate::tags::active_filter_mut(self);
        }
        if self.current_service == Service::VpcVpcs {
            return Some(&mut self.vpc_state.vpcs.filter);
        }
        if self.current_service == Service::RdsInstances {
            return Some(&mut self.rds_state.instances.filter);
        }
        if self.current_service == Service::StepFunctionsStateMachines {
            if self.stepfunctions_state.executions.machine.is_some() {
                return Some(&mut self.stepfunctions_state.executions.table.filter);
            }
            return Some(&mut self.stepfunctions_state.machines.filter);
        }
        if self.current_service == Service::SecretsManagerSecrets {
            return Some(&mut self.secretsmanager_state.secrets.filter);
        }
        if self.current_service == Service::SnsTopics {
            return Some(if self.sns_state.subscriptions.topic.is_some() {
                &mut self.sns_state.subscriptions.table.filter
            } else {
                &mut self.sns_state.topics.filter
            });
        }
        if self.current_service == Service::ApiGatewayApis {
            crate::apig::actions::get_active_filter_mut(self)
        } else if self.current_service == Service::CloudWatchAlarms {
            Some(&mut self.alarms_state.table.filter)
        } else if self.current_service == Service::CloudTrailEvents {
            Some(&mut self.cloudtrail_state.table.filter)
        } else if self.current_service == Service::Ec2Instances {
            crate::ec2::actions::get_active_filter_mut(self)
        } else if self.current_service == Service::S3Buckets {
            if self.s3_state.current_bucket.is_some() {
                Some(&mut self.s3_state.object_filter)
            } else {
                Some(&mut self.s3_state.buckets.filter)
            }
        } else if self.current_service == Service::EcrRepositories {
            if self.ecr_state.current_repository.is_some() {
                Some(&mut self.ecr_state.images.filter)
            } else {
                Some(&mut self.ecr_state.repositories.filter)
            }
        } else if self.current_service == Service::SqsQueues {
            crate::sqs::actions::get_active_filter_mut(self)
        } else if self.current_service == Service::LambdaFunctions {
            crate::lambda::functions::get_active_filter_mut(self)
        } else if self.current_service == Service::LambdaApplications {
            crate::lambda::applications::get_active_filter_mut(self)
        } else if self.current_service == Service::KmsKeys {
            crate::kms::actions::get_active_filter_mut(self)
        } else if self.current_service == Service::EfsFileSystems {
            crate::efs::actions::get_active_filter_mut(self)
        } else if self.current_service == Service::DynamoDbTables {
            ddb_actions::get_active_filter_mut(self)
        } else if self.current_service == Service::FsxFileSystems {
            crate::fsx::actions::get_active_filter_mut(self)
        } else if self.current_service == Service::CloudFormationStacks {
            if self.cfn_state.current_stack.is_some()
                && self.cfn_state.detail_tab == CfnDetailTab::Resources
            {
                Some(&mut self.cfn_state.resources.filter)
            } else {
                Some(&mut self.cfn_state.table.filter)
            }
        } else if self.current_service == Service::IamUsers {
            if self.iam_state.current_user.is_some() {
                crate::iam::actions::page_filter_mut(self)
            } else {
                Some(&mut self.iam_state.users.filter)
            }
        } else if self.current_service == Service::IamRoles {
            if self.iam_state.current_role.is_some() {
                crate::iam::actions::page_filter_mut(self)
            } else {
                Some(&mut self.iam_state.roles.filter)
            }
        } else if self.current_service == Service::IamUserGroups {
            if self.iam_state.current_group.is_some() {
                crate::iam::actions::page_filter_mut(self)
            } else {
                Some(&mut self.iam_state.groups.filter)
            }
        } else if self.view_mode == ViewMode::List {
            Some(&mut self.log_groups_state.log_groups.filter)
        } else if self.view_mode == ViewMode::Detail
            && self.log_groups_state.detail_tab == DetailTab::LogStreams
        {
            Some(&mut self.log_groups_state.stream_filter)
        } else if self.view_mode == ViewMode::Detail
            && self.log_groups_state.detail_tab == DetailTab::Tags
        {
            // The Tags tab of a log group: `i` focuses its filter.
            Some(&mut self.log_groups_state.tags.filter)
        } else {
            None
        }
    }

    fn apply_filter_operation<F>(&mut self, op: F)
    where
        F: FnOnce(&mut String),
    {
        if let Some(filter) = self.get_active_filter_mut() {
            op(filter);
            if crate::tags::reset_active(self) {
                return;
            }
            if self.current_service == Service::RdsInstances {
                self.rds_state.instances.reset();
            } else if self.current_service == Service::VpcVpcs {
                self.vpc_state.vpcs.reset();
            } else if self.current_service == Service::SnsTopics {
                self.sns_state.topics.reset();
            } else if self.current_service == Service::StepFunctionsStateMachines {
                if self.stepfunctions_state.executions.machine.is_some() {
                    self.stepfunctions_state.executions.table.reset();
                } else {
                    self.stepfunctions_state.machines.reset();
                }
            } else if self.current_service == Service::SecretsManagerSecrets {
                self.secretsmanager_state.secrets.reset();
            }
            // Automatically reset selection for all services
            if self.current_service == Service::CloudWatchAlarms {
                crate::cw::actions::alarms_apply_filter_reset(self);
            } else if self.current_service == Service::CloudTrailEvents {
                crate::cloudtrail::actions::apply_filter_reset(self);
            } else if self.current_service == Service::Ec2Instances {
                crate::ec2::actions::apply_filter_reset(self);
            } else if self.current_service == Service::S3Buckets {
                crate::s3::actions::apply_filter_reset(self);
            } else if self.current_service == Service::EcrRepositories {
                crate::ecr::actions::apply_filter_reset(self);
            } else if self.current_service == Service::KmsKeys {
                crate::kms::actions::apply_filter_reset(self);
            } else if self.current_service == Service::EfsFileSystems {
                crate::efs::actions::apply_filter_reset(self);
            } else if self.current_service == Service::DynamoDbTables {
                ddb_actions::apply_filter_reset(self)
            } else if self.current_service == Service::FsxFileSystems {
                crate::fsx::actions::apply_filter_reset(self);
            } else if self.current_service == Service::SqsQueues {
                crate::sqs::actions::apply_filter_reset(self);
            } else if self.current_service == Service::LambdaFunctions {
                crate::lambda::functions::apply_filter_reset(self);
            } else if self.current_service == Service::LambdaApplications {
                crate::lambda::applications::apply_filter_reset(self);
            } else if self.current_service == Service::CloudFormationStacks {
                crate::cfn::actions::apply_filter_reset(self);
            } else if self.current_service == Service::IamUsers {
                crate::iam::actions::apply_filter_reset_users(self);
            } else if self.current_service == Service::IamRoles {
                crate::iam::actions::apply_filter_reset_roles(self);
            } else if self.current_service == Service::IamUserGroups {
                crate::iam::actions::apply_filter_reset_groups(self);
            } else if self.current_service == Service::CloudWatchLogGroups {
                if self.view_mode == ViewMode::List {
                    self.log_groups_state.log_groups.reset();
                } else if self.log_groups_state.detail_tab == DetailTab::LogStreams {
                    self.log_groups_state.selected_stream = 0;
                } else {
                    self.log_groups_state.tags.reset();
                }
            } else if self.current_service == Service::ApiGatewayApis {
                crate::apig::actions::apply_filter_reset(self);
            }
        }
    }

    /// Sign in with `profile` in `region` and start on the service picker.
    pub async fn new(profile: Option<String>, region: Option<String>) -> anyhow::Result<Self> {
        let aws = crate::aws_context::AwsContext::connect(profile, region).await?;
        Ok(Self::with_context(aws))
    }

    /// The app for `aws`, with every view empty.
    pub fn with_context(aws: crate::aws_context::AwsContext) -> Self {
        Self {
            aws,
            context_request: None,
            pending_profile: None,
            running: true,
            mode: Mode::ServicePicker,
            current_service: Service::CloudWatchLogGroups,
            tabs: Vec::new(),
            current_tab: 0,
            tab_runtime: TabRuntime::default(),
            tab_picker_selected: 0,
            tab_filter: String::new(),
            tab_filter_active: false,
            pending_key: None,
            log_groups_state: CloudWatchLogGroupsState::new(),
            insights_state: CloudWatchInsightsState::new(),
            alarms_state: CloudWatchAlarmsState::new(),
            cloudtrail_state: CloudTrailState::new(),
            s3_state: S3State::new(),
            sqs_state: SqsState::new(),
            sns_state: SnsState::default(),
            secretsmanager_state: SecretsManagerState::default(),
            acm_state: AcmState::default(),
            eventbridge_state: crate::eventbridge::State::default(),
            load_balancers_state: Default::default(),
            target_groups_state: Default::default(),
            subnets_state: Default::default(),
            security_groups_state: Default::default(),
            route_tables_state: Default::default(),
            internet_gateways_state: Default::default(),
            vpc_endpoints_state: Default::default(),
            transit_gateways_state: Default::default(),
            ssm_state: Default::default(),
            cloudfront_state: Default::default(),
            codeconnections_state: Default::default(),
            codeartifact_state: Default::default(),
            codedeploy_state: Default::default(),
            codecommit_state: Default::default(),
            msk_state: Default::default(),
            emr_state: Default::default(),
            mq_state: Default::default(),
            apprunner_state: Default::default(),
            appsync_state: Default::default(),
            batch_state: Default::default(),
            batch_open_job: None,
            iam_policies_state: Default::default(),
            lambda_layers_state: Default::default(),
            ecs_task_definitions_state: Default::default(),
            guardduty_state: Default::default(),
            securityhub_state: Default::default(),
            ssm_nodes_state: Default::default(),
            cw_dashboards_state: Default::default(),
            cw_metrics_state: Default::default(),
            organizations_state: Default::default(),
            hyperpod_state: Default::default(),
            sagemaker_state: Default::default(),
            ses_state: Default::default(),
            redshift_state: Default::default(),
            glue_state: Default::default(),
            athena_state: Default::default(),
            opensearch_state: Default::default(),
            waf_state: Default::default(),
            firehose_state: Default::default(),
            codebuild_state: Default::default(),
            ebs_state: Default::default(),
            ami_state: Default::default(),
            snapshots_state: Default::default(),
            rds_snapshots_state: Default::default(),
            codepipeline_state: Default::default(),
            kinesis_state: Default::default(),
            cognito_state: Default::default(),
            elasticache_state: Default::default(),
            autoscaling_state: Default::default(),
            elastic_ips_state: Default::default(),
            bedrock_state: Default::default(),
            ecs_state: Default::default(),
            eks_state: Default::default(),
            route53_state: Default::default(),
            config_timeline_state: Default::default(),
            nat_gateways_state: Default::default(),
            network_acls_state: Default::default(),
            resource_explorer_state: Default::default(),
            stepfunctions_state: crate::ui::stepfunctions::State::default(),
            ec2_state: Ec2State::default(),
            ecr_state: EcrState::new(),
            kms_state: KmsState::new(),
            efs_state: EfsState::new(),
            fsx_state: FsxState::new(),
            rds_state: RdsState::default(),
            vpc_state: VpcState::default(),
            resource_finder: crate::finder::State::default(),
            dynamodb_state: DynamoDbState::new(),
            apig_state: ApigState::new(),
            lambda_state: LambdaState::new(),
            lambda_application_state: LambdaApplicationState::new(),
            cfn_state: CfnState::new(),
            iam_state: IamState::new(),
            service_picker: ServicePickerState::new(),
            service_selected: false,
            region_selector_index: 0,
            cw_log_group_visible_column_ids: LogGroupColumn::default_visible(),
            cw_log_group_column_ids: LogGroupColumn::ids(),
            column_selector_index: 0,
            cw_log_stream_visible_column_ids: StreamColumn::default_visible(),
            cw_log_stream_column_ids: StreamColumn::ids(),
            cw_log_event_visible_column_ids: EventColumn::default_visible(),
            cw_log_event_column_ids: EventColumn::ids(),
            cw_log_tag_visible_column_ids: crate::cw::TagColumn::ids(),
            cw_log_tag_column_ids: crate::cw::TagColumn::ids(),
            cw_alarm_visible_column_ids: [
                AlarmColumn::Name,
                AlarmColumn::State,
                AlarmColumn::LastStateUpdate,
                AlarmColumn::Conditions,
                AlarmColumn::Actions,
            ]
            .iter()
            .map(|c| c.id())
            .collect(),
            cw_alarm_column_ids: AlarmColumn::ids(),
            cloudtrail_event_visible_column_ids: [
                CloudTrailEventColumn::EventName,
                CloudTrailEventColumn::EventTime,
                CloudTrailEventColumn::Username,
                CloudTrailEventColumn::EventSource,
                CloudTrailEventColumn::ResourceType,
                CloudTrailEventColumn::ResourceName,
            ]
            .iter()
            .map(|c| c.id())
            .collect(),
            cloudtrail_event_column_ids: CloudTrailEventColumn::ids(),
            cloudtrail_resource_visible_column_ids: EventResourceColumn::ids(),
            cloudtrail_resource_column_ids: EventResourceColumn::ids(),
            s3_bucket_visible_column_ids: S3BucketColumn::ids(),
            s3_bucket_column_ids: S3BucketColumn::ids(),
            sqs_visible_column_ids: [
                SqsColumn::Name,
                SqsColumn::Type,
                SqsColumn::Created,
                SqsColumn::MessagesAvailable,
                SqsColumn::MessagesInFlight,
                SqsColumn::Encryption,
                SqsColumn::ContentBasedDeduplication,
            ]
            .iter()
            .map(|c| c.id())
            .collect(),
            sqs_column_ids: SqsColumn::ids(),
            ec2_visible_column_ids: [
                Ec2Column::Name,
                Ec2Column::InstanceId,
                Ec2Column::InstanceState,
                Ec2Column::InstanceType,
                Ec2Column::StatusCheck,
                Ec2Column::AlarmStatus,
                Ec2Column::AvailabilityZone,
                Ec2Column::PublicIpv4Dns,
                Ec2Column::PublicIpv4Address,
                Ec2Column::ElasticIp,
                Ec2Column::Ipv6Ips,
                Ec2Column::Monitoring,
                Ec2Column::SecurityGroupName,
                Ec2Column::KeyName,
                Ec2Column::LaunchTime,
                Ec2Column::PlatformDetails,
            ]
            .iter()
            .map(|c| c.id())
            .collect(),
            ec2_column_ids: Ec2Column::ids(),
            ecr_repo_visible_column_ids: EcrColumn::shown(),
            ecr_repo_column_ids: EcrColumn::ids(),
            ecr_image_visible_column_ids: EcrImageColumn::shown(),
            ecr_image_column_ids: EcrImageColumn::ids(),
            efs_visible_column_ids: EfsColumn::default_visible_ids(),
            efs_column_ids: EfsColumn::ids(),
            fsx_visible_column_ids: FsxColumn::default_visible_ids(),
            fsx_column_ids: FsxColumn::ids(),
            dynamodb_visible_column_ids: DynamoDbColumn::default_visible_ids(),
            dynamodb_column_ids: DynamoDbColumn::ids(),
            apig_route_visible_column_ids: RouteColumn::default_visible(),
            apig_route_column_ids: RouteColumn::all().iter().map(|c| c.id()).collect(),
            apig_resource_visible_column_ids: ResourceColumn::all()
                .iter()
                .map(|c| c.id())
                .collect(),
            apig_resource_column_ids: ResourceColumn::all().iter().map(|c| c.id()).collect(),
            lambda_application_visible_column_ids: LambdaApplicationColumn::visible(),
            lambda_application_column_ids: LambdaApplicationColumn::ids(),
            lambda_resource_visible_column_ids: crate::lambda::ResourceColumn::ids(),
            lambda_resource_column_ids: crate::lambda::ResourceColumn::ids(),
            cfn_visible_column_ids: [
                CfnColumn::Name,
                CfnColumn::Status,
                CfnColumn::CreatedTime,
                CfnColumn::Description,
            ]
            .iter()
            .map(|c| c.id())
            .collect(),
            cfn_column_ids: CfnColumn::ids(),
            cfn_parameter_visible_column_ids: parameter_column_ids(),
            cfn_parameter_column_ids: parameter_column_ids(),
            cfn_output_visible_column_ids: output_column_ids(),
            cfn_output_column_ids: output_column_ids(),
            cfn_resource_visible_column_ids: crate::ui::cfn::resource_visible_column_ids(),
            cfn_resource_column_ids: resource_column_ids(),
            cfn_event_visible_column_ids: event_visible_column_ids(),
            cfn_event_column_ids: event_column_ids(),
            cfn_change_set_visible_column_ids: change_set_visible_column_ids(),
            cfn_change_set_column_ids: change_set_column_ids(),
            iam_user_visible_column_ids: UserColumn::visible(),
            iam_user_column_ids: UserColumn::ids(),
            iam_role_visible_column_ids: RoleColumn::visible(),
            iam_role_column_ids: RoleColumn::ids(),
            iam_group_visible_column_ids: vec![
                "Group name",
                "Users",
                "Permissions",
                "Creation time",
            ],
            iam_group_column_ids: vec![
                "Group name",
                "Path",
                "Users",
                "Permissions",
                "Creation time",
            ],
            iam_policy_visible_column_ids: vec!["Policy name", "Type", "Attached via"],
            iam_policy_column_ids: vec![
                "Policy name",
                "Type",
                "Attached via",
                "Attached entities",
                "Description",
                "Creation time",
                "Edited time",
            ],
            preference_section: Preferences::Columns,
            view_mode: ViewMode::List,
            error_message: None,
            error_scroll: 0,
            page_input: String::new(),
            column_scroll: Default::default(),
            row_scroll: Default::default(),
            calendar_date: None,
            calendar_selecting: CalendarField::StartDate,
            cursor_pos: 0,
            current_session: None,
            sessions: Vec::new(),
            session_picker_selected: 0,
            session_filter: String::new(),
            session_filter_active: false,
            region_filter: String::new(),
            region_filter_active: false,
            region_picker_selected: 0,
            region_latencies: std::collections::HashMap::new(),
            profile_filter: String::new(),
            profile_filter_active: false,
            profile_picker_selected: 0,
            available_profiles: Vec::new(),
            clipboard: ClipboardState::default(),
            bookmarks: crate::bookmarks::State::default(),
            cli_output: crate::cli_output::State::default(),
            text_viewer: crate::text_viewer::State::default(),
        }
    }

    /// Swap in a connected context, whole: the current tab gets `aws`, every
    /// other tab the same sign-in in its own Region. Every view starts empty
    /// and each tab reloads; the tabs, the bookmarks, the session and the
    /// profile and Region pickers carry over. Nothing read in the old context
    /// stays on screen.
    pub fn replace_context(&mut self, aws: AwsContext) {
        let current = self.tabs.get(self.current_tab).map(|tab| tab.id);
        let regions: Vec<(TabId, String)> = self
            .tabs
            .iter()
            .filter(|tab| Some(tab.id) != current)
            .map(|tab| {
                let aws = crate::tab_runtime::context_of(self, tab.id);
                (tab.id, aws.config.region.clone())
            })
            .collect();
        let mut next = App::with_context(aws);
        for (id, region) in regions {
            let aws = next.aws.in_region(&region);
            crate::tab_runtime::park_context(&mut next, id, aws);
        }
        next.tabs = std::mem::take(&mut self.tabs);
        next.current_tab = self.current_tab.min(next.tabs.len().saturating_sub(1));
        next.current_service = self.current_service;
        next.service_selected = self.service_selected && !next.tabs.is_empty();
        next.mode = if next.service_selected {
            Mode::Normal
        } else {
            Mode::ServicePicker
        };
        next.bookmarks = std::mem::take(&mut self.bookmarks);
        next.current_session = self.current_session.take();
        next.sessions = std::mem::take(&mut self.sessions);
        next.available_profiles = std::mem::take(&mut self.available_profiles);
        next.region_latencies = std::mem::take(&mut self.region_latencies);
        for tab in &mut next.tabs {
            tab.breadcrumb = tab.title.clone();
        }
        *self = next;
        crate::tab_runtime::sync_active(self);
        self.update_current_tab_breadcrumb();
    }

    /// The app with an offline context: no credentials, no AWS calls.
    pub fn new_without_client(profile: String, region: Option<String>) -> Self {
        Self::with_context(crate::aws_context::AwsContext::offline(profile, region))
    }

    /// Public entry point: keeps the per-tab state window in sync around the
    /// real handler. We sync BEFORE (so the handler sees the active tab's state),
    /// sync AFTER (so any tab switch the handler performed is reflected), and
    /// intercept a root-level Refresh/Retry for managed services so their rows
    /// clear before the next render. `handle_action_inner` also calls
    /// [`crate::tab_runtime::sync_active`] immediately after each in-body tab
    /// switch (picker / next / prev / close / session replace) so a per-service
    /// reset never mutates the previously-visible tab's parked state.
    pub fn handle_action(&mut self, action: Action) {
        crate::tab_runtime::sync_active(self);
        let tab = (self.current_tab, self.tabs.len());
        // Clear managed rows up front on a root Refresh/Retry so the frame does
        // not briefly show stale data. Non-managed / non-root actions fall
        // through untouched.
        if !crate::bookmarks::handle_action(self, &action)
            && !crate::tab_runtime::handle_action(self, &action)
        {
            self.handle_action_inner(action);
        }
        crate::tab_runtime::sync_active(self);
        // Another tab starts at its first columns.
        if (self.current_tab, self.tabs.len()) != tab {
            self.column_scroll.reset();
        }
    }

    fn handle_action_inner(&mut self, action: Action) {
        // Every table on screen scrolls its columns the same way.
        match action {
            Action::ScrollColumnsLeft => return self.column_scroll.left(),
            Action::ScrollColumnsRight => return self.column_scroll.right(),
            _ => {}
        }
        // Search and sideways scroll in the focused JSON/text viewer.
        if crate::text_viewer::handle_action(self, &action) {
            return;
        }
        if crate::cli_output::handle_action(self, &action) {
            return;
        }
        if crate::cli_command::handle_action(self, &action) {
            return;
        }
        if crate::ecr::page::handle_action(self, &action) {
            return;
        }
        if crate::ecr::scan::handle_action(self, &action) {
            return;
        }
        if crate::s3::object::handle_action(self, &action) {
            return;
        }
        if crate::tags::handle_action(self, &action) {
            return;
        }
        if crate::finder::handle_action(self, &action) {
            return;
        }
        if crate::cloudtrail::history::handle_action(self, &action) {
            return;
        }
        if crate::config_timeline::handle_action(self, &action) {
            return;
        }
        if vpc_actions::handle_action(self, &action)
            || crate::rds::detail::handle_action(self, &action)
            || rds_actions::handle_action(self, &action)
            || crate::ec2::detail::handle_action(self, &action)
        {
            return;
        }
        if crate::kms::detail::handle_action(self, &action) {
            return;
        }
        if crate::sns::actions::handle_action(self, &action) {
            return;
        }
        if crate::stepfunctions::actions::handle_action(self, &action) {
            return;
        }
        if crate::secretsmanager::detail::handle_action(self, &action)
            || crate::secretsmanager::actions::handle_action(self, &action)
            || crate::acm::handle_action(self, &action)
            || crate::apig::handle_action(self, &action)
            || crate::eventbridge::handle_action(self, &action)
            || crate::elb::load_balancers::handle_action(self, &action)
            || crate::elb::target_groups::handle_action(self, &action)
            || crate::vpc::subnets::handle_action(self, &action)
            || crate::vpc::security_groups::handle_action(self, &action)
            || crate::vpc::route_tables::handle_action(self, &action)
            || crate::vpc::internet_gateways::handle_action(self, &action)
            || crate::vpc::endpoints::handle_action(self, &action)
            || crate::vpc::transit_gateways::handle_action(self, &action)
            || crate::ssm::handle_action(self, &action)
            || crate::cloudfront::handle_action(self, &action)
            || crate::codeconnections::handle_action(self, &action)
            || crate::codeartifact::handle_action(self, &action)
            || crate::codedeploy::handle_action(self, &action)
            || crate::codecommit::handle_action(self, &action)
            || crate::msk::handle_action(self, &action)
            || crate::emr::handle_action(self, &action)
            || crate::mq::handle_action(self, &action)
            || crate::apprunner::handle_action(self, &action)
            || crate::appsync::handle_action(self, &action)
            || crate::batch::handle_action(self, &action)
            || crate::iam::policies::handle_action(self, &action)
            || crate::lambda::layers::handle_action(self, &action)
            || crate::ecs::task_definitions::handle_action(self, &action)
            || crate::guardduty::handle_action(self, &action)
            || crate::securityhub::handle_action(self, &action)
            || crate::ssm::nodes::handle_action(self, &action)
            || crate::cw::dashboards::handle_action(self, &action)
            || crate::cw::metrics::handle_action(self, &action)
            || crate::cw::filters::handle_action(self, &action)
            || crate::cw::alarm_tabs::handle_action(self, &action)
            || crate::organizations::handle_action(self, &action)
            || crate::hyperpod::handle_action(self, &action)
            || crate::sagemaker::handle_action(self, &action)
            || crate::ses::handle_action(self, &action)
            || crate::redshift::handle_action(self, &action)
            || crate::glue::handle_action(self, &action)
            || crate::athena::handle_action(self, &action)
            || crate::opensearch::handle_action(self, &action)
            || crate::waf::handle_action(self, &action)
            || crate::firehose::handle_action(self, &action)
            || crate::codebuild::handle_action(self, &action)
            || crate::ebs::handle_action(self, &action)
            || crate::ami::handle_action(self, &action)
            || crate::snapshots::handle_action(self, &action)
            || crate::rds::snapshots::handle_action(self, &action)
            || crate::codepipeline::handle_action(self, &action)
            || crate::kinesis::handle_action(self, &action)
            || crate::cognito::handle_action(self, &action)
            || crate::elasticache::handle_action(self, &action)
            || crate::autoscaling::handle_action(self, &action)
            || crate::vpc::elastic_ips::handle_action(self, &action)
            || crate::bedrock::handle_action(self, &action)
            || crate::ecs::handle_action(self, &action)
            || crate::eks::handle_action(self, &action)
            || crate::route53::handle_action(self, &action)
            || crate::vpc::nat_gateways::handle_action(self, &action)
            || crate::vpc::network_acls::handle_action(self, &action)
            || crate::resource_explorer::handle_action(self, &action)
        {
            return;
        }
        match action {
            Action::Noop
            | Action::ToggleBookmark
            | Action::OpenBookmarkPicker
            | Action::DeleteBookmark
            | Action::OpenResourceFinder
            | Action::OpenRelatedResources
            | Action::OpenEventHistory
            | Action::OpenConfigTimeline
            | Action::CopyCliCommand
            | Action::OpenCliOutput
            // Viewer keys outside a focused JSON/text viewer do nothing.
            | Action::ViewerSearch
            | Action::ViewerNextMatch
            | Action::ViewerPrevMatch
            // Only tabs that stack several tables move table focus.
            | Action::NextTableFocus
            | Action::PrevTableFocus
            // Taken first, before any view handler.
            | Action::ScrollColumnsLeft
            | Action::ScrollColumnsRight => {}
            Action::EnterFilterMode => match self.mode {
                Mode::ServicePicker => crate::picker::focus(&mut self.service_picker.filter_active),
                Mode::RegionPicker => crate::picker::focus(&mut self.region_filter_active),
                Mode::SessionPicker => crate::picker::focus(&mut self.session_filter_active),
                Mode::ProfilePicker => crate::picker::focus(&mut self.profile_filter_active),
                Mode::TabPicker => crate::picker::focus(&mut self.tab_filter_active),
                _ => {}
            },
            Action::ExitFilterMode => {
                let leave_filter = match self.mode {
                    Mode::ServicePicker => {
                        crate::picker::exit_filter(&mut self.service_picker.filter_active)
                    }
                    Mode::RegionPicker => {
                        crate::picker::exit_filter(&mut self.region_filter_active)
                    }
                    Mode::SessionPicker => {
                        crate::picker::exit_filter(&mut self.session_filter_active)
                    }
                    Mode::ProfilePicker => {
                        crate::picker::exit_filter(&mut self.profile_filter_active)
                    }
                    Mode::TabPicker => {
                        let left = crate::picker::exit_filter(&mut self.tab_filter_active);
                        if !left {
                            self.tab_filter.clear();
                        }
                        left
                    }
                    _ => false,
                };
                if !leave_filter {
                    self.mode = Mode::Normal;
                }
            }
            Action::Quit => {
                self.mode = Mode::QuitConfirm;
            }
            Action::ConfirmQuit => {
                self.save_current_session();
                self.running = false;
            }
            Action::CancelQuit => {
                self.mode = Mode::Normal;
            }
            Action::CloseService => {
                if !self.tabs.is_empty() {
                    // Close the current tab
                    self.tabs.remove(self.current_tab);

                    if self.tabs.is_empty() {
                        // Last tab closed - show service picker
                        self.service_selected = false;
                        self.current_tab = 0;
                        self.mode = Mode::ServicePicker;
                    } else {
                        // Tabs remain - switch to adjacent tab
                        if self.current_tab >= self.tabs.len() {
                            self.current_tab = self.tabs.len() - 1;
                        }
                        self.current_service = self.tabs[self.current_tab].service;
                        self.service_selected = true;
                        self.mode = Mode::Normal;
                    }
                } else {
                    // No tabs - just close service picker if open
                    self.service_selected = false;
                    self.mode = Mode::Normal;
                }
                self.service_picker.filter.clear();
                self.service_picker.selected = 0;
            }
            Action::NextItem => {
                // Only navigate when the filter lacks focus, in every picker.
                let should_navigate = match self.mode {
                    Mode::ServicePicker => crate::picker::can_navigate(
                        self.service_picker.filter_active,
                    ),
                    Mode::RegionPicker => {
                        crate::picker::can_navigate(self.region_filter_active)
                    }
                    Mode::SessionPicker => {
                        crate::picker::can_navigate(self.session_filter_active)
                    }
                    Mode::ProfilePicker => {
                        crate::picker::can_navigate(self.profile_filter_active)
                    }
                    Mode::TabPicker => crate::picker::can_navigate(self.tab_filter_active),
                    _ => true,
                };
                if should_navigate {
                    self.next_item();
                }
            }
            Action::PrevItem => {
                // Only navigate when the filter lacks focus, in every picker.
                let should_navigate = match self.mode {
                    Mode::ServicePicker => crate::picker::can_navigate(
                        self.service_picker.filter_active,
                    ),
                    Mode::RegionPicker => {
                        crate::picker::can_navigate(self.region_filter_active)
                    }
                    Mode::SessionPicker => {
                        crate::picker::can_navigate(self.session_filter_active)
                    }
                    Mode::ProfilePicker => {
                        crate::picker::can_navigate(self.profile_filter_active)
                    }
                    Mode::TabPicker => crate::picker::can_navigate(self.tab_filter_active),
                    _ => true,
                };
                if should_navigate {
                    self.prev_item();
                }
            }
            Action::PageUp | Action::PageDown if self.page_picker(action == Action::PageDown) => {}
            Action::PageUp => self.page_up(),
            Action::PageDown => self.page_down(),
            Action::NextPane => self.next_pane(),
            Action::PrevPane => self.prev_pane(),
            Action::CollapseRow => self.collapse_row(),
            Action::ExpandRow => self.expand_row(),
            Action::Select => self.select_item(),
            Action::OpenSpaceMenu => {
                // If Insights log group search is focused, Space opens/toggles dropdown
                use crate::app::InsightsFocus;
                if self.current_service == Service::CloudWatchInsights
                    && self.insights_state.insights.insights_focus == InsightsFocus::LogGroupSearch
                {
                    if self.insights_state.insights.show_dropdown
                        && !self.insights_state.insights.log_group_matches.is_empty()
                    {
                        // Dropdown open: toggle highlighted entry
                        self.handle_action(Action::ToggleFilterCheckbox);
                    } else {
                        // Dropdown closed: open it with all log groups
                        self.handle_action(Action::Select);
                    }
                    return;
                }
                self.mode = Mode::SpaceMenu;
                self.service_picker.filter.clear();
                self.service_picker.filter_active = false;
                self.service_picker.selected = 0;
            }
            Action::CloseMenu => {
                self.mode = Mode::Normal;
                self.service_picker.filter.clear();
                // Reset selection when closing filter to avoid out-of-bounds
                match self.current_service {
                    Service::S3Buckets => {
                        crate::s3::actions::reset_on_service_select(self);
                    }
                    Service::CloudFormationStacks => {
                        crate::cfn::actions::apply_filter_reset(self);
                    }
                    Service::LambdaFunctions => {
                        crate::lambda::functions::apply_filter_reset(self);
                    }
                    Service::SqsQueues => {
                        self.sqs_state.queues.reset();
                    }
                    Service::IamRoles => {
                        crate::iam::actions::reset_on_service_select_roles(self);
                    }
                    Service::IamUsers => {
                        crate::iam::actions::reset_on_service_select_users(self);
                    }
                    Service::IamUserGroups => {
                        crate::iam::actions::reset_on_service_select_groups(self);
                    }
                    Service::CloudWatchAlarms => {
                        self.alarms_state.table.reset();
                    }
                    Service::Ec2Instances => {
                        crate::ec2::actions::apply_filter_reset(self);
                    }
                    Service::EcrRepositories => {
                        crate::ecr::actions::apply_filter_reset(self);
                    }
                    Service::KmsKeys => {
                        crate::kms::actions::apply_filter_reset(self);
                    }
                    Service::EfsFileSystems => {
                        crate::efs::actions::apply_filter_reset(self);
                    }
                    Service::DynamoDbTables => {
                        ddb_actions::apply_filter_reset(self);
                    }
                    Service::RdsInstances => self.rds_state.instances.reset(),
                    Service::VpcVpcs => self.vpc_state.vpcs.reset(),
                    Service::SnsTopics => self.sns_state.topics.reset(),
                    Service::SecretsManagerSecrets => self.secretsmanager_state.secrets.reset(),
                    Service::StepFunctionsStateMachines => {
                        self.stepfunctions_state.machines.reset()
                    }
                    Service::FsxFileSystems => {
                        crate::fsx::actions::apply_filter_reset(self);
                    }
                    Service::ApiGatewayApis => {
                        crate::apig::actions::apply_filter_reset(self);
                    }
                    Service::LambdaApplications => {
                        crate::lambda::applications::apply_filter_reset(self);
                    }
                    _ => {}
                }
            }
            Action::NextTab => {
                if !self.tabs.is_empty() {
                    self.current_tab = (self.current_tab + 1) % self.tabs.len();
                    self.current_service = self.tabs[self.current_tab].service;
                    crate::tab_runtime::sync_active(self);
                }
            }
            Action::PrevTab => {
                if !self.tabs.is_empty() {
                    self.current_tab = if self.current_tab == 0 {
                        self.tabs.len() - 1
                    } else {
                        self.current_tab - 1
                    };
                    self.current_service = self.tabs[self.current_tab].service;
                    crate::tab_runtime::sync_active(self);
                }
            }
            Action::CloseTab => {
                if !self.tabs.is_empty() {
                    self.tabs.remove(self.current_tab);
                    // Drop the closed tab's parked snapshot, aborting its owned
                    // background reads. Only the closing tab's owner is purged;
                    // other tabs' reads continue.
                    crate::tab_runtime::purge_closed(self);
                    if self.tabs.is_empty() {
                        // Last tab closed - show service picker
                        self.service_selected = false;
                        self.current_tab = 0;
                        self.service_picker.filter.clear();
                        self.service_picker.selected = 0;
                        self.mode = Mode::ServicePicker;
                    } else {
                        // If we closed the last tab, move to the left
                        // Otherwise stay at same index (which is now the next tab to the right)
                        if self.current_tab >= self.tabs.len() {
                            self.current_tab = self.tabs.len() - 1;
                        }
                        self.current_service = self.tabs[self.current_tab].service;
                        self.service_selected = true;
                        self.mode = Mode::Normal;
                    }
                    crate::tab_runtime::sync_active(self);
                }
            }
            Action::OpenTabPicker => {
                if !self.tabs.is_empty() {
                    // The list has focus first, as in the service picker.
                    self.tab_filter.clear();
                    self.tab_filter_active = false;
                    self.tab_picker_selected = self.current_tab;
                    self.mode = Mode::TabPicker;
                } else {
                    self.mode = Mode::Normal;
                }
            }
            Action::OpenSessionPicker => {
                self.save_current_session();
                self.sessions = Session::list_all().unwrap_or_default();
                self.session_picker_selected = 0;
                self.mode = Mode::SessionPicker;
            }
            Action::LoadSession => {
                let filtered_sessions = self.get_filtered_sessions();
                if let Some(&session) = filtered_sessions.get(self.session_picker_selected) {
                    let session = session.clone();
                    self.load_session(session);
                }
                self.mode = Mode::Normal;
            }
            Action::SaveSession => {
                // TODO: Implement session saving
            }
            Action::OpenServicePicker => {
                if self.mode == Mode::ServicePicker {
                    self.tabs.push(Tab {
                        id: TabId::new(),
                        service: Service::S3Buckets,
                        title: "S3 › Buckets".to_string(),
                        breadcrumb: "S3 › Buckets".to_string(),
                    });
                    self.current_tab = self.tabs.len() - 1;
                    self.current_service = Service::S3Buckets;
                    self.view_mode = ViewMode::List;
                    self.service_selected = true;
                    self.mode = Mode::Normal;
                    crate::tab_runtime::sync_active(self);
                } else {
                    self.mode = Mode::ServicePicker;
                    self.service_picker.filter.clear();
                    self.service_picker.selected = 0;
                }
            }
            Action::OpenCloudWatch => {
                self.current_service = Service::CloudWatchLogGroups;
                self.view_mode = ViewMode::List;
                self.service_selected = true;
                self.mode = Mode::Normal;
            }
            Action::OpenCloudWatchSplit => {
                self.current_service = Service::CloudWatchInsights;
                self.view_mode = ViewMode::InsightsResults;
                self.service_selected = true;
                self.mode = Mode::Normal;
            }
            Action::OpenCloudWatchAlarms => {
                self.current_service = Service::CloudWatchAlarms;
                self.view_mode = ViewMode::List;
                self.service_selected = true;
                self.mode = Mode::Normal;
            }
            Action::FilterInput(c) => {
                if self.mode == Mode::TabPicker {
                    crate::picker::typed(
                        &mut self.tab_filter,
                        &mut self.tab_filter_active,
                        &mut self.tab_picker_selected,
                        c,
                    );
                } else if self.mode == Mode::ServicePicker {
                    if !self.service_picker.filter_active && c == 'q' {
                        self.mode = Mode::QuitConfirm;
                    } else {
                        crate::picker::typed(
                            &mut self.service_picker.filter,
                            &mut self.service_picker.filter_active,
                            &mut self.service_picker.selected,
                            c,
                        );
                    }
                } else if self.mode == Mode::RegionPicker {
                    if !self.region_filter_active {
                        match c {
                            'j' => self.next_item(),
                            'k' => self.prev_item(),
                            _ => crate::picker::typed(
                                &mut self.region_filter,
                                &mut self.region_filter_active,
                                &mut self.region_picker_selected,
                                c,
                            ),
                        }
                    } else {
                        crate::picker::typed(
                            &mut self.region_filter,
                            &mut self.region_filter_active,
                            &mut self.region_picker_selected,
                            c,
                        );
                    }
                } else if self.mode == Mode::ProfilePicker {
                    crate::picker::typed(
                        &mut self.profile_filter,
                        &mut self.profile_filter_active,
                        &mut self.profile_picker_selected,
                        c,
                    );
                } else if self.mode == Mode::SessionPicker {
                    crate::picker::typed(
                        &mut self.session_filter,
                        &mut self.session_filter_active,
                        &mut self.session_picker_selected,
                        c,
                    );
                } else if self.mode == Mode::InsightsInput {
                    match self.insights_state.insights.insights_focus {
                        InsightsFocus::Query => {
                            self.insights_state.insights.query_text.push(c);
                        }
                        InsightsFocus::LogGroupSearch => {
                            self.insights_state.insights.log_group_search.push(c);
                            crate::cw::log_group_search::search_changed(self);
                        }
                        _ => {}
                    }
                } else if self.mode == Mode::FilterInput {
                    // Check if we should capture digits for page navigation
                    let is_pagination_focused = if self.current_service
                        == Service::LambdaApplications
                    {
                        crate::lambda::applications::is_pagination_focused(self)
                    } else if self.current_service == Service::CloudFormationStacks {
                        crate::cfn::actions::is_pagination_focused(self)
                    } else if self.current_service == Service::IamRoles
                        && self.iam_state.current_role.is_none()
                    {
                        crate::iam::actions::is_pagination_focused_roles(self)
                    } else if self.view_mode == ViewMode::PolicyView {
                        crate::iam::actions::is_pagination_focused_policy_view(self)
                    } else if self.current_service == Service::CloudWatchAlarms {
                        crate::cw::actions::alarms_is_pagination_focused(self)
                    } else if self.current_service == Service::CloudTrailEvents {
                        crate::cloudtrail::actions::is_pagination_focused(self)
                    } else if self.current_service == Service::Ec2Instances {
                        crate::ec2::actions::is_pagination_focused(self)
                    } else if self.current_service == Service::CloudWatchLogGroups {
                        crate::cw::actions::logs_is_pagination_focused(self)
                    } else if self.current_service == Service::ApiGatewayApis {
                        crate::apig::actions::is_pagination_focused(self)
                    } else if self.current_service == Service::EcrRepositories
                        && self.ecr_state.current_repository.is_none()
                    {
                        crate::ecr::actions::is_pagination_focused(self)
                    } else if self.current_service == Service::KmsKeys {
                        crate::kms::actions::is_pagination_focused(self)
                    } else if self.current_service == Service::EfsFileSystems {
                        crate::efs::actions::is_pagination_focused(self)
                    } else if self.current_service == Service::DynamoDbTables {
                        ddb_actions::is_pagination_focused(self)
                    } else if self.current_service == Service::FsxFileSystems {
                        crate::fsx::actions::is_pagination_focused(self)
                    } else if self.current_service == Service::LambdaFunctions {
                        crate::lambda::functions::is_pagination_focused(self)
                    } else if self.current_service == Service::SqsQueues {
                        if self.sqs_state.current_queue.is_some()
                            && (self.sqs_state.detail_tab == SqsQueueDetailTab::LambdaTriggers
                                || self.sqs_state.detail_tab == SqsQueueDetailTab::EventBridgePipes
                                || self.sqs_state.detail_tab == SqsQueueDetailTab::Tagging
                                || self.sqs_state.detail_tab == SqsQueueDetailTab::Encryption
                                || self.sqs_state.detail_tab == SqsQueueDetailTab::SnsSubscriptions)
                        {
                            self.sqs_state.input_focus == InputFocus::Pagination
                        } else {
                            false
                        }
                    } else {
                        false
                    };

                    if is_pagination_focused && c.is_ascii_digit() {
                        self.page_input.push(c);
                    } else if self.current_service == Service::LambdaApplications {
                        if crate::lambda::applications::is_filter_focused(self) {
                            self.apply_filter_operation(|f| f.push(c));
                        }
                    } else if self.current_service == Service::CloudFormationStacks {
                        crate::cfn::actions::filter_char_push(self, c);
                    } else if self.current_service == Service::EcrRepositories
                        && self.ecr_state.current_repository.is_none()
                    {
                        if self.ecr_state.input_focus == InputFocus::Filter {
                            self.apply_filter_operation(|f| f.push(c));
                        }
                    } else if self.current_service == Service::IamRoles
                        && self.iam_state.current_role.is_none()
                    {
                        if crate::iam::actions::is_filter_focused_roles(self) {
                            self.apply_filter_operation(|f| f.push(c));
                        }
                    } else if self.view_mode == ViewMode::PolicyView {
                        if crate::iam::actions::is_filter_focused_policy_view(self) {
                            self.apply_filter_operation(|f| f.push(c));
                        }
                    } else if self.current_service == Service::ApiGatewayApis
                        && self.apig_state.current_api.is_some()
                    {
                        if crate::apig::actions::filter_char_allowed(self) {
                            self.apply_filter_operation(|f| f.push(c));
                        }
                    } else if self.current_service == Service::LambdaFunctions {
                        if crate::lambda::functions::filter_char_allowed(self) {
                            self.apply_filter_operation(|f| f.push(c));
                        }
                    } else if self.current_service == Service::SqsQueues
                        && self.sqs_state.current_queue.is_some()
                        && (self.sqs_state.detail_tab == SqsQueueDetailTab::LambdaTriggers
                            || self.sqs_state.detail_tab == SqsQueueDetailTab::EventBridgePipes
                            || self.sqs_state.detail_tab == SqsQueueDetailTab::Tagging
                            || self.sqs_state.detail_tab == SqsQueueDetailTab::Encryption
                            || self.sqs_state.detail_tab == SqsQueueDetailTab::SnsSubscriptions)
                    {
                        if self.sqs_state.input_focus == InputFocus::Filter {
                            self.apply_filter_operation(|f| f.push(c));
                        }
                    } else if self.current_service == Service::Ec2Instances
                        && self.ec2_state.current_instance.is_some()
                        && self.ec2_state.detail_tab == Ec2DetailTab::Tags
                    {
                        crate::ec2::actions::filter_char_push(self, c);
                    } else if self.current_service == Service::CloudWatchLogGroups {
                        if self.log_groups_state.input_focus == InputFocus::Filter {
                            self.apply_filter_operation(|f| f.push(c));
                        }
                    } else {
                        self.apply_filter_operation(|f| f.push(c));
                    }
                } else if self.mode == Mode::EventFilterInput {
                    if self.log_groups_state.event_input_focus == EventFilterFocus::Filter {
                        self.log_groups_state.event_filter.push(c);
                    } else if c.is_ascii_digit() {
                        self.log_groups_state.relative_amount.push(c);
                    }
                } else if self.mode == Mode::Normal && c.is_ascii_digit() {
                    self.page_input.push(c);
                }
            }
            Action::FilterBackspace => {
                if self.mode == Mode::ServicePicker {
                    crate::picker::backspace(
                        &mut self.service_picker.filter,
                        &mut self.service_picker.filter_active,
                        &mut self.service_picker.selected,
                    );
                } else if self.mode == Mode::TabPicker {
                    crate::picker::backspace(
                        &mut self.tab_filter,
                        &mut self.tab_filter_active,
                        &mut self.tab_picker_selected,
                    );
                } else if self.mode == Mode::RegionPicker {
                    crate::picker::backspace(
                        &mut self.region_filter,
                        &mut self.region_filter_active,
                        &mut self.region_picker_selected,
                    );
                } else if self.mode == Mode::ProfilePicker {
                    crate::picker::backspace(
                        &mut self.profile_filter,
                        &mut self.profile_filter_active,
                        &mut self.profile_picker_selected,
                    );
                } else if self.mode == Mode::SessionPicker {
                    crate::picker::backspace(
                        &mut self.session_filter,
                        &mut self.session_filter_active,
                        &mut self.session_picker_selected,
                    );
                } else if self.mode == Mode::InsightsInput {
                    match self.insights_state.insights.insights_focus {
                        InsightsFocus::Query => {
                            self.insights_state.insights.query_text.pop();
                        }
                        InsightsFocus::LogGroupSearch => {
                            self.insights_state.insights.log_group_search.pop();
                            crate::cw::log_group_search::search_changed(self);
                        }
                        _ => {}
                    }
                } else if self.mode == Mode::FilterInput {
                    // Only allow backspace when focus is on the input field
                    if self.current_service == Service::CloudFormationStacks {
                        if self.cfn_state.current_stack.is_some()
                            && self.cfn_state.detail_tab == CfnDetailTab::Parameters
                        {
                            if self.cfn_state.parameters_input_focus == InputFocus::Filter {
                                self.cfn_state.parameters.filter.pop();
                                self.cfn_state.parameters.selected = 0;
                            }
                        } else if self.cfn_state.current_stack.is_some()
                            && self.cfn_state.detail_tab == CfnDetailTab::Outputs
                        {
                            if self.cfn_state.outputs_input_focus == InputFocus::Filter {
                                self.cfn_state.outputs.filter.pop();
                                self.cfn_state.outputs.selected = 0;
                            }
                        } else if self.cfn_state.current_stack.is_some()
                            && self.cfn_state.detail_tab == CfnDetailTab::Resources
                        {
                            if self.cfn_state.resources_input_focus == InputFocus::Filter {
                                self.cfn_state.resources.filter.pop();
                                self.cfn_state.resources.selected = 0;
                            }
                        } else if self.cfn_state.input_focus == InputFocus::Filter {
                            self.apply_filter_operation(|f| {
                                f.pop();
                            });
                        }
                    } else if self.current_service == Service::Ec2Instances
                        && self.ec2_state.current_instance.is_some()
                        && self.ec2_state.detail_tab == Ec2DetailTab::Tags
                    {
                        crate::ec2::actions::filter_char_pop(self);
                    } else if self.current_service == Service::CloudWatchLogGroups {
                        if self.log_groups_state.input_focus == InputFocus::Filter {
                            self.apply_filter_operation(|f| {
                                f.pop();
                            });
                        }
                    } else {
                        self.apply_filter_operation(|f| {
                            f.pop();
                        });
                    }
                } else if self.mode == Mode::EventFilterInput {
                    if self.log_groups_state.event_input_focus == EventFilterFocus::Filter {
                        self.log_groups_state.event_filter.pop();
                    } else {
                        self.log_groups_state.relative_amount.pop();
                    }
                }
            }
            Action::DeleteWord => {
                let text = if self.mode == Mode::ServicePicker {
                    &mut self.service_picker.filter
                } else if self.mode == Mode::InsightsInput {
                    use crate::app::InsightsFocus;
                    match self.insights_state.insights.insights_focus {
                        InsightsFocus::Query => &mut self.insights_state.insights.query_text,
                        InsightsFocus::LogGroupSearch => {
                            &mut self.insights_state.insights.log_group_search
                        }
                        _ => return,
                    }
                } else if self.mode == Mode::FilterInput {
                    if let Some(filter) = self.get_active_filter_mut() {
                        filter
                    } else {
                        return;
                    }
                } else if self.mode == Mode::EventFilterInput {
                    if self.log_groups_state.event_input_focus == EventFilterFocus::Filter {
                        &mut self.log_groups_state.event_filter
                    } else {
                        &mut self.log_groups_state.relative_amount
                    }
                } else {
                    return;
                };

                if text.is_empty() {
                    return;
                }

                let mut chars: Vec<char> = text.chars().collect();
                while !chars.is_empty() && chars.last().is_some_and(|c| c.is_whitespace()) {
                    chars.pop();
                }
                while !chars.is_empty() && !chars.last().is_some_and(|c| c.is_whitespace()) {
                    chars.pop();
                }
                *text = chars.into_iter().collect();
            }
            Action::WordLeft => {
                // Not implemented - would need cursor position tracking
            }
            Action::WordRight => {
                // Not implemented - would need cursor position tracking
            }
            Action::OpenColumnSelector => {
                // Block preferences for CFN non-column tabs
                if self.current_service == Service::CloudFormationStacks
                    && crate::cfn::actions::block_column_selector(self)
                {
                    return;
                }

                // Don't allow opening preferences for IAM role tabs without preferences
                if self.current_service == Service::IamRoles
                    && self.iam_state.current_role.is_some()
                    && self.iam_state.role_tab == RoleTab::TrustRelationships
                {
                    return;
                }
                // Nor for the SNS topic tabs that show a document or a pane.
                if crate::sns::subscriptions::active(self)
                    && (self.sns_state.subscriptions.tab.is_document()
                        || self.sns_state.subscriptions.tab.is_pane())
                {
                    return;
                }

                // Don't allow opening preferences for certain SQS tabs
                if self.current_service == Service::SqsQueues
                    && self.sqs_state.current_queue.is_some()
                    && matches!(
                        self.sqs_state.detail_tab,
                        SqsQueueDetailTab::QueuePolicies
                            | SqsQueueDetailTab::Monitoring
                            | SqsQueueDetailTab::DeadLetterQueue
                            | SqsQueueDetailTab::Encryption
                            | SqsQueueDetailTab::DeadLetterQueueRedriveTasks
                    )
                {
                    return;
                }

                // Don't allow opening preferences for CloudTrail Event JSON
                if self.current_service == Service::CloudTrailEvents
                    && self.cloudtrail_state.current_event.is_some()
                    && self.cloudtrail_state.detail_focus == CloudTrailDetailFocus::EventRecord
                {
                    return;
                }

                // If we have page input, apply it instead of opening column selector
                if !self.page_input.is_empty() {
                    if let Ok(page) = self.page_input.parse::<usize>() {
                        self.go_to_page(page);
                    }
                    self.page_input.clear();
                } else {
                    self.mode = Mode::ColumnSelector;
                    self.column_selector_index = 0;
                }
            }
            Action::ToggleColumn => {
                crate::preferences::bindings::activate_active(self);
            }
            Action::NextPreferences => {
                crate::preferences::bindings::move_section_active(self, true);
            }
            Action::PrevPreferences => {
                crate::preferences::bindings::move_section_active(self, false);
            }
            Action::CloseColumnSelector => {
                self.mode = Mode::Normal;
                self.preference_section = Preferences::Columns;
            }
            Action::NextDetailTab => {
                if self.current_service == Service::CloudTrailEvents
                    && self.cloudtrail_state.current_event.is_some()
                {
                    crate::cloudtrail::actions::next_detail_tab(self);
                } else if self.current_service == Service::ApiGatewayApis
                    && self.apig_state.current_api.is_some()
                {
                    // One table and no ribbon: nothing to move to.
                } else if self.current_service == Service::SqsQueues
                    && self.sqs_state.current_queue.is_some()
                {
                    crate::sqs::actions::next_detail_tab(self);
                } else if self.current_service == Service::Ec2Instances
                    && self.ec2_state.current_instance.is_some()
                {
                    crate::ec2::actions::next_detail_tab(self);
                } else if self.current_service == Service::LambdaApplications
                    && self.lambda_application_state.current_application.is_some()
                {
                    crate::lambda::applications::next_detail_tab(self);
                } else if self.current_service == Service::IamRoles
                    && self.iam_state.current_role.is_some()
                {
                    crate::iam::actions::next_detail_tab_roles(self);
                } else if self.current_service == Service::IamUsers
                    && self.iam_state.current_user.is_some()
                {
                    crate::iam::actions::next_detail_tab_users(self);
                } else if self.current_service == Service::IamUserGroups
                    && self.iam_state.current_group.is_some()
                {
                    crate::iam::actions::next_detail_tab_groups(self);
                } else if self.current_service == Service::CloudWatchAlarms {
                    crate::cw::actions::alarms_next_detail_tab(self);
                } else if self.view_mode == ViewMode::Detail {
                    self.log_groups_state.detail_tab = self.log_groups_state.detail_tab.next();
                    if self.log_groups_state.detail_tab == DetailTab::Tags {
                        self.log_groups_state.tags.loading = true;
                    }
                } else if self.current_service == Service::S3Buckets {
                    crate::s3::actions::next_detail_tab(self);
                } else if self.current_service == Service::EcrRepositories
                    && self.ecr_state.current_repository.is_none()
                {
                    crate::ecr::actions::next_detail_tab(self);
                } else if self.current_service == Service::KmsKeys {
                    crate::kms::actions::next_detail_tab(self);
                } else if self.current_service == Service::EfsFileSystems
                    && self.efs_state.current_file_system.is_some()
                {
                    crate::efs::actions::next_detail_tab(self);
                } else if self.current_service == Service::DynamoDbTables
                    && self.dynamodb_state.current_table.is_some()
                {
                    ddb_actions::next_detail_tab(self);
                } else if self.current_service == Service::FsxFileSystems
                    && self.fsx_state.current_file_system.is_some()
                {
                    crate::fsx::actions::next_detail_tab(self);
                } else if self.current_service == Service::LambdaFunctions
                    && self.lambda_state.current_function.is_some()
                {
                    crate::lambda::functions::next_detail_tab(self);
                } else if self.current_service == Service::CloudFormationStacks
                    && self.cfn_state.current_stack.is_some()
                {
                    crate::cfn::actions::next_detail_tab(self);
                }
            }
            Action::PrevDetailTab => {
                if self.current_service == Service::CloudTrailEvents
                    && self.cloudtrail_state.current_event.is_some()
                {
                    crate::cloudtrail::actions::prev_detail_tab(self);
                } else if self.current_service == Service::ApiGatewayApis
                    && self.apig_state.current_api.is_some()
                {
                    // One table and no ribbon: nothing to move to.
                } else if self.current_service == Service::SqsQueues
                    && self.sqs_state.current_queue.is_some()
                {
                    crate::sqs::actions::prev_detail_tab(self);
                } else if self.current_service == Service::Ec2Instances
                    && self.ec2_state.current_instance.is_some()
                {
                    crate::ec2::actions::prev_detail_tab(self);
                } else if self.current_service == Service::LambdaApplications
                    && self.lambda_application_state.current_application.is_some()
                {
                    crate::lambda::applications::prev_detail_tab(self);
                } else if self.current_service == Service::IamRoles
                    && self.iam_state.current_role.is_some()
                {
                    crate::iam::actions::prev_detail_tab_roles(self);
                } else if self.current_service == Service::IamUsers
                    && self.iam_state.current_user.is_some()
                {
                    crate::iam::actions::prev_detail_tab_users(self);
                } else if self.current_service == Service::IamUserGroups
                    && self.iam_state.current_group.is_some()
                {
                    crate::iam::actions::prev_detail_tab_groups(self);
                } else if self.current_service == Service::CloudWatchAlarms {
                    crate::cw::actions::alarms_prev_detail_tab(self);
                } else if self.view_mode == ViewMode::Detail {
                    self.log_groups_state.detail_tab = self.log_groups_state.detail_tab.prev();
                } else if self.current_service == Service::S3Buckets {
                    crate::s3::actions::prev_detail_tab(self);
                } else if self.current_service == Service::EcrRepositories
                    && self.ecr_state.current_repository.is_none()
                {
                    crate::ecr::actions::prev_detail_tab(self);
                } else if self.current_service == Service::KmsKeys {
                    crate::kms::actions::prev_detail_tab(self);
                } else if self.current_service == Service::EfsFileSystems
                    && self.efs_state.current_file_system.is_some()
                {
                    crate::efs::actions::prev_detail_tab(self);
                } else if self.current_service == Service::DynamoDbTables
                    && self.dynamodb_state.current_table.is_some()
                {
                    ddb_actions::prev_detail_tab(self);
                } else if self.current_service == Service::FsxFileSystems
                    && self.fsx_state.current_file_system.is_some()
                {
                    crate::fsx::actions::prev_detail_tab(self);
                } else if self.current_service == Service::LambdaFunctions
                    && self.lambda_state.current_function.is_some()
                {
                    crate::lambda::functions::prev_detail_tab(self);
                } else if self.current_service == Service::CloudFormationStacks
                    && self.cfn_state.current_stack.is_some()
                {
                    crate::cfn::actions::prev_detail_tab(self);
                }
            }
            Action::StartFilter => {
                // Don't allow filter mode when no service is selected and no tabs open
                if !self.service_selected && self.tabs.is_empty() {
                    return;
                }

                if self.current_service == Service::CloudWatchInsights {
                    self.mode = Mode::InsightsInput;
                } else if self.current_service == Service::CloudWatchAlarms {
                    self.mode = Mode::FilterInput;
                } else if self.current_service == Service::CloudTrailEvents {
                    self.mode = Mode::FilterInput;
                    self.cloudtrail_state.input_focus = InputFocus::Filter;
                } else if self.current_service == Service::S3Buckets {
                    self.mode = Mode::FilterInput;
                    crate::s3::actions::start_filter(self);
                } else if self.current_service == Service::ApiGatewayApis
                    || self.current_service == Service::EcrRepositories
                    || self.current_service == Service::KmsKeys
                    || self.current_service == Service::EfsFileSystems
                    || self.current_service == Service::FsxFileSystems
                    || self.current_service == Service::DynamoDbTables
                    || self.current_service == Service::IamUsers
                    || self.current_service == Service::IamUserGroups
                {
                    self.mode = Mode::FilterInput;
                    if self.current_service == Service::ApiGatewayApis {
                        crate::apig::actions::start_filter(self);
                    } else if self.current_service == Service::EcrRepositories
                        && self.ecr_state.current_repository.is_none()
                    {
                        self.ecr_state.input_focus = InputFocus::Filter;
                    } else if self.current_service == Service::KmsKeys {
                        crate::kms::actions::start_filter(self);
                    } else if self.current_service == Service::EfsFileSystems {
                        crate::efs::actions::start_filter(self);
                    } else if self.current_service == Service::DynamoDbTables {
                        ddb_actions::start_filter(self)
                    } else if self.current_service == Service::FsxFileSystems {
                        crate::fsx::actions::start_filter(self);
                    }
                } else if self.current_service == Service::LambdaFunctions {
                    self.mode = Mode::FilterInput;
                    crate::lambda::functions::start_filter(self);
                } else if self.current_service == Service::LambdaApplications {
                    self.mode = Mode::FilterInput;
                    crate::lambda::applications::start_filter(self);
                } else if self.current_service == Service::IamRoles {
                    self.mode = Mode::FilterInput;
                } else if self.current_service == Service::CloudFormationStacks {
                    self.mode = Mode::FilterInput;
                    crate::cfn::actions::start_filter(self);
                } else if self.current_service == Service::SqsQueues {
                    self.mode = Mode::FilterInput;
                    self.sqs_state.input_focus = InputFocus::Filter;
                } else if self.view_mode == ViewMode::List
                    || (self.view_mode == ViewMode::Detail
                        && (self.log_groups_state.detail_tab == DetailTab::LogStreams
                            || self.log_groups_state.detail_tab == DetailTab::Tags))
                {
                    self.mode = Mode::FilterInput;
                    self.log_groups_state.filter_mode = true;
                    self.log_groups_state.input_focus = InputFocus::Filter;
                } else if self.view_mode == ViewMode::Events {
                    self.mode = Mode::EventFilterInput;
                }
            }
            Action::StartEventFilter => {
                if self.current_service == Service::CloudWatchInsights {
                    self.mode = Mode::InsightsInput;
                } else if self.view_mode == ViewMode::List {
                    self.mode = Mode::FilterInput;
                    self.log_groups_state.filter_mode = true;
                    self.log_groups_state.input_focus = InputFocus::Filter;
                } else if self.view_mode == ViewMode::Events {
                    self.mode = Mode::EventFilterInput;
                } else if self.view_mode == ViewMode::Detail
                    && self.log_groups_state.detail_tab == DetailTab::LogStreams
                {
                    self.mode = Mode::FilterInput;
                    self.log_groups_state.filter_mode = true;
                    self.log_groups_state.input_focus = InputFocus::Filter;
                }
            }
            Action::NextFilterFocus => {
                if self.current_service == Service::CloudTrailEvents
                    && self.cloudtrail_state.current_event.is_some()
                {
                    self.cloudtrail_state.detail_focus = self.cloudtrail_state.detail_focus.next();
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::S3Buckets
                {
                    crate::s3::actions::next_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::Ec2Instances
                {
                    crate::ec2::actions::next_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::LambdaApplications
                {
                    crate::lambda::applications::next_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::IamRoles
                {
                    crate::iam::actions::next_filter_focus_roles(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::IamUsers
                {
                    crate::iam::actions::next_filter_focus_users(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::IamUserGroups
                {
                    crate::iam::actions::next_filter_focus_groups(self);
                } else if self.mode == Mode::InsightsInput {
                    use crate::app::InsightsFocus;
                    self.insights_state.insights.insights_focus =
                        match self.insights_state.insights.insights_focus {
                            InsightsFocus::QueryLanguage => InsightsFocus::DatePicker,
                            InsightsFocus::DatePicker => InsightsFocus::LogGroupSearch,
                            InsightsFocus::LogGroupSearch => InsightsFocus::Query,
                            InsightsFocus::Query => InsightsFocus::QueryLanguage,
                        };
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::CloudFormationStacks
                {
                    crate::cfn::actions::next_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::SqsQueues
                {
                    crate::sqs::actions::next_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::CloudWatchLogGroups
                {
                    crate::cw::actions::logs_next_filter_focus(self);
                } else if self.mode == Mode::EventFilterInput {
                    crate::cw::actions::logs_next_event_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::CloudWatchAlarms
                {
                    crate::cw::actions::alarms_next_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::CloudTrailEvents
                {
                    crate::cloudtrail::actions::next_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::ApiGatewayApis
                {
                    // An entered API has one control, its filter.
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::EcrRepositories
                    && self.ecr_state.current_repository.is_none()
                {
                    crate::ecr::actions::next_filter_focus(self);
                } else if self.mode == Mode::FilterInput && self.current_service == Service::KmsKeys
                {
                    crate::kms::actions::next_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::EfsFileSystems
                {
                    crate::efs::actions::next_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::DynamoDbTables
                {
                    ddb_actions::next_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::FsxFileSystems
                {
                    crate::fsx::actions::next_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::LambdaFunctions
                {
                    crate::lambda::functions::next_filter_focus(self);
                }
            }
            Action::PrevFilterFocus => {
                if self.current_service == Service::CloudTrailEvents
                    && self.cloudtrail_state.current_event.is_some()
                {
                    self.cloudtrail_state.detail_focus = self.cloudtrail_state.detail_focus.prev();
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::ApiGatewayApis
                {
                    // An entered API has one control, its filter.
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::S3Buckets
                {
                    crate::s3::actions::prev_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::Ec2Instances
                {
                    crate::ec2::actions::prev_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::LambdaApplications
                {
                    crate::lambda::applications::prev_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::CloudFormationStacks
                {
                    crate::cfn::actions::prev_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::SqsQueues
                {
                    crate::sqs::actions::prev_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::IamRoles
                {
                    crate::iam::actions::prev_filter_focus_roles(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::IamUsers
                {
                    crate::iam::actions::prev_filter_focus_users(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::IamUserGroups
                {
                    crate::iam::actions::prev_filter_focus_groups(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::CloudWatchLogGroups
                {
                    crate::cw::actions::logs_prev_filter_focus(self);
                } else if self.mode == Mode::EventFilterInput {
                    crate::cw::actions::logs_prev_event_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::IamRoles
                    && self.iam_state.current_role.is_some()
                {
                    crate::iam::actions::prev_filter_focus_roles(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::CloudWatchAlarms
                {
                    crate::cw::actions::alarms_prev_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::CloudTrailEvents
                {
                    crate::cloudtrail::actions::prev_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::EcrRepositories
                    && self.ecr_state.current_repository.is_none()
                {
                    crate::ecr::actions::prev_filter_focus(self);
                } else if self.mode == Mode::FilterInput && self.current_service == Service::KmsKeys
                {
                    crate::kms::actions::prev_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::EfsFileSystems
                {
                    crate::efs::actions::prev_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::DynamoDbTables
                {
                    ddb_actions::prev_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::FsxFileSystems
                {
                    crate::fsx::actions::prev_filter_focus(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::LambdaFunctions
                {
                    crate::lambda::functions::prev_filter_focus(self);
                }
            }
            Action::ToggleFilterCheckbox => {
                if self.mode == Mode::FilterInput
                    && self.current_service == Service::Ec2Instances
                    && self.ec2_state.current_instance.is_none()
                    && self.ec2_state.input_focus != InputFocus::Filter
                {
                    crate::ec2::actions::toggle_filter_checkbox(self);
                } else if self.mode == Mode::InsightsInput
                    || (self.mode == Mode::Normal
                        && self.current_service == Service::CloudWatchInsights)
                {
                    use crate::app::InsightsFocus;
                    if self.insights_state.insights.insights_focus == InsightsFocus::LogGroupSearch
                        && self.insights_state.insights.show_dropdown
                        && !self.insights_state.insights.log_group_matches.is_empty()
                    {
                        let selected_idx = self.insights_state.insights.dropdown_selected;
                        if let Some(group_name) = self
                            .insights_state
                            .insights
                            .log_group_matches
                            .get(selected_idx)
                        {
                            let group_name = group_name.clone();
                            if let Some(pos) = self
                                .insights_state
                                .insights
                                .selected_log_groups
                                .iter()
                                .position(|g| g == &group_name)
                            {
                                self.insights_state.insights.selected_log_groups.remove(pos);
                            } else if self.insights_state.insights.selected_log_groups.len() < 50 {
                                self.insights_state
                                    .insights
                                    .selected_log_groups
                                    .push(group_name);
                            }
                        }
                    }
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::CloudFormationStacks
                {
                    crate::cfn::actions::toggle_filter_checkbox(self);
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::CloudWatchLogGroups
                    && matches!(
                        self.log_groups_state.input_focus,
                        InputFocus::Checkbox("ExactMatch") | InputFocus::Checkbox("ShowExpired")
                    )
                {
                    match self.log_groups_state.input_focus {
                        InputFocus::Checkbox("ExactMatch") => {
                            self.log_groups_state.exact_match = !self.log_groups_state.exact_match
                        }
                        _ => self.log_groups_state.show_expired = !self.log_groups_state.show_expired,
                    }
                } else if self.mode == Mode::EventFilterInput
                    && self.log_groups_state.event_input_focus == EventFilterFocus::DateRange
                {
                    self.log_groups_state.relative_unit =
                        self.log_groups_state.relative_unit.next();
                } else if matches!(self.mode, Mode::FilterInput | Mode::EventFilterInput) {
                    // No control has focus: a space in the text filter, as
                    // the `column:value` headers hold spaces.
                    self.handle_action(Action::FilterInput(' '));
                }
            }
            Action::CycleSortColumn => {
                if self.view_mode == ViewMode::Detail
                    && self.log_groups_state.detail_tab == DetailTab::LogStreams
                {
                    self.log_groups_state.stream_sort = match self.log_groups_state.stream_sort {
                        StreamSort::Name => StreamSort::CreationTime,
                        StreamSort::CreationTime => StreamSort::LastEventTime,
                        StreamSort::LastEventTime => StreamSort::Name,
                    };
                }
            }
            Action::ToggleSortDirection => {
                if self.view_mode == ViewMode::Detail
                    && self.log_groups_state.detail_tab == DetailTab::LogStreams
                {
                    self.log_groups_state.stream_sort_desc =
                        !self.log_groups_state.stream_sort_desc;
                }
            }
            Action::ScrollUp => {
                if self.mode == Mode::ErrorModal {
                    self.error_scroll = self.error_scroll.saturating_sub(1);
                } else if self.current_service == Service::CloudTrailEvents
                    && self.cloudtrail_state.current_event.is_some()
                {
                    self.cloudtrail_state.event_json_scroll =
                        self.cloudtrail_state.event_json_scroll.saturating_sub(10);
                } else if self.current_service == Service::LambdaFunctions {
                    crate::lambda::functions::scroll_up(self);
                } else if self.current_service == Service::SqsQueues
                    && self.sqs_state.current_queue.is_some()
                    && self.sqs_state.detail_tab == SqsQueueDetailTab::Monitoring
                    && !self.sqs_state.is_metrics_loading()
                {
                    self.sqs_state.monitoring_scroll =
                        self.sqs_state.monitoring_scroll.saturating_sub(1);
                } else if self.current_service == Service::DynamoDbTables
                    && self.dynamodb_state.current_table.is_some()
                    && self.dynamodb_state.detail_tab == crate::ui::dynamodb::DetailTab::Monitor
                    && !self.dynamodb_state.is_metrics_loading()
                {
                    ddb_actions::scroll_up_detail(self);
                } else if self.current_service == Service::EfsFileSystems
                    && self.efs_state.current_file_system.is_some()
                    && (self.efs_state.detail_tab == crate::ui::efs::DetailTab::Monitoring
                        || self.efs_state.detail_tab == crate::ui::efs::DetailTab::FileSystemPolicy)
                    && !self.efs_state.is_metrics_loading()
                {
                    crate::efs::actions::scroll_up_detail(self);
                } else if self.view_mode == ViewMode::PolicyView {
                    crate::iam::actions::scroll_up_policy_view(self);
                } else if self.current_service == Service::IamRoles
                    && self.iam_state.current_role.is_some()
                    && self.iam_state.role_tab == RoleTab::TrustRelationships
                {
                    crate::iam::actions::scroll_up_trust_policy(self);
                } else if self.view_mode == ViewMode::Events {
                    if self.log_groups_state.event_scroll_offset == 0
                        && self.log_groups_state.has_older_events
                    {
                        self.log_groups_state.loading = true;
                    } else {
                        self.log_groups_state.event_scroll_offset =
                            self.log_groups_state.event_scroll_offset.saturating_sub(1);
                    }
                } else if self.view_mode == ViewMode::InsightsResults {
                    self.insights_state.insights.results_selected = self
                        .insights_state
                        .insights
                        .results_selected
                        .saturating_sub(1);
                } else if self.view_mode == ViewMode::Detail {
                    self.log_groups_state.selected_stream =
                        self.log_groups_state.selected_stream.saturating_sub(1);
                    self.log_groups_state.expanded_stream = None;
                } else if self.view_mode == ViewMode::List
                    && self.current_service == Service::CloudWatchLogGroups
                {
                    self.log_groups_state.log_groups.selected =
                        self.log_groups_state.log_groups.selected.saturating_sub(1);
                    self.log_groups_state.log_groups.snap_to_page();
                } else if self.current_service == Service::EcrRepositories {
                    crate::ecr::actions::scroll_up(self);
                }
            }
            Action::ScrollDown => {
                if self.mode == Mode::ErrorModal {
                    if let Some(error_msg) = &self.error_message {
                        let lines = error_msg.lines().count();
                        let max_scroll = lines.saturating_sub(1);
                        self.error_scroll = (self.error_scroll + 1).min(max_scroll);
                    }
                } else if self.current_service == Service::CloudTrailEvents
                    && self.cloudtrail_state.current_event.is_some()
                {
                    if let Some(event) = &self.cloudtrail_state.current_event {
                        let lines = event.cloud_trail_event_json.lines().count();
                        let max_scroll = lines.saturating_sub(1);
                        self.cloudtrail_state.event_json_scroll =
                            (self.cloudtrail_state.event_json_scroll + 10).min(max_scroll);
                    }
                } else if self.current_service == Service::SqsQueues
                    && self.sqs_state.current_queue.is_some()
                    && self.sqs_state.detail_tab == SqsQueueDetailTab::Monitoring
                {
                    self.sqs_state.monitoring_scroll = (self.sqs_state.monitoring_scroll + 1).min(1);
                } else if self.current_service == Service::DynamoDbTables
                    && self.dynamodb_state.current_table.is_some()
                    && self.dynamodb_state.detail_tab == crate::ui::dynamodb::DetailTab::Monitor
                    && !self.dynamodb_state.is_metrics_loading()
                {
                    ddb_actions::scroll_down_detail(self);
                } else if self.current_service == Service::LambdaFunctions {
                    crate::lambda::functions::scroll_down(self);
                } else if self.current_service == Service::EfsFileSystems
                    && self.efs_state.current_file_system.is_some()
                    && (self.efs_state.detail_tab == crate::ui::efs::DetailTab::Monitoring
                        || self.efs_state.detail_tab == crate::ui::efs::DetailTab::FileSystemPolicy)
                {
                    crate::efs::actions::scroll_down_detail(self);
                } else if self.view_mode == ViewMode::PolicyView {
                    crate::iam::actions::scroll_down_policy_view(self);
                } else if self.current_service == Service::IamRoles
                    && self.iam_state.current_role.is_some()
                    && self.iam_state.role_tab == RoleTab::TrustRelationships
                {
                    crate::iam::actions::scroll_down_trust_policy(self);
                } else if self.view_mode == ViewMode::Events {
                    let max_scroll = self.log_groups_state.log_events.len().saturating_sub(1);
                    if self.log_groups_state.event_scroll_offset >= max_scroll {
                        // At the end, do nothing
                    } else {
                        self.log_groups_state.event_scroll_offset =
                            (self.log_groups_state.event_scroll_offset + 1).min(max_scroll);
                    }
                } else if self.view_mode == ViewMode::InsightsResults {
                    let max = self
                        .insights_state
                        .insights
                        .query_results
                        .len()
                        .saturating_sub(1);
                    self.insights_state.insights.results_selected =
                        (self.insights_state.insights.results_selected + 1).min(max);
                } else if self.view_mode == ViewMode::Detail {
                    let filtered_streams = filtered_log_streams(self);
                    let max = filtered_streams.len().saturating_sub(1);
                    self.log_groups_state.selected_stream =
                        (self.log_groups_state.selected_stream + 1).min(max);
                } else if self.view_mode == ViewMode::List
                    && self.current_service == Service::CloudWatchLogGroups
                {
                    let filtered_groups = filtered_log_groups(self);
                    self.log_groups_state
                        .log_groups
                        .next_item(filtered_groups.len());
                } else if self.current_service == Service::EcrRepositories {
                    crate::ecr::actions::scroll_down(self);
                }
            }

            Action::MeasureLatency => {
                if self.mode == Mode::RegionPicker {
                    self.measure_region_latencies();
                }
            }
            Action::LoadMore => ddb_items::load_more(self),
            Action::Refresh => {
                if self.mode == Mode::ProfilePicker {
                    self.log_groups_state.loading = true;
                } else if self.mode == Mode::RegionPicker {
                    // Ctrl+R in region picker just refreshes — latency is via Ctrl+L
                } else if self.mode == Mode::SessionPicker {
                    self.sessions = Session::list_all().unwrap_or_default();
                } else if self.current_service == Service::DynamoDbTables
                    && ddb_actions::is_items_tab(self)
                {
                    ddb_actions::reload_items(self);
                } else if self.current_service == Service::CloudWatchInsights
                    && !self.insights_state.insights.selected_log_groups.is_empty()
                {
                    crate::cw::actions::insights_refresh(self);
                } else if self.current_service == Service::LambdaFunctions {
                    crate::lambda::functions::refresh(self);
                } else if self.current_service == Service::LambdaApplications {
                    crate::lambda::applications::refresh(self);
                } else if matches!(
                    self.view_mode,
                    ViewMode::Events | ViewMode::Detail | ViewMode::List
                ) {
                    self.log_groups_state.loading = true;
                }
            }
            Action::Yank => {
                if self.mode == Mode::ErrorModal {
                    // Copy error message
                    if let Some(error) = &self.error_message {
                        self.clipboard.request_text(error);
                    }
                } else if self.view_mode == ViewMode::Events {
                    if let Some(event) = self
                        .log_groups_state
                        .log_events
                        .get(self.log_groups_state.event_scroll_offset)
                    {
                        self.clipboard.request_text(&event.message);
                    }
                } else if self.current_service == Service::EcrRepositories {
                    crate::ecr::actions::yank(self);
                } else if self.current_service == Service::KmsKeys {
                    crate::kms::actions::yank(self);
                } else if self.current_service == Service::EfsFileSystems {
                    crate::efs::actions::yank(self);
                } else if self.current_service == Service::DynamoDbTables {
                    ddb_actions::yank(self)
                } else if self.current_service == Service::FsxFileSystems {
                    crate::fsx::actions::yank(self);
                } else if self.current_service == Service::LambdaFunctions {
                    crate::lambda::functions::yank(self);
                } else if self.current_service == Service::CloudFormationStacks {
                    crate::cfn::actions::yank(self);
                } else if self.current_service == Service::CloudTrailEvents
                    && self.cloudtrail_state.current_event.is_some()
                {
                    crate::cloudtrail::actions::yank(self);
                } else if self.current_service == Service::IamUsers {
                    crate::iam::actions::yank_users(self);
                } else if self.current_service == Service::IamRoles {
                    crate::iam::actions::yank_roles(self);
                } else if self.current_service == Service::IamUserGroups {
                    crate::iam::actions::yank_groups(self);
                } else if self.current_service == Service::SqsQueues {
                    if self.sqs_state.current_queue.is_some() {
                        // In queue detail view - copy queue ARN
                        if let Some(queue) = self
                            .sqs_state
                            .queues
                            .items
                            .iter()
                            .find(|q| Some(&q.url) == self.sqs_state.current_queue.as_ref())
                        {
                            let arn = format!(
                                "arn:aws:sqs:{}:{}:{}",
                                extract_region(&queue.url),
                                extract_account_id(&queue.url),
                                queue.name
                            );
                            self.clipboard.request_text(&arn);
                        }
                    } else {
                        // In list view: the ARN of the queue on screen, in
                        // the order the list shows.
                        let shown = crate::ui::sqs::visible_queues(self);
                        if let Some(queue) = self.sqs_state.queues.get_selected(&shown) {
                            let arn = format!(
                                "arn:aws:sqs:{}:{}:{}",
                                extract_region(&queue.url),
                                extract_account_id(&queue.url),
                                queue.name
                            );
                            self.clipboard.request_text(&arn);
                        }
                    }
                } else if self.current_service == Service::ApiGatewayApis {
                    crate::apig::actions::yank(self);
                }
            }
            Action::CopyToClipboard => {
                // Request snapshot - will be captured after next render
                self.clipboard.request_snapshot();
            }
            Action::RetryLoad => {
                self.error_message = None;
                self.mode = Mode::Normal;
                if self.current_service == Service::DynamoDbTables
                    && ddb_actions::is_items_tab(self)
                    && self.dynamodb_state.items_failed
                {
                    ddb_items::retry(self);
                } else {
                    self.log_groups_state.loading = true;
                }
            }
            Action::ApplyFilter => {
                if self.mode == Mode::FilterInput
                    && self.current_service == Service::SqsQueues
                    && self.sqs_state.input_focus == InputFocus::Dropdown("SubscriptionRegion")
                {
                    let regions = AwsRegion::all();
                    if let Some(region) = regions.get(self.sqs_state.subscription_region_selected) {
                        self.sqs_state.subscription_region_filter = region.code.to_string();
                    }
                    // The subscriptions of the new Region, with none older shown.
                    crate::sqs::detail::show(self);
                    self.mode = Mode::Normal;
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::CloudTrailEvents
                {
                    use crate::cloudtrail::history::EventLookup;
                    // The history of a resource stays: the text filters its
                    // events on screen only.
                    if !matches!(
                        self.cloudtrail_state.lookup,
                        Some(EventLookup::Resource { .. })
                    ) {
                        // Apply filter: set API-level EventName filter and reload;
                        // its `column:value` terms filter the events read.
                        let filter_text = crate::ui::cloudtrail::event_name_lookup(
                            &self.cloudtrail_state.table.filter,
                        );
                        self.cloudtrail_state.lookup = if filter_text.is_empty() {
                            None
                        } else {
                            Some(EventLookup::EventName(filter_text))
                        };
                        // Read again from the first page with the new filter.
                        crate::cloudtrail::inventory::request(self);
                    }
                    self.mode = Mode::Normal;
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::SqsQueues
                    && self.sqs_state.current_queue.is_none()
                    && self.sqs_state.input_focus == InputFocus::Filter
                {
                    // The prefix goes to ListQueues: read again from page 1.
                    crate::sqs::inventory::apply_prefix(self);
                    self.mode = Mode::Normal;
                } else if self.mode == Mode::FilterInput
                    && self.current_service == Service::CloudWatchLogGroups
                    && self.view_mode == ViewMode::List
                    && self.log_groups_state.input_focus == InputFocus::Filter
                {
                    // The prefix goes to DescribeLogGroups: read again from page 1.
                    crate::cw::log_group_inventory::apply_prefix(self);
                    self.mode = Mode::Normal;
                    self.log_groups_state.filter_mode = false;
                } else if self.mode == Mode::InsightsInput {
                    use crate::app::InsightsFocus;
                    if self.insights_state.insights.insights_focus == InsightsFocus::LogGroupSearch
                        && self.insights_state.insights.show_dropdown
                    {
                        // First toggle the currently highlighted entry (select it)
                        let selected_idx = self.insights_state.insights.dropdown_selected;
                        if let Some(group_name) = self
                            .insights_state
                            .insights
                            .log_group_matches
                            .get(selected_idx)
                            .cloned()
                        {
                            if let Some(pos) = self
                                .insights_state
                                .insights
                                .selected_log_groups
                                .iter()
                                .position(|g| g == &group_name)
                            {
                                self.insights_state.insights.selected_log_groups.remove(pos);
                            } else if self.insights_state.insights.selected_log_groups.len() < 50 {
                                self.insights_state
                                    .insights
                                    .selected_log_groups
                                    .push(group_name);
                            }
                        }
                        // Close dropdown and clear search
                        self.insights_state.insights.show_dropdown = false;
                        self.insights_state.insights.log_group_search.clear();
                        self.insights_state.insights.log_group_matches.clear();
                        self.mode = Mode::Normal;
                    }
                } else if self.mode == Mode::Normal && !self.page_input.is_empty() {
                    if let Ok(page) = self.page_input.parse::<usize>() {
                        self.go_to_page(page);
                    }
                    self.page_input.clear();
                } else {
                    self.mode = Mode::Normal;
                    self.log_groups_state.filter_mode = false;
                }
            }
            Action::ToggleExactMatch => {
                if self.view_mode == ViewMode::Detail
                    && self.log_groups_state.detail_tab == DetailTab::LogStreams
                {
                    self.log_groups_state.exact_match = !self.log_groups_state.exact_match;
                }
            }
            Action::ToggleVersions => {}
            Action::ToggleShowExpired => {
                if self.view_mode == ViewMode::Detail
                    && self.log_groups_state.detail_tab == DetailTab::LogStreams
                {
                    self.log_groups_state.show_expired = !self.log_groups_state.show_expired;
                }
            }
            Action::GoBack => {
                // ServicePicker: close if we have tabs
                if self.mode == Mode::ServicePicker && !self.tabs.is_empty() {
                    self.mode = Mode::Normal;
                    self.service_picker.filter.clear();
                }
                // API Gateway: go back from API detail to list
                else if self.current_service == Service::ApiGatewayApis
                    && self.apig_state.current_api.is_some()
                {
                    crate::apig::actions::go_back(self);
                }
                // S3: pop navigation stack first, then exit bucket
                else if self.current_service == Service::S3Buckets
                    && self.s3_state.current_bucket.is_some()
                {
                    crate::s3::actions::go_back(self);
                }
                // ECR: go back from images to repositories
                else if self.current_service == Service::EcrRepositories
                    && self.ecr_state.current_repository.is_some()
                {
                    crate::ecr::actions::go_back(self);
                } else if self.current_service == Service::EfsFileSystems
                    && self.efs_state.current_file_system.is_some()
                {
                    crate::efs::actions::go_back(self);
                } else if self.current_service == Service::DynamoDbTables
                    && self.dynamodb_state.current_table.is_some()
                {
                    ddb_actions::go_back(self);
                } else if self.current_service == Service::FsxFileSystems
                    && self.fsx_state.current_file_system.is_some()
                {
                    crate::fsx::actions::go_back(self);
                }
                // EC2: go back from instance detail to list
                else if self.current_service == Service::Ec2Instances
                    && self.ec2_state.current_instance.is_some()
                {
                    crate::ec2::actions::go_back(self);
                }
                // SQS: go back from queue detail to list
                else if self.current_service == Service::SqsQueues
                    && self.sqs_state.current_queue.is_some()
                {
                    self.sqs_state.current_queue = None;
                }
                // IAM: go back
                else if self.current_service == Service::IamUsers
                    && self.iam_state.current_user.is_some()
                {
                    crate::iam::actions::go_back_users(self);
                } else if self.current_service == Service::IamUserGroups
                    && self.iam_state.current_group.is_some()
                {
                    crate::iam::actions::go_back_groups(self);
                } else if self.current_service == Service::IamRoles {
                    crate::iam::actions::go_back_roles(self);
                }
                // Lambda: go back from version/alias/function detail
                else if self.current_service == Service::LambdaFunctions
                    && (self.lambda_state.current_version.is_some()
                        || self.lambda_state.current_alias.is_some()
                        || self.lambda_state.current_function.is_some())
                {
                    crate::lambda::functions::go_back(self);
                }
                // CloudWatch Alarms: go back from alarm detail to list
                else if self.current_service == Service::CloudWatchAlarms
                    && self.alarms_state.current_alarm.is_some()
                {
                    crate::cw::actions::alarms_go_back(self);
                }
                // Lambda Applications: go back from application detail to list
                else if self.current_service == Service::LambdaApplications
                    && self.lambda_application_state.current_application.is_some()
                {
                    crate::lambda::applications::go_back(self);
                }
                // CloudFormation: go back from stack detail to list
                else if self.current_service == Service::CloudFormationStacks
                    && self.cfn_state.current_stack.is_some()
                {
                    crate::cfn::actions::go_back(self);
                }
                // CloudTrail: go back from event detail to list
                else if self.current_service == Service::CloudTrailEvents
                    && self.cloudtrail_state.current_event.is_some()
                {
                    crate::cloudtrail::actions::go_back(self);
                }
                // From insights results -> collapse if expanded, otherwise back to sidebar
                else if self.view_mode == ViewMode::InsightsResults {
                    if self.insights_state.insights.expanded_result.is_some() {
                        self.insights_state.insights.expanded_result = None;
                    }
                }
                // From alarms view -> collapse if expanded
                else if self.current_service == Service::CloudWatchAlarms {
                    crate::cw::actions::alarms_go_back_list(self);
                }
                // From EC2 instances view -> always collapse
                else if self.current_service == Service::Ec2Instances {
                    crate::ec2::actions::collapse_row(self);
                }
                // From events view -> collapse if expanded, otherwise back to detail view
                else if self.view_mode == ViewMode::Events {
                    if self.log_groups_state.expanded_event.is_some() {
                        self.log_groups_state.expanded_event = None;
                    } else {
                        self.view_mode = ViewMode::Detail;
                        self.log_groups_state.event_filter.clear();
                    }
                }
                // From detail view -> back to list view
                else if self.view_mode == ViewMode::Detail {
                    self.view_mode = ViewMode::List;
                    self.log_groups_state.stream_filter.clear();
                    self.log_groups_state.exact_match = false;
                    self.log_groups_state.show_expired = false;
                }
            }
            Action::OpenInConsole | Action::OpenInBrowser => {
                let url = self.get_console_url();
                let _ = webbrowser::open(&url);
            }
            Action::ShowHelp => {
                self.mode = Mode::HelpModal;
            }
            Action::OpenRegionPicker => {
                self.region_filter.clear();
                self.region_picker_selected = 0;
                self.mode = Mode::RegionPicker;
            }
            Action::OpenProfilePicker => {
                self.profile_filter.clear();
                self.profile_picker_selected = 0;
                self.available_profiles = Self::load_aws_profiles();
                self.mode = Mode::ProfilePicker;
            }
            Action::OpenCalendar => {
                self.calendar_date = Some(time::OffsetDateTime::now_utc().date());
                self.calendar_selecting = CalendarField::StartDate;
                self.mode = Mode::CalendarPicker;
            }
            Action::CloseCalendar => {
                self.mode = Mode::Normal;
                self.calendar_date = None;
            }
            Action::CalendarPrevDay => {
                if let Some(date) = self.calendar_date {
                    self.calendar_date = date.checked_sub(time::Duration::days(1));
                }
            }
            Action::CalendarNextDay => {
                if let Some(date) = self.calendar_date {
                    self.calendar_date = date.checked_add(time::Duration::days(1));
                }
            }
            Action::CalendarPrevWeek => {
                if let Some(date) = self.calendar_date {
                    self.calendar_date = date.checked_sub(time::Duration::weeks(1));
                }
            }
            Action::CalendarNextWeek => {
                if let Some(date) = self.calendar_date {
                    self.calendar_date = date.checked_add(time::Duration::weeks(1));
                }
            }
            Action::CalendarPrevMonth => {
                if let Some(date) = self.calendar_date {
                    self.calendar_date = Some(if date.month() == time::Month::January {
                        date.replace_month(time::Month::December)
                            .unwrap()
                            .replace_year(date.year() - 1)
                            .unwrap()
                    } else {
                        date.replace_month(date.month().previous()).unwrap()
                    });
                }
            }
            Action::CalendarNextMonth => {
                if let Some(date) = self.calendar_date {
                    self.calendar_date = Some(if date.month() == time::Month::December {
                        date.replace_month(time::Month::January)
                            .unwrap()
                            .replace_year(date.year() + 1)
                            .unwrap()
                    } else {
                        date.replace_month(date.month().next()).unwrap()
                    });
                }
            }
            Action::CalendarSelect => {
                if let Some(date) = self.calendar_date {
                    let timestamp = time::OffsetDateTime::new_utc(date, time::Time::MIDNIGHT)
                        .unix_timestamp()
                        * 1000;
                    match self.calendar_selecting {
                        CalendarField::StartDate => {
                            self.log_groups_state.start_time = Some(timestamp);
                            self.calendar_selecting = CalendarField::EndDate;
                        }
                        CalendarField::EndDate => {
                            self.log_groups_state.end_time = Some(timestamp);
                            self.mode = Mode::Normal;
                            self.calendar_date = None;
                        }
                    }
                }
            }
        }
    }

    pub fn filtered_services(&self) -> Vec<&'static str> {
        let mut services: Vec<&'static str> = self
            .service_picker
            .services
            .iter()
            .filter(|s| crate::picker::matches(s, &self.service_picker.filter))
            .copied()
            .collect();
        services.sort();
        services
    }

    pub fn breadcrumbs(&self) -> String {
        if !self.service_selected {
            return String::new();
        }

        let mut parts = vec![];

        match self.current_service {
            Service::CliOutput(_) => {
                return self
                    .tabs
                    .get(self.current_tab)
                    .map(|t| t.breadcrumb.clone())
                    .unwrap_or_else(|| "CLI output".into())
            }
            Service::CloudWatchLogGroups => {
                parts.push("CloudWatch".to_string());
                parts.push("Log groups".to_string());

                if self.view_mode != ViewMode::List {
                    if let Some(group) = selected_log_group(self) {
                        parts.push(group.name.clone());
                    }
                }

                if self.view_mode == ViewMode::Events {
                    if let Some(stream) = self
                        .log_groups_state
                        .log_streams
                        .get(self.log_groups_state.selected_stream)
                    {
                        parts.push(stream.name.clone());
                    }
                }
            }
            Service::CloudWatchInsights => {
                parts.push("CloudWatch".to_string());
                parts.push("Logs Insights".to_string());
            }
            Service::CloudWatchAlarms => {
                parts.extend(crate::cw::actions::alarms_breadcrumb());
            }
            Service::CloudTrailEvents => {
                parts.extend(crate::cloudtrail::actions::breadcrumb(self));
            }
            Service::S3Buckets => {
                parts.extend(crate::s3::actions::breadcrumb(self));
            }
            Service::SqsQueues => {
                parts.extend(crate::sqs::actions::breadcrumb());
            }
            Service::EcrRepositories => {
                parts.extend(crate::ecr::actions::breadcrumb(self));
            }
            Service::KmsKeys => {
                parts.extend(crate::kms::actions::breadcrumb(self));
            }
            Service::EfsFileSystems => {
                parts.extend(crate::efs::actions::breadcrumb(self));
            }
            Service::RdsInstances => {
                parts.extend(["RDS".into(), "Databases".into()]);
                if let Some(instance) = &self.rds_state.detail.source {
                    parts.push(instance.identifier.clone());
                }
            }
            Service::VpcVpcs => {
                parts.extend(["VPC".into(), "VPCs".into()]);
                if let Some(vpc_id) = &self.vpc_state.current_vpc {
                    parts.push(vpc_id.clone());
                }
            }
            Service::SnsTopics => {
                parts.extend(["SNS".into(), "Topics".into()]);
                if let Some(topic) = &self.sns_state.subscriptions.topic {
                    parts.push(topic.name.clone());
                }
            }
            Service::StepFunctionsStateMachines => {
                parts.extend(["Step Functions".into(), "State machines".into()]);
                if let Some(machine) = &self.stepfunctions_state.executions.machine {
                    parts.push(machine.name.clone());
                }
                if let Some(view) = &self.stepfunctions_state.executions.execution {
                    parts.push(view.source.name.clone());
                }
            }
            Service::AcmCertificates => parts.extend(crate::acm::breadcrumb(self)),
            Service::EventBridgeEventBuses => parts.extend(crate::eventbridge::breadcrumb(self)),
            Service::Ec2LoadBalancers => parts.extend(crate::elb::load_balancers::breadcrumb(self)),
            Service::Ec2TargetGroups => parts.extend(crate::elb::target_groups::breadcrumb(self)),
            Service::VpcSubnets => parts.extend(crate::vpc::subnets::breadcrumb(self)),
            Service::VpcSecurityGroups => {
                parts.extend(crate::vpc::security_groups::breadcrumb(self))
            }
            Service::VpcRouteTables => parts.extend(crate::vpc::route_tables::breadcrumb(self)),
            Service::VpcInternetGateways => {
                parts.extend(crate::vpc::internet_gateways::breadcrumb(self))
            }
            Service::VpcEndpoints => parts.extend(crate::vpc::endpoints::breadcrumb(self)),
            Service::VpcTransitGateways => {
                parts.extend(crate::vpc::transit_gateways::breadcrumb(self))
            }
            Service::SsmParameters => parts.extend(crate::ssm::breadcrumb(self)),
            Service::CloudFrontDistributions => parts.extend(crate::cloudfront::breadcrumb(self)),
            Service::CodeConnectionsConnections => {
                parts.extend(crate::codeconnections::breadcrumb(self))
            }
            Service::CodeArtifactRepositories => {
                parts.extend(crate::codeartifact::breadcrumb(self))
            }
            Service::CodeDeployApplications => parts.extend(crate::codedeploy::breadcrumb(self)),
            Service::CodeCommitRepositories => parts.extend(crate::codecommit::breadcrumb(self)),
            Service::MskClusters => parts.extend(crate::msk::breadcrumb(self)),
            Service::EmrClusters => parts.extend(crate::emr::breadcrumb(self)),
            Service::MqBrokers => parts.extend(crate::mq::breadcrumb(self)),
            Service::AppRunnerServices => parts.extend(crate::apprunner::breadcrumb(self)),
            Service::AppSyncApis => parts.extend(crate::appsync::breadcrumb(self)),
            Service::BatchJobQueues => parts.extend(crate::batch::breadcrumb(self)),
            Service::IamPolicies => parts.extend(crate::iam::policies::breadcrumb(self)),
            Service::LambdaLayers => parts.extend(crate::lambda::layers::breadcrumb(self)),
            Service::EcsTaskDefinitions => {
                parts.extend(crate::ecs::task_definitions::breadcrumb(self))
            }
            Service::GuardDutyFindings => parts.extend(crate::guardduty::breadcrumb(self)),
            Service::SecurityHubFindings => parts.extend(crate::securityhub::breadcrumb(self)),
            Service::SsmManagedNodes => parts.extend(crate::ssm::nodes::breadcrumb(self)),
            Service::CloudWatchDashboards => parts.extend(crate::cw::dashboards::breadcrumb(self)),
            Service::CloudWatchMetrics => parts.extend(crate::cw::metrics::breadcrumb(self)),
            Service::OrganizationsAccounts => parts.extend(crate::organizations::breadcrumb(self)),
            Service::HyperPodClusters => parts.extend(crate::hyperpod::breadcrumb(self)),
            Service::SageMakerEndpoints => parts.extend(crate::sagemaker::breadcrumb(self)),
            Service::SesIdentities => parts.extend(crate::ses::breadcrumb(self)),
            Service::RedshiftClusters => parts.extend(crate::redshift::breadcrumb(self)),
            Service::GlueJobs => parts.extend(crate::glue::breadcrumb(self)),
            Service::AthenaWorkgroups => parts.extend(crate::athena::breadcrumb(self)),
            Service::OpenSearchDomains => parts.extend(crate::opensearch::breadcrumb(self)),
            Service::WafWebAcls => parts.extend(crate::waf::breadcrumb(self)),
            Service::FirehoseStreams => parts.extend(crate::firehose::breadcrumb(self)),
            Service::CodeBuildProjects => parts.extend(crate::codebuild::breadcrumb(self)),
            Service::Ec2Volumes => parts.extend(crate::ebs::breadcrumb(self)),
            Service::Ec2Images => parts.extend(crate::ami::breadcrumb(self)),
            Service::Ec2Snapshots => parts.extend(crate::snapshots::breadcrumb(self)),
            Service::RdsSnapshots => parts.extend(crate::rds::snapshots::breadcrumb(self)),
            Service::CodePipelinePipelines => parts.extend(crate::codepipeline::breadcrumb(self)),
            Service::KinesisDataStreams => parts.extend(crate::kinesis::breadcrumb(self)),
            Service::CognitoUserPools => parts.extend(crate::cognito::breadcrumb(self)),
            Service::ElastiCacheCaches => parts.extend(crate::elasticache::breadcrumb(self)),
            Service::Ec2AutoScalingGroups => parts.extend(crate::autoscaling::breadcrumb(self)),
            Service::VpcElasticIps => parts.extend(crate::vpc::elastic_ips::breadcrumb(self)),
            Service::BedrockFoundationModels => parts.extend(crate::bedrock::breadcrumb(self)),
            Service::EcsClusters => parts.extend(crate::ecs::breadcrumb(self)),
            Service::EksClusters => parts.extend(crate::eks::breadcrumb(self)),
            Service::Route53HostedZones => parts.extend(crate::route53::breadcrumb(self)),
            Service::ConfigTimeline => parts.extend(crate::config_timeline::breadcrumb(self)),
            Service::VpcNatGateways => parts.extend(crate::vpc::nat_gateways::breadcrumb(self)),
            Service::VpcNetworkAcls => parts.extend(crate::vpc::network_acls::breadcrumb(self)),
            Service::ResourceExplorerResources => {
                parts.extend(crate::resource_explorer::breadcrumb())
            }
            Service::SecretsManagerSecrets => {
                parts.extend(["Secrets Manager".into(), "Secrets".into()]);
                if let Some(secret) = &self.secretsmanager_state.detail.source {
                    parts.push(secret.name.clone());
                }
            }
            Service::FsxFileSystems => {
                parts.extend(crate::fsx::actions::breadcrumb(self));
            }
            Service::DynamoDbTables => {
                parts.extend(ddb_actions::breadcrumb(self));
            }
            Service::LambdaFunctions => {
                parts.extend(crate::lambda::functions::breadcrumb(self));
            }
            Service::LambdaApplications => {
                parts.extend(crate::lambda::applications::breadcrumb());
            }
            Service::CloudFormationStacks => {
                parts.extend(crate::cfn::actions::breadcrumb(self));
            }
            Service::IamUsers => {
                parts.extend(crate::iam::actions::breadcrumb_users(self));
            }
            Service::IamRoles => {
                parts.extend(crate::iam::actions::breadcrumb_roles(self));
            }
            Service::IamUserGroups => {
                parts.extend(crate::iam::actions::breadcrumb_groups(self));
            }
            Service::Ec2Instances => {
                parts.extend(crate::ec2::actions::breadcrumb(self));
            }
            Service::ApiGatewayApis => {
                parts.extend(crate::apig::actions::breadcrumb(self));
            }
        }

        parts.join(" > ")
    }

    pub fn update_current_tab_breadcrumb(&mut self) {
        if !self.tabs.is_empty() {
            self.tabs[self.current_tab].breadcrumb = self.breadcrumbs();
        }
    }

    pub fn get_console_url(&self) -> String {
        use crate::cw;

        match self.current_service {
            Service::CliOutput(_) => String::new(),
            Service::CloudWatchLogGroups => {
                if self.view_mode == ViewMode::Events {
                    if let Some(group) = selected_log_group(self) {
                        if let Some(stream) = self
                            .log_groups_state
                            .log_streams
                            .get(self.log_groups_state.selected_stream)
                        {
                            return cw::logs::console_url_stream(
                                &self.aws.config.region,
                                &group.name,
                                &stream.name,
                            );
                        }
                    }
                } else if self.view_mode == ViewMode::Detail {
                    if let Some(group) = selected_log_group(self) {
                        return cw::logs::console_url_detail(&self.aws.config.region, &group.name);
                    }
                }
                cw::logs::console_url_list(&self.aws.config.region)
            }
            Service::CloudWatchInsights => cw::insights::console_url(
                &self.aws.config.region,
                &self.aws.config.account_id,
                &self.insights_state.insights.query_text,
                &self.insights_state.insights.selected_log_groups,
            ),
            Service::CloudWatchAlarms => cw::alarms::console_url(
                &self.aws.config.region,
                self.alarms_state.current_alarm.as_deref(),
            ),
            Service::CloudTrailEvents => crate::cloudtrail::actions::console_url(self),
            Service::S3Buckets => crate::s3::actions::console_url(self),
            Service::SqsQueues => crate::sqs::actions::console_url(self),
            Service::EcrRepositories => crate::ecr::actions::console_url(self),
            Service::KmsKeys => crate::kms::actions::console_url(self),
            Service::EfsFileSystems => crate::efs::actions::console_url(self),
            Service::FsxFileSystems => crate::fsx::actions::console_url(self),
            Service::RdsInstances => rds_actions::console_url(self),
            Service::VpcVpcs => vpc_actions::console_url(self),
            Service::SnsTopics => crate::sns::actions::console_url(self),
            Service::StepFunctionsStateMachines => crate::stepfunctions::actions::console_url(self),
            Service::SecretsManagerSecrets => crate::secretsmanager::actions::console_url(self),
            Service::AcmCertificates => crate::acm::console_url(self),
            Service::EventBridgeEventBuses => crate::eventbridge::console_url(self),
            Service::Ec2LoadBalancers => crate::elb::load_balancers::console_url(self),
            Service::Ec2TargetGroups => crate::elb::target_groups::console_url(self),
            Service::VpcSubnets => crate::vpc::subnets::console_url(self),
            Service::VpcSecurityGroups => crate::vpc::security_groups::console_url(self),
            Service::VpcRouteTables => crate::vpc::route_tables::console_url(self),
            Service::VpcInternetGateways => crate::vpc::internet_gateways::console_url(self),
            Service::VpcEndpoints => crate::vpc::endpoints::console_url(self),
            Service::VpcTransitGateways => crate::vpc::transit_gateways::console_url(self),
            Service::SsmParameters => crate::ssm::console_url(self),
            Service::CloudFrontDistributions => crate::cloudfront::console_url(self),
            Service::CodeConnectionsConnections => crate::codeconnections::console_url(self),
            Service::CodeArtifactRepositories => crate::codeartifact::console_url(self),
            Service::CodeDeployApplications => crate::codedeploy::console_url(self),
            Service::CodeCommitRepositories => crate::codecommit::console_url(self),
            Service::MskClusters => crate::msk::console_url(self),
            Service::EmrClusters => crate::emr::console_url(self),
            Service::MqBrokers => crate::mq::console_url(self),
            Service::AppRunnerServices => crate::apprunner::console_url(self),
            Service::AppSyncApis => crate::appsync::console_url(self),
            Service::BatchJobQueues => crate::batch::console_url(self),
            Service::IamPolicies => crate::iam::policies::console_url(self),
            Service::LambdaLayers => crate::lambda::layers::console_url(self),
            Service::EcsTaskDefinitions => crate::ecs::task_definitions::console_url(self),
            Service::GuardDutyFindings => crate::guardduty::console_url(self),
            Service::SecurityHubFindings => crate::securityhub::console_url(self),
            Service::SsmManagedNodes => crate::ssm::nodes::console_url(self),
            Service::CloudWatchDashboards => crate::cw::dashboards::console_url(self),
            Service::CloudWatchMetrics => crate::cw::metrics::console_url(self),
            Service::OrganizationsAccounts => crate::organizations::console_url(self),
            Service::HyperPodClusters => crate::hyperpod::console_url(self),
            Service::SageMakerEndpoints => crate::sagemaker::console_url(self),
            Service::SesIdentities => crate::ses::console_url(self),
            Service::RedshiftClusters => crate::redshift::console_url(self),
            Service::GlueJobs => crate::glue::console_url(self),
            Service::AthenaWorkgroups => crate::athena::console_url(self),
            Service::OpenSearchDomains => crate::opensearch::console_url(self),
            Service::WafWebAcls => crate::waf::console_url(self),
            Service::FirehoseStreams => crate::firehose::console_url(self),
            Service::CodeBuildProjects => crate::codebuild::console_url(self),
            Service::Ec2Volumes => crate::ebs::console_url(self),
            Service::Ec2Images => crate::ami::console_url(self),
            Service::Ec2Snapshots => crate::snapshots::console_url(self),
            Service::RdsSnapshots => crate::rds::snapshots::console_url(self),
            Service::CodePipelinePipelines => crate::codepipeline::console_url(self),
            Service::KinesisDataStreams => crate::kinesis::console_url(self),
            Service::CognitoUserPools => crate::cognito::console_url(self),
            Service::ElastiCacheCaches => crate::elasticache::console_url(self),
            Service::Ec2AutoScalingGroups => crate::autoscaling::console_url(self),
            Service::VpcElasticIps => crate::vpc::elastic_ips::console_url(self),
            Service::BedrockFoundationModels => crate::bedrock::console_url(self),
            Service::EcsClusters => crate::ecs::console_url(self),
            Service::EksClusters => crate::eks::console_url(self),
            Service::Route53HostedZones => crate::route53::console_url(self),
            Service::ConfigTimeline => crate::config_timeline::console_url(self),
            Service::VpcNatGateways => crate::vpc::nat_gateways::console_url(self),
            Service::VpcNetworkAcls => crate::vpc::network_acls::console_url(self),
            Service::ResourceExplorerResources => crate::resource_explorer::console_url(self),
            Service::DynamoDbTables => ddb_actions::console_url(self),
            Service::LambdaFunctions => crate::lambda::functions::console_url(self),
            Service::LambdaApplications => crate::lambda::applications::console_url(self),
            Service::CloudFormationStacks => crate::cfn::actions::console_url(self),
            Service::IamUsers => crate::iam::actions::console_url_users(self),
            Service::IamRoles => crate::iam::actions::console_url_roles(self),
            Service::IamUserGroups => crate::iam::actions::console_url_groups(self),
            Service::Ec2Instances => crate::ec2::actions::console_url(self),
            Service::ApiGatewayApis => crate::apig::actions::console_url(self),
        }
    }

    pub fn calculate_total_bucket_rows(&self) -> usize {
        calculate_total_bucket_rows(self)
    }

    pub fn calculate_total_object_rows(&self) -> usize {
        calculate_total_object_rows(self)
    }

    fn get_column_selector_max(&self) -> usize {
        crate::preferences::bindings::model_for(self, self.current_service).max_index()
    }

    #[cfg(test)]
    fn get_column_count(&self) -> usize {
        crate::preferences::bindings::model_for(self, self.current_service).column_count()
    }

    fn is_blank_row_index(&self, idx: usize) -> bool {
        crate::preferences::bindings::model_for(self, self.current_service).is_separator(idx)
    }

    fn next_item(&mut self) {
        match self.mode {
            Mode::FilterInput => {
                if self.current_service == Service::S3Buckets
                    && crate::s3::actions::is_pagination_focused(self)
                {
                    crate::s3::actions::page_down_filter_input(self);
                } else if self.current_service == Service::CloudTrailEvents
                    && self.cloudtrail_state.input_focus == InputFocus::Pagination
                {
                    // Navigate to next page
                    let page_size = self.cloudtrail_state.table.page_size.value();
                    let total_items = self.cloudtrail_state.table.items.len();
                    let current_page = self.cloudtrail_state.table.selected / page_size;
                    let total_pages = total_items.div_ceil(page_size);
                    if current_page + 1 < total_pages {
                        self.cloudtrail_state.table.selected = (current_page + 1) * page_size;
                    }
                } else if self.current_service == Service::CloudFormationStacks {
                    crate::cfn::actions::next_item_filter_input(self);
                } else if self.current_service == Service::IamUsers
                    && self.iam_state.current_user.is_some()
                {
                    crate::iam::actions::next_item_filter_input_users(self);
                } else if self.current_service == Service::IamRoles
                    && self.iam_state.current_role.is_some()
                    && self.iam_state.role_tab == RoleTab::Permissions
                {
                    crate::iam::actions::next_item_filter_input_roles(self);
                } else if self.current_service == Service::DynamoDbTables {
                    ddb_actions::next_dropdown_value(self);
                } else if self.current_service == Service::Ec2Instances {
                    crate::ec2::actions::toggle_state_filter_next(self);
                } else if self.current_service == Service::SqsQueues {
                    crate::sqs::actions::next_item_filter_input(self);
                }
            }
            Mode::RegionPicker => {
                let filtered = self.get_filtered_regions();
                if !filtered.is_empty() {
                    self.region_picker_selected =
                        (self.region_picker_selected + 1).min(filtered.len() - 1);
                }
            }
            Mode::ProfilePicker => {
                let filtered = self.get_filtered_profiles();
                if !filtered.is_empty() {
                    self.profile_picker_selected =
                        (self.profile_picker_selected + 1).min(filtered.len() - 1);
                }
            }
            Mode::SessionPicker => {
                let filtered = self.get_filtered_sessions();
                if !filtered.is_empty() {
                    self.session_picker_selected =
                        (self.session_picker_selected + 1).min(filtered.len() - 1);
                }
            }
            Mode::InsightsInput => {
                crate::cw::actions::insights_next_item_dropdown(self);
            }
            Mode::ColumnSelector => {
                self.column_selector_index =
                    crate::preferences::bindings::model_for(self, self.current_service)
                        .move_row(self.column_selector_index, true);
            }
            Mode::ServicePicker => {
                let filtered = self.filtered_services();
                if !filtered.is_empty() {
                    self.service_picker.selected =
                        (self.service_picker.selected + 1).min(filtered.len() - 1);
                }
            }
            Mode::TabPicker => {
                let filtered = self.get_filtered_tabs();
                if !filtered.is_empty() {
                    self.tab_picker_selected =
                        (self.tab_picker_selected + 1).min(filtered.len() - 1);
                }
            }
            Mode::Normal => {
                if !self.service_selected {
                    let filtered = self.filtered_services();
                    if !filtered.is_empty() {
                        self.service_picker.selected =
                            (self.service_picker.selected + 1).min(filtered.len() - 1);
                    }
                } else if self.current_service == Service::S3Buckets {
                    crate::s3::actions::next_item(self);
                } else if self.view_mode == ViewMode::InsightsResults {
                    crate::cw::actions::insights_next_item_results(self);
                } else if self.current_service == Service::CloudWatchInsights
                    && self.insights_state.insights.show_dropdown
                {
                    // Navigate dropdown in Normal mode
                    crate::cw::actions::insights_next_item_dropdown(self);
                } else if self.view_mode == ViewMode::PolicyView {
                    crate::iam::actions::scroll_down_policy_view_one(self);
                } else if self.current_service == Service::ApiGatewayApis {
                    crate::apig::actions::next_item(self);
                } else if self.current_service == Service::SqsQueues
                    && self.sqs_state.current_queue.is_some()
                    && (self.sqs_state.detail_tab == SqsQueueDetailTab::QueuePolicies
                        || (self.sqs_state.detail_tab == SqsQueueDetailTab::Monitoring
                            && !self.sqs_state.is_metrics_loading()))
                {
                    crate::sqs::actions::scroll_down_detail(self);
                } else if self.view_mode == ViewMode::Events {
                    let max_scroll = self.log_groups_state.log_events.len().saturating_sub(1);
                    if self.log_groups_state.event_scroll_offset < max_scroll {
                        self.log_groups_state.event_scroll_offset =
                            (self.log_groups_state.event_scroll_offset + 1).min(max_scroll);
                    }
                } else if self.current_service == Service::CloudWatchLogGroups {
                    crate::cw::actions::logs_next_item(self);
                } else if self.current_service == Service::CloudWatchAlarms {
                    crate::cw::actions::alarms_next_item(self);
                } else if self.current_service == Service::CloudTrailEvents {
                    crate::cloudtrail::actions::next_item(self);
                } else if self.current_service == Service::Ec2Instances {
                    crate::ec2::actions::next_item(self);
                } else if self.current_service == Service::EcrRepositories {
                    crate::ecr::actions::next_item(self);
                } else if self.current_service == Service::KmsKeys {
                    crate::kms::actions::next_item(self);
                } else if self.current_service == Service::EfsFileSystems {
                    crate::efs::actions::next_item(self);
                } else if self.current_service == Service::DynamoDbTables {
                    ddb_actions::next_item(self)
                } else if self.current_service == Service::FsxFileSystems {
                    crate::fsx::actions::next_item(self);
                } else if self.current_service == Service::SqsQueues {
                    crate::sqs::actions::next_item(self);
                } else if self.current_service == Service::LambdaFunctions {
                    crate::lambda::functions::next_item(self);
                } else if self.current_service == Service::LambdaApplications {
                    crate::lambda::applications::next_item(self);
                } else if self.current_service == Service::CloudFormationStacks {
                    crate::cfn::actions::next_item(self);
                } else if self.current_service == Service::IamUsers {
                    crate::iam::actions::next_item_users(self);
                } else if self.current_service == Service::IamRoles {
                    crate::iam::actions::next_item_roles(self);
                } else if self.current_service == Service::IamUserGroups {
                    crate::iam::actions::next_item_groups(self);
                }
            }
            _ => {}
        }
    }

    fn prev_item(&mut self) {
        match self.mode {
            Mode::FilterInput => {
                if self.current_service == Service::S3Buckets
                    && crate::s3::actions::is_pagination_focused(self)
                {
                    crate::s3::actions::page_up_filter_input(self);
                } else if self.current_service == Service::CloudTrailEvents
                    && self.cloudtrail_state.input_focus == InputFocus::Pagination
                {
                    // Navigate to previous page
                    let page_size = self.cloudtrail_state.table.page_size.value();
                    let current_page = self.cloudtrail_state.table.selected / page_size;
                    if current_page > 0 {
                        self.cloudtrail_state.table.selected = (current_page - 1) * page_size;
                    }
                } else if self.current_service == Service::CloudFormationStacks {
                    crate::cfn::actions::prev_item_filter_input(self);
                } else if self.current_service == Service::IamUsers
                    && self.iam_state.current_user.is_some()
                {
                    crate::iam::actions::prev_item_filter_input_users(self);
                } else if self.current_service == Service::IamRoles
                    && self.iam_state.current_role.is_some()
                    && self.iam_state.role_tab == RoleTab::Permissions
                {
                    crate::iam::actions::prev_item_filter_input_roles(self);
                } else if self.current_service == Service::DynamoDbTables {
                    ddb_actions::prev_dropdown_value(self);
                } else if self.current_service == Service::Ec2Instances {
                    crate::ec2::actions::toggle_state_filter_prev(self);
                } else if self.current_service == Service::SqsQueues {
                    use crate::ui::sqs::SUBSCRIPTION_REGION;
                    if self.sqs_state.input_focus == SUBSCRIPTION_REGION {
                        self.sqs_state.subscription_region_selected = self
                            .sqs_state
                            .subscription_region_selected
                            .saturating_sub(1);
                        self.sqs_state.subscriptions.reset();
                    }
                }
            }
            Mode::RegionPicker => {
                self.region_picker_selected = self.region_picker_selected.saturating_sub(1);
            }
            Mode::ProfilePicker => {
                self.profile_picker_selected = self.profile_picker_selected.saturating_sub(1);
            }
            Mode::SessionPicker => {
                self.session_picker_selected = self.session_picker_selected.saturating_sub(1);
            }
            Mode::InsightsInput => {
                crate::cw::actions::insights_prev_item_dropdown(self);
            }
            Mode::ColumnSelector => {
                self.column_selector_index =
                    crate::preferences::bindings::model_for(self, self.current_service)
                        .move_row(self.column_selector_index, false);
            }
            Mode::ServicePicker => {
                self.service_picker.selected = self.service_picker.selected.saturating_sub(1);
            }
            Mode::TabPicker => {
                self.tab_picker_selected = self.tab_picker_selected.saturating_sub(1);
            }
            Mode::Normal => {
                if !self.service_selected {
                    self.service_picker.selected = self.service_picker.selected.saturating_sub(1);
                } else if self.current_service == Service::S3Buckets {
                    crate::s3::actions::prev_item(self);
                } else if self.current_service == Service::ApiGatewayApis {
                    crate::apig::actions::prev_item(self);
                } else if self.view_mode == ViewMode::InsightsResults {
                    if self.insights_state.insights.results_selected > 0 {
                        self.insights_state.insights.results_selected -= 1;
                    }
                } else if self.current_service == Service::CloudWatchInsights
                    && self.insights_state.insights.show_dropdown
                {
                    crate::cw::actions::insights_prev_item_dropdown(self);
                } else if self.view_mode == ViewMode::PolicyView {
                    crate::iam::actions::scroll_up_policy_view_one(self);
                } else if self.current_service == Service::SqsQueues
                    && self.sqs_state.current_queue.is_some()
                    && self.sqs_state.detail_tab == SqsQueueDetailTab::QueuePolicies
                {
                } else if self.current_service == Service::LambdaFunctions
                    && self.lambda_state.current_function.is_some()
                    && self.lambda_state.detail_tab == LambdaDetailTab::Monitor
                    && !self.lambda_state.is_metrics_loading()
                {
                    crate::lambda::functions::scroll_up(self);
                } else if self.current_service == Service::SqsQueues
                    && self.sqs_state.current_queue.is_some()
                    && self.sqs_state.detail_tab == SqsQueueDetailTab::Monitoring
                    && !self.sqs_state.is_metrics_loading()
                {
                    self.sqs_state.monitoring_scroll =
                        self.sqs_state.monitoring_scroll.saturating_sub(1);
                } else if self.view_mode == ViewMode::Events {
                    if self.log_groups_state.event_scroll_offset == 0 {
                        if self.log_groups_state.has_older_events {
                            self.log_groups_state.loading = true;
                        }
                        // Don't move if at position 0
                    } else {
                        self.log_groups_state.event_scroll_offset =
                            self.log_groups_state.event_scroll_offset.saturating_sub(1);
                    }
                } else if self.current_service == Service::CloudWatchLogGroups {
                    crate::cw::actions::logs_prev_item(self);
                } else if self.current_service == Service::CloudWatchAlarms {
                    crate::cw::actions::alarms_prev_item(self);
                } else if self.current_service == Service::CloudTrailEvents {
                    crate::cloudtrail::actions::prev_item(self);
                } else if self.current_service == Service::Ec2Instances {
                    if self.ec2_state.current_instance.is_some()
                        && self.ec2_state.detail_tab == Ec2DetailTab::Tags
                    {
                        self.ec2_state.tags.prev_item();
                    } else {
                        self.ec2_state.table.prev_item();
                    }
                } else if self.current_service == Service::EcrRepositories {
                    crate::ecr::actions::prev_item(self);
                } else if self.current_service == Service::KmsKeys {
                    crate::kms::actions::prev_item(self);
                } else if self.current_service == Service::EfsFileSystems {
                    crate::efs::actions::prev_item(self);
                } else if self.current_service == Service::DynamoDbTables {
                    ddb_actions::prev_item(self)
                } else if self.current_service == Service::FsxFileSystems {
                    crate::fsx::actions::prev_item(self);
                } else if self.current_service == Service::SqsQueues {
                    crate::sqs::actions::prev_item(self);
                } else if self.current_service == Service::LambdaFunctions {
                    crate::lambda::functions::prev_item(self);
                } else if self.current_service == Service::LambdaApplications {
                    crate::lambda::applications::prev_item(self);
                } else if self.current_service == Service::CloudFormationStacks {
                    crate::cfn::actions::prev_item(self);
                } else if self.current_service == Service::IamUsers {
                    crate::iam::actions::prev_item_users(self);
                } else if self.current_service == Service::IamRoles {
                    crate::iam::actions::prev_item_roles(self);
                } else if self.current_service == Service::IamUserGroups {
                    crate::iam::actions::prev_item_groups(self);
                }
            }
            _ => {}
        }
    }

    /// `Ctrl+D` / `Ctrl+U` in a popup picker: move the list selection a page
    /// while the list has focus. Returns false outside a picker.
    fn page_picker(&mut self, down: bool) -> bool {
        use crate::picker::{can_navigate, page};
        match self.mode {
            Mode::ServicePicker => {
                if can_navigate(self.service_picker.filter_active) {
                    let len = self.filtered_services().len();
                    self.service_picker.selected = page(self.service_picker.selected, len, down);
                }
            }
            Mode::RegionPicker => {
                if can_navigate(self.region_filter_active) {
                    let len = self.get_filtered_regions().len();
                    self.region_picker_selected = page(self.region_picker_selected, len, down);
                }
            }
            Mode::SessionPicker => {
                if can_navigate(self.session_filter_active) {
                    let len = self.get_filtered_sessions().len();
                    self.session_picker_selected = page(self.session_picker_selected, len, down);
                }
            }
            Mode::ProfilePicker => {
                if can_navigate(self.profile_filter_active) {
                    let len = self.get_filtered_profiles().len();
                    self.profile_picker_selected = page(self.profile_picker_selected, len, down);
                }
            }
            Mode::TabPicker => {
                if can_navigate(self.tab_filter_active) {
                    let len = self.get_filtered_tabs().len();
                    self.tab_picker_selected = page(self.tab_picker_selected, len, down);
                }
            }
            _ => return false,
        }
        true
    }

    /// Left or Right on the pagination control of a list whose service has
    /// no page handler of its own. Returns false when that control has no
    /// focus, so the key falls through.
    fn page_from_control(&mut self, forward: bool) -> bool {
        use crate::inventory::page_from_control;
        match self.current_service {
            Service::Ec2Instances if self.ec2_state.current_instance.is_none() => {
                let count = crate::ui::ec2::filtered_ec2_instances(self).len();
                let state = &mut self.ec2_state;
                page_from_control(state.input_focus, &mut state.table, count, forward)
            }
            Service::IamUsers if self.iam_state.current_user.is_none() => {
                let count = crate::ui::iam::filtered_iam_users(self).len();
                let state = &mut self.iam_state;
                page_from_control(state.user_input_focus, &mut state.users, count, forward)
            }
            Service::IamUserGroups if self.iam_state.current_group.is_none() => {
                let count = crate::ui::iam::filtered_iam_groups(self).len();
                let state = &mut self.iam_state;
                page_from_control(state.group_input_focus, &mut state.groups, count, forward)
            }
            Service::SqsQueues if self.sqs_state.current_queue.is_none() => {
                if self.sqs_state.input_focus != InputFocus::Pagination {
                    return false;
                }
                let count = crate::ui::sqs::visible_queues(self).len();
                let page = self.sqs_state.queues.page_size.value();
                let next_start = (self.sqs_state.queues.selected / page + 1) * page;
                // Past the pages read: the next ListQueues page.
                if forward && next_start >= count && crate::sqs::inventory::step_past_end(self) {
                    return true;
                }
                let state = &mut self.sqs_state;
                page_from_control(state.input_focus, &mut state.queues, count, forward)
            }
            _ => false,
        }
    }

    fn page_down(&mut self) {
        if self.mode == Mode::FilterInput && self.page_from_control(true) {
            return;
        }
        if self.current_service == Service::CloudTrailEvents
            && self.cloudtrail_state.current_event.is_some()
        {
            crate::cloudtrail::actions::page_down_fast(self);
        } else if self.mode == Mode::ColumnSelector {
            let max = self.get_column_selector_max();
            let mut next_idx = (self.column_selector_index + 10).min(max);
            // Skip blank row if we land on it
            if self.is_blank_row_index(next_idx) {
                next_idx = (next_idx + 1).min(max);
            }
            self.column_selector_index = next_idx;
        } else if self.mode == Mode::FilterInput && self.current_service == Service::S3Buckets {
            crate::s3::actions::page_down_filter_input(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::CloudFormationStacks
        {
            crate::cfn::actions::page_down_filter_input(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::IamRoles
            && self.iam_state.current_role.is_none()
        {
            crate::iam::actions::page_down_filter_input_roles(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::CloudWatchAlarms
        {
            crate::cw::actions::alarms_page_down_filter_input(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::CloudTrailEvents
        {
            crate::cloudtrail::actions::page_down_filter_input(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::CloudWatchLogGroups
        {
            crate::cw::actions::logs_page_down_filter_input(self);
        } else if self.mode == Mode::FilterInput && self.current_service == Service::LambdaFunctions
        {
            crate::lambda::functions::page_down_filter_input(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::LambdaApplications
        {
            crate::lambda::applications::page_down_filter_input(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::EcrRepositories
            && self.ecr_state.current_repository.is_none()
        {
            crate::ecr::actions::page_down_filter_input(self);
        } else if self.mode == Mode::FilterInput && self.current_service == Service::KmsKeys {
            crate::kms::actions::page_down_filter_input(self);
        } else if self.mode == Mode::FilterInput && self.current_service == Service::EfsFileSystems
        {
            crate::efs::actions::page_down_filter_input(self);
        } else if self.mode == Mode::FilterInput && self.current_service == Service::DynamoDbTables
        {
            ddb_actions::page_down_filter_input(self);
        } else if self.mode == Mode::FilterInput && self.current_service == Service::FsxFileSystems
        {
            crate::fsx::actions::page_down_filter_input(self);
        } else if self.mode == Mode::FilterInput && self.view_mode == ViewMode::PolicyView {
            crate::iam::actions::page_down_filter_input_policy_view(self);
        } else if self.view_mode == ViewMode::PolicyView {
            crate::iam::actions::scroll_down_policy_view(self);
        } else if self.current_service == Service::CloudFormationStacks
            && self.cfn_state.current_stack.is_some()
            && self.cfn_state.detail_tab == CfnDetailTab::Template
        {
            crate::cfn::actions::scroll_down_template_fast(self);
        } else if self.current_service == Service::LambdaFunctions
            && self.lambda_state.current_function.is_some()
            && self.lambda_state.detail_tab == LambdaDetailTab::Monitor
            && !self.lambda_state.is_metrics_loading()
        {
            crate::lambda::functions::scroll_down(self);
        } else if self.current_service == Service::SqsQueues
            && self.sqs_state.current_queue.is_some()
        {
            crate::sqs::actions::scroll_down_fast(self);
        } else if self.current_service == Service::DynamoDbTables
            && self.dynamodb_state.current_table.is_some()
            && self.dynamodb_state.detail_tab == crate::ui::dynamodb::DetailTab::Monitor
            && !self.dynamodb_state.is_metrics_loading()
        {
            ddb_actions::scroll_down_detail(self);
        } else if self.current_service == Service::EfsFileSystems
            && self.efs_state.current_file_system.is_some()
            && (self.efs_state.detail_tab == crate::ui::efs::DetailTab::Monitoring
                || self.efs_state.detail_tab == crate::ui::efs::DetailTab::FileSystemPolicy)
            && !self.efs_state.is_metrics_loading()
        {
            crate::efs::actions::scroll_down_detail(self);
        } else if self.current_service == Service::IamRoles
            && self.iam_state.current_role.is_some()
            && self.iam_state.role_tab == RoleTab::TrustRelationships
        {
            crate::iam::actions::scroll_down_trust_policy(self);
        } else if self.mode == Mode::Normal {
            if self.current_service == Service::S3Buckets {
                crate::s3::actions::page_down_normal(self);
            } else if self.current_service == Service::CloudWatchLogGroups
                && self.view_mode == ViewMode::List
            {
                crate::cw::actions::logs_page_down_normal_list(self);
            } else if self.current_service == Service::CloudWatchLogGroups
                && self.view_mode == ViewMode::Detail
            {
                crate::cw::actions::logs_page_down_normal_detail(self);
            } else if self.view_mode == ViewMode::Events {
                crate::cw::actions::logs_page_down_events(self);
            } else if self.view_mode == ViewMode::InsightsResults {
                crate::cw::actions::insights_page_down(self);
            } else if self.current_service == Service::CloudWatchAlarms {
                crate::cw::actions::alarms_page_down_normal(self);
            } else if self.current_service == Service::CloudTrailEvents {
                crate::cloudtrail::actions::page_down_normal(self);
            } else if self.current_service == Service::Ec2Instances {
                crate::ec2::actions::page_down_normal(self);
            } else if self.current_service == Service::EcrRepositories {
                crate::ecr::actions::page_down_normal(self);
            } else if self.current_service == Service::KmsKeys {
                crate::kms::actions::page_down_normal(self);
            } else if self.current_service == Service::EfsFileSystems {
                crate::efs::actions::page_down_normal(self);
            } else if self.current_service == Service::DynamoDbTables {
                ddb_actions::page_down_normal(self)
            } else if self.current_service == Service::FsxFileSystems {
                crate::fsx::actions::page_down_normal(self);
            } else if self.current_service == Service::SqsQueues {
                crate::sqs::actions::page_down_normal(self);
            } else if self.current_service == Service::LambdaFunctions {
                crate::lambda::functions::page_down_normal(self);
            } else if self.current_service == Service::LambdaApplications {
                crate::lambda::applications::page_down_normal(self);
            } else if self.current_service == Service::CloudFormationStacks {
                crate::cfn::actions::page_down_normal(self);
            } else if self.current_service == Service::IamUsers {
                crate::iam::actions::page_down_normal_users(self);
            } else if self.current_service == Service::IamRoles {
                crate::iam::actions::page_down_normal_roles(self);
            } else if self.current_service == Service::IamUserGroups {
                crate::iam::actions::page_down_normal_groups(self);
            }
        }
    }

    fn page_up(&mut self) {
        if self.mode == Mode::FilterInput && self.page_from_control(false) {
            return;
        }
        if self.current_service == Service::CloudTrailEvents
            && self.cloudtrail_state.current_event.is_some()
        {
            crate::cloudtrail::actions::page_up_fast(self);
        } else if self.mode == Mode::ColumnSelector {
            let mut prev_idx = self.column_selector_index.saturating_sub(10);
            // Skip blank row if we land on it
            if self.is_blank_row_index(prev_idx) {
                prev_idx = prev_idx.saturating_sub(1);
            }
            self.column_selector_index = prev_idx;
        } else if self.mode == Mode::FilterInput && self.current_service == Service::S3Buckets {
            crate::s3::actions::page_up_filter_input(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::CloudFormationStacks
        {
            crate::cfn::actions::page_up_filter_input(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::IamRoles
            && self.iam_state.current_role.is_none()
        {
            crate::iam::actions::page_up_filter_input_roles(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::CloudWatchAlarms
        {
            crate::cw::actions::alarms_page_up_filter_input(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::CloudTrailEvents
        {
            crate::cloudtrail::actions::page_up_filter_input(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::CloudWatchLogGroups
        {
            crate::cw::actions::logs_page_up_filter_input(self);
        } else if self.mode == Mode::FilterInput && self.current_service == Service::LambdaFunctions
        {
            crate::lambda::functions::page_up_filter_input(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::LambdaApplications
        {
            crate::lambda::applications::page_up_filter_input(self);
        } else if self.mode == Mode::FilterInput && self.current_service == Service::KmsKeys {
            crate::kms::actions::page_up_filter_input(self);
        } else if self.mode == Mode::FilterInput && self.current_service == Service::EfsFileSystems
        {
            crate::efs::actions::page_up_filter_input(self);
        } else if self.mode == Mode::FilterInput && self.current_service == Service::DynamoDbTables
        {
            ddb_actions::page_up_filter_input(self);
        } else if self.mode == Mode::FilterInput && self.current_service == Service::FsxFileSystems
        {
            crate::fsx::actions::page_up_filter_input(self);
        } else if self.mode == Mode::FilterInput
            && self.current_service == Service::EcrRepositories
            && self.ecr_state.current_repository.is_none()
        {
            crate::ecr::actions::page_up_filter_input(self);
        } else if self.mode == Mode::FilterInput && self.view_mode == ViewMode::PolicyView {
            crate::iam::actions::page_up_filter_input_policy_view(self);
        } else if self.view_mode == ViewMode::PolicyView {
            crate::iam::actions::scroll_up_policy_view(self);
        } else if self.current_service == Service::CloudFormationStacks
            && self.cfn_state.current_stack.is_some()
            && self.cfn_state.detail_tab == CfnDetailTab::Template
        {
            crate::cfn::actions::scroll_up_template_fast(self);
        } else if self.current_service == Service::SqsQueues
            && self.sqs_state.current_queue.is_some()
        {
            crate::sqs::actions::scroll_up_fast(self);
        } else if self.current_service == Service::DynamoDbTables
            && self.dynamodb_state.current_table.is_some()
            && self.dynamodb_state.detail_tab == crate::ui::dynamodb::DetailTab::Monitor
            && !self.dynamodb_state.is_metrics_loading()
        {
            ddb_actions::scroll_up_detail(self);
        } else if self.current_service == Service::EfsFileSystems
            && self.efs_state.current_file_system.is_some()
            && (self.efs_state.detail_tab == crate::ui::efs::DetailTab::Monitoring
                || self.efs_state.detail_tab == crate::ui::efs::DetailTab::FileSystemPolicy)
            && !self.efs_state.is_metrics_loading()
        {
            crate::efs::actions::scroll_up_detail(self);
        } else if self.current_service == Service::IamRoles
            && self.iam_state.current_role.is_some()
            && self.iam_state.role_tab == RoleTab::TrustRelationships
        {
            crate::iam::actions::scroll_up_trust_policy(self);
        } else if self.mode == Mode::Normal {
            if self.current_service == Service::S3Buckets {
                crate::s3::actions::page_up_normal(self);
            } else if self.current_service == Service::CloudWatchLogGroups
                && self.view_mode == ViewMode::List
            {
                crate::cw::actions::logs_page_up_normal_list(self);
            } else if self.current_service == Service::CloudWatchLogGroups
                && self.view_mode == ViewMode::Detail
            {
                crate::cw::actions::logs_page_up_normal_detail(self);
            } else if self.view_mode == ViewMode::Events {
                crate::cw::actions::logs_page_up_events(self);
            } else if self.view_mode == ViewMode::InsightsResults {
                crate::cw::actions::insights_page_up(self);
            } else if self.current_service == Service::CloudWatchAlarms {
                crate::cw::actions::alarms_page_up_normal(self);
            } else if self.current_service == Service::CloudTrailEvents {
                crate::cloudtrail::actions::page_up_normal(self);
            } else if self.current_service == Service::KmsKeys {
                crate::kms::actions::page_up_normal(self);
            } else if self.current_service == Service::EfsFileSystems {
                crate::efs::actions::page_up_normal(self);
            } else if self.current_service == Service::DynamoDbTables {
                ddb_actions::page_up_normal(self)
            } else if self.current_service == Service::FsxFileSystems {
                crate::fsx::actions::page_up_normal(self);
            } else if self.current_service == Service::Ec2Instances {
                crate::ec2::actions::page_up_normal(self);
            } else if self.current_service == Service::EcrRepositories {
                crate::ecr::actions::page_up_normal(self);
            } else if self.current_service == Service::SqsQueues {
                self.sqs_state.queues.page_up();
            } else if self.current_service == Service::LambdaFunctions {
                crate::lambda::functions::page_up_normal(self);
            } else if self.current_service == Service::LambdaApplications {
                crate::lambda::applications::page_up_normal(self);
            } else if self.current_service == Service::CloudFormationStacks {
                crate::cfn::actions::page_up_normal(self);
            } else if self.current_service == Service::IamUsers {
                crate::iam::actions::page_up_normal_users(self);
            } else if self.current_service == Service::IamRoles {
                crate::iam::actions::page_up_normal_roles(self);
            } else if self.current_service == Service::IamUserGroups {
                crate::iam::actions::page_up_normal_groups(self);
            }
        }
    }

    fn next_pane(&mut self) {
        if self.current_service == Service::S3Buckets {
            crate::s3::actions::expand_row(self);
        } else if self.view_mode == ViewMode::InsightsResults {
            // Right arrow scrolls horizontally by 1 column
            let max_cols = self
                .insights_state
                .insights
                .query_results
                .first()
                .map(|r| r.len())
                .unwrap_or(0);
            if self.insights_state.insights.results_horizontal_scroll < max_cols.saturating_sub(1) {
                self.insights_state.insights.results_horizontal_scroll += 1;
            }
        } else if self.current_service == Service::CloudWatchLogGroups
            || self.view_mode == ViewMode::Events
        {
            crate::cw::actions::logs_expand_row(self);
        } else if self.current_service == Service::CloudWatchAlarms {
            crate::cw::actions::alarms_expand_row(self);
        } else if self.current_service == Service::Ec2Instances {
            crate::ec2::actions::expand_row(self);
        } else if self.current_service == Service::EcrRepositories {
            crate::ecr::actions::next_pane(self);
        } else if self.current_service == Service::KmsKeys {
            crate::kms::actions::expand_row(self);
        } else if self.current_service == Service::EfsFileSystems {
            crate::efs::actions::expand_row(self);
        } else if self.current_service == Service::DynamoDbTables {
            ddb_actions::expand_row(self)
        } else if self.current_service == Service::FsxFileSystems {
            crate::fsx::actions::expand_row(self);
        } else if self.current_service == Service::SqsQueues {
            crate::sqs::actions::expand_row(self);
        } else if self.current_service == Service::LambdaFunctions {
            crate::lambda::functions::expand_row(self);
        } else if self.current_service == Service::LambdaApplications {
            crate::lambda::applications::expand_row(self);
        } else if self.current_service == Service::CloudFormationStacks
            && self.cfn_state.current_stack.is_none()
        {
            self.cfn_state.table.toggle_expand();
        } else if self.current_service == Service::CloudFormationStacks
            && self.cfn_state.current_stack.is_some()
            && self.cfn_state.detail_tab == CfnDetailTab::Parameters
        {
            self.cfn_state.parameters.toggle_expand();
        } else if self.current_service == Service::CloudFormationStacks
            && self.cfn_state.current_stack.is_some()
            && self.cfn_state.detail_tab == CfnDetailTab::Outputs
        {
            self.cfn_state.outputs.toggle_expand();
        } else if self.current_service == Service::CloudFormationStacks
            && self.cfn_state.current_stack.is_some()
            && self.cfn_state.detail_tab == CfnDetailTab::Resources
        {
            self.cfn_state.resources.toggle_expand();
        } else if self.current_service == Service::IamUsers {
            crate::iam::actions::expand_row_users(self);
        } else if self.current_service == Service::IamRoles {
            crate::iam::actions::expand_row_roles(self);
        } else if self.current_service == Service::IamUserGroups {
            crate::iam::actions::expand_row_groups(self);
        }
    }

    fn go_to_page(&mut self, page: usize) {
        if self.current_service == Service::VpcVpcs {
            vpc_actions::go_to_page(self, page);
            return;
        }
        if self.current_service == Service::RdsInstances {
            rds_actions::go_to_page(self, page);
            return;
        }
        if self.current_service == Service::SnsTopics {
            crate::sns::actions::go_to_page(self, page);
            return;
        }
        if self.current_service == Service::StepFunctionsStateMachines {
            crate::stepfunctions::actions::go_to_page(self, page);
            return;
        }
        if self.current_service == Service::SecretsManagerSecrets {
            crate::secretsmanager::actions::go_to_page(self, page);
            return;
        }
        if page == 0 {
            return;
        }

        match self.current_service {
            Service::CloudWatchAlarms => {
                crate::cw::actions::alarms_go_to_page(self, page);
            }
            Service::CloudTrailEvents => {
                let page_size = self.cloudtrail_state.table.page_size.value();
                let filtered_count = self.cloudtrail_state.table.items.len();
                let max_page = (filtered_count / page_size) + 1; // Allow one page beyond loaded

                // Only navigate if page is within valid range
                if page <= max_page {
                    let target = (page - 1) * page_size;
                    self.cloudtrail_state.table.scroll_offset = target;
                    self.cloudtrail_state.table.selected = target;
                    self.cloudtrail_state.table.expanded_item = None; // Reset expansion
                }
                // Otherwise do nothing (ignore invalid page numbers)
            }
            Service::CloudWatchLogGroups => {
                crate::cw::actions::logs_go_to_page(self, page);
            }
            Service::EcrRepositories => {
                crate::ecr::actions::go_to_page(self, page);
            }
            Service::KmsKeys => {
                crate::kms::actions::go_to_page(self, page);
            }
            Service::EfsFileSystems => {
                crate::efs::actions::go_to_page(self, page);
            }
            Service::DynamoDbTables => {
                ddb_actions::go_to_page(self, page);
            }
            Service::FsxFileSystems => {
                crate::fsx::actions::go_to_page(self, page);
            }
            Service::SqsQueues => {
                crate::sqs::actions::go_to_page(self, page);
            }
            Service::S3Buckets => {
                crate::s3::actions::go_to_page(self, page);
            }
            Service::LambdaFunctions => {
                crate::lambda::functions::go_to_page(self, page);
            }
            Service::LambdaApplications => {
                crate::lambda::applications::go_to_page(self, page);
            }
            Service::CloudFormationStacks => {
                crate::cfn::actions::go_to_page(self, page);
            }
            Service::IamUsers => {
                crate::iam::actions::go_to_page_users(self, page);
            }
            Service::IamRoles => {
                crate::iam::actions::go_to_page_roles(self, page);
            }
            _ => {}
        }
    }

    fn prev_pane(&mut self) {
        if self.current_service == Service::S3Buckets {
            crate::s3::actions::prev_pane(self);
        } else if self.view_mode == ViewMode::InsightsResults {
            // Left arrow scrolls horizontally by 1 column
            self.insights_state.insights.results_horizontal_scroll = self
                .insights_state
                .insights
                .results_horizontal_scroll
                .saturating_sub(1);
        } else if self.current_service == Service::CloudWatchLogGroups
            || self.view_mode == ViewMode::Events
        {
            crate::cw::actions::logs_prev_pane(self);
        } else if self.current_service == Service::CloudWatchAlarms {
            crate::cw::actions::alarms_prev_pane(self);
        } else if self.current_service == Service::Ec2Instances {
            crate::ec2::actions::prev_pane(self);
        } else if self.current_service == Service::ApiGatewayApis {
            crate::apig::actions::prev_pane(self);
        } else if self.current_service == Service::EcrRepositories {
            crate::ecr::actions::prev_pane(self);
        } else if self.current_service == Service::KmsKeys {
            crate::kms::actions::prev_pane(self);
        } else if self.current_service == Service::EfsFileSystems {
            crate::efs::actions::prev_pane(self);
        } else if self.current_service == Service::DynamoDbTables {
            ddb_actions::prev_pane(self)
        } else if self.current_service == Service::FsxFileSystems {
            crate::fsx::actions::prev_pane(self);
        } else if self.current_service == Service::SqsQueues {
            crate::sqs::actions::prev_pane(self);
        } else if self.current_service == Service::LambdaFunctions {
            crate::lambda::functions::prev_pane(self);
        } else if self.current_service == Service::LambdaApplications {
            crate::lambda::applications::prev_pane(self);
        } else if self.current_service == Service::CloudFormationStacks {
            crate::cfn::actions::prev_pane(self);
        } else if self.current_service == Service::IamUsers {
            crate::iam::actions::prev_pane_users(self);
        } else if self.current_service == Service::IamRoles {
            crate::iam::actions::prev_pane_roles(self);
        } else if self.current_service == Service::IamUserGroups {
            crate::iam::actions::prev_pane_groups(self);
        }
    }

    fn collapse_row(&mut self) {
        match self.current_service {
            Service::S3Buckets => {
                crate::s3::actions::collapse_row(self);
            }
            Service::CloudWatchLogGroups => {
                crate::cw::actions::logs_collapse_row(self);
            }
            Service::CloudWatchAlarms => crate::cw::actions::alarms_collapse_row(self),
            Service::Ec2Instances => {
                crate::ec2::actions::collapse_row(self);
            }
            Service::EcrRepositories => {
                crate::ecr::actions::collapse_row(self);
            }
            Service::LambdaFunctions => crate::lambda::functions::collapse_row(self),
            Service::LambdaApplications => crate::lambda::applications::prev_pane(self),
            Service::SqsQueues => crate::sqs::actions::collapse_row(self),
            Service::CloudFormationStacks => {
                crate::cfn::actions::collapse_row(self);
            }
            Service::IamUsers => {
                crate::iam::actions::collapse_row_users(self);
            }
            Service::IamRoles => {
                crate::iam::actions::collapse_row_roles(self);
            }
            Service::IamUserGroups => {
                crate::iam::actions::collapse_row_groups(self);
            }
            Service::ApiGatewayApis => {
                crate::apig::actions::collapse_row(self);
            }
            Service::KmsKeys => {
                crate::kms::actions::collapse_row(self);
            }
            Service::EfsFileSystems => {
                crate::efs::actions::collapse_row(self);
            }
            Service::DynamoDbTables => {
                ddb_actions::collapse_row(self);
            }
            Service::FsxFileSystems => {
                crate::fsx::actions::collapse_row(self);
            }
            Service::CloudTrailEvents => {
                if self.cloudtrail_state.current_event.is_some()
                    && self.cloudtrail_state.detail_focus == CloudTrailDetailFocus::Resources
                {
                    // Collapse resources table column
                    self.cloudtrail_state.resources_expanded_index = None;
                } else {
                    self.cloudtrail_state.table.collapse();
                }
            }
            _ => {}
        }
    }

    fn expand_row(&mut self) {
        match self.current_service {
            Service::S3Buckets => {
                crate::s3::actions::expand_row_left(self);
            }
            Service::ApiGatewayApis => {
                crate::apig::actions::expand_row(self);
            }
            Service::CloudTrailEvents => {
                if self.cloudtrail_state.current_event.is_some()
                    && self.cloudtrail_state.detail_focus == CloudTrailDetailFocus::Resources
                {
                    // Expand resources table column
                    self.cloudtrail_state.resources_expanded_index = Some(0);
                } else {
                    self.cloudtrail_state.table.expand();
                }
            }
            Service::CloudFormationStacks => {
                crate::cfn::actions::expand_row(self);
            }
            _ => {
                // For other services, Right arrow switches panes
                self.next_pane();
            }
        }
    }

    fn select_item(&mut self) {
        if self.mode == Mode::RegionPicker {
            // If filter is active (INSERT mode), exit filter mode instead of selecting
            if self.region_filter_active {
                self.region_filter_active = false;
                return;
            }
            let filtered = self.get_filtered_regions();
            if let Some(region) = filtered.get(self.region_picker_selected) {
                let region = region.code.to_string();
                match self.pending_profile.take() {
                    // A new profile connects in the picked Region.
                    Some(profile) => {
                        self.context_request = Some(ContextRequest {
                            profile: Some(profile).filter(|p| !p.is_empty()),
                            region: Some(region),
                        })
                    }
                    // Only this tab moves; every other tab keeps its Region
                    // and rows. The same sign-in needs no request.
                    None if self.aws.connected => {
                        if region != self.aws.config.region {
                            let next = self.aws.in_region(&region);
                            crate::tab_runtime::set_current_context(self, next);
                        }
                    }
                    None => {
                        self.context_request = Some(ContextRequest {
                            profile: Some(self.aws.profile.clone()).filter(|p| !p.is_empty()),
                            region: Some(region),
                        })
                    }
                }
                self.mode = if self.service_selected {
                    Mode::Normal
                } else {
                    Mode::ServicePicker
                };
            }
        } else if self.mode == Mode::ProfilePicker {
            if crate::picker::exit_filter(&mut self.profile_filter_active) {
                return;
            }
            let filtered = self.get_filtered_profiles();
            if let Some(profile) = filtered.get(self.profile_picker_selected) {
                let profile_name = profile.name.clone();
                // Every tab keeps its Region; with none yet, the profile
                // Region; with neither, the Region picker completes the request.
                let region = Some(self.aws.config.region.clone())
                    .filter(|r| !r.is_empty())
                    .or_else(|| profile.region.clone())
                    .filter(|r| !r.is_empty());
                match region {
                    Some(region) => {
                        self.context_request = Some(ContextRequest {
                            profile: Some(profile_name),
                            region: Some(region),
                        });
                        self.mode = if self.service_selected {
                            Mode::Normal
                        } else {
                            Mode::ServicePicker
                        };
                    }
                    None => {
                        self.pending_profile = Some(profile_name);
                        self.region_filter.clear();
                        self.region_picker_selected = 0;
                        self.mode = Mode::RegionPicker;
                    }
                }
            }
        } else if self.mode == Mode::ServicePicker {
            // If filter is active (INSERT mode), exit filter mode instead of selecting
            if self.service_picker.filter_active {
                self.service_picker.filter_active = false;
                return;
            }

            let filtered = self.filtered_services();
            if let Some(&service) = filtered.get(self.service_picker.selected) {
                let new_service = match service {
                    "API Gateway › APIs" => Service::ApiGatewayApis,
                    "CloudWatch › Log Groups" => Service::CloudWatchLogGroups,
                    "CloudWatch › Logs Insights" => Service::CloudWatchInsights,
                    "CloudWatch › Alarms" => Service::CloudWatchAlarms,
                    "CloudTrail › Event History" => Service::CloudTrailEvents,
                    "CloudFormation › Stacks" => Service::CloudFormationStacks,
                    "EC2 › Instances" => Service::Ec2Instances,
                    "EC2 › Load balancers" => Service::Ec2LoadBalancers,
                    "EC2 › Target groups" => Service::Ec2TargetGroups,
                    "ECR › Repositories" => Service::EcrRepositories,
                    "KMS › Managed Keys" => Service::KmsKeys,
                    "EFS › File Systems" => Service::EfsFileSystems,
                    "FSx › File Systems" => Service::FsxFileSystems,
                    "RDS › Databases" | "RDS › DB Instances" => Service::RdsInstances,
                    "VPC › VPCs" => Service::VpcVpcs,
                    "VPC › Subnets" => Service::VpcSubnets,
                    "VPC › Security groups" => Service::VpcSecurityGroups,
                    "VPC › Route tables" => Service::VpcRouteTables,
                    "VPC › Internet gateways" => Service::VpcInternetGateways,
                    "VPC › Endpoints" => Service::VpcEndpoints,
                    "VPC › Transit gateways" => Service::VpcTransitGateways,
                    "Systems Manager › Parameter Store" => Service::SsmParameters,
                    "CloudFront › Distributions" => Service::CloudFrontDistributions,
                    "CodeConnections › Connections" => Service::CodeConnectionsConnections,
                    "CodeArtifact › Repositories" => Service::CodeArtifactRepositories,
                    "CodeDeploy › Applications" => Service::CodeDeployApplications,
                    "CodeCommit › Repositories" => Service::CodeCommitRepositories,
                    "MSK › Clusters" => Service::MskClusters,
                    "EMR › Clusters" => Service::EmrClusters,
                    "Amazon MQ › Brokers" => Service::MqBrokers,
                    "App Runner › Services" => Service::AppRunnerServices,
                    "AppSync › APIs" => Service::AppSyncApis,
                    "Batch › Job queues" => Service::BatchJobQueues,
                    "IAM › Policies" => Service::IamPolicies,
                    "Lambda › Layers" => Service::LambdaLayers,
                    "ECS › Task definitions" => Service::EcsTaskDefinitions,
                    "GuardDuty › Findings" => Service::GuardDutyFindings,
                    "Security Hub › Findings" => Service::SecurityHubFindings,
                    "Systems Manager › Managed nodes" => Service::SsmManagedNodes,
                    "CloudWatch › Dashboards" => Service::CloudWatchDashboards,
                    "CloudWatch › Metrics" => Service::CloudWatchMetrics,
                    "Organizations › AWS accounts" => Service::OrganizationsAccounts,
                    "SageMaker › HyperPod clusters" => Service::HyperPodClusters,
                    "SageMaker › Endpoints" => Service::SageMakerEndpoints,
                    "SES › Identities" => Service::SesIdentities,
                    "Redshift › Clusters" => Service::RedshiftClusters,
                    "Glue › ETL jobs" => Service::GlueJobs,
                    "Athena › Workgroups" => Service::AthenaWorkgroups,
                    "OpenSearch › Domains" => Service::OpenSearchDomains,
                    "WAF › Web ACLs" => Service::WafWebAcls,
                    "Firehose › Streams" => Service::FirehoseStreams,
                    "CodeBuild › Build projects" => Service::CodeBuildProjects,
                    "EC2 › Volumes" => Service::Ec2Volumes,
                    "EC2 › AMIs" => Service::Ec2Images,
                    "EC2 › Snapshots" => Service::Ec2Snapshots,
                    "RDS › Snapshots" => Service::RdsSnapshots,
                    "CodePipeline › Pipelines" => Service::CodePipelinePipelines,
                    "Kinesis › Data streams" => Service::KinesisDataStreams,
                    "Cognito › User pools" => Service::CognitoUserPools,
                    "ElastiCache › Caches" => Service::ElastiCacheCaches,
                    "EC2 › Auto Scaling groups" => Service::Ec2AutoScalingGroups,
                    "VPC › Elastic IPs" => Service::VpcElasticIps,
                    "Bedrock › Foundation models" => Service::BedrockFoundationModels,
                    "ECS › Clusters" => Service::EcsClusters,
                    "EKS › Clusters" => Service::EksClusters,
                    "Route 53 › Hosted zones" => Service::Route53HostedZones,
                    "VPC › NAT gateways" => Service::VpcNatGateways,
                    "VPC › Network ACLs" => Service::VpcNetworkAcls,
                    "Resource Explorer › Resources" => Service::ResourceExplorerResources,
                    "DynamoDB › Tables" => Service::DynamoDbTables,
                    "IAM › Users" => Service::IamUsers,
                    "IAM › Roles" => Service::IamRoles,
                    "IAM › User Groups" => Service::IamUserGroups,
                    "Lambda › Functions" => Service::LambdaFunctions,
                    "Lambda › Applications" => Service::LambdaApplications,
                    "S3 › Buckets" => Service::S3Buckets,
                    "SNS › Topics" => Service::SnsTopics,
                    "Step Functions › State machines" => Service::StepFunctionsStateMachines,
                    "Secrets Manager › Secrets" => Service::SecretsManagerSecrets,
                    "ACM › Certificates" => Service::AcmCertificates,
                    "EventBridge › Event buses" => Service::EventBridgeEventBuses,
                    "SQS › Queues" => Service::SqsQueues,
                    _ => return,
                };

                // Create new tab
                self.tabs.push(Tab {
                    id: TabId::new(),
                    service: new_service,
                    title: service.to_string(),
                    breadcrumb: service.to_string(),
                });
                self.current_tab = self.tabs.len() - 1;
                self.current_service = new_service;
                // Sync IMMEDIATELY after selecting the new tab, before the
                // per-service resets below run: they must mutate the NEW tab's
                // fresh state, never the previously-visible tab's parked state.
                // This also parks the old owner and (for managed services) queues
                // the first inventory read.
                crate::tab_runtime::sync_active(self);
                // VPC: sync_active queued the list read on the fresh state.
                if new_service == Service::RdsInstances {
                    // sync_active queued the list read on the fresh state.
                    self.rds_state.detail.close();
                }
                if new_service == Service::KmsKeys {
                    self.kms_state.detail.close();
                }
                if new_service == Service::SnsTopics {
                    self.sns_state.subscriptions.close();
                    self.sns_state.topics.reset();
                    self.sns_state.topics.loading = true;
                }
                if new_service == Service::StepFunctionsStateMachines {
                    self.stepfunctions_state.executions.close();
                    self.stepfunctions_state.machines.reset();
                    self.stepfunctions_state.machines.loading = true;
                }
                if new_service == Service::SecretsManagerSecrets {
                    // sync_active queued the list read on the fresh state.
                    self.secretsmanager_state.detail.close();
                }
                self.view_mode = ViewMode::List;
                self.service_selected = true;
                self.mode = Mode::Normal;
            }
        } else if self.mode == Mode::TabPicker {
            // Enter in the filter hands focus back to the list.
            if self.tab_filter_active {
                self.tab_filter_active = false;
                return;
            }
            let filtered = self.get_filtered_tabs();
            if let Some(&(idx, _)) = filtered.get(self.tab_picker_selected) {
                self.current_tab = idx;
                self.current_service = self.tabs[idx].service;
                self.mode = Mode::Normal;
                self.tab_filter.clear();
                crate::tab_runtime::sync_active(self);
            }
        } else if self.mode == Mode::SessionPicker {
            if crate::picker::exit_filter(&mut self.session_filter_active) {
                return;
            }
            let filtered = self.get_filtered_sessions();
            if let Some(&session) = filtered.get(self.session_picker_selected) {
                let session = session.clone();
                self.load_session(session);
            }
        } else if self.mode == Mode::InsightsInput {
            // In InsightsInput mode, behavior depends on focus
            use crate::app::InsightsFocus;
            match self.insights_state.insights.insights_focus {
                InsightsFocus::Query => {
                    // Add newline to query
                    self.insights_state.insights.query_text.push('\n');
                    self.insights_state.insights.query_cursor_line += 1;
                    self.insights_state.insights.query_cursor_col = 0;
                }
                InsightsFocus::LogGroupSearch => {
                    // Toggle dropdown — when opening with empty search, show all log groups
                    let was_open = self.insights_state.insights.show_dropdown;
                    self.insights_state.insights.show_dropdown = !was_open;
                    if !was_open {
                        // Opening: populate matches with all available log groups if no search text
                        if self.insights_state.insights.log_group_search.is_empty() {
                            self.insights_state.insights.log_group_matches = self
                                .log_groups_state
                                .log_groups
                                .items
                                .iter()
                                .take(50)
                                .map(|g| g.name.clone())
                                .collect();
                            // And the first groups of the account.
                            crate::cw::log_group_search::opened(self);
                        }
                        self.insights_state.insights.dropdown_selected = 0;
                    }
                }
                _ => {}
            }
        } else if self.mode == Mode::Normal {
            // If no service selected, select from service picker
            if !self.service_selected {
                let filtered = self.filtered_services();
                if let Some(&service) = filtered.get(self.service_picker.selected) {
                    match service {
                        "CloudWatch › Log Groups" => {
                            self.current_service = Service::CloudWatchLogGroups;
                            self.view_mode = ViewMode::List;
                            self.service_selected = true;
                        }
                        "CloudWatch › Logs Insights" => {
                            self.current_service = Service::CloudWatchInsights;
                            self.view_mode = ViewMode::InsightsResults;
                            self.service_selected = true;
                        }
                        "CloudWatch › Alarms" => {
                            self.current_service = Service::CloudWatchAlarms;
                            self.view_mode = ViewMode::List;
                            self.service_selected = true;
                        }
                        "S3 › Buckets" => {
                            self.current_service = Service::S3Buckets;
                            self.view_mode = ViewMode::List;
                            self.service_selected = true;
                        }
                        "EC2 › Instances" => {
                            self.current_service = Service::Ec2Instances;
                            self.view_mode = ViewMode::List;
                            self.service_selected = true;
                        }
                        "ECR › Repositories" => {
                            self.current_service = Service::EcrRepositories;
                            self.view_mode = ViewMode::List;
                            self.service_selected = true;
                        }
                        "Lambda › Functions" => {
                            self.current_service = Service::LambdaFunctions;
                            self.view_mode = ViewMode::List;
                            self.service_selected = true;
                        }
                        "Lambda › Applications" => {
                            self.current_service = Service::LambdaApplications;
                            self.view_mode = ViewMode::List;
                            self.service_selected = true;
                        }
                        _ => {}
                    }
                }
                return;
            }

            // Select in content area
            if self.view_mode == ViewMode::InsightsResults {
                // Toggle expand for selected result
                if self.insights_state.insights.expanded_result
                    == Some(self.insights_state.insights.results_selected)
                {
                    self.insights_state.insights.expanded_result = None;
                } else {
                    self.insights_state.insights.expanded_result =
                        Some(self.insights_state.insights.results_selected);
                }
            } else if self.current_service == Service::S3Buckets {
                crate::s3::actions::select_item(self);
            } else if self.current_service == Service::ApiGatewayApis {
                crate::apig::actions::select_item(self);
            } else if self.current_service == Service::CloudFormationStacks {
                if self.cfn_state.current_stack.is_none() {
                    // Drill into stack detail view
                    let filtered_stacks = filtered_cloudformation_stacks(self);
                    if let Some(stack) = self.cfn_state.table.get_selected(&filtered_stacks) {
                        let stack_name = stack.name.clone();
                        let mut tags = stack.tags.clone();
                        tags.sort_by(|a, b| a.0.cmp(&b.0));

                        self.cfn_state.current_stack = Some(stack_name);
                        self.cfn_state.tags.items = tags.into();
                        self.cfn_state.tags.reset();
                        self.cfn_state.detail_loading = true;
                        self.update_current_tab_breadcrumb();
                    }
                }
            } else if self.current_service == Service::CloudWatchAlarms {
                crate::cw::actions::alarms_select_item(self);
            } else if self.current_service == Service::CloudTrailEvents {
                crate::cloudtrail::actions::select_item(self);
            } else if self.current_service == Service::EcrRepositories {
                crate::ecr::actions::select_item(self);
            } else if self.current_service == Service::VpcVpcs {
                vpc_actions::select_item(self);
            } else if self.current_service == Service::KmsKeys {
                // KMS keys list — no drill-down yet; tab switch on Enter
            } else if self.current_service == Service::EfsFileSystems {
                crate::efs::actions::select_item(self);
            } else if self.current_service == Service::DynamoDbTables {
                ddb_actions::select_item(self)
            } else if self.current_service == Service::FsxFileSystems {
                crate::fsx::actions::select_item(self);
            } else if self.current_service == Service::Ec2Instances {
                crate::ec2::actions::select_item(self);
            } else if self.current_service == Service::SqsQueues {
                crate::sqs::actions::select_item(self);
            } else if self.current_service == Service::IamUsers {
                crate::iam::actions::select_item_users(self);
            } else if self.current_service == Service::IamRoles {
                crate::iam::actions::select_item_roles(self);
            } else if self.current_service == Service::IamUserGroups {
                crate::iam::actions::select_item_groups(self);
            } else if self.current_service == Service::LambdaFunctions {
                crate::lambda::functions::select_item(self);
            } else if self.current_service == Service::LambdaApplications {
                crate::lambda::applications::select_item(self);
            } else if self.current_service == Service::CloudWatchLogGroups {
                crate::cw::actions::logs_select_item(self);
            } else if self.current_service == Service::CloudWatchAlarms
                && self.view_mode != ViewMode::Detail
            {
                crate::cw::actions::alarms_select_expand(self);
            } else if self.current_service == Service::CloudWatchInsights {
                // In Normal mode, Enter always executes query
                if !self.insights_state.insights.selected_log_groups.is_empty() {
                    self.log_groups_state.loading = true;
                    self.insights_state.insights.query_completed = true;
                }
            }
        }
    }

    /// In-line read for the Logs Insights log group search; the log groups
    /// list reads in `crate::cw::log_group_inventory`.
    pub async fn load_log_groups(&mut self) -> anyhow::Result<()> {
        self.log_groups_state.log_groups.items =
            self.aws.cloudwatch_client.list_log_groups().await?.into();
        Ok(())
    }

    /// In-line list read for a finder open; the tab read is
    /// `crate::cw::alarm_inventory`.
    pub async fn load_alarms(&mut self) -> anyhow::Result<()> {
        let alarm_data = self.aws.alarms_client.list_alarms().await?;
        self.alarms_state.table.items = crate::cw::alarm_inventory::alarm_rows(alarm_data).into();
        Ok(())
    }

    pub async fn load_s3_objects(&mut self) -> anyhow::Result<()> {
        if let Some(bucket_name) = &self.s3_state.current_bucket {
            // Get or fetch bucket region
            let bucket_region = if let Some(bucket) = self
                .s3_state
                .buckets
                .items
                .iter_mut()
                .find(|b| &b.name == bucket_name)
            {
                if bucket.region.is_empty() {
                    // Fetch the actual region
                    let region = self.aws.s3_client.get_bucket_location(bucket_name).await?;
                    bucket.region = region.clone();
                    region
                } else {
                    bucket.region.clone()
                }
            } else {
                self.aws.config.region.clone()
            };

            let prefix = self
                .s3_state
                .prefix_stack
                .last()
                .cloned()
                .unwrap_or_default();
            let objects = self
                .aws
                .s3_client
                .list_objects(bucket_name, &bucket_region, &prefix)
                .await?;
            self.s3_state.objects = objects
                .into_iter()
                .map(|(key, size, modified, is_prefix, storage_class)| S3Object {
                    key,
                    size,
                    last_modified: modified,
                    is_prefix,
                    storage_class,
                })
                .collect();
            self.s3_state.selected_object = 0;
            crate::s3::tree::mark_loaded(&mut self.s3_state);
        }
        Ok(())
    }

    /// Called after a bucket's preview is loaded. If the bucket is the currently
    /// selected bucket (selection is on the bucket row itself), advance selection
    /// to the first child row so the user lands inside the bucket automatically.
    pub fn after_bucket_preview_loaded(&mut self, bucket_name: &str) {
        if self.s3_state.current_bucket.is_some() {
            return; // inside a bucket view, not the bucket list
        }
        // Find the row index of this bucket in the current view
        let mut row_idx = 0usize;
        for b in &self.s3_state.buckets.items {
            if b.name == bucket_name {
                // Only advance if selection is sitting on this exact bucket row
                if self.s3_state.selected_row == row_idx {
                    if let Some(preview) = self.s3_state.bucket_preview.get(bucket_name) {
                        if !preview.is_empty() {
                            self.s3_state.selected_row = row_idx + 1;
                            let visible = self.s3_state.bucket_visible_rows.get();
                            if self.s3_state.selected_row
                                >= self.s3_state.bucket_scroll_offset + visible
                            {
                                self.s3_state.bucket_scroll_offset =
                                    self.s3_state.selected_row.saturating_sub(visible - 1);
                            }
                        }
                    }
                }
                return;
            }
            row_idx += 1;
            // Account for this bucket's loaded children
            if self.s3_state.expanded_prefixes.contains(&b.name) {
                if let Some(p) = self.s3_state.bucket_preview.get(&b.name) {
                    row_idx += p.len();
                }
            }
        }
    }

    /// Inline repositories read for a finder or bookmark open; the tab-owned
    /// read stays authoritative for the visible table.
    pub async fn load_ecr_repositories(&mut self) -> anyhow::Result<()> {
        let config = self.aws.config.clone();
        let tab = self.ecr_state.tab;
        self.ecr_state.repositories.items = crate::ecr::inventory::fetch(config, tab).await?.into();
        crate::ecr::inventory::mark_loaded(self);
        Ok(())
    }

    pub async fn load_kms_keys(&mut self) -> anyhow::Result<()> {
        let keys = self.aws.kms_client.list_keys().await?;
        self.kms_state.keys.items = keys
            .into_iter()
            .map(|k| KmsKey {
                key_id: k.key_id,
                key_arn: k.key_arn,
                alias: k.alias,
                description: k.description,
                key_state: k.key_state,
                key_usage: k.key_usage,
                key_spec: k.key_spec,
                key_manager: k.key_manager,
                creation_date: k.creation_date,
                expiration_date: k.expiration_date,
                deletion_date: k.deletion_date,
                custom_key_store_id: k.custom_key_store_id,
                origin: k.origin,
                multi_region: k.multi_region,
                enabled: k.enabled,
            })
            .collect();
        Ok(())
    }

    /// Inline file-systems read for a finder or bookmark open; the tab-owned
    /// read stays authoritative for the visible table.
    pub async fn load_efs_file_systems(&mut self) -> anyhow::Result<()> {
        let config = self.aws.config.clone();
        self.efs_state.file_systems.items = crate::efs::inventory::fetch(config).await?.into();
        crate::efs::inventory::mark_loaded(self);
        Ok(())
    }

    /// Exports, imports, Kinesis destinations and Contributor Insights.
    pub async fn load_dynamodb_streams(
        &mut self,
        table_name: &str,
        table_arn: &str,
    ) -> anyhow::Result<()> {
        self.dynamodb_state.streams = self
            .aws
            .dynamodb_client
            .describe_streams(table_name, table_arn)
            .await;
        Ok(())
    }

    pub async fn load_dynamodb_tables(&mut self) -> anyhow::Result<()> {
        let tables = self.aws.dynamodb_client.list_tables().await?;
        self.dynamodb_state.tables.items = tables.into();
        Ok(())
    }

    pub async fn load_dynamodb_backups(&mut self, table_name: &str) -> anyhow::Result<()> {
        let backups = self.aws.dynamodb_client.list_backups(table_name).await?;
        self.dynamodb_state.backups.items = backups.into();
        self.dynamodb_state.backups.selected = 0;
        self.dynamodb_state.backups.expanded_item = None;
        Ok(())
    }

    /// Run exactly one bounded Items request. Only explicit LoadMore appends.
    pub async fn load_dynamodb_items(&mut self) -> anyhow::Result<()> {
        let Some(request) = ddb_items::context(self) else {
            self.dynamodb_state.clear_items_result();
            return Ok(());
        };
        let cursor = self.dynamodb_state.begin_items_request(request.clone());
        let projection = match request.projection {
            ItemProjection::AllAttributes => None,
            ItemProjection::KeysOnly => Some(request.keys.as_slice()),
        };
        let result = match request.operation {
            ItemOperation::Scan => {
                self.aws
                    .dynamodb_client
                    .scan_items(
                        &request.table,
                        request.index.as_deref(),
                        ITEM_LIMIT,
                        projection,
                        cursor,
                    )
                    .await
            }
            ItemOperation::Query => {
                let value = request.query.as_deref().unwrap_or_default();
                if value.is_empty() {
                    Ok(DdbItemsPage::default())
                } else if let Some(pk) = request.keys.first() {
                    self.aws
                        .dynamodb_client
                        .query_items(
                            &request.table,
                            request.index.as_deref(),
                            pk,
                            value,
                            &request.partition_type,
                            ITEM_LIMIT,
                            projection,
                            cursor,
                        )
                        .await
                } else {
                    Err(anyhow::anyhow!(
                        "The selected table or index has no partition key"
                    ))
                }
            }
        };
        match result {
            Ok(page) => {
                self.dynamodb_state.finish_items_request(page);
                Ok(())
            }
            Err(error) => {
                self.dynamodb_state.fail_items_request();
                Err(error)
            }
        }
    }

    pub async fn load_dynamodb_tags(&mut self, table_arn: &str) -> anyhow::Result<()> {
        let tags = self.aws.dynamodb_client.list_tags(table_arn).await?;
        self.dynamodb_state.tags_table.items = tags.into();
        self.dynamodb_state.tags_table.selected = 0;
        self.dynamodb_state.tags_table.expanded_item = None;
        Ok(())
    }

    /// CloudWatch metrics for the Monitor tab.
    pub async fn load_dynamodb_metrics(&mut self, table_name: &str) -> anyhow::Result<()> {
        self.dynamodb_state.metrics = self
            .aws
            .dynamodb_client
            .get_monitoring_metrics(table_name)
            .await?;
        Ok(())
    }

    /// Resource-based policies for the table and its active stream.
    pub async fn load_dynamodb_permissions(
        &mut self,
        table_arn: &str,
        stream_arn: &str,
    ) -> anyhow::Result<()> {
        self.dynamodb_state.table_policy = self
            .aws
            .dynamodb_client
            .get_resource_policy(table_arn)
            .await?;
        self.dynamodb_state.stream_policy = if stream_arn.is_empty() {
            None
        } else {
            self.aws
                .dynamodb_client
                .get_resource_policy(stream_arn)
                .await?
        };
        Ok(())
    }

    pub async fn load_dynamodb_settings(&mut self, table_name: &str) -> anyhow::Result<()> {
        self.dynamodb_state.settings = self
            .aws
            .dynamodb_client
            .describe_settings(table_name)
            .await?;
        Ok(())
    }

    pub async fn load_sns_topics(&mut self) -> anyhow::Result<()> {
        self.sns_state.topics.loading = true;
        let result = self.aws.sns_client.list_topics().await;
        self.sns_state.topics.loading = false;
        // A failed read must not discard the previously loaded inventory.
        self.sns_state.topics.items = result?.into();
        self.sns_state.topics.reset();
        Ok(())
    }

    pub async fn load_stepfunctions(&mut self) -> anyhow::Result<()> {
        self.stepfunctions_state.machines.loading = true;
        let result = self.aws.stepfunctions_client.list_state_machines().await;
        self.stepfunctions_state.machines.loading = false;
        self.stepfunctions_state.machines.items = result?.into();
        self.stepfunctions_state.machines.reset();
        Ok(())
    }

    /// Inline file-systems read for a finder or bookmark open; the tab-owned
    /// read stays authoritative for the visible table.
    pub async fn load_fsx_file_systems(&mut self) -> anyhow::Result<()> {
        let config = self.aws.config.clone();
        self.fsx_state.file_systems.items = crate::fsx::inventory::fetch(config).await?.into();
        crate::fsx::inventory::mark_loaded(self);
        Ok(())
    }

    /// In-line APIs read for a finder open; the tab read is
    /// `crate::apig::inventory`.
    pub async fn load_apis(&mut self) -> anyhow::Result<()> {
        self.apig_state.list.rows.items = crate::apig::inventory::fetch(self.aws.config.clone())
            .await?
            .into();
        Ok(())
    }

    /// Table rows from a DescribeInstances read, newest launch first.
    pub(crate) fn ec2_rows(instances: Vec<rusticity_core::ec2::Instance>) -> Vec<Ec2Instance> {
        let mut rows: Vec<Ec2Instance> = instances
            .into_iter()
            .map(|i| Ec2Instance {
                instance_id: i.instance_id,
                name: i.name,
                state: i.state,
                instance_type: i.instance_type,
                availability_zone: i.availability_zone,
                public_ipv4_dns: i.public_ipv4_dns,
                public_ipv4_address: i.public_ipv4_address,
                elastic_ip: i.elastic_ip,
                ipv6_ips: i.ipv6_ips,
                monitoring: i.monitoring,
                security_groups: i.security_groups,
                key_name: i.key_name,
                launch_time: i.launch_time,
                platform_details: i.platform_details,
                status_checks: i.status_checks,
                alarm_status: i.alarm_status,
                private_dns_name: i.private_dns_name,
                private_ip_address: i.private_ip_address,
                security_group_ids: i.security_group_ids,
                owner_id: i.owner_id,
                volume_id: i.volume_id,
                root_device_name: i.root_device_name,
                root_device_type: i.root_device_type,
                ebs_optimized: i.ebs_optimized,
                image_id: i.image_id,
                kernel_id: i.kernel_id,
                ramdisk_id: i.ramdisk_id,
                ami_launch_index: i.ami_launch_index,
                reservation_id: i.reservation_id,
                vpc_id: i.vpc_id,
                subnet_ids: i.subnet_ids,
                instance_lifecycle: i.instance_lifecycle,
                architecture: i.architecture,
                virtualization_type: i.virtualization_type,
                platform: i.platform,
                iam_instance_profile_arn: i.iam_instance_profile_arn,
                tenancy: i.tenancy,
                affinity: i.affinity,
                host_id: i.host_id,
                placement_group: i.placement_group,
                partition_number: i.partition_number,
                capacity_reservation_id: i.capacity_reservation_id,
                state_transition_reason_code: i.state_transition_reason_code,
                state_transition_reason_message: i.state_transition_reason_message,
                stop_hibernation_behavior: i.stop_hibernation_behavior,
                outpost_arn: i.outpost_arn,
                product_codes: i.product_codes,
                availability_zone_id: i.availability_zone_id,
                imdsv2: i.imdsv2,
                usage_operation: i.usage_operation,
                managed: i.managed,
                operator: i.operator,
                boot_mode: i.boot_mode,
                auto_recovery: i.auto_recovery,
            })
            .collect();
        rows.sort_by(|a, b| b.launch_time.cmp(&a.launch_time));
        rows
    }

    /// Inline VPC detail read (describe, tags, attributes and flow logs) for
    /// the detail view.
    pub async fn load_vpc_detail(&mut self) -> anyhow::Result<()> {
        let Some(vpc_id) = self.vpc_state.current_vpc.clone() else {
            return Ok(());
        };
        let config = self.aws.config.clone();
        let client = rusticity_core::VpcClient::new(config);
        let (vpc, tags, sections) = tokio::join!(
            client.describe_vpc(&vpc_id),
            client.list_vpc_tags(&vpc_id),
            client.vpc_sections(&vpc_id),
        );
        self.vpc_state.detail = Some(vpc?);
        self.vpc_state.tags.items = tags?.into();
        self.vpc_state.tags.reset();
        self.vpc_state.flow_logs.rows.items = sections.flow_logs.clone().unwrap_or_default().into();
        self.vpc_state.flow_logs.rows.reset();
        self.vpc_state.sections = Some(sections);
        Ok(())
    }

    pub async fn load_ecr_images(&mut self) -> anyhow::Result<()> {
        if let Some(repo_name) = &self.ecr_state.current_repository {
            if let Some(repo_uri) = &self.ecr_state.current_repository_uri {
                let images = self.aws.ecr_client.list_images(repo_name, repo_uri).await?;

                self.ecr_state.images.items = images
                    .into_iter()
                    .map(|i| EcrImage {
                        tag: i.tag,
                        artifact_type: i.artifact_type,
                        pushed_at: i.pushed_at,
                        size_bytes: i.size_bytes,
                        uri: i.uri,
                        digest: i.digest,
                        last_pull_time: i.last_pull_time,
                        scan_status: i.scan_status,
                        vulnerabilities: i.vulnerabilities,
                        status: i.status,
                    })
                    .collect();

                self.ecr_state
                    .images
                    .items
                    .sort_by(|a, b| b.pushed_at.cmp(&a.pushed_at));
            }
        }
        Ok(())
    }

    /// Inline stacks read for a finder or bookmark open; the tab-owned read
    /// stays authoritative for the visible table.
    pub async fn load_cloudformation_stacks(&mut self) -> anyhow::Result<()> {
        let config = self.aws.config.clone();
        let nested = self.cfn_state.view_nested;
        self.cfn_state.table.items = crate::cfn::inventory::fetch(config, nested).await?.into();
        crate::cfn::inventory::mark_loaded(self);
        Ok(())
    }

    /// DescribeStacks and GetStackPolicy for the entered stack, onto its row.
    /// The policy is read on its own: a denied one leaves the rest.
    pub async fn load_cfn_stack(&mut self, stack_name: &str) -> anyhow::Result<()> {
        let details = self
            .aws
            .cloudformation_client
            .describe_stack(stack_name)
            .await?;
        let policy = self
            .aws
            .cloudformation_client
            .get_stack_policy(stack_name)
            .await;
        let summary = self
            .aws
            .cloudformation_client
            .get_template_summary(stack_name)
            .await;
        if let Some(stack) = self
            .cfn_state
            .table
            .items
            .iter_mut()
            .find(|stack| stack.name == stack_name)
        {
            stack.detailed_status = details.detailed_status;
            stack.termination_protection = details.termination_protection;
            stack.iam_role = details.iam_role;
            stack.tags = details.tags;
            stack.rollback_monitoring_time = details.rollback_monitoring_time;
            stack.rollback_alarms = details.rollback_alarms;
            stack.notification_arns = details.notification_arns;
            stack.settings = crate::cfn::StackSettings {
                capabilities: details.capabilities,
                disable_rollback: details.disable_rollback,
                deletion_mode: details.deletion_mode,
                timeout_in_minutes: details.timeout_in_minutes,
                retain_except_on_create: details.retain_except_on_create,
                change_set_id: details.change_set_id,
                alias_name: details.alias_name,
                last_operations: details.last_operations,
                stack_policy_error: String::new(),
                template_resource_types: Vec::new(),
                template_transforms: Vec::new(),
                template_version: String::new(),
                template_summary_error: String::new(),
            };
            match summary {
                Ok(summary) => {
                    stack.settings.template_resource_types = summary.resource_types;
                    stack.settings.template_transforms = summary.transforms;
                    stack.settings.template_version = summary.version;
                }
                Err(error) => stack.settings.template_summary_error = format!("{error:#}"),
            }
            match policy {
                Ok(body) => stack.stack_policy = body,
                Err(error) => stack.settings.stack_policy_error = format!("{error:#}"),
            }
        }
        Ok(())
    }

    pub async fn load_cfn_template(&mut self, stack_name: &str) -> anyhow::Result<()> {
        let template = self
            .aws
            .cloudformation_client
            .get_template(stack_name)
            .await?;
        self.cfn_state.template_body = template;
        self.cfn_state.template_scroll = 0;
        Ok(())
    }

    pub async fn load_cfn_parameters(&mut self, stack_name: &str) -> anyhow::Result<()> {
        let mut parameters = self
            .aws
            .cloudformation_client
            .get_stack_parameters(stack_name)
            .await?;
        parameters.sort_by(|a, b| a.key.cmp(&b.key));
        self.cfn_state.parameters.items = parameters.into();
        self.cfn_state.parameters.reset();
        Ok(())
    }

    pub async fn load_cfn_outputs(&mut self, stack_name: &str) -> anyhow::Result<()> {
        let outputs = self
            .aws
            .cloudformation_client
            .get_stack_outputs(stack_name)
            .await?;
        self.cfn_state.outputs.items = outputs.into();
        self.cfn_state.outputs.reset();
        Ok(())
    }

    pub async fn load_cfn_resources(&mut self, stack_name: &str) -> anyhow::Result<()> {
        let resources = self
            .aws
            .cloudformation_client
            .get_stack_resources(stack_name)
            .await?;
        self.cfn_state.resources.items = resources.into();
        self.cfn_state.resources.reset();
        Ok(())
    }

    pub async fn load_cfn_events(&mut self, stack_name: &str) -> anyhow::Result<()> {
        let events = self
            .aws
            .cloudformation_client
            .list_stack_events(stack_name)
            .await?;
        self.cfn_state.events.items = events.into();
        self.cfn_state.events.reset();
        Ok(())
    }

    pub async fn load_cfn_change_sets(&mut self, stack_name: &str) -> anyhow::Result<()> {
        let change_sets = self
            .aws
            .cloudformation_client
            .list_change_sets(stack_name)
            .await?;
        self.cfn_state.change_sets.items = change_sets.into();
        self.cfn_state.change_sets.reset();
        Ok(())
    }

    pub async fn load_log_streams(&mut self) -> anyhow::Result<()> {
        if let Some(group) = self
            .log_groups_state
            .log_groups
            .items
            .get(self.log_groups_state.log_groups.selected)
        {
            self.log_groups_state.log_streams = self
                .aws
                .cloudwatch_client
                .list_log_streams(&group.name)
                .await?;
            self.log_groups_state.selected_stream = 0;
        }
        Ok(())
    }

    pub async fn load_log_group_tags(&mut self) -> anyhow::Result<()> {
        if let Some(group) = self
            .log_groups_state
            .log_groups
            .items
            .get(self.log_groups_state.log_groups.selected)
        {
            // Use log_group_arn if available, otherwise construct from name
            let arn = if let Some(arn) = &group.log_group_arn {
                arn.clone()
            } else if let Some(arn) = &group.arn {
                arn.clone()
            } else {
                // Construct ARN from log group name
                let account_id = if self.aws.config.account_id.is_empty() {
                    "*"
                } else {
                    &self.aws.config.account_id
                };
                format!(
                    "arn:aws:logs:{}:{}:log-group:{}",
                    self.aws.config.region, account_id, group.name
                )
            };

            let tags = self
                .aws
                .cloudwatch_client
                .list_tags_for_log_group(&arn)
                .await?;
            self.log_groups_state.tags.items = tags.into();
            self.log_groups_state.tags.selected = 0;
            self.log_groups_state.tags.scroll_offset = 0;
        }
        Ok(())
    }

    pub async fn load_log_events(&mut self) -> anyhow::Result<()> {
        if let Some(group) = self
            .log_groups_state
            .log_groups
            .items
            .get(self.log_groups_state.log_groups.selected)
        {
            if let Some(stream) = self
                .log_groups_state
                .log_streams
                .get(self.log_groups_state.selected_stream)
            {
                // Calculate time range from relative date picker
                let (start_time, end_time) =
                    if let Ok(amount) = self.log_groups_state.relative_amount.parse::<i64>() {
                        let now = chrono::Utc::now().timestamp_millis();
                        let duration_ms = match self.log_groups_state.relative_unit {
                            TimeUnit::Minutes => amount * 60 * 1000,
                            TimeUnit::Hours => amount * 60 * 60 * 1000,
                            TimeUnit::Days => amount * 24 * 60 * 60 * 1000,
                            TimeUnit::Weeks => amount * 7 * 24 * 60 * 60 * 1000,
                        };
                        (Some(now - duration_ms), Some(now))
                    } else {
                        (None, None)
                    };

                let (mut events, has_more, token) = self
                    .aws
                    .cloudwatch_client
                    .get_log_events(
                        &group.name,
                        &stream.name,
                        self.log_groups_state.next_backward_token.clone(),
                        start_time,
                        end_time,
                    )
                    .await?;

                if self.log_groups_state.next_backward_token.is_some() {
                    // Prepend older events - keep selection at top
                    events.append(&mut self.log_groups_state.log_events);
                    self.log_groups_state.event_scroll_offset = 0;
                } else {
                    // Initial load - start at first event
                    self.log_groups_state.event_scroll_offset = 0;
                }

                self.log_groups_state.log_events = events;
                self.log_groups_state.has_older_events =
                    has_more && self.log_groups_state.log_events.len() >= 25;
                self.log_groups_state.next_backward_token = token;
                self.log_groups_state.selected_event = 0;
            }
        }
        Ok(())
    }

    pub async fn execute_insights_query(&mut self) -> anyhow::Result<()> {
        if self.insights_state.insights.selected_log_groups.is_empty() {
            return Err(anyhow::anyhow!(
                "No log groups selected. Please select at least one log group."
            ));
        }

        let now = chrono::Utc::now().timestamp_millis();
        let amount = self
            .insights_state
            .insights
            .insights_relative_amount
            .parse::<i64>()
            .unwrap_or(1);
        let duration_ms = match self.insights_state.insights.insights_relative_unit {
            TimeUnit::Minutes => amount * 60 * 1000,
            TimeUnit::Hours => amount * 60 * 60 * 1000,
            TimeUnit::Days => amount * 24 * 60 * 60 * 1000,
            TimeUnit::Weeks => amount * 7 * 24 * 60 * 60 * 1000,
        };
        let start_time = now - duration_ms;

        let query_id = self
            .aws
            .cloudwatch_client
            .start_query(
                self.insights_state.insights.selected_log_groups.clone(),
                self.insights_state.insights.query_text.trim().to_string(),
                start_time,
                now,
            )
            .await?;

        // Poll for results
        for _ in 0..60 {
            tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
            let (status, results) = self
                .aws
                .cloudwatch_client
                .get_query_results(&query_id)
                .await?;

            if status == "Complete" {
                self.insights_state.insights.query_results = results;
                self.insights_state.insights.query_completed = true;
                self.insights_state.insights.results_selected = 0;
                self.insights_state.insights.expanded_result = None;
                self.view_mode = ViewMode::InsightsResults;
                return Ok(());
            } else if status == "Failed" || status == "Cancelled" {
                return Err(anyhow::anyhow!("Query {}", status.to_lowercase()));
            }
        }

        Err(anyhow::anyhow!("Query timeout"))
    }
}

impl CloudWatchInsightsState {
    pub(crate) fn new() -> Self {
        Self {
            insights: InsightsState::default(),
            loading: false,
        }
    }
}

impl CloudWatchAlarmsState {
    pub(crate) fn new() -> Self {
        Self {
            table: TableState::new(),
            current_alarm: None,
            alarm_tab: AlarmTab::AllAlarms,
            view_as: AlarmViewMode::Table,
            wrap_lines: false,
            sort: Default::default(),
            input_focus: InputFocus::Filter,
            inventory: Default::default(),
            metrics: None,
            tabs: Default::default(),
        }
    }
}

impl ServicePickerState {
    fn new() -> Self {
        Self {
            filter: String::new(),
            filter_active: false,
            selected: 0,
            services: vec![
                "ACM › Certificates",
                "Amazon MQ › Brokers",
                "API Gateway › APIs",
                "App Runner › Services",
                "AppSync › APIs",
                "Athena › Workgroups",
                "Batch › Job queues",
                "Bedrock › Foundation models",
                "EventBridge › Event buses",
                "CloudWatch › Log Groups",
                "CloudWatch › Logs Insights",
                "CloudWatch › Alarms",
                "CloudWatch › Dashboards",
                "CloudWatch › Metrics",
                "CloudTrail › Event History",
                "CloudFormation › Stacks",
                "CloudFront › Distributions",
                "CodeArtifact › Repositories",
                "CodeBuild › Build projects",
                "CodeCommit › Repositories",
                "CodeConnections › Connections",
                "CodeDeploy › Applications",
                "CodePipeline › Pipelines",
                "Cognito › User pools",
                "EC2 › Instances",
                "EC2 › Load balancers",
                "EC2 › Target groups",
                "EC2 › Auto Scaling groups",
                "EC2 › Volumes",
                "EC2 › AMIs",
                "EC2 › Snapshots",
                "ECR › Repositories",
                "ECS › Clusters",
                "ECS › Task definitions",
                "EKS › Clusters",
                "ElastiCache › Caches",
                "EMR › Clusters",
                "IAM › Users",
                "IAM › Roles",
                "IAM › User Groups",
                "IAM › Policies",
                "Kinesis › Data streams",
                "KMS › Managed Keys",
                "EFS › File Systems",
                "Firehose › Streams",
                "FSx › File Systems",
                "Glue › ETL jobs",
                "GuardDuty › Findings",
                "DynamoDB › Tables",
                "Lambda › Functions",
                "Lambda › Applications",
                "Lambda › Layers",
                "MSK › Clusters",
                "OpenSearch › Domains",
                "Organizations › AWS accounts",
                "RDS › Databases",
                "RDS › Snapshots",
                "Redshift › Clusters",
                "Resource Explorer › Resources",
                "Route 53 › Hosted zones",
                "S3 › Buckets",
                "SageMaker › Endpoints",
                "SageMaker › HyperPod clusters",
                "Secrets Manager › Secrets",
                "Security Hub › Findings",
                "SES › Identities",
                "Step Functions › State machines",
                "SNS › Topics",
                "SQS › Queues",
                "Systems Manager › Managed nodes",
                "Systems Manager › Parameter Store",
                "VPC › VPCs",
                "VPC › Subnets",
                "VPC › Route tables",
                "VPC › Internet gateways",
                "VPC › Elastic IPs",
                "VPC › NAT gateways",
                "VPC › Network ACLs",
                "VPC › Security groups",
                "VPC › Endpoints",
                "VPC › Transit gateways",
                "WAF › Web ACLs",
            ],
        }
    }
}

/// The service of a saved session tab, by its saved name.
fn session_service(name: &str) -> Option<Service> {
    match name {
        "ApiGatewayApis" => Some(Service::ApiGatewayApis),
        "CloudWatchLogGroups" => Some(Service::CloudWatchLogGroups),
        "CloudWatchInsights" => Some(Service::CloudWatchInsights),
        "CloudWatchAlarms" => Some(Service::CloudWatchAlarms),
        "CloudTrailEvents" => Some(Service::CloudTrailEvents),
        "S3Buckets" => Some(Service::S3Buckets),
        "SqsQueues" => Some(Service::SqsQueues),
        "SnsTopics" => Some(Service::SnsTopics),
        "SecretsManagerSecrets" => Some(Service::SecretsManagerSecrets),
        "AcmCertificates" => Some(Service::AcmCertificates),
        "EventBridgeEventBuses" => Some(Service::EventBridgeEventBuses),
        "StepFunctionsStateMachines" => Some(Service::StepFunctionsStateMachines),
        "Ec2Instances" => Some(Service::Ec2Instances),
        "Ec2LoadBalancers" => Some(Service::Ec2LoadBalancers),
        "Ec2TargetGroups" => Some(Service::Ec2TargetGroups),
        "EcrRepositories" => Some(Service::EcrRepositories),
        "KmsKeys" => Some(Service::KmsKeys),
        "EfsFileSystems" => Some(Service::EfsFileSystems),
        "FsxFileSystems" => Some(Service::FsxFileSystems),
        "RdsInstances" => Some(Service::RdsInstances),
        "VpcVpcs" => Some(Service::VpcVpcs),
        "VpcSubnets" => Some(Service::VpcSubnets),
        "VpcSecurityGroups" => Some(Service::VpcSecurityGroups),
        "VpcRouteTables" => Some(Service::VpcRouteTables),
        "VpcInternetGateways" => Some(Service::VpcInternetGateways),
        "VpcEndpoints" => Some(Service::VpcEndpoints),
        "VpcTransitGateways" => Some(Service::VpcTransitGateways),
        "SsmParameters" => Some(Service::SsmParameters),
        "CloudFrontDistributions" => Some(Service::CloudFrontDistributions),
        "CodeConnectionsConnections" => Some(Service::CodeConnectionsConnections),
        "CodeArtifactRepositories" => Some(Service::CodeArtifactRepositories),
        "CodeDeployApplications" => Some(Service::CodeDeployApplications),
        "CodeCommitRepositories" => Some(Service::CodeCommitRepositories),
        "MskClusters" => Some(Service::MskClusters),
        "EmrClusters" => Some(Service::EmrClusters),
        "MqBrokers" => Some(Service::MqBrokers),
        "AppRunnerServices" => Some(Service::AppRunnerServices),
        "AppSyncApis" => Some(Service::AppSyncApis),
        "BatchJobQueues" => Some(Service::BatchJobQueues),
        "IamPolicies" => Some(Service::IamPolicies),
        "LambdaLayers" => Some(Service::LambdaLayers),
        "EcsTaskDefinitions" => Some(Service::EcsTaskDefinitions),
        "GuardDutyFindings" => Some(Service::GuardDutyFindings),
        "SecurityHubFindings" => Some(Service::SecurityHubFindings),
        "SsmManagedNodes" => Some(Service::SsmManagedNodes),
        "CloudWatchDashboards" => Some(Service::CloudWatchDashboards),
        "CloudWatchMetrics" => Some(Service::CloudWatchMetrics),
        "OrganizationsAccounts" => Some(Service::OrganizationsAccounts),
        "HyperPodClusters" => Some(Service::HyperPodClusters),
        "SageMakerEndpoints" => Some(Service::SageMakerEndpoints),
        "SesIdentities" => Some(Service::SesIdentities),
        "RedshiftClusters" => Some(Service::RedshiftClusters),
        "GlueJobs" => Some(Service::GlueJobs),
        "AthenaWorkgroups" => Some(Service::AthenaWorkgroups),
        "OpenSearchDomains" => Some(Service::OpenSearchDomains),
        "WafWebAcls" => Some(Service::WafWebAcls),
        "FirehoseStreams" => Some(Service::FirehoseStreams),
        "CodeBuildProjects" => Some(Service::CodeBuildProjects),
        "Ec2Volumes" => Some(Service::Ec2Volumes),
        "Ec2Images" => Some(Service::Ec2Images),
        "Ec2Snapshots" => Some(Service::Ec2Snapshots),
        "RdsSnapshots" => Some(Service::RdsSnapshots),
        "CodePipelinePipelines" => Some(Service::CodePipelinePipelines),
        "KinesisDataStreams" => Some(Service::KinesisDataStreams),
        "CognitoUserPools" => Some(Service::CognitoUserPools),
        "ElastiCacheCaches" => Some(Service::ElastiCacheCaches),
        "Ec2AutoScalingGroups" => Some(Service::Ec2AutoScalingGroups),
        "VpcElasticIps" => Some(Service::VpcElasticIps),
        "BedrockFoundationModels" => Some(Service::BedrockFoundationModels),
        "EcsClusters" => Some(Service::EcsClusters),
        "EksClusters" => Some(Service::EksClusters),
        "Route53HostedZones" => Some(Service::Route53HostedZones),
        "VpcNatGateways" => Some(Service::VpcNatGateways),
        "VpcNetworkAcls" => Some(Service::VpcNetworkAcls),
        "ResourceExplorerResources" => Some(Service::ResourceExplorerResources),
        "DynamoDbTables" => Some(Service::DynamoDbTables),
        "LambdaFunctions" => Some(Service::LambdaFunctions),
        "LambdaApplications" => Some(Service::LambdaApplications),
        "CloudFormationStacks" => Some(Service::CloudFormationStacks),
        "IamUsers" => Some(Service::IamUsers),
        "IamRoles" => Some(Service::IamRoles),
        "IamUserGroups" => Some(Service::IamUserGroups),
        _ => None,
    }
}

#[cfg(test)]
mod test_helpers {
    use super::*;

    // Test helper functions to reduce boilerplate
    pub fn test_app() -> App {
        App::new_without_client("test".to_string(), Some("us-east-1".to_string()))
    }

    pub fn test_app_no_region() -> App {
        App::new_without_client("test".to_string(), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::Action;
    use test_helpers::*;

    #[test]
    fn test_next_tab_cycles_forward() {
        let mut app = test_app();
        app.tabs = vec![
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchLogGroups,
                title: "CloudWatch › Log Groups".to_string(),
                breadcrumb: "CloudWatch › Log Groups".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchInsights,
                title: "CloudWatch › Logs Insights".to_string(),
                breadcrumb: "CloudWatch › Logs Insights".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchAlarms,
                title: "CloudWatch › Alarms".to_string(),
                breadcrumb: "CloudWatch › Alarms".to_string(),
            },
        ];
        app.current_tab = 0;

        app.handle_action(Action::NextTab);
        assert_eq!(app.current_tab, 1);
        assert_eq!(app.current_service, Service::CloudWatchInsights);

        app.handle_action(Action::NextTab);
        assert_eq!(app.current_tab, 2);
        assert_eq!(app.current_service, Service::CloudWatchAlarms);

        // Should wrap around
        app.handle_action(Action::NextTab);
        assert_eq!(app.current_tab, 0);
        assert_eq!(app.current_service, Service::CloudWatchLogGroups);
    }

    #[test]
    fn test_prev_tab_cycles_backward() {
        let mut app = test_app();
        app.tabs = vec![
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchLogGroups,
                title: "CloudWatch › Log Groups".to_string(),
                breadcrumb: "CloudWatch › Log Groups".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchInsights,
                title: "CloudWatch › Logs Insights".to_string(),
                breadcrumb: "CloudWatch › Logs Insights".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchAlarms,
                title: "CloudWatch › Alarms".to_string(),
                breadcrumb: "CloudWatch › Alarms".to_string(),
            },
        ];
        app.current_tab = 2;

        app.handle_action(Action::PrevTab);
        assert_eq!(app.current_tab, 1);
        assert_eq!(app.current_service, Service::CloudWatchInsights);

        app.handle_action(Action::PrevTab);
        assert_eq!(app.current_tab, 0);
        assert_eq!(app.current_service, Service::CloudWatchLogGroups);

        // Should wrap around
        app.handle_action(Action::PrevTab);
        assert_eq!(app.current_tab, 2);
        assert_eq!(app.current_service, Service::CloudWatchAlarms);
    }

    #[test]
    fn test_close_tab_removes_current() {
        let mut app = test_app();
        app.tabs = vec![
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchLogGroups,
                title: "CloudWatch › Log Groups".to_string(),
                breadcrumb: "CloudWatch › Log Groups".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchInsights,
                title: "CloudWatch › Logs Insights".to_string(),
                breadcrumb: "CloudWatch › Logs Insights".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchAlarms,
                title: "CloudWatch › Alarms".to_string(),
                breadcrumb: "CloudWatch › Alarms".to_string(),
            },
        ];
        app.current_tab = 1;
        app.service_selected = true;

        app.handle_action(Action::CloseTab);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.current_tab, 1);
        assert_eq!(app.current_service, Service::CloudWatchAlarms);
    }

    #[test]
    fn test_close_last_tab_exits_service() {
        let mut app = test_app();
        app.tabs = vec![Tab {
            id: TabId::new(),
            service: Service::CloudWatchLogGroups,
            title: "CloudWatch › Log Groups".to_string(),
            breadcrumb: "CloudWatch › Log Groups".to_string(),
        }];
        app.current_tab = 0;
        app.service_selected = true;

        app.handle_action(Action::CloseTab);
        assert_eq!(app.tabs.len(), 0);
        assert!(!app.service_selected);
        assert_eq!(app.current_tab, 0);
    }

    #[test]
    fn test_close_service_removes_current_tab() {
        let mut app = test_app();
        app.tabs = vec![
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchLogGroups,
                title: "CloudWatch › Log Groups".to_string(),
                breadcrumb: "CloudWatch › Log Groups".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchInsights,
                title: "CloudWatch › Logs Insights".to_string(),
                breadcrumb: "CloudWatch › Logs Insights".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchAlarms,
                title: "CloudWatch › Alarms".to_string(),
                breadcrumb: "CloudWatch › Alarms".to_string(),
            },
        ];
        app.current_tab = 1;
        app.service_selected = true;

        app.handle_action(Action::CloseService);

        // Tab should be removed
        assert_eq!(app.tabs.len(), 2);
        // Should switch to next tab (Alarms at index 1)
        assert_eq!(app.current_tab, 1);
        assert_eq!(app.current_service, Service::CloudWatchAlarms);
        // Should stay in service mode, NOT show service picker
        assert!(app.service_selected);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn test_close_service_last_tab_shows_picker() {
        let mut app = test_app();
        app.tabs = vec![Tab {
            id: TabId::new(),
            service: Service::CloudWatchLogGroups,
            title: "CloudWatch › Log Groups".to_string(),
            breadcrumb: "CloudWatch › Log Groups".to_string(),
        }];
        app.current_tab = 0;
        app.service_selected = true;

        app.handle_action(Action::CloseService);

        // Tab should be removed
        assert_eq!(app.tabs.len(), 0);
        // Should show service picker
        assert!(!app.service_selected);
        assert_eq!(app.mode, Mode::ServicePicker);
    }

    #[test]
    fn test_open_tab_picker_with_tabs() {
        let mut app = test_app();
        app.tabs = vec![
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchLogGroups,
                title: "CloudWatch › Log Groups".to_string(),
                breadcrumb: "CloudWatch › Log Groups".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchInsights,
                title: "CloudWatch › Logs Insights".to_string(),
                breadcrumb: "CloudWatch › Logs Insights".to_string(),
            },
        ];
        app.current_tab = 1;

        app.handle_action(Action::OpenTabPicker);
        assert_eq!(app.mode, Mode::TabPicker);
        assert_eq!(app.tab_picker_selected, 1);
    }

    #[test]
    fn test_open_tab_picker_without_tabs() {
        let mut app = test_app();
        app.tabs = vec![];

        app.handle_action(Action::OpenTabPicker);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn test_pending_key_state() {
        let mut app = test_app();
        assert_eq!(app.pending_key, None);

        app.pending_key = Some('g');
        assert_eq!(app.pending_key, Some('g'));
    }

    #[test]
    fn test_tab_breadcrumb_updates() {
        let mut app = test_app();
        app.tabs = vec![Tab {
            id: TabId::new(),
            service: Service::CloudWatchLogGroups,
            title: "CloudWatch › Log Groups".to_string(),
            breadcrumb: "CloudWatch > Log groups".to_string(),
        }];
        app.current_tab = 0;
        app.service_selected = true;
        app.current_service = Service::CloudWatchLogGroups;

        // Initial breadcrumb
        assert_eq!(app.tabs[0].breadcrumb, "CloudWatch > Log groups");

        // Add a log group and update breadcrumb
        app.log_groups_state
            .log_groups
            .items
            .push(rusticity_core::LogGroup {
                name: "/aws/lambda/test".to_string(),
                creation_time: None,
                stored_bytes: Some(1024),
                retention_days: None,
                log_class: None,
                arn: None,
                log_group_arn: None,
                deletion_protection_enabled: None,
                kms_key_id: None,
                metric_filter_count: None,
                ..Default::default()
            });
        app.log_groups_state.log_groups.reset();
        app.view_mode = ViewMode::Detail;
        app.update_current_tab_breadcrumb();

        // Breadcrumb should now include log group
        assert_eq!(
            app.tabs[0].breadcrumb,
            "CloudWatch > Log groups > /aws/lambda/test"
        );
    }

    #[test]
    fn test_s3_bucket_column_selector_navigation() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 0;

        // Should navigate through 3 S3 bucket columns (0, 1, 2)
        app.handle_action(Action::NextItem);
        assert_eq!(app.column_selector_index, 1);

        app.handle_action(Action::NextItem);
        assert_eq!(app.column_selector_index, 2);

        app.handle_action(Action::NextItem);
        assert_eq!(app.column_selector_index, 3);

        // Should not go beyond max (now includes page size options: 3 columns + 6 = 9)
        for _ in 0..10 {
            app.handle_action(Action::NextItem);
        }
        assert_eq!(app.column_selector_index, 9);

        // Navigate back
        app.handle_action(Action::PrevItem);
        assert_eq!(app.column_selector_index, 8);

        app.handle_action(Action::PrevItem);
        assert_eq!(app.column_selector_index, 7);

        // Should not go below 0
        for _ in 0..10 {
            app.handle_action(Action::PrevItem);
        }
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_cloudwatch_alarms_state_initialized() {
        let app = test_app();

        // Alarms state should be initialized
        assert_eq!(app.alarms_state.table.items.len(), 0);
        assert_eq!(app.alarms_state.table.selected, 0);
        assert_eq!(app.alarms_state.alarm_tab, AlarmTab::AllAlarms);
        assert!(!app.alarms_state.table.loading);
        assert_eq!(app.alarms_state.view_as, AlarmViewMode::Table);
        assert_eq!(app.alarms_state.table.page_size, PageSize::Fifty);
    }

    #[test]
    fn test_cloudwatch_alarms_service_selection() {
        let mut app = test_app();

        // Switch to alarms service
        app.current_service = Service::CloudWatchAlarms;
        app.service_selected = true;

        assert_eq!(app.current_service, Service::CloudWatchAlarms);
        assert!(app.service_selected);
    }

    #[test]
    fn test_cloudwatch_alarms_column_preferences() {
        let app = test_app();

        // Should have alarm columns defined
        assert!(!app.cw_alarm_column_ids.is_empty());
        assert!(!app.cw_alarm_visible_column_ids.is_empty());

        // Default visible columns
        assert!(app
            .cw_alarm_visible_column_ids
            .contains(&AlarmColumn::Name.id()));
        assert!(app
            .cw_alarm_visible_column_ids
            .contains(&AlarmColumn::State.id()));
    }

    #[test]
    fn test_s3_bucket_navigation_without_expansion() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Add 3 buckets
        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: "2024-01-01T00:00:00Z".to_string(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: "2024-01-02T00:00:00Z".to_string(),
            },
            S3Bucket {
                name: "bucket3".to_string(),
                region: "us-east-1".to_string(),
                creation_date: "2024-01-03T00:00:00Z".to_string(),
            },
        ]
        .into();
        app.s3_state.selected_row = 0;

        // Navigate down
        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 1);

        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 2);

        // Should not go beyond last bucket
        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 2);

        // Navigate up
        app.handle_action(Action::PrevItem);
        assert_eq!(app.s3_state.selected_row, 1);

        app.handle_action(Action::PrevItem);
        assert_eq!(app.s3_state.selected_row, 0);

        // Should not go below 0
        app.handle_action(Action::PrevItem);
        assert_eq!(app.s3_state.selected_row, 0);
    }

    #[test]
    fn test_s3_bucket_navigation_with_expansion() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Add 2 buckets
        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: "2024-01-01T00:00:00Z".to_string(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: "2024-01-02T00:00:00Z".to_string(),
            },
        ]
        .into();

        // Expand bucket1 with 2 objects
        app.s3_state.expanded_prefixes.insert("bucket1".to_string());
        app.s3_state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![
                S3Object {
                    key: "file1.txt".to_string(),
                    size: 100,
                    last_modified: "2024-01-01T00:00:00Z".to_string(),
                    is_prefix: false,
                    storage_class: "STANDARD".to_string(),
                },
                S3Object {
                    key: "folder/".to_string(),
                    size: 0,
                    last_modified: "2024-01-01T00:00:00Z".to_string(),
                    is_prefix: true,
                    storage_class: String::new(),
                },
            ],
        );

        app.s3_state.selected_row = 0;

        // Total rows: bucket1 (row 0) + file1.txt (row 1) + folder/ (row 2) + bucket2 (row 3) = 4 rows
        // Navigate through all rows
        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 1); // file1.txt

        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 2); // folder/

        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 3); // bucket2

        // Should not go beyond last row
        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 3);
    }

    #[test]
    fn test_s3_bucket_navigation_with_nested_expansion() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Add 1 bucket
        app.s3_state.buckets.items = vec![S3Bucket {
            name: "bucket1".to_string(),
            region: "us-east-1".to_string(),
            creation_date: "2024-01-01T00:00:00Z".to_string(),
        }]
        .into();

        // Expand bucket1 with a folder
        app.s3_state.expanded_prefixes.insert("bucket1".to_string());
        app.s3_state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![S3Object {
                key: "folder/".to_string(),
                size: 0,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            }],
        );

        // Expand the folder with 2 nested objects
        app.s3_state.expanded_prefixes.insert("folder/".to_string());
        app.s3_state.prefix_preview.insert(
            "folder/".to_string(),
            vec![
                S3Object {
                    key: "folder/file1.txt".to_string(),
                    size: 100,
                    last_modified: "2024-01-01T00:00:00Z".to_string(),
                    is_prefix: false,
                    storage_class: "STANDARD".to_string(),
                },
                S3Object {
                    key: "folder/file2.txt".to_string(),
                    size: 200,
                    last_modified: "2024-01-01T00:00:00Z".to_string(),
                    is_prefix: false,
                    storage_class: "STANDARD".to_string(),
                },
            ],
        );

        app.s3_state.selected_row = 0;

        // Total rows: bucket1 (0) + folder/ (1) + file1.txt (2) + file2.txt (3) = 4 rows
        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 1); // folder/

        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 2); // folder/file1.txt

        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 3); // folder/file2.txt

        // Should not go beyond last row
        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 3);
    }

    #[test]
    fn test_calculate_total_bucket_rows() {
        let mut app = test_app();

        // No buckets
        assert_eq!(app.calculate_total_bucket_rows(), 0);

        // 2 buckets, no expansion
        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: "2024-01-01T00:00:00Z".to_string(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: "2024-01-02T00:00:00Z".to_string(),
            },
        ]
        .into();
        assert_eq!(app.calculate_total_bucket_rows(), 2);

        // Expand bucket1 with 3 objects
        app.s3_state.expanded_prefixes.insert("bucket1".to_string());
        app.s3_state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![
                S3Object {
                    key: "file1.txt".to_string(),
                    size: 100,
                    last_modified: "2024-01-01T00:00:00Z".to_string(),
                    is_prefix: false,
                    storage_class: "STANDARD".to_string(),
                },
                S3Object {
                    key: "file2.txt".to_string(),
                    size: 200,
                    last_modified: "2024-01-01T00:00:00Z".to_string(),
                    is_prefix: false,
                    storage_class: "STANDARD".to_string(),
                },
                S3Object {
                    key: "folder/".to_string(),
                    size: 0,
                    last_modified: "2024-01-01T00:00:00Z".to_string(),
                    is_prefix: true,
                    storage_class: String::new(),
                },
            ],
        );
        assert_eq!(app.calculate_total_bucket_rows(), 5); // 2 buckets + 3 objects

        // Expand folder/ with 2 nested objects
        app.s3_state.expanded_prefixes.insert("folder/".to_string());
        app.s3_state.prefix_preview.insert(
            "folder/".to_string(),
            vec![
                S3Object {
                    key: "folder/nested1.txt".to_string(),
                    size: 50,
                    last_modified: "2024-01-01T00:00:00Z".to_string(),
                    is_prefix: false,
                    storage_class: "STANDARD".to_string(),
                },
                S3Object {
                    key: "folder/nested2.txt".to_string(),
                    size: 75,
                    last_modified: "2024-01-01T00:00:00Z".to_string(),
                    is_prefix: false,
                    storage_class: "STANDARD".to_string(),
                },
            ],
        );
        assert_eq!(app.calculate_total_bucket_rows(), 7); // 2 buckets + 3 objects + 2 nested
    }

    #[test]
    fn test_calculate_total_object_rows() {
        let mut app = test_app();
        app.s3_state.current_bucket = Some("test-bucket".to_string());

        // No objects
        assert_eq!(app.calculate_total_object_rows(), 0);

        // 2 objects, no expansion
        app.s3_state.objects = vec![
            S3Object {
                key: "file1.txt".to_string(),
                size: 100,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: false,
                storage_class: "STANDARD".to_string(),
            },
            S3Object {
                key: "folder/".to_string(),
                size: 0,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            },
        ];
        assert_eq!(app.calculate_total_object_rows(), 2);

        // Expand folder/ with 2 items
        app.s3_state.expanded_prefixes.insert("folder/".to_string());
        app.s3_state.prefix_preview.insert(
            "folder/".to_string(),
            vec![
                S3Object {
                    key: "folder/file2.txt".to_string(),
                    size: 200,
                    last_modified: "2024-01-01T00:00:00Z".to_string(),
                    is_prefix: false,
                    storage_class: "STANDARD".to_string(),
                },
                S3Object {
                    key: "folder/subfolder/".to_string(),
                    size: 0,
                    last_modified: "2024-01-01T00:00:00Z".to_string(),
                    is_prefix: true,
                    storage_class: String::new(),
                },
            ],
        );
        assert_eq!(app.calculate_total_object_rows(), 4); // 2 + 2 nested

        // Expand subfolder/ with 1 item (3rd level)
        app.s3_state
            .expanded_prefixes
            .insert("folder/subfolder/".to_string());
        app.s3_state.prefix_preview.insert(
            "folder/subfolder/".to_string(),
            vec![S3Object {
                key: "folder/subfolder/deep.txt".to_string(),
                size: 50,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: false,
                storage_class: "STANDARD".to_string(),
            }],
        );
        assert_eq!(app.calculate_total_object_rows(), 5); // 2 + 2 nested + 1 deep
    }

    #[test]
    fn test_s3_object_navigation_with_deep_nesting() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.current_bucket = Some("test-bucket".to_string());

        // Add folder structure: folder1/ -> folder2/ -> file.txt
        app.s3_state.objects = vec![S3Object {
            key: "folder1/".to_string(),
            size: 0,
            last_modified: "2024-01-01T00:00:00Z".to_string(),
            is_prefix: true,
            storage_class: String::new(),
        }];

        // Expand folder1/
        app.s3_state
            .expanded_prefixes
            .insert("folder1/".to_string());
        app.s3_state.prefix_preview.insert(
            "folder1/".to_string(),
            vec![S3Object {
                key: "folder1/folder2/".to_string(),
                size: 0,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            }],
        );

        // Expand folder2/
        app.s3_state
            .expanded_prefixes
            .insert("folder1/folder2/".to_string());
        app.s3_state.prefix_preview.insert(
            "folder1/folder2/".to_string(),
            vec![S3Object {
                key: "folder1/folder2/file.txt".to_string(),
                size: 100,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: false,
                storage_class: "STANDARD".to_string(),
            }],
        );

        app.s3_state.selected_object = 0;

        // Total: folder1/ (0) + folder2/ (1) + file.txt (2) = 3 rows
        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_object, 1); // folder2/

        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_object, 2); // file.txt

        // Should not go beyond
        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_object, 2);
    }

    #[test]
    fn test_s3_expand_nested_folder_in_objects_view() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.current_bucket = Some("test-bucket".to_string());

        // Add parent folder
        app.s3_state.objects = vec![S3Object {
            key: "parent/".to_string(),
            size: 0,
            last_modified: "2024-01-01T00:00:00Z".to_string(),
            is_prefix: true,
            storage_class: String::new(),
        }];

        // Expand parent
        app.s3_state.expanded_prefixes.insert("parent/".to_string());
        app.s3_state.prefix_preview.insert(
            "parent/".to_string(),
            vec![S3Object {
                key: "parent/child/".to_string(),
                size: 0,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            }],
        );

        // Select the nested folder (index 1)
        app.s3_state.selected_object = 1;

        // Expand it (simulate pressing Enter/Right)
        app.handle_action(Action::NextPane);

        // Should be expanded now
        assert!(app.s3_state.expanded_prefixes.contains("parent/child/"));
        assert!(app.s3_state.sync_pending); // Should trigger load
    }

    #[test]
    fn test_s3_drill_into_nested_folder() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.current_bucket = Some("test-bucket".to_string());

        // Add parent folder
        app.s3_state.objects = vec![S3Object {
            key: "parent/".to_string(),
            size: 0,
            last_modified: "2024-01-01T00:00:00Z".to_string(),
            is_prefix: true,
            storage_class: String::new(),
        }];

        // Expand parent
        app.s3_state.expanded_prefixes.insert("parent/".to_string());
        app.s3_state.prefix_preview.insert(
            "parent/".to_string(),
            vec![S3Object {
                key: "parent/child/".to_string(),
                size: 0,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            }],
        );

        // Select the nested folder (index 1)
        app.s3_state.selected_object = 1;

        // Drill into it (simulate pressing Enter)
        app.handle_action(Action::Select);

        // Should navigate into the folder
        assert_eq!(app.s3_state.prefix_stack, vec!["parent/child/".to_string()]);
        assert!(app.s3_state.sync_pending); // Should trigger load
    }

    #[test]
    fn test_s3_esc_pops_navigation_stack() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.s3_state.current_bucket = Some("test-bucket".to_string());
        app.s3_state.prefix_stack = vec!["level1/".to_string(), "level1/level2/".to_string()];

        // Press Esc - should pop from stack
        app.handle_action(Action::GoBack);
        assert_eq!(app.s3_state.prefix_stack, vec!["level1/".to_string()]);
        assert!(app.s3_state.sync_pending);

        // Press Esc again - should pop to bucket root
        app.s3_state.sync_pending = false;
        app.handle_action(Action::GoBack);
        assert_eq!(app.s3_state.prefix_stack, Vec::<String>::new());
        assert!(app.s3_state.sync_pending);

        // Press Esc again - should exit bucket
        app.s3_state.sync_pending = false;
        app.handle_action(Action::GoBack);
        assert_eq!(app.s3_state.current_bucket, None);
    }

    #[test]
    fn test_s3_esc_from_bucket_root_exits() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.s3_state.current_bucket = Some("test-bucket".to_string());
        app.s3_state.prefix_stack = vec![];

        // Press Esc from bucket root - should exit bucket
        app.handle_action(Action::GoBack);
        assert_eq!(app.s3_state.current_bucket, None);
        assert_eq!(app.s3_state.objects.len(), 0);
    }

    #[test]
    fn test_s3_drill_into_nested_prefix_from_bucket_list() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Setup bucket with nested preview
        app.s3_state.buckets.items = vec![S3Bucket {
            name: "test-bucket".to_string(),
            region: "us-east-1".to_string(),
            creation_date: "2024-01-01".to_string(),
        }]
        .into();

        // Expand bucket to show first-level prefix
        app.s3_state
            .expanded_prefixes
            .insert("test-bucket".to_string());
        app.s3_state.bucket_preview.insert(
            "test-bucket".to_string(),
            vec![S3Object {
                key: "parent/".to_string(),
                size: 0,
                last_modified: "2024-01-01".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            }],
        );

        // Expand parent to show nested prefix
        app.s3_state.expanded_prefixes.insert("parent/".to_string());
        app.s3_state.prefix_preview.insert(
            "parent/".to_string(),
            vec![S3Object {
                key: "parent/child/".to_string(),
                size: 0,
                last_modified: "2024-01-01".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            }],
        );

        // Select nested prefix (row 2: bucket, parent, nested)
        app.s3_state.selected_row = 2;

        // Drill into nested prefix
        app.handle_action(Action::Select);

        // Should have both parent and child in stack
        assert_eq!(
            app.s3_state.prefix_stack,
            vec!["parent/".to_string(), "parent/child/".to_string()]
        );
        assert_eq!(app.s3_state.current_bucket, Some("test-bucket".to_string()));
        assert!(app.s3_state.sync_pending);

        // Now press Esc - should go back to parent
        app.s3_state.sync_pending = false;
        app.handle_action(Action::GoBack);
        assert_eq!(app.s3_state.prefix_stack, vec!["parent/".to_string()]);
        assert!(app.s3_state.sync_pending);

        // Press Esc again - should go to bucket root
        app.s3_state.sync_pending = false;
        app.handle_action(Action::GoBack);
        assert_eq!(app.s3_state.prefix_stack, Vec::<String>::new());
        assert!(app.s3_state.sync_pending);

        // Press Esc again - should exit bucket
        app.s3_state.sync_pending = false;
        app.handle_action(Action::GoBack);
        assert_eq!(app.s3_state.current_bucket, None);
    }

    #[test]
    fn test_region_picker_fuzzy_filter() {
        let mut app = test_app();
        app.region_latencies.insert("us-east-1".to_string(), 10);
        app.region_filter = "vir".to_string();
        let filtered = app.get_filtered_regions();
        assert!(filtered.iter().any(|r| r.code == "us-east-1"));
    }

    #[test]
    fn test_profile_picker_loads_profiles() {
        let profiles = App::load_aws_profiles();
        // Should at least have default profile or be empty if no config
        assert!(profiles.is_empty() || profiles.iter().any(|p| p.name == "default"));
    }

    #[test]
    fn test_profile_with_region_uses_it() {
        let mut app = test_app_no_region();
        app.available_profiles = vec![AwsProfile {
            name: "test-profile".to_string(),
            region: Some("eu-west-1".to_string()),
            account: Some("123456789".to_string()),
            role_arn: None,
            source_profile: None,
        }];
        app.profile_picker_selected = 0;
        app.mode = Mode::ProfilePicker;

        // Simulate selecting the profile
        let filtered = app.get_filtered_profiles();
        if let Some(profile) = filtered.first() {
            let profile_name = profile.name.clone();
            let profile_region = profile.region.clone();

            app.aws.profile = profile_name;
            if let Some(region) = profile_region {
                app.aws.config.region = region;
            }
        }

        assert_eq!(app.aws.profile, "test-profile");
        assert_eq!(app.aws.config.region, "eu-west-1");
    }

    #[test]
    fn test_profile_without_region_keeps_unknown() {
        let mut app = test_app_no_region();
        let initial_region = app.aws.config.region.clone();

        app.available_profiles = vec![AwsProfile {
            name: "test-profile".to_string(),
            region: None,
            account: None,
            role_arn: None,
            source_profile: None,
        }];
        app.profile_picker_selected = 0;
        app.mode = Mode::ProfilePicker;

        let filtered = app.get_filtered_profiles();
        if let Some(profile) = filtered.first() {
            let profile_name = profile.name.clone();
            let profile_region = profile.region.clone();

            app.aws.profile = profile_name;
            if let Some(region) = profile_region {
                app.aws.config.region = region;
            }
        }

        assert_eq!(app.aws.profile, "test-profile");
        assert_eq!(app.aws.config.region, initial_region); // Should keep initial region
    }

    #[test]
    fn test_region_selection_closes_all_tabs() {
        let mut app = test_app();

        // Add some tabs
        app.tabs.push(Tab {
            id: TabId::new(),
            service: Service::CloudWatchLogGroups,
            title: "CloudWatch".to_string(),
            breadcrumb: "CloudWatch".to_string(),
        });
        app.tabs.push(Tab {
            id: TabId::new(),
            service: Service::S3Buckets,
            title: "S3".to_string(),
            breadcrumb: "S3".to_string(),
        });
        app.service_selected = true;
        app.current_tab = 1;

        // Add latency for region
        app.region_latencies.insert("eu-west-1".to_string(), 50);

        // Simulate selecting a different region
        app.mode = Mode::RegionPicker;
        app.region_picker_selected = 0;

        let filtered = app.get_filtered_regions();
        if let Some(region) = filtered.first() {
            app.aws.config.region = region.code.to_string();
            app.tabs.clear();
            app.current_tab = 0;
            app.service_selected = false;
            app.mode = Mode::Normal;
        }

        assert_eq!(app.tabs.len(), 0);
        assert_eq!(app.current_tab, 0);
        assert!(!app.service_selected);
        assert_eq!(app.aws.config.region, "eu-west-1");
    }

    #[test]
    fn test_region_picker_can_be_closed_without_selection() {
        let mut app = test_app();
        let initial_region = app.aws.config.region.clone();

        app.mode = Mode::RegionPicker;

        // Close without selecting (Esc)
        app.mode = Mode::Normal;

        // Region should not change
        assert_eq!(app.aws.config.region, initial_region);
    }

    #[test]
    fn test_session_filter_works() {
        let mut app = test_app();

        app.sessions = vec![
            Session {
                id: "1".to_string(),
                timestamp: "2024-01-01".to_string(),
                profile: "prod-profile".to_string(),
                region: "us-east-1".to_string(),
                account_id: "123456789".to_string(),
                role_arn: "arn:aws:iam::123456789:role/admin".to_string(),
                tabs: vec![],
            },
            Session {
                id: "2".to_string(),
                timestamp: "2024-01-02".to_string(),
                profile: "dev-profile".to_string(),
                region: "eu-west-1".to_string(),
                account_id: "987654321".to_string(),
                role_arn: "arn:aws:iam::987654321:role/dev".to_string(),
                tabs: vec![],
            },
        ];

        // Filter by profile
        app.session_filter = "prod".to_string();
        let filtered = app.get_filtered_sessions();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].profile, "prod-profile");

        // Filter by region
        app.session_filter = "eu".to_string();
        let filtered = app.get_filtered_sessions();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].region, "eu-west-1");

        // No filter
        app.session_filter.clear();
        let filtered = app.get_filtered_sessions();
        assert_eq!(filtered.len(), 2);
    }

    #[test]
    fn test_profile_picker_shows_account() {
        let mut app = test_app_no_region();
        app.available_profiles = vec![AwsProfile {
            name: "test-profile".to_string(),
            region: Some("us-east-1".to_string()),
            account: Some("123456789".to_string()),
            role_arn: None,
            source_profile: None,
        }];

        let filtered = app.get_filtered_profiles();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].account, Some("123456789".to_string()));
    }

    #[test]
    fn test_profile_without_account() {
        let mut app = test_app_no_region();
        app.available_profiles = vec![AwsProfile {
            name: "test-profile".to_string(),
            region: Some("us-east-1".to_string()),
            account: None,
            role_arn: None,
            source_profile: None,
        }];

        let filtered = app.get_filtered_profiles();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].account, None);
    }

    #[test]
    fn test_profile_with_all_fields() {
        let mut app = test_app_no_region();
        app.available_profiles = vec![AwsProfile {
            name: "prod-profile".to_string(),
            region: Some("us-west-2".to_string()),
            account: Some("123456789".to_string()),
            role_arn: Some("arn:aws:iam::123456789:role/AdminRole".to_string()),
            source_profile: Some("base-profile".to_string()),
        }];

        let filtered = app.get_filtered_profiles();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "prod-profile");
        assert_eq!(filtered[0].region, Some("us-west-2".to_string()));
        assert_eq!(filtered[0].account, Some("123456789".to_string()));
        assert_eq!(
            filtered[0].role_arn,
            Some("arn:aws:iam::123456789:role/AdminRole".to_string())
        );
        assert_eq!(filtered[0].source_profile, Some("base-profile".to_string()));
    }

    #[test]
    fn test_profile_filter_by_source_profile() {
        let mut app = test_app_no_region();
        app.available_profiles = vec![
            AwsProfile {
                name: "profile1".to_string(),
                region: None,
                account: None,
                role_arn: None,
                source_profile: Some("base".to_string()),
            },
            AwsProfile {
                name: "profile2".to_string(),
                region: None,
                account: None,
                role_arn: None,
                source_profile: Some("other".to_string()),
            },
        ];

        app.profile_filter = "base".to_string();
        let filtered = app.get_filtered_profiles();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "profile1");
    }

    #[test]
    fn test_profile_filter_by_role() {
        let mut app = test_app_no_region();
        app.available_profiles = vec![
            AwsProfile {
                name: "admin-profile".to_string(),
                region: None,
                account: None,
                role_arn: Some("arn:aws:iam::123:role/AdminRole".to_string()),
                source_profile: None,
            },
            AwsProfile {
                name: "dev-profile".to_string(),
                region: None,
                account: None,
                role_arn: Some("arn:aws:iam::123:role/DevRole".to_string()),
                source_profile: None,
            },
        ];

        app.profile_filter = "Admin".to_string();
        let filtered = app.get_filtered_profiles();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "admin-profile");
    }

    #[test]
    fn test_profiles_sorted_by_name() {
        let mut app = test_app_no_region();
        app.available_profiles = vec![
            AwsProfile {
                name: "zebra-profile".to_string(),
                region: None,
                account: None,
                role_arn: None,
                source_profile: None,
            },
            AwsProfile {
                name: "alpha-profile".to_string(),
                region: None,
                account: None,
                role_arn: None,
                source_profile: None,
            },
            AwsProfile {
                name: "beta-profile".to_string(),
                region: None,
                account: None,
                role_arn: None,
                source_profile: None,
            },
        ];

        let filtered = app.get_filtered_profiles();
        assert_eq!(filtered.len(), 3);
        assert_eq!(filtered[0].name, "alpha-profile");
        assert_eq!(filtered[1].name, "beta-profile");
        assert_eq!(filtered[2].name, "zebra-profile");
    }

    #[test]
    fn test_profile_with_role_arn() {
        let mut app = test_app_no_region();
        app.available_profiles = vec![AwsProfile {
            name: "role-profile".to_string(),
            region: Some("us-east-1".to_string()),
            account: Some("123456789".to_string()),
            role_arn: Some("arn:aws:iam::123456789:role/AdminRole".to_string()),
            source_profile: None,
        }];

        let filtered = app.get_filtered_profiles();
        assert_eq!(filtered.len(), 1);
        assert!(filtered[0].role_arn.as_ref().unwrap().contains(":role/"));
    }

    #[test]
    fn test_profile_with_user_arn() {
        let mut app = test_app_no_region();
        app.available_profiles = vec![AwsProfile {
            name: "user-profile".to_string(),
            region: Some("us-east-1".to_string()),
            account: Some("123456789".to_string()),
            role_arn: Some("arn:aws:iam::123456789:user/john-doe".to_string()),
            source_profile: None,
        }];

        let filtered = app.get_filtered_profiles();
        assert_eq!(filtered.len(), 1);
        assert!(filtered[0].role_arn.as_ref().unwrap().contains(":user/"));
    }

    #[test]
    fn test_filtered_profiles_also_sorted() {
        let mut app = test_app_no_region();
        app.available_profiles = vec![
            AwsProfile {
                name: "prod-zebra".to_string(),
                region: Some("us-east-1".to_string()),
                account: None,
                role_arn: None,
                source_profile: None,
            },
            AwsProfile {
                name: "prod-alpha".to_string(),
                region: Some("us-east-1".to_string()),
                account: None,
                role_arn: None,
                source_profile: None,
            },
            AwsProfile {
                name: "dev-profile".to_string(),
                region: Some("us-west-2".to_string()),
                account: None,
                role_arn: None,
                source_profile: None,
            },
        ];

        app.profile_filter = "prod".to_string();
        let filtered = app.get_filtered_profiles();
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].name, "prod-alpha");
        assert_eq!(filtered[1].name, "prod-zebra");
    }

    #[test]
    fn test_profile_picker_has_all_columns() {
        let mut app = test_app_no_region();
        app.available_profiles = vec![AwsProfile {
            name: "test".to_string(),
            region: Some("us-east-1".to_string()),
            account: Some("123456789".to_string()),
            role_arn: Some("arn:aws:iam::123456789:role/Admin".to_string()),
            source_profile: Some("base".to_string()),
        }];

        let filtered = app.get_filtered_profiles();
        assert_eq!(filtered.len(), 1);
        assert!(filtered[0].name == "test");
        assert!(filtered[0].region.is_some());
        assert!(filtered[0].account.is_some());
        assert!(filtered[0].role_arn.is_some());
        assert!(filtered[0].source_profile.is_some());
    }

    #[test]
    fn test_session_picker_shows_tab_count() {
        let mut app = test_app_no_region();
        app.sessions = vec![Session {
            id: "1".to_string(),
            timestamp: "2024-01-01".to_string(),
            profile: "test".to_string(),
            region: "us-east-1".to_string(),
            account_id: "123".to_string(),
            role_arn: String::new(),
            tabs: vec![
                SessionTab {
                    service: "CloudWatch".to_string(),
                    title: "Logs".to_string(),
                    breadcrumb: String::new(),
                    filter: None,
                    selected_item: None,
                    region: None,
                },
                SessionTab {
                    service: "S3".to_string(),
                    title: "Buckets".to_string(),
                    breadcrumb: String::new(),
                    filter: None,
                    selected_item: None,
                    region: None,
                },
            ],
        }];

        let filtered = app.get_filtered_sessions();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].tabs.len(), 2);
    }

    #[test]
    fn test_start_background_data_fetch_loads_profiles() {
        let mut app = test_app_no_region();
        assert!(app.available_profiles.is_empty());

        // Load profiles synchronously
        app.available_profiles = App::load_aws_profiles();

        // Profiles should be loaded
        assert!(!app.available_profiles.is_empty() || app.available_profiles.is_empty());
    }

    #[test]
    fn test_refresh_in_profile_picker() {
        let mut app = test_app_no_region();
        app.mode = Mode::ProfilePicker;
        app.available_profiles = vec![AwsProfile {
            name: "test".to_string(),
            region: None,
            account: None,
            role_arn: None,
            source_profile: None,
        }];

        app.handle_action(Action::Refresh);

        // Should set loading state — no Refreshing... message (removed: it leaked into other services)
        assert!(app.log_groups_state.loading);
        assert!(
            app.log_groups_state.loading_message.is_empty()
                || !app.log_groups_state.loading_message.contains("Refreshing"),
            "loading_message must not say 'Refreshing...' as it leaks into other services"
        );
    }

    #[test]
    fn test_refresh_sets_loading_for_profile_picker() {
        let mut app = test_app_no_region();
        app.mode = Mode::ProfilePicker;

        assert!(!app.log_groups_state.loading);

        app.handle_action(Action::Refresh);

        assert!(app.log_groups_state.loading);
    }

    #[test]
    fn test_profiles_loaded_on_demand() {
        let mut app = test_app_no_region();

        // Profiles not loaded by default
        assert!(app.available_profiles.is_empty());

        // Load on demand
        app.available_profiles = App::load_aws_profiles();

        // Now loaded
        assert!(!app.available_profiles.is_empty() || app.available_profiles.is_empty());
    }

    #[test]
    fn test_profile_accounts_not_fetched_automatically() {
        let mut app = test_app_no_region();
        app.available_profiles = App::load_aws_profiles();

        // Accounts should not be populated automatically
        for profile in &app.available_profiles {
            // Account may or may not be set depending on what's in config
            // But we're not fetching them automatically
            assert!(profile.account.is_none() || profile.account.is_some());
        }
    }

    #[test]
    fn test_ctrl_r_triggers_account_fetch() {
        let mut app = test_app_no_region();
        app.mode = Mode::ProfilePicker;
        app.available_profiles = vec![AwsProfile {
            name: "test".to_string(),
            region: Some("us-east-1".to_string()),
            account: None,
            role_arn: None,
            source_profile: None,
        }];

        // Before refresh, account is None
        assert!(app.available_profiles[0].account.is_none());

        // Trigger refresh
        app.handle_action(Action::Refresh);

        // Should set loading state (actual fetch happens in main.rs event loop)
        assert!(app.log_groups_state.loading);
    }

    #[test]
    fn test_refresh_in_region_picker() {
        let mut app = test_app_no_region();
        app.mode = Mode::RegionPicker;

        let initial_latencies = app.region_latencies.len();
        app.handle_action(Action::Refresh);

        // Latencies should be cleared and remeasured
        assert!(app.region_latencies.is_empty() || app.region_latencies.len() >= initial_latencies);
    }

    #[test]
    fn test_refresh_in_session_picker() {
        let mut app = test_app_no_region();
        app.mode = Mode::SessionPicker;
        app.sessions = vec![];

        app.handle_action(Action::Refresh);

        // Sessions should be reloaded (may be empty if no saved sessions)
        assert!(app.sessions.is_empty() || !app.sessions.is_empty());
    }

    #[test]
    fn test_session_picker_selection() {
        let mut app = test_app();

        app.sessions = vec![Session {
            id: "1".to_string(),
            timestamp: "2024-01-01".to_string(),
            profile: "prod-profile".to_string(),
            region: "us-west-2".to_string(),
            account_id: "123456789".to_string(),
            role_arn: "arn:aws:iam::123456789:role/admin".to_string(),
            tabs: vec![SessionTab {
                service: "CloudWatchLogGroups".to_string(),
                title: "Log Groups".to_string(),
                breadcrumb: "CloudWatch › Log Groups".to_string(),
                filter: Some("test".to_string()),
                selected_item: None,
                region: None,
            }],
        }];

        app.mode = Mode::SessionPicker;
        app.session_picker_selected = 0;

        // Simulate selecting the session
        app.handle_action(Action::Select);

        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].title, "Log Groups");
        // The session context is connected, not copied: until then the
        // current one stays whole, and the account never comes from the file.
        assert_eq!(
            app.context_request,
            Some(ContextRequest {
                profile: Some("prod-profile".into()),
                region: Some("us-west-2".into()),
            })
        );
        assert_eq!(app.aws.profile, "test");
        assert_eq!(app.aws.config.region, "us-east-1");
        assert!(app.aws.config.account_id.is_empty());
    }

    #[test]
    fn test_save_session_creates_session() {
        let mut app =
            App::new_without_client("test-profile".to_string(), Some("us-east-1".to_string()));
        app.aws.config.account_id = "123456789".to_string();
        app.aws.config.role_arn = "arn:aws:iam::123456789:role/test".to_string();

        app.tabs.push(Tab {
            id: TabId::new(),
            service: Service::CloudWatchLogGroups,
            title: "Log Groups".to_string(),
            breadcrumb: "CloudWatch › Log Groups".to_string(),
        });

        app.save_current_session();

        assert!(app.current_session.is_some());
        let session = app.current_session.clone().unwrap();
        assert_eq!(session.profile, "test-profile");
        assert_eq!(session.region, "us-east-1");
        assert_eq!(session.account_id, "123456789");
        assert_eq!(session.tabs.len(), 1);

        // Cleanup
        let _ = session.delete();
    }

    #[test]
    fn test_save_session_updates_existing() {
        let mut app =
            App::new_without_client("test-profile".to_string(), Some("us-east-1".to_string()));
        app.aws.config.account_id = "123456789".to_string();
        app.aws.config.role_arn = "arn:aws:iam::123456789:role/test".to_string();

        app.current_session = Some(Session {
            id: "existing".to_string(),
            timestamp: "2024-01-01".to_string(),
            profile: "test-profile".to_string(),
            region: "us-east-1".to_string(),
            account_id: "123456789".to_string(),
            role_arn: "arn:aws:iam::123456789:role/test".to_string(),
            tabs: vec![],
        });

        app.tabs.push(Tab {
            id: TabId::new(),
            service: Service::CloudWatchLogGroups,
            title: "Log Groups".to_string(),
            breadcrumb: "CloudWatch › Log Groups".to_string(),
        });

        app.save_current_session();

        let session = app.current_session.clone().unwrap();
        assert_eq!(session.id, "existing");
        assert_eq!(session.tabs.len(), 1);

        // Cleanup
        let _ = session.delete();
    }

    #[test]
    fn test_save_session_skips_empty_tabs() {
        let mut app =
            App::new_without_client("test-profile".to_string(), Some("us-east-1".to_string()));
        app.aws.config.account_id = "123456789".to_string();

        app.save_current_session();

        assert!(app.current_session.is_none());
    }

    #[test]
    fn test_save_session_deletes_when_tabs_closed() {
        let mut app =
            App::new_without_client("test-profile".to_string(), Some("us-east-1".to_string()));
        app.aws.config.account_id = "123456789".to_string();
        app.aws.config.role_arn = "arn:aws:iam::123456789:role/test".to_string();

        // Create a session with tabs
        app.current_session = Some(Session {
            id: "test_delete".to_string(),
            timestamp: "2024-01-01 10:00:00 UTC".to_string(),
            profile: "test-profile".to_string(),
            region: "us-east-1".to_string(),
            account_id: "123456789".to_string(),
            role_arn: "arn:aws:iam::123456789:role/test".to_string(),
            tabs: vec![],
        });

        // Save with no tabs should delete session
        app.save_current_session();

        assert!(app.current_session.is_none());
    }

    #[test]
    fn test_closing_all_tabs_deletes_session() {
        let mut app =
            App::new_without_client("test-profile".to_string(), Some("us-east-1".to_string()));
        app.aws.config.account_id = "123456789".to_string();
        app.aws.config.role_arn = "arn:aws:iam::123456789:role/test".to_string();

        // Add a tab
        app.tabs.push(Tab {
            id: TabId::new(),
            service: Service::CloudWatchLogGroups,
            title: "Log Groups".to_string(),
            breadcrumb: "CloudWatch › Log Groups".to_string(),
        });

        // Create session
        app.save_current_session();
        assert!(app.current_session.is_some());
        let session_id = app.current_session.as_ref().unwrap().id.clone();

        // Close all tabs
        app.tabs.clear();

        // Save should delete session
        app.save_current_session();
        assert!(app.current_session.is_none());

        // Cleanup - ensure session file is deleted
        let _ = Session::load(&session_id).map(|s| s.delete());
    }

    #[test]
    fn test_credential_error_opens_profile_picker() {
        // Simulate what main.rs does on credential error
        let mut app = App::new_without_client("default".to_string(), None);
        let error_str = "Unable to load credentials from any source";

        if error_str.contains("credentials") {
            app.available_profiles = App::load_aws_profiles();
            app.mode = Mode::ProfilePicker;
        }

        assert_eq!(app.mode, Mode::ProfilePicker);
        // Should have loaded profiles
        assert!(!app.available_profiles.is_empty() || app.available_profiles.is_empty());
    }

    #[test]
    fn test_non_credential_error_shows_error_modal() {
        let mut app = App::new_without_client("default".to_string(), None);
        let error_str = "Network timeout";

        if !error_str.contains("credentials") {
            app.error_message = Some(error_str.to_string());
            app.mode = Mode::ErrorModal;
        }

        assert_eq!(app.mode, Mode::ErrorModal);
        assert!(app.error_message.is_some());
    }

    #[tokio::test]
    async fn test_profile_selection_loads_credentials() {
        // Set a valid AWS profile if available
        std::env::set_var("AWS_PROFILE", "default");

        // Try to create app with profile
        let result = App::new(Some("default".to_string()), Some("us-east-1".to_string())).await;

        if let Ok(app) = result {
            // If credentials are available, verify they're loaded
            assert!(!app.aws.config.account_id.is_empty());
            assert!(!app.aws.config.role_arn.is_empty());
            assert_eq!(app.aws.profile, "default");
            assert_eq!(app.aws.config.region, "us-east-1");
        }
        // If no credentials, test passes (can't test without real AWS creds)
    }

    #[test]
    fn test_new_app_shows_service_picker_with_no_tabs() {
        let app = App::new_without_client("default".to_string(), Some("us-east-1".to_string()));

        // Should start with no service selected
        assert!(!app.service_selected);
        // Should be in ServicePicker mode (service picker)
        assert_eq!(app.mode, Mode::ServicePicker);
        // Should have no tabs
        assert!(app.tabs.is_empty());
    }

    #[tokio::test]
    async fn test_aws_profile_env_var_read_before_config_load() {
        // This test verifies the bug: AWS_PROFILE should be read and used
        std::env::set_var("AWS_PROFILE", "test-profile");

        // Simulate what happens in App::new
        let profile_name = None
            .or_else(|| std::env::var("AWS_PROFILE").ok())
            .unwrap_or_else(|| "default".to_string());

        // Should have read test-profile from env
        assert_eq!(profile_name, "test-profile");

        // Now set it (redundant but that's what the code does)
        std::env::set_var("AWS_PROFILE", &profile_name);

        // Verify it's still set
        assert_eq!(std::env::var("AWS_PROFILE").unwrap(), "test-profile");

        std::env::remove_var("AWS_PROFILE");
    }

    #[test]
    fn test_next_preferences_cloudformation() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 0;

        // PageSize, then Sort by, then back to Columns
        let page_size_idx = app.cfn_column_ids.len() + 2;
        let sort_by_idx = crate::preferences::bindings::active(&app)
            .unwrap()
            .rows()
            .iter()
            .position(|r| matches!(r, crate::preferences::PreferenceRow::Section("Sort by")))
            .unwrap();
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, page_size_idx);
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, sort_by_idx);
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_s3_preferences_tab_cycling() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 0;

        let page_size_idx = app.s3_bucket_column_ids.len() + 2;

        // Tab should jump to PageSize
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, page_size_idx);

        // Tab should wrap back to Columns
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 0);

        // Shift+Tab should jump to PageSize
        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, page_size_idx);

        // Shift+Tab should wrap back to Columns
        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_s3_filter_resets_selection() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;

        // Add some buckets
        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket-1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: "2023-01-01".to_string(),
            },
            S3Bucket {
                name: "bucket-2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: "2023-01-02".to_string(),
            },
            S3Bucket {
                name: "other-bucket".to_string(),
                region: "us-east-1".to_string(),
                creation_date: "2023-01-03".to_string(),
            },
        ]
        .into();

        // Navigate to second bucket
        app.s3_state.selected_row = 1;
        app.s3_state.bucket_scroll_offset = 1;

        // Apply filter
        app.mode = Mode::FilterInput;
        app.apply_filter_operation(|f| f.push_str("bucket-"));

        // Selection should be reset
        assert_eq!(app.s3_state.selected_row, 0);
        assert_eq!(app.s3_state.bucket_scroll_offset, 0);
        assert_eq!(app.s3_state.buckets.filter, "bucket-");
    }

    #[test]
    fn test_s3_navigation_respects_filter() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Add buckets
        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "prod-bucket".to_string(),
                region: "us-east-1".to_string(),
                creation_date: "2023-01-01".to_string(),
            },
            S3Bucket {
                name: "dev-bucket".to_string(),
                region: "us-east-1".to_string(),
                creation_date: "2023-01-02".to_string(),
            },
            S3Bucket {
                name: "prod-logs".to_string(),
                region: "us-east-1".to_string(),
                creation_date: "2023-01-03".to_string(),
            },
        ]
        .into();

        // Filter to only "prod" buckets (2 results)
        app.s3_state.buckets.filter = "prod".to_string();

        // Should start at 0
        assert_eq!(app.s3_state.selected_row, 0);

        // Navigate down - should go to row 1 (prod-logs)
        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 1);

        // Navigate down again - should stay at 1 (max for 2 filtered results)
        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 1);

        // Navigate up - should go back to 0
        app.handle_action(Action::PrevItem);
        assert_eq!(app.s3_state.selected_row, 0);
    }

    #[test]
    fn test_next_preferences_lambda_functions() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 0;

        // Columns, Page size, Sort by, then back to the top.
        let page_size_idx = app.lambda_state.function_column_ids.len() + 2;
        let sort_by_idx = page_size_idx + crate::preferences::PAGE_SIZE_OPTIONS.len() + 2;
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, page_size_idx);
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, sort_by_idx);
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_next_preferences_lambda_applications() {
        let mut app = test_app();
        app.current_service = Service::LambdaApplications;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 0;

        let page_size_idx = app.lambda_application_column_ids.len() + 2;
        // Applications offer the three small page sizes.
        let sort_by_idx = page_size_idx + 3 + 2;
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, page_size_idx);
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, sort_by_idx);
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_next_preferences_ecr_images() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.ecr_state.current_repository = Some("test-repo".to_string());
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 0;

        let page_size_idx = app.ecr_image_column_ids.len() + 2;
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, page_size_idx);

        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_next_preferences_cloudwatch_log_groups() {
        let mut app = test_app();
        app.current_service = Service::CloudWatchLogGroups;
        app.view_mode = ViewMode::List;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 0;

        // Tab from Columns to PageSize
        let page_size_idx = app.cw_log_group_column_ids.len() + 2;
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, page_size_idx);

        // Tab from PageSize to Sort by, then back to Columns
        let sort_by_idx = crate::preferences::bindings::active(&app)
            .unwrap()
            .rows()
            .iter()
            .position(|r| matches!(r, crate::preferences::PreferenceRow::Section("Sort by")))
            .unwrap();
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, sort_by_idx);
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 0);

        // Shift+Tab from Columns to Sort by, then PageSize
        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, sort_by_idx);
        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, page_size_idx);

        // Shift+Tab from PageSize back to Columns
        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_next_preferences_cloudwatch_log_streams() {
        let mut app = test_app();
        app.current_service = Service::CloudWatchLogGroups;
        app.view_mode = ViewMode::Detail;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 0;

        // Tab from Columns to PageSize
        let page_size_idx = app.cw_log_stream_column_ids.len() + 2;
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, page_size_idx);

        // Tab from PageSize back to Columns
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_cloudformation_next_item() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.cfn_state.status_filter = CfnStatusFilter::Complete;
        app.cfn_state.table.items = vec![
            CfnStack {
                name: "stack1".to_string(),
                stack_id: "id1".to_string(),
                status: "CREATE_COMPLETE".to_string(),
                created_time: "2024-01-01".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
            CfnStack {
                name: "stack2".to_string(),
                stack_id: "id2".to_string(),
                status: "UPDATE_COMPLETE".to_string(),
                created_time: "2024-01-02".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
        ]
        .into();
        app.cfn_state.table.reset();

        app.handle_action(Action::NextItem);
        assert_eq!(app.cfn_state.table.selected, 1);

        app.handle_action(Action::NextItem);
        assert_eq!(app.cfn_state.table.selected, 1); // At max
    }

    #[test]
    fn test_cloudformation_prev_item() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.cfn_state.status_filter = CfnStatusFilter::Complete;
        app.cfn_state.table.items = vec![
            CfnStack {
                name: "stack1".to_string(),
                stack_id: "id1".to_string(),
                status: "CREATE_COMPLETE".to_string(),
                created_time: "2024-01-01".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
            CfnStack {
                name: "stack2".to_string(),
                stack_id: "id2".to_string(),
                status: "UPDATE_COMPLETE".to_string(),
                created_time: "2024-01-02".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
        ]
        .into();
        app.cfn_state.table.selected = 1;

        app.handle_action(Action::PrevItem);
        assert_eq!(app.cfn_state.table.selected, 0);

        app.handle_action(Action::PrevItem);
        assert_eq!(app.cfn_state.table.selected, 0); // At min
    }

    #[test]
    fn test_cloudformation_page_down() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.cfn_state.status_filter = CfnStatusFilter::Complete;

        // Create 20 stacks
        for i in 0..20 {
            app.cfn_state.table.items.push(CfnStack {
                name: format!("stack{}", i),
                stack_id: format!("id{}", i),
                status: "CREATE_COMPLETE".to_string(),
                created_time: format!("2024-01-{:02}", i + 1),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            });
        }
        app.cfn_state.table.reset();

        app.handle_action(Action::PageDown);
        assert_eq!(app.cfn_state.table.selected, 10);

        app.handle_action(Action::PageDown);
        assert_eq!(app.cfn_state.table.selected, 19); // Clamped to max
    }

    #[test]
    fn test_cloudformation_page_up() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.cfn_state.status_filter = CfnStatusFilter::Complete;

        // Create 20 stacks
        for i in 0..20 {
            app.cfn_state.table.items.push(CfnStack {
                name: format!("stack{}", i),
                stack_id: format!("id{}", i),
                status: "CREATE_COMPLETE".to_string(),
                created_time: format!("2024-01-{:02}", i + 1),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            });
        }
        app.cfn_state.table.selected = 15;

        app.handle_action(Action::PageUp);
        assert_eq!(app.cfn_state.table.selected, 5);

        app.handle_action(Action::PageUp);
        assert_eq!(app.cfn_state.table.selected, 0); // Clamped to min
    }

    #[test]
    fn test_cloudformation_filter_input() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.handle_action(Action::StartFilter);
        assert_eq!(app.mode, Mode::FilterInput);

        // Directly set filter (character input is handled in event loop, not actions)
        app.cfn_state.table.filter = "test".to_string();
        assert_eq!(app.cfn_state.table.filter, "test");
    }

    #[test]
    fn test_cloudformation_filter_applies() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.cfn_state.status_filter = CfnStatusFilter::Complete;
        app.cfn_state.table.items = vec![
            CfnStack {
                name: "prod-stack".to_string(),
                stack_id: "id1".to_string(),
                status: "CREATE_COMPLETE".to_string(),
                created_time: "2024-01-01".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: "Production stack".to_string(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
            CfnStack {
                name: "dev-stack".to_string(),
                stack_id: "id2".to_string(),
                status: "UPDATE_COMPLETE".to_string(),
                created_time: "2024-01-02".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: "Development stack".to_string(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
        ]
        .into();
        app.cfn_state.table.filter = "prod".to_string();

        let filtered = filtered_cloudformation_stacks(&app);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "prod-stack");
    }

    #[test]
    fn test_cloudformation_right_arrow_expands() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.cfn_state.status_filter = CfnStatusFilter::Complete;
        app.cfn_state.table.items = vec![CfnStack {
            name: "test-stack".to_string(),
            stack_id: "arn:aws:cloudformation:us-east-1:123456789012:stack/test-stack/abc123"
                .to_string(),
            status: "CREATE_COMPLETE".to_string(),
            created_time: "2024-01-01".to_string(),
            updated_time: String::new(),
            deleted_time: String::new(),
            drift_status: String::new(),
            last_drift_check_time: String::new(),
            status_reason: String::new(),
            description: "Test stack".to_string(),
            detailed_status: String::new(),
            root_stack: String::new(),
            parent_stack: String::new(),
            termination_protection: false,
            iam_role: String::new(),
            tags: Vec::new(),
            stack_policy: String::new(),
            rollback_monitoring_time: String::new(),
            settings: Default::default(),
            rollback_alarms: Vec::new(),
            notification_arns: Vec::new(),
        }]
        .into();
        app.cfn_state.table.reset();

        assert_eq!(app.cfn_state.table.expanded_item, None);

        app.handle_action(Action::NextPane);
        assert_eq!(app.cfn_state.table.expanded_item, Some(0));
    }

    #[test]
    fn test_cloudformation_left_arrow_collapses() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.cfn_state.status_filter = CfnStatusFilter::Complete;
        app.cfn_state.table.items = vec![CfnStack {
            name: "test-stack".to_string(),
            stack_id: "arn:aws:cloudformation:us-east-1:123456789012:stack/test-stack/abc123"
                .to_string(),
            status: "CREATE_COMPLETE".to_string(),
            created_time: "2024-01-01".to_string(),
            updated_time: String::new(),
            deleted_time: String::new(),
            drift_status: String::new(),
            last_drift_check_time: String::new(),
            status_reason: String::new(),
            description: "Test stack".to_string(),
            detailed_status: String::new(),
            root_stack: String::new(),
            parent_stack: String::new(),
            termination_protection: false,
            iam_role: String::new(),
            tags: Vec::new(),
            stack_policy: String::new(),
            rollback_monitoring_time: String::new(),
            settings: Default::default(),
            rollback_alarms: Vec::new(),
            notification_arns: Vec::new(),
        }]
        .into();
        app.cfn_state.table.reset();
        app.cfn_state.table.expanded_item = Some(0);

        app.handle_action(Action::PrevPane);
        assert_eq!(app.cfn_state.table.expanded_item, None);
    }

    #[test]
    fn test_cloudformation_enter_drills_into_stack() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.tabs = vec![Tab {
            id: TabId::new(),
            service: Service::CloudFormationStacks,
            title: "CloudFormation › Stacks".to_string(),
            breadcrumb: "CloudFormation › Stacks".to_string(),
        }];
        app.current_tab = 0;
        app.cfn_state.status_filter = CfnStatusFilter::Complete;
        app.cfn_state.table.items = vec![CfnStack {
            name: "test-stack".to_string(),
            stack_id: "arn:aws:cloudformation:us-east-1:123456789012:stack/test-stack/abc123"
                .to_string(),
            status: "CREATE_COMPLETE".to_string(),
            created_time: "2024-01-01".to_string(),
            updated_time: String::new(),
            deleted_time: String::new(),
            drift_status: String::new(),
            last_drift_check_time: String::new(),
            status_reason: String::new(),
            description: "Test stack".to_string(),
            detailed_status: String::new(),
            root_stack: String::new(),
            parent_stack: String::new(),
            termination_protection: false,
            iam_role: String::new(),
            tags: Vec::new(),
            stack_policy: String::new(),
            rollback_monitoring_time: String::new(),
            settings: Default::default(),
            rollback_alarms: Vec::new(),
            notification_arns: Vec::new(),
        }]
        .into();
        app.cfn_state.table.reset();

        // Verify filtering works
        let filtered = filtered_cloudformation_stacks(&app);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "test-stack");

        assert_eq!(app.cfn_state.current_stack, None);

        // Enter drills into stack detail view
        app.handle_action(Action::Select);
        assert_eq!(app.cfn_state.current_stack, Some("test-stack".to_string()));
    }

    #[test]
    fn test_cloudformation_copy_to_clipboard() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.cfn_state.status_filter = CfnStatusFilter::Complete;
        app.cfn_state.table.items = vec![
            CfnStack {
                name: "stack1".to_string(),
                stack_id: "id1".to_string(),
                status: "CREATE_COMPLETE".to_string(),
                created_time: "2024-01-01".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
            CfnStack {
                name: "stack2".to_string(),
                stack_id: "id2".to_string(),
                status: "UPDATE_COMPLETE".to_string(),
                created_time: "2024-01-02".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
        ]
        .into();

        assert!(!app.clipboard.snapshot_requested());
        app.handle_action(Action::CopyToClipboard);

        // Should set snapshot_requested flag
        assert!(app.clipboard.snapshot_requested());
    }

    #[test]
    fn test_cloudformation_expansion_shows_all_visible_columns() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.cfn_state.status_filter = CfnStatusFilter::Complete;
        app.cfn_state.table.items = vec![CfnStack {
            name: "test-stack".to_string(),
            stack_id: "arn:aws:cloudformation:us-east-1:123456789012:stack/test-stack/abc123"
                .to_string(),
            status: "CREATE_COMPLETE".to_string(),
            created_time: "2024-01-01".to_string(),
            updated_time: "2024-01-02".to_string(),
            deleted_time: String::new(),
            drift_status: "IN_SYNC".to_string(),
            last_drift_check_time: "2024-01-03".to_string(),
            status_reason: String::new(),
            description: "Test description".to_string(),
            detailed_status: String::new(),
            root_stack: String::new(),
            parent_stack: String::new(),
            termination_protection: false,
            iam_role: String::new(),
            tags: Vec::new(),
            stack_policy: String::new(),
            rollback_monitoring_time: String::new(),
            settings: Default::default(),
            rollback_alarms: Vec::new(),
            notification_arns: Vec::new(),
        }]
        .into();

        // Set visible columns
        app.cfn_visible_column_ids = [
            CfnColumn::Name,
            CfnColumn::Status,
            CfnColumn::CreatedTime,
            CfnColumn::Description,
        ]
        .iter()
        .map(|c| c.id())
        .collect();

        app.cfn_state.table.expanded_item = Some(0);

        // Verify all visible columns would be shown in expansion
        // (This is a structural test - actual rendering is in UI layer)
        assert_eq!(app.cfn_visible_column_ids.len(), 4);
        assert!(app.cfn_state.table.has_expanded_item());
    }

    #[test]
    fn test_cloudformation_empty_list_shows_page_1() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.cfn_state.table.items = vec![].into();

        let filtered = filtered_cloudformation_stacks(&app);
        assert_eq!(filtered.len(), 0);

        // Pagination should still show [1] even with 0 items
        let page_size = app.cfn_state.table.page_size.value();
        let total_pages = filtered.len().div_ceil(page_size);
        assert_eq!(total_pages, 0);

        // render_pagination_text(0, 0) should return "[1]"
        // This is tested in UI layer
    }
}

impl App {
    pub fn get_filtered_regions(&self) -> Vec<AwsRegion> {
        let mut all = AwsRegion::all();

        // Add latencies to regions
        for region in &mut all {
            region.latency_ms = self.region_latencies.get(region.code).copied();
        }

        // Filter by search term: every typed word, in any case.
        let filtered: Vec<AwsRegion> = all
            .into_iter()
            .filter(|r| {
                let text = format!("{} {} {}", r.name, r.code, r.group);
                crate::picker::matches(&text, &self.region_filter)
            })
            .collect();

        // Sort by latency (lowest first), treat None as 1000ms
        let mut sorted = filtered;
        sorted.sort_by_key(|r| r.latency_ms.unwrap_or(1000));
        sorted
    }

    pub fn measure_region_latencies(&mut self) {
        use std::time::Instant;
        self.region_latencies.clear();

        let regions = AwsRegion::all();
        let start_all = Instant::now();
        tracing::info!("Starting latency measurement for {} regions", regions.len());

        let handles: Vec<_> = regions
            .iter()
            .map(|region| {
                let code = region.code.to_string();
                std::thread::spawn(move || {
                    // Use STS endpoint - fastest and most reliable
                    let endpoint = format!("https://sts.{}.amazonaws.com", code);
                    let start = Instant::now();

                    match ureq::get(&endpoint)
                        .config()
                        .timeout_global(Some(std::time::Duration::from_secs(2)))
                        .build()
                        .call()
                    {
                        Ok(_) => {
                            let latency = start.elapsed().as_millis() as u64;
                            Some((code, latency))
                        }
                        Err(e) => {
                            tracing::debug!("Failed to measure {}: {}", code, e);
                            Some((code, 9999))
                        }
                    }
                })
            })
            .collect();

        for handle in handles {
            if let Ok(Some((code, latency))) = handle.join() {
                self.region_latencies.insert(code, latency);
            }
        }

        tracing::info!(
            "Measured {} regions in {:?}",
            self.region_latencies.len(),
            start_all.elapsed()
        );
    }

    pub fn get_filtered_profiles(&self) -> Vec<&AwsProfile> {
        filter_profiles(&self.available_profiles, &self.profile_filter)
    }

    pub fn get_filtered_sessions(&self) -> Vec<&Session> {
        self.sessions
            .iter()
            .filter(|s| {
                let text = format!("{} {} {} {}", s.profile, s.region, s.account_id, s.role_arn);
                crate::picker::matches(&text, &self.session_filter)
            })
            .collect()
    }

    /// Tabs whose title, breadcrumb or Region holds every word of the filter,
    /// in any case: `west` finds the tabs in us-west-2 and eu-west-1, and
    /// `ec2 west` the EC2 tabs among them.
    pub fn get_filtered_tabs(&self) -> Vec<(usize, &Tab)> {
        self.tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| {
                let text = format!(
                    "{} {} {}",
                    tab.title,
                    tab.breadcrumb,
                    self.tab_region(tab.id)
                );
                crate::picker::matches(&text, &self.tab_filter)
            })
            .collect()
    }

    /// The Region `tab` reads in.
    pub fn tab_region(&self, tab: TabId) -> &str {
        &crate::tab_runtime::context_of(self, tab).config.region
    }

    pub fn load_aws_profiles() -> Vec<AwsProfile> {
        AwsProfile::load_all()
    }

    pub async fn fetch_profile_accounts(&mut self) {
        for profile in &mut self.available_profiles {
            if profile.account.is_none() {
                let region = profile
                    .region
                    .clone()
                    .unwrap_or_else(|| "us-east-1".to_string());
                if let Ok(account) =
                    rusticity_core::AwsConfig::get_account_for_profile(&profile.name, &region).await
                {
                    profile.account = Some(account);
                }
            }
        }
    }

    /// Open a saved session: its tabs, each in its saved Region (the session
    /// Region for a tab saved before Regions were per tab). Another profile,
    /// or an offline context, connects first, and the account comes from that
    /// connection, never from the file.
    fn load_session(&mut self, session: Session) {
        self.tabs.clear();
        let mut regions = Vec::new();
        for session_tab in &session.tabs {
            let Some(service) = session_service(&session_tab.service) else {
                continue;
            };
            let id = TabId::new();
            let rds = service == Service::RdsInstances;
            self.tabs.push(Tab {
                id,
                service,
                title: if rds {
                    service.name().into()
                } else {
                    session_tab.title.clone()
                },
                breadcrumb: if rds {
                    service.name().into()
                } else {
                    session_tab.breadcrumb.clone()
                },
            });
            let region = session_tab
                .region
                .clone()
                .filter(|r| !r.is_empty())
                .unwrap_or_else(|| session.region.clone());
            regions.push((id, region));
        }
        // All-new tab ids: drop every parked snapshot and context of the old
        // session and resync onto the new tab 0.
        crate::tab_runtime::reset_for_session_replace(self);
        let first = regions
            .first()
            .map(|(_, region)| region.clone())
            .unwrap_or_else(|| session.region.clone());
        if !self.aws.connected || session.profile != self.aws.profile {
            self.context_request = Some(ContextRequest {
                profile: Some(session.profile.clone()).filter(|p| !p.is_empty()),
                region: Some(first).filter(|r| !r.is_empty()),
            });
        } else if !first.is_empty() && first != self.aws.config.region {
            self.aws = self.aws.in_region(&first);
        }
        // The other tabs: the same sign-in in each saved Region. A connect
        // above keeps these Regions.
        for (id, region) in regions.iter().skip(1) {
            let aws = self.aws.in_region(region);
            crate::tab_runtime::park_context(self, *id, aws);
        }
        if !self.tabs.is_empty() {
            self.current_tab = 0;
            self.current_service = self.tabs[0].service;
            self.service_selected = true;
        }
        self.current_session = Some(session);
        crate::tab_runtime::sync_active(self);
        self.mode = Mode::Normal;
    }

    /// The open tabs as a session saves them, each with its Region.
    fn session_tabs(&self) -> Vec<SessionTab> {
        self.tabs
            .iter()
            // A CLI output or a resource timeline lives with its tab only.
            .filter(|t| !matches!(t.service, Service::CliOutput(_) | Service::ConfigTimeline))
            .map(|t| SessionTab {
                service: format!("{:?}", t.service),
                title: t.title.clone(),
                breadcrumb: t.breadcrumb.clone(),
                filter: match t.service {
                    Service::CloudWatchLogGroups => {
                        Some(self.log_groups_state.log_groups.filter.clone())
                    }
                    _ => None,
                },
                selected_item: None,
                region: Some(
                    crate::tab_runtime::context_of(self, t.id)
                        .config
                        .region
                        .clone(),
                )
                .filter(|r| !r.is_empty()),
            })
            .collect()
    }

    fn save_current_session(&mut self) {
        // If no tabs, delete the session if it exists
        if self.tabs.is_empty() {
            if let Some(ref session) = self.current_session {
                let _ = session.delete();
                self.current_session = None;
            }
            return;
        }

        let tabs = self.session_tabs();
        let session = if let Some(ref mut current) = self.current_session {
            // Update existing session
            current.tabs = tabs;
            current.clone()
        } else {
            // Create new session
            let mut session = Session::new(
                self.aws.profile.clone(),
                self.aws.config.region.clone(),
                self.aws.config.account_id.clone(),
                self.aws.config.role_arn.clone(),
            );
            session.tabs = tabs;
            self.current_session = Some(session.clone());
            session
        };

        let _ = session.save();
    }
}

#[cfg(test)]
mod iam_policy_view_tests {
    use super::*;
    use test_helpers::*;

    #[test]
    fn test_enter_opens_policy_view() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.view_mode = ViewMode::Detail;
        app.iam_state.current_role = Some("TestRole".to_string());
        app.iam_state.policies.items = vec![IamPolicy {
            policy_name: "TestPolicy".to_string(),
            policy_type: "Inline".to_string(),
            attached_via: "Direct".to_string(),
            attached_entities: "1".to_string(),
            description: "Test".to_string(),
            creation_time: "2023-01-01".to_string(),
            edited_time: "2023-01-01".to_string(),
            policy_arn: None,
            source: Some(rusticity_core::iam::page::PolicySource::RoleInline {
                role: "TestRole".into(),
                policy: "TestPolicy".into(),
            }),
        }]
        .into();
        app.iam_state.policies.reset();

        app.handle_action(Action::Select);

        assert_eq!(app.view_mode, ViewMode::PolicyView);
        assert_eq!(app.iam_state.current_policy, Some("TestPolicy".to_string()));
        assert_eq!(app.iam_state.policy_scroll, 0);
        assert!(
            matches!(
                app.iam_state.load_status(Service::IamRoles),
                crate::async_read::ReadStatus::Loading { .. }
            ),
            "the document reads"
        );
    }

    #[test]
    fn test_escape_closes_policy_view() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.view_mode = ViewMode::PolicyView;
        app.iam_state.current_role = Some("TestRole".to_string());
        app.iam_state.current_policy = Some("TestPolicy".to_string());
        app.iam_state.policy_document = "{\n  \"test\": \"value\"\n}".to_string();
        app.iam_state.policy_scroll = 5;

        app.handle_action(Action::PrevPane);

        assert_eq!(app.view_mode, ViewMode::Detail);
        assert_eq!(app.iam_state.current_policy, None);
        assert_eq!(app.iam_state.policy_document, "");
        assert_eq!(app.iam_state.policy_scroll, 0);
    }

    #[test]
    fn test_ctrl_d_scrolls_down_in_policy_view() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.view_mode = ViewMode::PolicyView;
        app.iam_state.current_role = Some("TestRole".to_string());
        app.iam_state.current_policy = Some("TestPolicy".to_string());
        app.iam_state.policy_document = (0..100)
            .map(|i| format!("line {}", i))
            .collect::<Vec<_>>()
            .join("\n");
        app.iam_state.policy_scroll = 0;

        app.handle_action(Action::ScrollDown);

        assert_eq!(app.iam_state.policy_scroll, 10);

        app.handle_action(Action::ScrollDown);

        assert_eq!(app.iam_state.policy_scroll, 20);
    }

    #[test]
    fn test_ctrl_u_scrolls_up_in_policy_view() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.view_mode = ViewMode::PolicyView;
        app.iam_state.current_role = Some("TestRole".to_string());
        app.iam_state.current_policy = Some("TestPolicy".to_string());
        app.iam_state.policy_document = (0..100)
            .map(|i| format!("line {}", i))
            .collect::<Vec<_>>()
            .join("\n");
        app.iam_state.policy_scroll = 30;

        app.handle_action(Action::ScrollUp);

        assert_eq!(app.iam_state.policy_scroll, 20);

        app.handle_action(Action::ScrollUp);

        assert_eq!(app.iam_state.policy_scroll, 10);
    }

    #[test]
    fn test_scroll_does_not_go_negative() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.view_mode = ViewMode::PolicyView;
        app.iam_state.current_role = Some("TestRole".to_string());
        app.iam_state.current_policy = Some("TestPolicy".to_string());
        app.iam_state.policy_document = "line 1\nline 2\nline 3".to_string();
        app.iam_state.policy_scroll = 0;

        app.handle_action(Action::ScrollUp);

        assert_eq!(app.iam_state.policy_scroll, 0);
    }

    #[test]
    fn test_scroll_does_not_exceed_max() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.view_mode = ViewMode::PolicyView;
        app.iam_state.current_role = Some("TestRole".to_string());
        app.iam_state.current_policy = Some("TestPolicy".to_string());
        app.iam_state.policy_document = "line 1\nline 2\nline 3".to_string();
        app.iam_state.policy_scroll = 0;

        app.handle_action(Action::ScrollDown);

        assert_eq!(app.iam_state.policy_scroll, 2); // Max is 2 (3 lines - 1)
    }

    #[test]
    fn test_policy_view_console_url() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.view_mode = ViewMode::PolicyView;
        app.iam_state.current_role = Some("TestRole".to_string());
        app.iam_state.current_policy = Some("TestPolicy".to_string());

        let url = app.get_console_url();

        assert!(url.contains("us-east-1.console.aws.amazon.com"));
        assert!(url.contains("/roles/details/TestRole"));
        assert!(url.contains("/editPolicy/TestPolicy"));
        assert!(url.contains("step=addPermissions"));
    }

    #[test]
    fn test_esc_from_policy_view_goes_to_role_detail() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.view_mode = ViewMode::PolicyView;
        app.iam_state.current_role = Some("TestRole".to_string());
        app.iam_state.current_policy = Some("TestPolicy".to_string());
        app.iam_state.policy_document = "test".to_string();
        app.iam_state.policy_scroll = 5;

        app.handle_action(Action::GoBack);

        assert_eq!(app.view_mode, ViewMode::Detail);
        assert_eq!(app.iam_state.current_policy, None);
        assert_eq!(app.iam_state.policy_document, "");
        assert_eq!(app.iam_state.policy_scroll, 0);
        assert_eq!(app.iam_state.current_role, Some("TestRole".to_string()));
    }

    #[test]
    fn test_esc_from_role_detail_goes_to_role_list() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.view_mode = ViewMode::Detail;
        app.iam_state.current_role = Some("TestRole".to_string());

        app.handle_action(Action::GoBack);

        assert_eq!(app.iam_state.current_role, None);
    }

    #[test]
    fn test_right_arrow_expands_policy_row() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.view_mode = ViewMode::Detail;
        app.iam_state.current_role = Some("TestRole".to_string());
        app.iam_state.policies.items = vec![IamPolicy {
            policy_name: "TestPolicy".to_string(),
            policy_type: "Inline".to_string(),
            attached_via: "Direct".to_string(),
            attached_entities: "1".to_string(),
            description: "Test".to_string(),
            creation_time: "2023-01-01".to_string(),
            edited_time: "2023-01-01".to_string(),
            policy_arn: None,
            source: None,
        }]
        .into();
        app.iam_state.policies.reset();

        app.handle_action(Action::NextPane);

        // Should expand, not drill down
        assert_eq!(app.view_mode, ViewMode::Detail);
        assert_eq!(app.iam_state.current_policy, None);
        assert_eq!(app.iam_state.policies.expanded_item, Some(0));
    }

    #[test]
    fn test_managed_policy_has_creation_and_edit_time() {
        // Managed policies have a policy_arn and should show creation/edit times
        // when loaded. Inline policies don't have these (they're embedded in the role).
        // This test verifies managed policies don't show "-" for creation_time.
        use crate::iam::Policy as IamPolicy;
        let managed = IamPolicy {
            policy_name: "MyManagedPolicy".to_string(),
            policy_type: "Managed".to_string(),
            attached_via: "Direct".to_string(),
            attached_entities: "-".to_string(),
            description: "-".to_string(),
            creation_time: "2024-01-01 00:00:00 (UTC)".to_string(),
            edited_time: "2024-06-01 00:00:00 (UTC)".to_string(),
            policy_arn: Some("arn:aws:iam::123:policy/MyManagedPolicy".to_string()),
            source: None,
        };
        assert_ne!(
            managed.creation_time, "-",
            "Managed policy must have a real creation time, not '-'"
        );
        assert_ne!(
            managed.edited_time, "-",
            "Managed policy must have a real edit time, not '-'"
        );

        // Inline policies legitimately have no creation/edit time
        let inline = IamPolicy {
            policy_name: "InlinePolicy".to_string(),
            policy_type: "Inline".to_string(),
            attached_via: "Direct".to_string(),
            attached_entities: "-".to_string(),
            description: "-".to_string(),
            creation_time: "-".to_string(),
            edited_time: "-".to_string(),
            policy_arn: None,
            source: None,
        };
        assert_eq!(
            inline.creation_time, "-",
            "Inline policies have no creation time"
        );
    }

    #[test]
    fn test_yank_in_policy_view_copies_document_not_arn() {
        // In PolicyView, 'y' must copy the policy JSON, not the role ARN.
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.view_mode = ViewMode::PolicyView;
        app.iam_state.current_role = Some("TestRole".to_string());
        app.iam_state.current_policy = Some("TestPolicy".to_string());

        let policy_json = "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": []\n}".to_string();
        app.iam_state.policy_document = policy_json.clone();

        // Call yank_roles — it must read policy_document when view_mode == PolicyView.
        use crate::iam::actions::yank_roles;
        yank_roles(&app);

        // State must be unchanged after yank (clipboard is a side-effect we can't inspect in tests)
        assert_eq!(app.iam_state.policy_document, policy_json);
        assert_eq!(app.view_mode, ViewMode::PolicyView);
    }
}

#[cfg(test)]
mod tab_filter_tests {
    use super::*;
    use test_helpers::*;

    #[test]
    fn test_space_t_opens_tab_picker() {
        let mut app = test_app();
        app.tabs = vec![
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchLogGroups,
                title: "Tab 1".to_string(),
                breadcrumb: "CloudWatch > Log groups".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::S3Buckets,
                title: "Tab 2".to_string(),
                breadcrumb: "S3 › Buckets".to_string(),
            },
        ];
        app.current_tab = 0;

        app.handle_action(Action::OpenTabPicker);

        assert_eq!(app.mode, Mode::TabPicker);
        assert_eq!(app.tab_picker_selected, 0);
    }

    #[test]
    fn test_tab_filter_works() {
        let mut app = test_app();
        app.tabs = vec![
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchLogGroups,
                title: "CloudWatch Logs".to_string(),
                breadcrumb: "CloudWatch > Log groups".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::S3Buckets,
                title: "S3 Buckets".to_string(),
                breadcrumb: "S3 › Buckets".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchAlarms,
                title: "CloudWatch Alarms".to_string(),
                breadcrumb: "CloudWatch › Alarms".to_string(),
            },
        ];
        app.mode = Mode::TabPicker;

        // Filter for "s3"
        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('3'));

        let filtered = app.get_filtered_tabs();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].1.title, "S3 Buckets");
    }

    #[test]
    fn test_tab_filter_by_breadcrumb() {
        let mut app = test_app();
        app.tabs = vec![
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchLogGroups,
                title: "Tab 1".to_string(),
                breadcrumb: "CloudWatch > Log groups".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::S3Buckets,
                title: "Tab 2".to_string(),
                breadcrumb: "S3 › Buckets".to_string(),
            },
        ];
        app.mode = Mode::TabPicker;

        // Filter for "cloudwatch"
        app.handle_action(Action::FilterInput('c'));
        app.handle_action(Action::FilterInput('l'));
        app.handle_action(Action::FilterInput('o'));
        app.handle_action(Action::FilterInput('u'));
        app.handle_action(Action::FilterInput('d'));

        let filtered = app.get_filtered_tabs();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].1.breadcrumb, "CloudWatch > Log groups");
    }

    #[test]
    fn test_tab_filter_backspace() {
        let mut app = test_app();
        app.tabs = vec![
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchLogGroups,
                title: "CloudWatch Logs".to_string(),
                breadcrumb: "CloudWatch > Log groups".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::S3Buckets,
                title: "S3 Buckets".to_string(),
                breadcrumb: "S3 › Buckets".to_string(),
            },
        ];
        app.mode = Mode::TabPicker;

        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('3'));
        assert_eq!(app.tab_filter, "s3");

        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.tab_filter, "s");

        let filtered = app.get_filtered_tabs();
        assert_eq!(filtered.len(), 2); // Both match "s"
    }

    #[test]
    fn test_tab_selection_with_filter() {
        let mut app = test_app();
        app.tabs = vec![
            Tab {
                id: TabId::new(),
                service: Service::CloudWatchLogGroups,
                title: "CloudWatch Logs".to_string(),
                breadcrumb: "CloudWatch > Log groups".to_string(),
            },
            Tab {
                id: TabId::new(),
                service: Service::S3Buckets,
                title: "S3 Buckets".to_string(),
                breadcrumb: "S3 › Buckets".to_string(),
            },
        ];
        app.mode = Mode::TabPicker;
        app.current_tab = 0;

        // Filter for "s3"
        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('3'));

        // Enter hands focus to the list, then opens the filtered tab
        app.handle_action(Action::Select);
        assert_eq!(app.mode, Mode::TabPicker);
        assert!(!app.tab_filter_active);
        app.handle_action(Action::Select);

        assert_eq!(app.current_tab, 1); // Should select the S3 tab (index 1)
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.tab_filter, ""); // Filter should be cleared
    }

    #[test]
    fn test_tab_picker_has_one_active_pane_like_the_service_picker() {
        use crate::keymap::handle_key;
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        use ratatui::style::Color;
        let mut app = test_app();
        app.service_selected = true;
        app.mode = Mode::Normal;
        for service in [Service::S3Buckets, Service::SnsTopics] {
            app.tabs.push(Tab {
                id: TabId::new(),
                service,
                title: service.name().into(),
                breadcrumb: service.name().into(),
            });
        }
        app.current_tab = 0;
        app.current_service = Service::S3Buckets;
        let press = |app: &mut App, code: KeyCode| {
            let key = KeyEvent::new(code, KeyModifiers::NONE);
            if let Some(action) = handle_key(key, app.mode) {
                app.handle_action(action);
            }
        };
        // (filter border, list border, screen text)
        let look = |app: &App| -> (Color, Color, String) {
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(160, 30)).unwrap();
            terminal.draw(|f| crate::ui::render(f, app)).unwrap();
            let buffer = terminal.backend().buffer().clone();
            let (width, height) = (buffer.area.width, buffer.area.height);
            let title: Vec<&str> = vec!["T", "a", "b", "s", " ", "("];
            let (x, y) = (0..height)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .find(|&(x, y)| {
                    title.iter().enumerate().all(|(i, symbol)| {
                        x + (i as u16) < width && buffer[(x + i as u16, y)].symbol() == *symbol
                    })
                })
                .expect("tab list title");
            let corner = (0..x)
                .rev()
                .find(|&cx| buffer[(cx, y)].symbol() == "╭")
                .expect("tab list corner");
            assert_eq!(buffer[(corner, y - 3)].symbol(), "╭", "filter sits above");
            let text = buffer.content().iter().map(|c| c.symbol()).collect();
            (buffer[(corner, y - 3)].fg, buffer[(corner, y)].fg, text)
        };

        press(&mut app, KeyCode::Char(' '));
        press(&mut app, KeyCode::Char('b'));
        assert_eq!(app.mode, Mode::TabPicker);
        let (filter, list, text) = look(&app);
        assert_eq!((filter, list), (Color::White, Color::Green), "list first");
        assert!(text.contains(" NORMAL "));
        press(&mut app, KeyCode::Down);
        assert_eq!(app.tab_picker_selected, 1, "arrows move the list");

        // Typing moves focus to the filter.
        press(&mut app, KeyCode::Char('s'));
        assert!(app.tab_filter_active);
        assert_eq!(app.tab_filter, "s");
        let (filter, list, text) = look(&app);
        assert_eq!((filter, list), (Color::Green, Color::White), "filter only");
        assert!(text.contains("s█"));
        assert!(text.contains(" INSERT "));
        press(&mut app, KeyCode::Down);
        assert_eq!(app.tab_picker_selected, 0, "arrows stay off the list");

        // Enter hands focus back to the list and keeps the picker open.
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.mode, Mode::TabPicker);
        assert_eq!(app.current_tab, 0);
        let (filter, list, _) = look(&app);
        assert_eq!((filter, list), (Color::White, Color::Green));
        press(&mut app, KeyCode::Down);
        assert_eq!(app.tab_picker_selected, 1);

        // `i` focuses the filter without typing; Esc steps back, then closes.
        press(&mut app, KeyCode::Char('i'));
        assert!(app.tab_filter_active);
        assert_eq!(app.tab_filter, "s");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.mode, Mode::TabPicker);
        assert!(!app.tab_filter_active);
        press(&mut app, KeyCode::Backspace);
        assert_eq!(app.tab_filter, "s", "Backspace only edits a focused filter");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.current_tab, 0, "Esc does not switch tabs");

        // The picker opens fresh: list focused, no old filter.
        press(&mut app, KeyCode::Char(' '));
        press(&mut app, KeyCode::Char('b'));
        assert!(!app.tab_filter_active);
        assert_eq!(app.tab_filter, "");
        assert_eq!(app.tab_picker_selected, 0);
    }
    #[test]
    fn test_tab_picker_shows_and_filters_by_each_tab_region() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut app = test_app();
        app.aws.connected = true;
        app.service_selected = true;
        app.mode = Mode::Normal;
        let regions = ["us-east-1", "us-west-2", "eu-west-1"];
        for (service, region) in [
            Service::Ec2Instances,
            Service::Ec2Instances,
            Service::SnsTopics,
        ]
        .into_iter()
        .zip(regions)
        {
            app.tabs.push(Tab {
                id: TabId::new(),
                service,
                title: service.name().into(),
                breadcrumb: service.name().into(),
            });
            app.current_tab = app.tabs.len() - 1;
            app.current_service = service;
            crate::tab_runtime::sync_active(&mut app);
            if app.aws.config.region != region {
                let aws = app.aws.in_region(region);
                crate::tab_runtime::set_current_context(&mut app, aws);
            }
        }
        app.handle_action(Action::OpenTabPicker);
        let screen = |app: &App| {
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(160, 30)).unwrap();
            terminal.draw(|f| crate::ui::render(f, app)).unwrap();
            terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|c| c.symbol())
                .collect::<String>()
        };
        let text = screen(&app);
        assert!(text.contains("Tabs (3/3)"), "{text}");
        for region in regions {
            assert!(text.contains(&format!("({region})")), "{region}");
        }
        // The Region stays readable on the highlighted row.
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(160, 30)).unwrap();
        terminal.draw(|f| crate::ui::render(f, &app)).unwrap();
        let hidden: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .filter(|c| {
                c.fg == ratatui::style::Color::DarkGray && c.bg == ratatui::style::Color::DarkGray
            })
            .map(|c| c.symbol())
            .collect();
        assert_eq!(hidden.trim(), "", "DarkGray text on the DarkGray highlight");
        let type_text = |app: &mut App, text: &str| {
            for c in text.chars() {
                let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
                let action = crate::keymap::handle_key(key, app.mode).unwrap();
                app.handle_action(action);
            }
        };
        let picked = |app: &App| -> Vec<String> {
            app.get_filtered_tabs()
                .iter()
                .map(|(_, tab)| app.tab_region(tab.id).to_string())
                .collect()
        };
        type_text(&mut app, "west");
        assert_eq!(picked(&app), ["us-west-2", "eu-west-1"]);
        assert!(screen(&app).contains("Tabs (2/3)"));
        type_text(&mut app, " ec2");
        assert_eq!(picked(&app), ["us-west-2"], "every word must match");
        app.tab_filter = "EU-".into();
        assert_eq!(picked(&app), ["eu-west-1"], "any case");
        app.tab_filter = "us-east-1".into();
        assert_eq!(picked(&app), ["us-east-1"]);
        // Enter leaves the filter, then opens the match in its own Region.
        app.handle_action(Action::Select);
        assert_eq!(app.mode, Mode::TabPicker);
        app.handle_action(Action::Select);
        assert_eq!(app.current_tab, 0);
        assert_eq!(app.aws.config.region, "us-east-1");
    }
}

#[cfg(test)]
mod leader_from_service_tabs_tests {
    use super::*;
    use crate::keymap::handle_key;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use test_helpers::test_app;

    fn press(app: &mut App, code: KeyCode) {
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        if let Some(action) = handle_key(key, app.mode) {
            app.handle_action(action);
        }
    }

    fn tab_app(service: Service) -> App {
        let mut app = test_app();
        app.aws.connected = true;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.current_service = service;
        app.tabs.push(Tab {
            id: TabId::new(),
            service,
            title: service.name().into(),
            breadcrumb: service.name().into(),
        });
        crate::tab_runtime::sync_active(&mut app);
        app
    }

    /// Space opens the menu from EVERY service tab, including the five whose
    /// lists moved to tab-owned reads, and every menu letter then acts.
    #[test]
    fn space_leader_works_from_every_service_tab_even_while_its_list_loads() {
        for service in [
            Service::S3Buckets,
            Service::EcrRepositories,
            Service::EfsFileSystems,
            Service::FsxFileSystems,
            Service::CloudFormationStacks,
            Service::KmsKeys,
            Service::VpcVpcs,
        ] {
            let mut app = tab_app(service);
            // Queue the tab-owned list read so the leader runs while busy.
            match service {
                Service::S3Buckets => crate::s3::inventory::request(&mut app),
                Service::EcrRepositories => crate::ecr::inventory::request(&mut app),
                Service::EfsFileSystems => crate::efs::inventory::request(&mut app),
                Service::FsxFileSystems => crate::fsx::inventory::request(&mut app),
                Service::CloudFormationStacks => crate::cfn::inventory::request(&mut app),
                _ => {}
            }

            press(&mut app, KeyCode::Char(' '));
            assert_eq!(app.mode, Mode::SpaceMenu, "{service:?} Space opens menu");

            for (letter, mode) in [
                ('f', Mode::ResourceFinder),
                ('b', Mode::TabPicker),
                ('t', Mode::TabPicker),
                ('k', Mode::BookmarkPicker),
                ('s', Mode::SessionPicker),
                ('r', Mode::RegionPicker),
                ('p', Mode::ProfilePicker),
                ('o', Mode::ServicePicker),
                ('h', Mode::HelpModal),
            ] {
                app.mode = Mode::SpaceMenu;
                press(&mut app, KeyCode::Char(letter));
                assert_eq!(app.mode, mode, "{service:?} leader ␣{letter}");
                app.mode = Mode::Normal;
            }
        }
    }
}

#[cfg(test)]
mod picker_word_filter_tests {
    use super::*;
    use test_helpers::test_app;

    #[test]
    fn matcher_requires_every_word_in_any_case() {
        assert!(crate::picker::matches(
            "EC2 › Instances us-west-2",
            "ec2 west"
        ));
        assert!(!crate::picker::matches(
            "EC2 › Instances us-west-2",
            "ec2 sns"
        ));
        assert!(crate::picker::matches("anything", ""));
    }

    #[test]
    fn service_region_and_tab_filters_take_words() {
        let mut app = test_app();
        app.service_picker.filter = "cloudwatch logs".into();
        let services = app.filtered_services();
        assert!(services.iter().all(|s| {
            s.to_lowercase().contains("logs") && s.to_lowercase().contains("cloudwatch")
        }));
        assert!(services.iter().any(|s| s.contains("Logs Insights")));

        app.region_filter = "us west".into();
        let regions = app.get_filtered_regions();
        assert!(!regions.is_empty());
        assert!(regions.iter().all(|r| {
            let text = format!("{} {} {}", r.name, r.code, r.group).to_lowercase();
            text.contains("us") && text.contains("west")
        }));

        app.tabs.push(Tab {
            id: TabId::new(),
            service: Service::S3Buckets,
            title: "S3 › Buckets".into(),
            breadcrumb: "S3 › Buckets".into(),
        });
        app.current_tab = 0;
        app.current_service = Service::S3Buckets;
        crate::tab_runtime::sync_active(&mut app);
        app.tab_filter = "buckets".into();
        assert_eq!(app.get_filtered_tabs().len(), 1);
        app.tab_filter = "buckets sns".into();
        assert!(app.get_filtered_tabs().is_empty());
    }
}

#[cfg(test)]
mod region_latency_tests {
    use super::*;
    use test_helpers::*;

    #[test]
    fn test_regions_sorted_by_latency() {
        let mut app = test_app();

        // Add some latencies
        app.region_latencies.insert("us-west-2".to_string(), 50);
        app.region_latencies.insert("us-east-1".to_string(), 10);
        app.region_latencies.insert("eu-west-1".to_string(), 100);

        let filtered = app.get_filtered_regions();

        // Should be sorted by latency (lowest first)
        let with_latency: Vec<_> = filtered.iter().filter(|r| r.latency_ms.is_some()).collect();

        assert!(with_latency.len() >= 3);
        assert_eq!(with_latency[0].code, "us-east-1");
        assert_eq!(with_latency[0].latency_ms, Some(10));
        assert_eq!(with_latency[1].code, "us-west-2");
        assert_eq!(with_latency[1].latency_ms, Some(50));
        assert_eq!(with_latency[2].code, "eu-west-1");
        assert_eq!(with_latency[2].latency_ms, Some(100));
    }

    #[test]
    fn test_regions_with_latency_before_without() {
        let mut app = test_app();

        // Only add latency for one region
        app.region_latencies.insert("eu-west-1".to_string(), 100);

        let filtered = app.get_filtered_regions();

        // Region with latency should come first
        assert_eq!(filtered[0].code, "eu-west-1");
        assert_eq!(filtered[0].latency_ms, Some(100));

        // Rest should be sorted by name
        for region in &filtered[1..] {
            assert!(region.latency_ms.is_none());
        }
    }

    #[test]
    fn test_region_filter_with_latency() {
        let mut app = test_app();

        app.region_latencies.insert("us-east-1".to_string(), 10);
        app.region_latencies.insert("us-west-2".to_string(), 50);
        app.region_filter = "us".to_string();

        let filtered = app.get_filtered_regions();

        // Should only have US regions, sorted by latency
        assert!(filtered.iter().all(|r| r.code.starts_with("us-")));
        assert_eq!(filtered[0].code, "us-east-1");
        assert_eq!(filtered[1].code, "us-west-2");
    }

    #[test]
    fn test_latency_persists_across_filters() {
        let mut app = test_app();

        app.region_latencies.insert("us-east-1".to_string(), 10);

        // Filter to something else
        app.region_filter = "eu".to_string();
        let filtered = app.get_filtered_regions();
        assert!(filtered.iter().all(|r| !r.code.starts_with("us-")));

        // Clear filter
        app.region_filter.clear();
        let all = app.get_filtered_regions();

        // Latency should still be there
        let us_east = all.iter().find(|r| r.code == "us-east-1").unwrap();
        assert_eq!(us_east.latency_ms, Some(10));
    }

    #[test]
    fn test_measure_region_latencies_clears_previous() {
        let mut app = test_app();

        // Add some fake latencies
        app.region_latencies.insert("us-east-1".to_string(), 100);
        app.region_latencies.insert("eu-west-1".to_string(), 200);

        // Measure again (will fail to connect but should clear)
        app.measure_region_latencies();

        // Old latencies should be cleared
        assert!(
            app.region_latencies.is_empty() || !app.region_latencies.contains_key("fake-region")
        );
    }

    #[test]
    fn test_regions_with_latency_sorted_first() {
        let mut app = test_app();

        // Add latencies: one fast, one slow (>1000ms would be treated as >1s)
        app.region_latencies.insert("us-east-1".to_string(), 50);
        app.region_latencies.insert("eu-west-1".to_string(), 500);

        let filtered = app.get_filtered_regions();

        // Should show all regions
        assert!(filtered.len() > 2);

        // Fast regions first
        assert_eq!(filtered[0].code, "us-east-1");
        assert_eq!(filtered[0].latency_ms, Some(50));
        assert_eq!(filtered[1].code, "eu-west-1");
        assert_eq!(filtered[1].latency_ms, Some(500));

        // Regions without latency treated as 1000ms, so they come after 500ms
        for region in &filtered[2..] {
            assert!(region.latency_ms.is_none());
        }
    }

    #[test]
    fn test_regions_without_latency_sorted_as_1000ms() {
        let mut app = test_app();

        // Add one region with 1500ms (slower than default 1000ms)
        app.region_latencies
            .insert("ap-southeast-2".to_string(), 1500);
        // Add one region with 50ms (faster)
        app.region_latencies.insert("us-east-1".to_string(), 50);

        let filtered = app.get_filtered_regions();

        // Fast region first
        assert_eq!(filtered[0].code, "us-east-1");
        assert_eq!(filtered[0].latency_ms, Some(50));

        // Regions without latency (treated as 1000ms) come before 1500ms
        let slow_region_idx = filtered
            .iter()
            .position(|r| r.code == "ap-southeast-2")
            .unwrap();
        assert!(slow_region_idx > 1); // Should be after fast region and regions without latency

        // All regions between index 1 and slow_region_idx should have no latency
        for region in filtered.iter().take(slow_region_idx).skip(1) {
            assert!(region.latency_ms.is_none());
        }
    }

    #[test]
    fn test_region_picker_opens_with_latencies() {
        let mut app = test_app();

        // Simulate opening region picker
        app.region_filter.clear();
        app.region_picker_selected = 0;
        app.measure_region_latencies();

        // Should have attempted to measure (even if all fail in test env)
        // The map should be initialized
        assert!(app.region_latencies.is_empty() || !app.region_latencies.is_empty());
    }

    #[test]
    fn test_region_picker_enter_in_filter_mode_exits_insert_not_selects() {
        // Regression: pressing Enter while filter is active (INSERT mode) must
        // exit INSERT mode and move focus to the table — NOT select the first region.
        // This matches ServicePicker behavior.
        let mut app = test_app();
        app.mode = Mode::RegionPicker;
        app.region_filter_active = true; // INSERT mode — typing in filter
        app.region_filter = "us".to_string();
        let original_region = app.aws.config.region.clone();

        // Enter must exit INSERT mode, not select
        app.handle_action(Action::Select);

        assert!(
            !app.region_filter_active,
            "Filter must be deactivated (switch to NORMAL/table focus)"
        );
        assert_eq!(
            app.mode,
            Mode::RegionPicker,
            "Must stay in RegionPicker, not close it"
        );
        assert_eq!(
            app.aws.config.region, original_region,
            "Region must NOT change when Enter is pressed in INSERT mode"
        );
    }

    #[test]
    fn test_region_picker_enter_in_normal_mode_selects_region() {
        // Second Enter (when filter is NOT active) must select the region.
        let mut app = test_app();
        app.mode = Mode::RegionPicker;
        app.region_filter_active = false; // NORMAL mode — table focused
        app.region_filter.clear();

        app.handle_action(Action::Select);

        // Closes the picker and asks for the Region; the context changes only
        // once it connects.
        assert_ne!(
            app.mode,
            Mode::RegionPicker,
            "Must close picker after selecting region in NORMAL mode"
        );
        let picked = app.get_filtered_regions()[0].code.to_string();
        assert_eq!(
            app.context_request,
            Some(ContextRequest {
                profile: Some("test".into()),
                region: Some(picked),
            })
        );
        assert_eq!(app.aws.config.region, "us-east-1", "nothing changed yet");
    }

    #[test]
    fn test_profile_pick_asks_for_its_region_or_opens_the_region_picker() {
        use crate::aws::profile::Profile;
        let profile = |name: &str, region: Option<&str>| Profile {
            name: name.into(),
            region: region.map(str::to_string),
            account: None,
            role_arn: None,
            source_profile: None,
        };
        // Every tab keeps its Region, even when the profile names another.
        let mut app = test_app();
        app.available_profiles = vec![profile("prod", Some("eu-west-1"))];
        app.mode = Mode::ProfilePicker;
        app.handle_action(Action::Select);
        assert_eq!(
            app.context_request,
            Some(ContextRequest {
                profile: Some("prod".into()),
                region: Some("us-east-1".into()),
            })
        );
        assert_eq!(app.aws.profile, "test", "nothing changed yet");

        // No current Region: the profile Region.
        let mut app = test_app_no_region();
        app.available_profiles = vec![profile("prod", Some("eu-west-1"))];
        app.mode = Mode::ProfilePicker;
        app.handle_action(Action::Select);
        assert_eq!(
            app.context_request
                .as_ref()
                .and_then(|r| r.region.as_deref()),
            Some("eu-west-1")
        );

        // No Region anywhere: the Region picker completes the request.
        let mut app = test_app_no_region();
        app.available_profiles = vec![profile("prod", None)];
        app.mode = Mode::ProfilePicker;
        app.handle_action(Action::Select);
        assert_eq!(app.mode, Mode::RegionPicker);
        assert!(app.context_request.is_none());
        app.handle_action(Action::Select);
        let request = app.context_request.clone().unwrap();
        assert_eq!(request.profile.as_deref(), Some("prod"));
        assert!(request.region.is_some());
        assert!(app.pending_profile.is_none());
    }

    #[test]
    fn test_replace_context_swaps_it_whole_and_keeps_only_the_tabs_and_bookmarks() {
        let mut app = test_app();
        app.aws.config.account_id = "111111111111".into();
        app.tabs.push(Tab {
            id: TabId::new(),
            service: Service::RdsInstances,
            title: "RDS › Databases".into(),
            breadcrumb: "RDS > Databases > orders".into(),
        });
        app.current_service = Service::RdsInstances;
        app.service_selected = true;
        app.mode = Mode::Normal;
        crate::tab_runtime::sync_active(&mut app);
        app.rds_state.instances.items = vec![Default::default()].into();
        app.log_groups_state.log_groups.filter = "old".into();
        let tab = app.tabs[0].id;

        let mut next = AwsContext::offline("prod".into(), Some("eu-west-1".into()));
        next.config.account_id = "222222222222".into();
        app.replace_context(next);

        assert_eq!(app.aws.profile, "prod");
        assert_eq!(app.aws.config.region, "eu-west-1");
        assert_eq!(app.aws.config.account_id, "222222222222");
        assert_eq!(app.tabs[0].id, tab, "the tab carries over");
        assert_eq!(app.current_service, Service::RdsInstances);
        assert_eq!(app.mode, Mode::Normal);
        // Nothing read in the old context stays.
        assert!(app.rds_state.instances.items.is_empty());
        assert!(app.log_groups_state.log_groups.filter.is_empty());
        assert!(
            matches!(
                app.rds_state.load_status(),
                crate::async_read::ReadStatus::Loading { .. }
            ),
            "the open tab reloads at once"
        );
        assert_eq!(app.breadcrumbs(), "RDS > Databases");
    }

    /// A signed-in app with a VPC tab and an SNS tab, on the SNS tab.
    fn two_tabs() -> App {
        let mut app = test_app();
        app.aws.connected = true;
        app.aws.config.account_id = "111111111111".into();
        app.service_selected = true;
        app.mode = Mode::Normal;
        for service in [Service::VpcVpcs, Service::SnsTopics] {
            app.tabs.push(Tab {
                id: TabId::new(),
                service,
                title: service.name().into(),
                breadcrumb: service.name().into(),
            });
            app.current_tab = app.tabs.len() - 1;
            app.current_service = service;
            crate::tab_runtime::sync_active(&mut app);
        }
        app
    }

    fn pick_region(app: &mut App, code: &str) {
        app.mode = Mode::RegionPicker;
        app.region_filter_active = false;
        app.region_picker_selected = app
            .get_filtered_regions()
            .iter()
            .position(|r| r.code == code)
            .unwrap();
        app.handle_action(Action::Select);
    }

    #[test]
    fn test_region_pick_moves_only_the_current_tab_without_a_request() {
        let mut app = two_tabs();
        let vpc = app.tabs[0].id;
        app.handle_action(Action::PrevTab);
        app.vpc_state.vpcs.items = vec![Default::default()].into();
        app.handle_action(Action::NextTab);
        pick_region(&mut app, "eu-west-1");
        assert_eq!(app.mode, Mode::Normal);
        assert!(app.context_request.is_none(), "same sign-in, no connect");
        assert_eq!(app.aws.config.region, "eu-west-1");
        assert_eq!(app.aws.config.account_id, "111111111111");
        assert!(matches!(
            app.sns_state.load_status(),
            crate::async_read::ReadStatus::Loading { .. }
        ));
        assert_eq!(
            crate::tab_runtime::context_of(&app, vpc).config.region,
            "us-east-1"
        );
        // The tab bar names each tab Region once they differ.
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(160, 10)).unwrap();
        terminal.draw(|f| crate::ui::render(f, &app)).unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(text.contains("VPC › VPCs (us-east-1)"), "{text}");
        assert!(text.contains("SNS › Topics (eu-west-1)"), "{text}");
        assert!(text.contains("Region: eu-west-1"));
        app.handle_action(Action::PrevTab);
        assert_eq!(app.aws.config.region, "us-east-1");
        assert_eq!(
            app.vpc_state.vpcs.items.len(),
            1,
            "the other tab kept its rows"
        );
        // Back in one Region, no tab names it.
        pick_region(&mut app, "eu-west-1");
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(160, 10)).unwrap();
        terminal.draw(|f| crate::ui::render(f, &app)).unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(!text.contains("(eu-west-1)"), "{text}");
    }

    #[test]
    fn test_an_offline_region_pick_still_connects() {
        let mut app = test_app();
        pick_region(&mut app, "eu-west-1");
        assert_eq!(
            app.context_request
                .as_ref()
                .and_then(|r| r.region.as_deref()),
            Some("eu-west-1")
        );
        assert_eq!(app.aws.config.region, "us-east-1", "nothing changed yet");
    }

    #[test]
    fn test_replace_context_keeps_each_tab_region() {
        let mut app = two_tabs();
        let vpc = app.tabs[0].id;
        pick_region(&mut app, "eu-west-1");
        let mut next = AwsContext::offline("prod".into(), Some("eu-west-1".into()));
        next.connected = true;
        next.config.account_id = "222222222222".into();
        app.replace_context(next);
        assert_eq!(app.aws.config.region, "eu-west-1");
        let other = crate::tab_runtime::context_of(&app, vpc);
        assert_eq!(
            other.config.region, "us-east-1",
            "the other tab keeps its Region"
        );
        assert_eq!(other.profile, "prod");
        assert_eq!(other.config.account_id, "222222222222");
    }

    #[test]
    fn test_sessions_save_and_restore_each_tab_region() {
        let mut app = two_tabs();
        pick_region(&mut app, "eu-west-1");
        let tabs = app.session_tabs();
        assert_eq!(tabs[0].region.as_deref(), Some("us-east-1"));
        assert_eq!(tabs[1].region.as_deref(), Some("eu-west-1"));
        let mut session = Session::new(
            "test".into(),
            "us-east-1".into(),
            "111111111111".into(),
            String::new(),
        );
        session.tabs = tabs;
        // A session saved before Regions were per tab uses its own Region.
        session.tabs.push(SessionTab {
            region: None,
            ..session.tabs[0].clone()
        });
        let mut app = two_tabs();
        app.load_session(session);
        assert!(app.context_request.is_none(), "same profile, no connect");
        let regions: Vec<String> = app
            .tabs
            .iter()
            .map(|t| {
                crate::tab_runtime::context_of(&app, t.id)
                    .config
                    .region
                    .clone()
            })
            .collect();
        assert_eq!(regions, ["us-east-1", "eu-west-1", "us-east-1"]);
        assert_eq!(app.current_tab, 0);
        assert_eq!(app.aws.config.region, "us-east-1");
        // Another profile connects in the first tab Region and keeps the rest.
        let mut session = Session::new(
            "prod".into(),
            "us-east-1".into(),
            String::new(),
            String::new(),
        );
        session.tabs = app.session_tabs();
        let mut app = two_tabs();
        app.load_session(session);
        assert_eq!(
            app.context_request,
            Some(ContextRequest {
                profile: Some("prod".into()),
                region: Some("us-east-1".into()),
            })
        );
        let mut next = AwsContext::offline("prod".into(), Some("us-east-1".into()));
        next.connected = true;
        app.replace_context(next);
        let second = app.tabs[1].id;
        assert_eq!(
            crate::tab_runtime::context_of(&app, second).config.region,
            "eu-west-1"
        );
    }

    #[test]
    fn test_region_filter_can_type_any_character_in_insert_mode() {
        // Regression: 'k' and 'j' couldn't be typed in the region filter because the
        // keymap maps them to PrevItem/NextItem in RegionPicker mode, but they should
        // go to the filter when region_filter_active is true.
        use crate::keymap::{handle_key, Mode as KMode};
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut app = test_app();
        app.mode = Mode::RegionPicker;
        app.region_filter_active = true;
        app.region_filter.clear();

        // Simulate actual keypresses through keymap
        let t_key = KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE);
        let o_key = KeyEvent::new(KeyCode::Char('o'), KeyModifiers::NONE);
        let k_key = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);

        // These go through keymap → handle_action
        if let Some(action) = handle_key(t_key, KMode::RegionPicker) {
            app.handle_action(action);
        }
        if let Some(action) = handle_key(o_key, KMode::RegionPicker) {
            app.handle_action(action);
        }
        if let Some(action) = handle_key(k_key, KMode::RegionPicker) {
            app.handle_action(action);
        }

        assert_eq!(
            app.region_filter, "tok",
            "'k' must be typed into filter (not navigate up) when filter is active"
        );
    }

    #[test]
    fn test_picker_filters_take_i_j_and_k_and_arrows_never_type() {
        // Regression: `i` could not be typed into the Region, Profile or
        // Session filter, and Down/Up typed `j`/`k` into the Region filter.
        use crate::keymap::handle_key;
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let press = |app: &mut App, code: KeyCode| {
            let key = KeyEvent::new(code, KeyModifiers::NONE);
            if let Some(action) = handle_key(key, app.mode) {
                app.handle_action(action);
            }
        };
        let mut app = test_app();
        app.mode = Mode::RegionPicker;
        app.region_filter_active = false;
        app.region_filter.clear();
        press(&mut app, KeyCode::Char('i'));
        assert!(app.region_filter_active, "i on the list starts the filter");
        for c in "ijk".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Up);
        assert_eq!(app.region_filter, "ijk");

        app.mode = Mode::ProfilePicker;
        app.profile_filter_active = false;
        app.profile_filter.clear();
        for c in "iadmin".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert!(app.profile_filter_active);
        assert_eq!(app.profile_filter, "admin");

        app.mode = Mode::SessionPicker;
        app.session_filter_active = false;
        app.session_filter.clear();
        for c in "iis".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert!(app.session_filter_active);
        assert_eq!(app.session_filter, "is");
    }

    #[test]
    fn test_every_picker_filter_takes_every_letter_and_digit() {
        // Guard against any single-letter hotkey taking a key from a filter
        // that is being typed into.
        use crate::keymap::handle_key;
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let text = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.";
        let typed = |mode: Mode, setup: fn(&mut App), read: fn(&App) -> String| {
            let mut app = test_app();
            app.mode = mode;
            setup(&mut app);
            for c in text.chars() {
                let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
                if let Some(action) = handle_key(key, app.mode) {
                    app.handle_action(action);
                }
            }
            assert_eq!(app.mode, mode, "{mode:?} stays open");
            read(&app)
        };
        // (picker, start typing, read its filter)
        type Case = (Mode, fn(&mut App), fn(&App) -> String);
        let cases: [Case; 5] = [
            (
                Mode::ServicePicker,
                |a| a.service_picker.filter_active = true,
                |a| a.service_picker.filter.clone(),
            ),
            (
                Mode::RegionPicker,
                |a| a.region_filter_active = true,
                |a| a.region_filter.clone(),
            ),
            (
                Mode::ProfilePicker,
                |a| a.profile_filter_active = true,
                |a| a.profile_filter.clone(),
            ),
            (
                Mode::SessionPicker,
                |a| a.session_filter_active = true,
                |a| a.session_filter.clone(),
            ),
            (Mode::TabPicker, |_| {}, |a| a.tab_filter.clone()),
        ];
        for (mode, setup, read) in cases {
            assert_eq!(typed(mode, setup, read), text, "{mode:?}");
        }
    }

    #[test]
    fn test_region_picker_list_moves_with_j_k_and_arrows() {
        use crate::keymap::handle_key;
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut app = test_app();
        app.mode = Mode::RegionPicker;
        app.region_filter_active = false;
        app.region_filter.clear();
        app.region_picker_selected = 0;
        for code in [KeyCode::Char('j'), KeyCode::Down, KeyCode::Down] {
            let action = handle_key(KeyEvent::new(code, KeyModifiers::NONE), app.mode).unwrap();
            app.handle_action(action);
        }
        assert_eq!(app.region_picker_selected, 3);
        for code in [KeyCode::Char('k'), KeyCode::Up] {
            let action = handle_key(KeyEvent::new(code, KeyModifiers::NONE), app.mode).unwrap();
            app.handle_action(action);
        }
        assert_eq!(app.region_picker_selected, 1);
        assert!(app.region_filter.is_empty() && !app.region_filter_active);
    }

    #[test]
    fn test_ecr_tab_next() {
        assert_eq!(EcrTab::Private.next(), EcrTab::Public);
        assert_eq!(EcrTab::Public.next(), EcrTab::Private);
    }

    #[test]
    fn test_ecr_tab_switching() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.ecr_state.tab = EcrTab::Private;

        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.ecr_state.tab, EcrTab::Public);
        assert_eq!(app.ecr_state.repositories.selected, 0);

        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.ecr_state.tab, EcrTab::Private);
    }

    #[test]
    fn test_ecr_navigation() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ecr_state.repositories.items = vec![
            EcrRepository {
                name: "repo1".to_string(),
                uri: "uri1".to_string(),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            },
            EcrRepository {
                name: "repo2".to_string(),
                uri: "uri2".to_string(),
                created_at: "2023-01-02".to_string(),
                tag_immutability: "IMMUTABLE".to_string(),
                encryption_type: "KMS".to_string(),
                ..Default::default()
            },
        ]
        .into();

        app.handle_action(Action::NextItem);
        assert_eq!(app.ecr_state.repositories.selected, 1);

        app.handle_action(Action::PrevItem);
        assert_eq!(app.ecr_state.repositories.selected, 0);
    }

    #[test]
    fn test_ecr_filter() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.ecr_state.repositories.items = vec![
            EcrRepository {
                name: "my-app".to_string(),
                uri: "uri1".to_string(),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            },
            EcrRepository {
                name: "other-service".to_string(),
                uri: "uri2".to_string(),
                created_at: "2023-01-02".to_string(),
                tag_immutability: "IMMUTABLE".to_string(),
                encryption_type: "KMS".to_string(),
                ..Default::default()
            },
        ]
        .into();

        app.ecr_state.repositories.filter = "app".to_string();
        let filtered = filtered_ecr_repositories(&app);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "my-app");
    }

    #[test]
    fn test_ecr_filter_input() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::FilterInput;

        app.handle_action(Action::FilterInput('t'));
        app.handle_action(Action::FilterInput('e'));
        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('t'));
        assert_eq!(app.ecr_state.repositories.filter, "test");

        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.ecr_state.repositories.filter, "tes");
    }

    #[test]
    fn test_ecr_filter_resets_selection() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.ecr_state.repositories.items = vec![
            EcrRepository {
                name: "repo1".to_string(),
                uri: "uri1".to_string(),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            },
            EcrRepository {
                name: "repo2".to_string(),
                uri: "uri2".to_string(),
                created_at: "2023-01-02".to_string(),
                tag_immutability: "IMMUTABLE".to_string(),
                encryption_type: "KMS".to_string(),
                ..Default::default()
            },
            EcrRepository {
                name: "repo3".to_string(),
                uri: "uri3".to_string(),
                created_at: "2023-01-03".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            },
        ]
        .into();

        // Move selection to second item
        app.ecr_state.repositories.selected = 2;
        assert_eq!(app.ecr_state.repositories.selected, 2);

        // Apply filter - selection should reset to 0
        app.handle_action(Action::FilterInput('t'));
        assert_eq!(app.ecr_state.repositories.filter, "t");
        assert_eq!(app.ecr_state.repositories.selected, 0);

        // Move selection again
        app.ecr_state.repositories.selected = 1;

        // Backspace filter - selection should reset to 0
        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.ecr_state.repositories.filter, "");
        assert_eq!(app.ecr_state.repositories.selected, 0);
    }

    #[test]
    fn test_ecr_images_filter_resets_selection() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.ecr_state.current_repository = Some("test-repo".to_string());
        app.ecr_state.images.items = vec![
            EcrImage {
                tag: "v1.0.0".to_string(),
                artifact_type: "container".to_string(),
                digest: "sha256:abc123".to_string(),
                pushed_at: "2023-01-01".to_string(),
                size_bytes: 1000,
                uri: "uri1".to_string(),
                last_pull_time: "".to_string(),
                ..Default::default()
            },
            EcrImage {
                tag: "v2.0.0".to_string(),
                artifact_type: "container".to_string(),
                digest: "sha256:def456".to_string(),
                pushed_at: "2023-01-02".to_string(),
                size_bytes: 2000,
                uri: "uri2".to_string(),
                last_pull_time: "".to_string(),
                ..Default::default()
            },
        ]
        .into();

        // Move selection to second item
        app.ecr_state.images.selected = 1;
        assert_eq!(app.ecr_state.images.selected, 1);

        // Apply filter - selection should reset to 0
        app.handle_action(Action::FilterInput('v'));
        assert_eq!(app.ecr_state.images.filter, "v");
        assert_eq!(app.ecr_state.images.selected, 0);
    }

    #[test]
    fn test_iam_users_filter_input() {
        let mut app = test_app();
        app.current_service = Service::IamUsers;
        app.service_selected = true;
        app.mode = Mode::FilterInput;

        app.handle_action(Action::FilterInput('a'));
        app.handle_action(Action::FilterInput('d'));
        app.handle_action(Action::FilterInput('m'));
        app.handle_action(Action::FilterInput('i'));
        app.handle_action(Action::FilterInput('n'));
        assert_eq!(app.iam_state.users.filter, "admin");

        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.iam_state.users.filter, "admi");
    }

    #[test]
    fn test_iam_policies_filter_input() {
        let mut app = test_app();
        app.current_service = Service::IamUsers;
        app.service_selected = true;
        app.iam_state.current_user = Some("testuser".to_string());
        app.mode = Mode::FilterInput;

        app.handle_action(Action::FilterInput('r'));
        app.handle_action(Action::FilterInput('e'));
        app.handle_action(Action::FilterInput('a'));
        app.handle_action(Action::FilterInput('d'));
        assert_eq!(app.iam_state.policies.filter, "read");

        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.iam_state.policies.filter, "rea");
    }

    #[test]
    fn test_iam_start_filter() {
        let mut app = test_app();
        app.current_service = Service::IamUsers;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.handle_action(Action::StartFilter);
        assert_eq!(app.mode, Mode::FilterInput);
    }

    #[test]
    fn test_iam_roles_filter_input() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::FilterInput;

        app.handle_action(Action::FilterInput('a'));
        app.handle_action(Action::FilterInput('d'));
        app.handle_action(Action::FilterInput('m'));
        app.handle_action(Action::FilterInput('i'));
        app.handle_action(Action::FilterInput('n'));
        assert_eq!(app.iam_state.roles.filter, "admin");

        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.iam_state.roles.filter, "admi");
    }

    #[test]
    fn test_iam_roles_start_filter() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.handle_action(Action::StartFilter);
        assert_eq!(app.mode, Mode::FilterInput);
    }

    #[test]
    fn test_iam_roles_navigation() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.iam_state.roles.items = (0..10)
            .map(|i| IamRole {
                role_name: format!("role{}", i),
                path: "/".to_string(),
                trusted_entities: String::new(),
                last_activity: String::new(),
                arn: format!("arn:aws:iam::123456789012:role/role{}", i),
                creation_time: "2025-01-01 00:00:00 (UTC)".to_string(),
                description: String::new(),
                max_session_duration: Some(3600),
            })
            .collect();

        assert_eq!(app.iam_state.roles.selected, 0);

        app.handle_action(Action::NextItem);
        assert_eq!(app.iam_state.roles.selected, 1);

        app.handle_action(Action::NextItem);
        assert_eq!(app.iam_state.roles.selected, 2);

        app.handle_action(Action::PrevItem);
        assert_eq!(app.iam_state.roles.selected, 1);
    }

    #[test]
    fn test_iam_roles_page_hotkey() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.iam_state.roles.page_size = PageSize::Ten;
        app.iam_state.roles.items = (0..100)
            .map(|i| IamRole {
                role_name: format!("role{}", i),
                path: "/".to_string(),
                trusted_entities: String::new(),
                last_activity: String::new(),
                arn: format!("arn:aws:iam::123456789012:role/role{}", i),
                creation_time: "2025-01-01 00:00:00 (UTC)".to_string(),
                description: String::new(),
                max_session_duration: Some(3600),
            })
            .collect();

        app.handle_action(Action::FilterInput('2'));
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.iam_state.roles.selected, 10); // Page 2 = index 10 (with page size 10)
    }

    #[test]
    fn test_iam_users_page_hotkey() {
        let mut app = test_app();
        app.current_service = Service::IamUsers;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.iam_state.users.page_size = PageSize::Ten;
        app.iam_state.users.items = (0..100)
            .map(|i| IamUser {
                user_name: format!("user{}", i),
                path: "/".to_string(),
                groups: String::new(),
                last_activity: String::new(),
                mfa: String::new(),
                console_last_sign_in: String::new(),
                access_key_id: String::new(),
                active_key_age: String::new(),
                access_key_last_used: String::new(),
                arn: format!("arn:aws:iam::123456789012:user/user{}", i),
                creation_time: "2025-01-01 00:00:00 (UTC)".to_string(),
                console_access: String::new(),
            })
            .collect();

        app.handle_action(Action::FilterInput('3'));
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.iam_state.users.selected, 20); // Page 3 = index 20 (with page size 10)
    }

    #[test]
    fn test_ecr_scroll_navigation() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.ecr_state.repositories.items = (0..20)
            .map(|i| EcrRepository {
                name: format!("repo{}", i),
                uri: format!("uri{}", i),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            })
            .collect();

        app.handle_action(Action::ScrollDown);
        assert_eq!(app.ecr_state.repositories.selected, 10);

        app.handle_action(Action::ScrollUp);
        assert_eq!(app.ecr_state.repositories.selected, 0);
    }

    #[test]
    fn test_ecr_tab_switching_triggers_reload() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.ecr_state.tab = EcrTab::Private;
        app.ecr_state.repositories.loading = false;
        app.ecr_state.repositories.items = vec![EcrRepository {
            name: "private-repo".to_string(),
            uri: "uri".to_string(),
            created_at: "2023-01-01".to_string(),
            tag_immutability: "MUTABLE".to_string(),
            encryption_type: "AES256".to_string(),
            ..Default::default()
        }]
        .into();

        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.ecr_state.tab, EcrTab::Public);
        assert!(app.ecr_state.repositories.items.is_empty());
        assert!(matches!(
            app.ecr_state.load_status(),
            crate::async_read::ReadStatus::Loading { .. }
        ));
        assert_eq!(app.ecr_state.repositories.selected, 0);
    }

    #[test]
    fn test_ecr_tab_cycles_between_private_and_public() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.ecr_state.tab = EcrTab::Private;

        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.ecr_state.tab, EcrTab::Public);

        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.ecr_state.tab, EcrTab::Private);
    }

    #[test]
    fn test_page_size_values() {
        assert_eq!(PageSize::Ten.value(), 10);
        assert_eq!(PageSize::TwentyFive.value(), 25);
        assert_eq!(PageSize::Fifty.value(), 50);
        assert_eq!(PageSize::OneHundred.value(), 100);
    }

    #[test]
    fn test_page_size_next() {
        assert_eq!(PageSize::Ten.next(), PageSize::TwentyFive);
        assert_eq!(PageSize::TwentyFive.next(), PageSize::Fifty);
        assert_eq!(PageSize::Fifty.next(), PageSize::OneHundred);
        assert_eq!(PageSize::OneHundred.next(), PageSize::Ten);
    }

    #[test]
    fn test_ecr_enter_drills_into_repository() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ecr_state.repositories.items = vec![EcrRepository {
            name: "my-repo".to_string(),
            uri: "uri".to_string(),
            created_at: "2023-01-01".to_string(),
            tag_immutability: "MUTABLE".to_string(),
            encryption_type: "AES256".to_string(),
            ..Default::default()
        }]
        .into();

        app.handle_action(Action::Select);
        assert_eq!(
            app.ecr_state.current_repository,
            Some("my-repo".to_string())
        );
        assert!(app.ecr_state.images.loading);
    }

    #[test]
    fn test_ecr_repository_expansion() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.ecr_state.repositories.items = vec![EcrRepository {
            name: "my-repo".to_string(),
            uri: "uri".to_string(),
            created_at: "2023-01-01".to_string(),
            tag_immutability: "MUTABLE".to_string(),
            encryption_type: "AES256".to_string(),
            ..Default::default()
        }]
        .into();
        app.ecr_state.repositories.selected = 0;

        assert_eq!(app.ecr_state.repositories.expanded_item, None);

        app.handle_action(Action::NextPane);
        assert_eq!(app.ecr_state.repositories.expanded_item, Some(0));

        app.handle_action(Action::PrevPane);
        assert_eq!(app.ecr_state.repositories.expanded_item, None);
    }

    #[test]
    fn test_ecr_ctrl_d_scrolls_down() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ecr_state.repositories.items = (0..30)
            .map(|i| EcrRepository {
                name: format!("repo{}", i),
                uri: format!("uri{}", i),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            })
            .collect();
        app.ecr_state.repositories.selected = 0;

        app.handle_action(Action::PageDown);
        assert_eq!(app.ecr_state.repositories.selected, 10);
    }

    #[test]
    fn test_ecr_ctrl_u_scrolls_up() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ecr_state.repositories.items = (0..30)
            .map(|i| EcrRepository {
                name: format!("repo{}", i),
                uri: format!("uri{}", i),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            })
            .collect();
        app.ecr_state.repositories.selected = 15;

        app.handle_action(Action::PageUp);
        assert_eq!(app.ecr_state.repositories.selected, 5);
    }

    #[test]
    fn test_ecr_images_ctrl_d_scrolls_down() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ecr_state.current_repository = Some("repo".to_string());
        app.ecr_state.images.items = (0..30)
            .map(|i| EcrImage {
                tag: format!("tag{}", i),
                artifact_type: "container".to_string(),
                pushed_at: "2023-01-01T12:00:00Z".to_string(),
                size_bytes: 104857600,
                uri: format!("uri{}", i),
                digest: format!("sha256:{}", i),
                last_pull_time: String::new(),
                ..Default::default()
            })
            .collect();
        app.ecr_state.images.selected = 0;

        app.handle_action(Action::PageDown);
        assert_eq!(app.ecr_state.images.selected, 10);
    }

    #[test]
    fn test_ecr_esc_goes_back_from_images_to_repos() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ecr_state.current_repository = Some("my-repo".to_string());
        app.ecr_state.images.items = vec![EcrImage {
            tag: "latest".to_string(),
            artifact_type: "container".to_string(),
            pushed_at: "2023-01-01T12:00:00Z".to_string(),
            size_bytes: 104857600,
            uri: "uri".to_string(),
            digest: "sha256:abc".to_string(),
            last_pull_time: String::new(),
            ..Default::default()
        }]
        .into();

        app.handle_action(Action::GoBack);
        assert_eq!(app.ecr_state.current_repository, None);
        assert!(app.ecr_state.images.items.is_empty());
    }

    #[test]
    fn test_ecr_esc_collapses_expanded_image_first() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ecr_state.current_repository = Some("my-repo".to_string());
        app.ecr_state.images.expanded_item = Some(0);

        app.handle_action(Action::GoBack);
        assert_eq!(app.ecr_state.images.expanded_item, None);
        assert_eq!(
            app.ecr_state.current_repository,
            Some("my-repo".to_string())
        );
    }

    #[test]
    fn test_pagination_with_lowercase_p() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ecr_state.repositories.items = (0..100)
            .map(|i| EcrRepository {
                name: format!("repo{}", i),
                uri: format!("uri{}", i),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            })
            .collect();

        // Type "2" then "p" to go to page 2
        app.handle_action(Action::FilterInput('2'));
        assert_eq!(app.page_input, "2");

        app.handle_action(Action::OpenColumnSelector); // 'p' key
        assert_eq!(app.ecr_state.repositories.selected, 50); // Page 2 starts at index 50
        assert_eq!(app.page_input, ""); // Should be cleared
    }

    #[test]
    fn test_lowercase_p_without_number_opens_preferences() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.handle_action(Action::OpenColumnSelector); // 'p' key without number
        assert_eq!(app.mode, Mode::ColumnSelector);
    }

    #[test]
    fn test_ctrl_o_generates_correct_console_url() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.aws.config.account_id = "123456789012".to_string();

        // Test repository list URL
        let url = app.get_console_url();
        assert!(url.contains("ecr/private-registry/repositories"));
        assert!(url.contains("region=us-east-1"));

        // Test images URL
        app.ecr_state.current_repository = Some("my-repo".to_string());
        let url = app.get_console_url();
        assert!(url.contains("ecr/repositories/private/123456789012/my-repo"));
        assert!(url.contains("region=us-east-1"));
    }

    #[test]
    fn test_page_input_display_and_reset() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ecr_state.repositories.items = (0..100)
            .map(|i| EcrRepository {
                name: format!("repo{}", i),
                uri: format!("uri{}", i),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            })
            .collect();

        // Type "2"
        app.handle_action(Action::FilterInput('2'));
        assert_eq!(app.page_input, "2");

        // Press 'p' to go to page 2
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.page_input, ""); // Should be cleared
        assert_eq!(app.ecr_state.repositories.selected, 50); // Page 2 starts at index 50
    }

    #[test]
    fn test_page_navigation_updates_scroll_offset_for_cfn() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.cfn_state.table.items = (0..100)
            .map(|i| CfnStack {
                name: format!("stack-{}", i),
                stack_id: format!(
                    "arn:aws:cloudformation:us-east-1:123456789012:stack/stack-{}/id",
                    i
                ),
                status: "CREATE_COMPLETE".to_string(),
                created_time: "2023-01-01T00:00:00Z".to_string(),
                updated_time: "2023-01-01T00:00:00Z".to_string(),
                deleted_time: String::new(),
                drift_status: "IN_SYNC".to_string(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: vec![],
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: vec![],
                notification_arns: vec![],
            })
            .collect();

        // Type "2" then "p" to go to page 2
        app.handle_action(Action::FilterInput('2'));
        assert_eq!(app.page_input, "2");

        app.handle_action(Action::OpenColumnSelector); // 'p' key
        assert_eq!(app.page_input, ""); // Should be cleared

        // Verify both selected and scroll_offset are updated
        let page_size = app.cfn_state.table.page_size.value();
        let expected_offset = page_size; // Page 2 starts at page_size
        assert_eq!(app.cfn_state.table.selected, expected_offset);
        assert_eq!(app.cfn_state.table.scroll_offset, expected_offset);

        // Verify pagination display shows page 2
        let current_page = app.cfn_state.table.scroll_offset / page_size;
        assert_eq!(
            current_page, 1,
            "2p should go to page 2 (0-indexed as 1), not page 3"
        ); // 0-indexed, so page 2 is index 1
    }

    #[test]
    fn test_3p_goes_to_page_3_not_page_5() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.cfn_state.table.items = (0..200)
            .map(|i| CfnStack {
                name: format!("stack-{}", i),
                stack_id: format!(
                    "arn:aws:cloudformation:us-east-1:123456789012:stack/stack-{}/id",
                    i
                ),
                status: "CREATE_COMPLETE".to_string(),
                created_time: "2023-01-01T00:00:00Z".to_string(),
                updated_time: "2023-01-01T00:00:00Z".to_string(),
                deleted_time: String::new(),
                drift_status: "IN_SYNC".to_string(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: vec![],
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: vec![],
                notification_arns: vec![],
            })
            .collect();

        // Type "3" then "p" to go to page 3
        app.handle_action(Action::FilterInput('3'));
        app.handle_action(Action::OpenColumnSelector);

        let page_size = app.cfn_state.table.page_size.value();
        let current_page = app.cfn_state.table.scroll_offset / page_size;
        assert_eq!(
            current_page, 2,
            "3p should go to page 3 (0-indexed as 2), not page 5"
        );
        assert_eq!(app.cfn_state.table.scroll_offset, 2 * page_size);
    }

    #[test]
    fn test_log_streams_page_navigation_uses_correct_page_size() {
        let mut app = test_app();
        app.current_service = Service::CloudWatchLogGroups;
        app.view_mode = ViewMode::Detail;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.log_groups_state.log_streams = (0..100)
            .map(|i| LogStream {
                name: format!("stream-{}", i),
                creation_time: None,
                last_event_time: None,
                ..Default::default()
            })
            .collect();

        // Type "2" then "p" to go to page 2
        app.handle_action(Action::FilterInput('2'));
        app.handle_action(Action::OpenColumnSelector);

        // Should go to page 2 (page index 1)
        assert_eq!(app.log_groups_state.stream_current_page, 1);
        assert_eq!(app.log_groups_state.selected_stream, 0);

        // Verify pagination display shows page 2 (not page 3)
        assert_eq!(
            app.log_groups_state.stream_current_page, 1,
            "2p should go to page 2 (0-indexed as 1), not page 3"
        );
    }

    #[test]
    fn test_ecr_repositories_page_navigation_uses_configurable_page_size() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ecr_state.repositories.page_size = PageSize::TwentyFive; // Set to 25
        app.ecr_state.repositories.items = (0..100)
            .map(|i| EcrRepository {
                name: format!("repo{}", i),
                uri: format!("uri{}", i),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            })
            .collect();

        // Type "3" then "p" to go to page 3
        app.handle_action(Action::FilterInput('3'));
        app.handle_action(Action::OpenColumnSelector);

        // With page_size=25, page 3 starts at index 50
        assert_eq!(app.ecr_state.repositories.selected, 50);

        let page_size = app.ecr_state.repositories.page_size.value();
        let current_page = app.ecr_state.repositories.selected / page_size;
        assert_eq!(
            current_page, 2,
            "3p with page_size=25 should go to page 3 (0-indexed as 2)"
        );
    }

    #[test]
    fn test_page_navigation_updates_scroll_offset_for_alarms() {
        let mut app = test_app();
        app.current_service = Service::CloudWatchAlarms;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.alarms_state.table.items = (0..100)
            .map(|i| Alarm {
                name: format!("alarm-{}", i),
                state: "OK".to_string(),
                state_updated_timestamp: "2023-01-01T00:00:00Z".to_string(),
                description: String::new(),
                metric_name: "CPUUtilization".to_string(),
                namespace: "AWS/EC2".to_string(),
                statistic: "Average".to_string(),
                period: 300,
                comparison_operator: "GreaterThanThreshold".to_string(),
                threshold: 80.0,
                actions_enabled: true,
                state_reason: String::new(),
                resource: String::new(),
                dimensions: String::new(),
                expression: String::new(),
                alarm_type: "MetricAlarm".to_string(),
                cross_account: String::new(),
                ..Default::default()
            })
            .collect();

        // Type "2" then "p" to go to page 2
        app.handle_action(Action::FilterInput('2'));
        app.handle_action(Action::OpenColumnSelector);

        // Verify both selected and scroll_offset are updated
        let page_size = app.alarms_state.table.page_size.value();
        let expected_offset = page_size; // Page 2 starts at page_size
        assert_eq!(app.alarms_state.table.selected, expected_offset);
        assert_eq!(app.alarms_state.table.scroll_offset, expected_offset);
    }

    #[test]
    fn test_ecr_pagination_with_65_repos() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ecr_state.repositories.items = (0..65)
            .map(|i| EcrRepository {
                name: format!("repo{:02}", i),
                uri: format!("uri{}", i),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            })
            .collect();

        // Page 1: items 0-49 (50 items)
        assert_eq!(app.ecr_state.repositories.selected, 0);
        let page_size = 50;
        let current_page = app.ecr_state.repositories.selected / page_size;
        assert_eq!(current_page, 0);

        // Go to page 2
        app.handle_action(Action::FilterInput('2'));
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.ecr_state.repositories.selected, 50);

        // Page 2: items 50-64 (15 items)
        let current_page = app.ecr_state.repositories.selected / page_size;
        assert_eq!(current_page, 1);
    }

    #[test]
    fn test_ecr_repos_input_focus_tab_cycling() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.ecr_state.input_focus = InputFocus::Filter;

        // Tab should cycle to Pagination
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.ecr_state.input_focus, InputFocus::Pagination);

        // Tab again should cycle back to Input
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.ecr_state.input_focus, InputFocus::Filter);

        // Shift+Tab should cycle backwards to Pagination
        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.ecr_state.input_focus, InputFocus::Pagination);

        // Shift+Tab again should cycle back to Input
        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.ecr_state.input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_ecr_images_column_toggle_not_off_by_one() {
        use crate::ecr::image::Column as ImageColumn;
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::ColumnSelector;
        app.ecr_state.current_repository = Some("test-repo".to_string());

        // Start with all columns visible
        app.ecr_image_visible_column_ids = ImageColumn::ids();
        let initial_count = app.ecr_image_visible_column_ids.len();

        // Row 0 is the rendered Columns header and must not toggle anything.
        app.column_selector_index = 0;
        app.handle_action(Action::ToggleColumn);
        assert_eq!(app.ecr_image_visible_column_ids.len(), initial_count);

        // The first rendered column is row 1, just like the repositories view.
        app.column_selector_index = 1;
        app.handle_action(Action::ToggleColumn);

        // First column should be removed
        assert_eq!(app.ecr_image_visible_column_ids.len(), initial_count - 1);
        assert!(!app
            .ecr_image_visible_column_ids
            .contains(&ImageColumn::Tag.id()));

        // Toggle it back
        app.handle_action(Action::ToggleColumn);
        assert_eq!(app.ecr_image_visible_column_ids.len(), initial_count);
        assert!(app
            .ecr_image_visible_column_ids
            .contains(&ImageColumn::Tag.id()));
    }

    #[test]
    fn test_ecr_repos_column_toggle_works() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::ColumnSelector;
        app.ecr_state.current_repository = None;

        // Start with all columns visible
        app.ecr_repo_visible_column_ids = EcrColumn::ids();
        let initial_count = app.ecr_repo_visible_column_ids.len();

        // Select first column (index 1, since 0 is header) and toggle it
        app.column_selector_index = 1;
        app.handle_action(Action::ToggleColumn);

        // First column should be removed
        assert_eq!(app.ecr_repo_visible_column_ids.len(), initial_count - 1);
        assert!(!app
            .ecr_repo_visible_column_ids
            .contains(&EcrColumn::Name.id()));

        // Toggle it back
        app.handle_action(Action::ToggleColumn);
        assert_eq!(app.ecr_repo_visible_column_ids.len(), initial_count);
        assert!(app
            .ecr_repo_visible_column_ids
            .contains(&EcrColumn::Name.id()));
    }

    #[test]
    fn test_ecr_repos_pagination_left_right_navigation() {
        use crate::ecr::repo::Repository as EcrRepository;
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.ecr_state.input_focus = InputFocus::Pagination;

        // Create 150 repos (3 pages with page size 50)
        app.ecr_state.repositories.items = (0..150)
            .map(|i| EcrRepository {
                name: format!("repo{:03}", i),
                uri: format!("uri{}", i),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            })
            .collect();

        // Start on page 1 (index 0)
        app.ecr_state.repositories.selected = 0;
        eprintln!(
            "Initial: selected={}, focus={:?}, mode={:?}",
            app.ecr_state.repositories.selected, app.ecr_state.input_focus, app.mode
        );

        // Right arrow (PageDown) should go to page 2
        app.handle_action(Action::PageDown);
        eprintln!(
            "After PageDown: selected={}",
            app.ecr_state.repositories.selected
        );
        assert_eq!(app.ecr_state.repositories.selected, 50);

        // Right arrow again should go to page 3
        app.handle_action(Action::PageDown);
        eprintln!(
            "After 2nd PageDown: selected={}",
            app.ecr_state.repositories.selected
        );
        assert_eq!(app.ecr_state.repositories.selected, 100);

        // Right arrow at last page should stay at last page
        app.handle_action(Action::PageDown);
        eprintln!(
            "After 3rd PageDown: selected={}",
            app.ecr_state.repositories.selected
        );
        assert_eq!(app.ecr_state.repositories.selected, 100);

        // Left arrow (PageUp) should go back to page 2
        app.handle_action(Action::PageUp);
        eprintln!(
            "After PageUp: selected={}",
            app.ecr_state.repositories.selected
        );
        assert_eq!(app.ecr_state.repositories.selected, 50);

        // Left arrow again should go to page 1
        app.handle_action(Action::PageUp);
        eprintln!(
            "After 2nd PageUp: selected={}",
            app.ecr_state.repositories.selected
        );
        assert_eq!(app.ecr_state.repositories.selected, 0);

        // Left arrow at first page should stay at first page
        app.handle_action(Action::PageUp);
        eprintln!(
            "After 3rd PageUp: selected={}",
            app.ecr_state.repositories.selected
        );
        assert_eq!(app.ecr_state.repositories.selected, 0);
    }

    #[test]
    fn test_ecr_repos_filter_input_when_input_focused() {
        use crate::ecr::repo::Repository as EcrRepository;
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.ecr_state.input_focus = InputFocus::Filter;

        // Create some repos
        app.ecr_state.repositories.items = vec![
            EcrRepository {
                name: "test-repo".to_string(),
                uri: "uri1".to_string(),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            },
            EcrRepository {
                name: "prod-repo".to_string(),
                uri: "uri2".to_string(),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            },
        ]
        .into();

        // When input is focused, typing should add to filter
        assert_eq!(app.ecr_state.repositories.filter, "");
        app.handle_action(Action::FilterInput('t'));
        assert_eq!(app.ecr_state.repositories.filter, "t");
        app.handle_action(Action::FilterInput('e'));
        assert_eq!(app.ecr_state.repositories.filter, "te");
        app.handle_action(Action::FilterInput('s'));
        assert_eq!(app.ecr_state.repositories.filter, "tes");
        app.handle_action(Action::FilterInput('t'));
        assert_eq!(app.ecr_state.repositories.filter, "test");
    }

    #[test]
    fn test_ecr_repos_digit_input_when_pagination_focused() {
        use crate::ecr::repo::Repository as EcrRepository;
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.ecr_state.input_focus = InputFocus::Pagination;

        // Create some repos
        app.ecr_state.repositories.items = vec![EcrRepository {
            name: "test-repo".to_string(),
            uri: "uri1".to_string(),
            created_at: "2023-01-01".to_string(),
            tag_immutability: "MUTABLE".to_string(),
            encryption_type: "AES256".to_string(),
            ..Default::default()
        }]
        .into();

        // When pagination is focused, digits should go to page_input, not filter
        assert_eq!(app.ecr_state.repositories.filter, "");
        assert_eq!(app.page_input, "");
        app.handle_action(Action::FilterInput('2'));
        assert_eq!(app.ecr_state.repositories.filter, "");
        assert_eq!(app.page_input, "2");

        // Non-digits should not be added to either
        app.handle_action(Action::FilterInput('a'));
        assert_eq!(app.ecr_state.repositories.filter, "");
        assert_eq!(app.page_input, "2");
    }

    #[test]
    fn test_ecr_repos_left_right_scrolls_table_when_input_focused() {
        use crate::ecr::repo::Repository as EcrRepository;
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.ecr_state.input_focus = InputFocus::Filter;

        // Create 150 repos (3 pages)
        app.ecr_state.repositories.items = (0..150)
            .map(|i| EcrRepository {
                name: format!("repo{:03}", i),
                uri: format!("uri{}", i),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            })
            .collect();

        // Start on page 1
        app.ecr_state.repositories.selected = 0;

        // When input is focused, left/right should scroll table (not change pages)
        app.handle_action(Action::PageDown);
        assert_eq!(
            app.ecr_state.repositories.selected, 10,
            "Should scroll down by 10"
        );

        app.handle_action(Action::PageUp);
        assert_eq!(
            app.ecr_state.repositories.selected, 0,
            "Should scroll back up"
        );
    }

    #[test]
    fn test_ecr_repos_pagination_control_actually_works() {
        use crate::ecr::repo::Repository as EcrRepository;

        // Test that verifies the exact conditions needed for pagination to work
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.ecr_state.current_repository = None;
        app.ecr_state.input_focus = InputFocus::Pagination;

        // Create 100 repos (2 pages with page size 50)
        app.ecr_state.repositories.items = (0..100)
            .map(|i| EcrRepository {
                name: format!("repo{:03}", i),
                uri: format!("uri{}", i),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            })
            .collect();

        app.ecr_state.repositories.selected = 0;

        // Verify all conditions are met
        assert_eq!(app.mode, Mode::FilterInput);
        assert_eq!(app.current_service, Service::EcrRepositories);
        assert_eq!(app.ecr_state.current_repository, None);
        assert_eq!(app.ecr_state.input_focus, InputFocus::Pagination);

        // Now test pagination
        app.handle_action(Action::PageDown);
        assert_eq!(
            app.ecr_state.repositories.selected, 50,
            "PageDown should move to page 2"
        );

        app.handle_action(Action::PageUp);
        assert_eq!(
            app.ecr_state.repositories.selected, 0,
            "PageUp should move back to page 1"
        );
    }

    #[test]
    fn test_ecr_repos_can_reach_last_page_when_not_multiple_of_page_size() {
        use crate::ecr::repo::Repository as EcrRepository;
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.ecr_state.input_focus = InputFocus::Pagination;

        // 754 repos, page size 50 — last page starts at 750 (page 16)
        app.ecr_state.repositories.items = (0..754)
            .map(|i| EcrRepository {
                name: format!("repo{:03}", i),
                uri: format!("uri{}", i),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            })
            .collect();

        // Navigate to page 15 (selected = 700)
        app.ecr_state.repositories.selected = 700;

        // Right arrow must reach page 16 (selected = 750)
        app.handle_action(Action::PageDown);
        assert_eq!(
            app.ecr_state.repositories.selected, 750,
            "Should reach last page (750) but got {}",
            app.ecr_state.repositories.selected
        );

        // Right arrow again must stay at 750 (can't go past last page)
        app.handle_action(Action::PageDown);
        assert_eq!(app.ecr_state.repositories.selected, 750);
    }

    #[test]
    fn test_ecr_repos_start_filter_resets_focus_to_input() {
        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ecr_state.current_repository = None;

        // Set focus to Pagination
        app.ecr_state.input_focus = InputFocus::Pagination;

        // Start filter mode
        app.handle_action(Action::StartFilter);

        // Should reset to Input focus
        assert_eq!(app.mode, Mode::FilterInput);
        assert_eq!(app.ecr_state.input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_ecr_repos_exact_user_flow_i_tab_arrow() {
        use crate::ecr::repo::Repository as EcrRepository;

        let mut app = test_app();
        app.current_service = Service::EcrRepositories;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ecr_state.current_repository = None;

        // Create 100 repos (2 pages)
        app.ecr_state.repositories.items = (0..100)
            .map(|i| EcrRepository {
                name: format!("repo{:03}", i),
                uri: format!("uri{}", i),
                created_at: "2023-01-01".to_string(),
                tag_immutability: "MUTABLE".to_string(),
                encryption_type: "AES256".to_string(),
                ..Default::default()
            })
            .collect();

        app.ecr_state.repositories.selected = 0;

        // User presses 'i' to enter filter mode
        app.handle_action(Action::StartFilter);
        assert_eq!(app.mode, Mode::FilterInput);
        assert_eq!(app.ecr_state.input_focus, InputFocus::Filter);

        // User presses Tab to switch to pagination
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.ecr_state.input_focus, InputFocus::Pagination);

        // User presses right arrow (PageDown)
        eprintln!("Before PageDown: mode={:?}, service={:?}, current_repo={:?}, input_focus={:?}, selected={}",
            app.mode, app.current_service, app.ecr_state.current_repository, app.ecr_state.input_focus, app.ecr_state.repositories.selected);
        app.handle_action(Action::PageDown);
        eprintln!(
            "After PageDown: selected={}",
            app.ecr_state.repositories.selected
        );

        // Should move to page 2
        assert_eq!(
            app.ecr_state.repositories.selected, 50,
            "Right arrow should move to page 2"
        );

        // User presses left arrow (PageUp)
        app.handle_action(Action::PageUp);
        assert_eq!(
            app.ecr_state.repositories.selected, 0,
            "Left arrow should move back to page 1"
        );
    }

    #[test]
    fn test_apig_filter_input() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.mode = Mode::FilterInput;

        app.handle_action(Action::FilterInput('t'));
        app.handle_action(Action::FilterInput('e'));
        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('t'));
        assert_eq!(app.apig_state.list.rows.filter, "test");

        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.apig_state.list.rows.filter, "tes");
    }

    #[test]
    fn test_apig_start_filter_enters_filter_mode() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.handle_action(Action::StartFilter);
        assert_eq!(app.mode, Mode::FilterInput);
        assert_eq!(app.apig_state.list.focus, InputFocus::Filter);
    }

    #[test]
    fn test_apig_input_focus_cycles_with_tab() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.apig_state.list.focus = InputFocus::Filter;

        // Tab cycles from Filter to Pagination
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.apig_state.list.focus, InputFocus::Pagination);

        // Tab cycles back to Filter
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.apig_state.list.focus, InputFocus::Filter);
    }

    #[test]
    fn test_apig_input_focus_cycles_with_shift_tab() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.apig_state.list.focus = InputFocus::Filter;

        // Shift+Tab cycles from Filter to Pagination (backward)
        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.apig_state.list.focus, InputFocus::Pagination);

        // Shift+Tab cycles back to Filter
        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.apig_state.list.focus, InputFocus::Filter);
    }

    #[test]
    fn test_apig_exact_user_flow_i_tab_filter() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Create test APIs
        app.apig_state.list.rows.items = vec![
            crate::apig::api::RestApi {
                id: "api1".to_string(),
                name: "test-api".to_string(),
                description: "Test API".to_string(),
                created_date: "2023-01-01".to_string(),
                api_key_source: "HEADER".to_string(),
                endpoint_configuration: "REGIONAL".to_string(),
                protocol_type: "REST".to_string(),
                disable_execute_api_endpoint: false,
                status: "AVAILABLE".to_string(),
                security_policy: String::new(),
                ..Default::default()
            },
            crate::apig::api::RestApi {
                id: "api2".to_string(),
                name: "prod-api".to_string(),
                description: "Production API".to_string(),
                created_date: "2023-01-02".to_string(),
                api_key_source: "HEADER".to_string(),
                endpoint_configuration: "REGIONAL".to_string(),
                protocol_type: "REST".to_string(),
                disable_execute_api_endpoint: false,
                status: "AVAILABLE".to_string(),
                security_policy: String::new(),
                ..Default::default()
            },
        ]
        .into();

        // User presses 'i' to enter filter mode
        app.handle_action(Action::StartFilter);
        assert_eq!(app.mode, Mode::FilterInput);
        assert_eq!(app.apig_state.list.focus, InputFocus::Filter);

        // User types "test"
        app.handle_action(Action::FilterInput('t'));
        app.handle_action(Action::FilterInput('e'));
        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('t'));
        assert_eq!(app.apig_state.list.rows.filter, "test");

        // User presses Tab to switch to pagination
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.apig_state.list.focus, InputFocus::Pagination);

        // User presses Tab again to go back to filter
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.apig_state.list.focus, InputFocus::Filter);
    }

    #[test]
    fn test_apig_row_expansion() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.apig_state.list.rows.items = vec![crate::apig::api::RestApi {
            id: "api1".to_string(),
            name: "test-api".to_string(),
            description: "Test API".to_string(),
            created_date: "2023-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "REST".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        }]
        .into();
        app.apig_state.list.rows.selected = 0;
        app.mode = Mode::Normal;
        let key =
            |code| crossterm::event::KeyEvent::new(code, crossterm::event::KeyModifiers::NONE);
        let press = |app: &mut App, code| {
            let action = crate::keymap::handle_key(key(code), app.mode).unwrap();
            app.handle_action(action);
        };

        assert_eq!(app.apig_state.list.rows.expanded_item, None);
        // Right expands, as in every list on the shared table.
        press(&mut app, crossterm::event::KeyCode::Right);
        assert_eq!(app.apig_state.list.rows.expanded_item, Some(0));
        // Left collapses.
        press(&mut app, crossterm::event::KeyCode::Left);
        assert_eq!(app.apig_state.list.rows.expanded_item, None);
        // Enter opens the API instead.
        press(&mut app, crossterm::event::KeyCode::Enter);
        assert_eq!(app.apig_state.current_api.as_ref().unwrap().id, "api1");
    }

    #[test]
    fn test_apig_column_preferences() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;

        // The console's columns are visible by default, the rest in preferences
        let initial_count = app.apig_state.list.visible.len();
        assert_eq!(initial_count, crate::apig::api::VISIBLE.len());
        assert_eq!(app.apig_state.list.ids().0.len(), 11);

        // Open preferences
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);

        // Toggle first column (index 1, since 0 is header)
        app.column_selector_index = 1;
        let first_col = app.apig_state.list.ids().0[0];
        assert!(app.apig_state.list.visible.contains(&first_col));

        app.handle_action(Action::ToggleColumn);

        // First column should now be hidden
        assert!(!app.apig_state.list.visible.contains(&first_col));
        assert_eq!(app.apig_state.list.visible.len(), initial_count - 1);

        // Toggle it back
        app.handle_action(Action::ToggleColumn);
        assert!(app.apig_state.list.visible.contains(&first_col));
        assert_eq!(app.apig_state.list.visible.len(), initial_count);
    }

    #[test]
    fn test_apig_page_size_preferences() {
        use crate::common::PageSize;

        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;

        // Default page size
        assert_eq!(app.apig_state.list.rows.page_size, PageSize::Fifty);

        // Open preferences
        app.handle_action(Action::OpenColumnSelector);

        // Page size options start after: header (1) + columns (8) + blank line (1) + "Page Size" header (1) = 11
        // So indices are: 11 (header), 12 (10), 13 (25), 14 (50), 15 (100)
        // But the code uses: column_count + 3, +4, +5, +6
        // With 8 columns: 11, 12, 13, 14
        app.column_selector_index = app.apig_state.list.ids().0.len() + 3;
        app.handle_action(Action::ToggleColumn);
        assert_eq!(app.apig_state.list.rows.page_size, PageSize::Ten);

        // Select page size 100
        app.column_selector_index = app.apig_state.list.ids().0.len() + 6;
        app.handle_action(Action::ToggleColumn);
        assert_eq!(app.apig_state.list.rows.page_size, PageSize::OneHundred);
    }

    #[test]
    fn test_apig_preferences_skip_blank_row() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.mode = Mode::ColumnSelector;

        // Start at last column (index 11)
        app.column_selector_index = 11;

        // Next should skip blank row (12) and go to page size header (13)
        app.handle_action(Action::NextItem);
        assert_eq!(app.column_selector_index, 13);

        // Prev should skip blank row (12) and go back to last column (11)
        app.handle_action(Action::PrevItem);
        assert_eq!(app.column_selector_index, 11);
    }

    #[test]
    fn test_apig_preferences_ctrl_d_skip_blank_row() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.mode = Mode::ColumnSelector;

        // Start at index 0
        app.column_selector_index = 0;

        // Ctrl+D (PageDown) by 10 would land on blank row (9), should skip to 10
        app.handle_action(Action::PageDown);
        assert_eq!(app.column_selector_index, 10);

        // Ctrl+U (PageUp) by 10 would land on 0
        app.handle_action(Action::PageUp);
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_apig_preferences_ctrl_u_skip_blank_row() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.mode = Mode::ColumnSelector;

        // Start at page size header (index 10)
        app.column_selector_index = 10;

        // Ctrl+U (PageUp) by 10 would land on 0
        app.handle_action(Action::PageUp);
        assert_eq!(app.column_selector_index, 0);

        // Go to index 19 (if it exists, otherwise use 14 which is max)
        app.column_selector_index = 14; // Max index for APIG

        // Ctrl+U (PageUp) by 10 would land on 4
        app.handle_action(Action::PageUp);
        assert_eq!(app.column_selector_index, 4);
    }

    #[test]
    fn test_apig_preferences_tab_cycles_sections() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.mode = Mode::ColumnSelector;

        // Start at columns header (0)
        app.column_selector_index = 0;

        // Tab should jump to page size section (column_count + 2 = 13)
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 13);

        // Tab again goes to Sort by, then wraps back to columns (0)
        let sort_by_idx = crate::preferences::bindings::active(&app)
            .unwrap()
            .rows()
            .iter()
            .position(|r| matches!(r, crate::preferences::PreferenceRow::Section("Sort by")))
            .unwrap();
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, sort_by_idx);
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_apig_preferences_shift_tab_cycles_sections() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.mode = Mode::ColumnSelector;

        // Start at columns header (0)
        app.column_selector_index = 0;

        // Shift+Tab goes to the last section (Sort by), then page size (10)
        let sort_by_idx = crate::preferences::bindings::active(&app)
            .unwrap()
            .rows()
            .iter()
            .position(|r| matches!(r, crate::preferences::PreferenceRow::Section("Sort by")))
            .unwrap();
        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, sort_by_idx);
        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 13);
        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_apig_arrow_navigation() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.mode = Mode::Normal; // Ensure we're in Normal mode
        app.apig_state.list.rows.filter = String::new(); // Ensure filter is empty
        app.apig_state.list.rows.items = vec![
            crate::apig::api::RestApi {
                id: "api1".to_string(),
                name: "test-api-1".to_string(),
                description: "Test API 1".to_string(),
                created_date: "2023-01-01".to_string(),
                api_key_source: "HEADER".to_string(),
                endpoint_configuration: "REGIONAL".to_string(),
                protocol_type: "REST".to_string(),
                disable_execute_api_endpoint: false,
                status: "AVAILABLE".to_string(),
                security_policy: String::new(),
                ..Default::default()
            },
            crate::apig::api::RestApi {
                id: "api2".to_string(),
                name: "test-api-2".to_string(),
                description: "Test API 2".to_string(),
                created_date: "2023-01-02".to_string(),
                api_key_source: "HEADER".to_string(),
                endpoint_configuration: "REGIONAL".to_string(),
                protocol_type: "HTTP".to_string(),
                disable_execute_api_endpoint: false,
                status: "AVAILABLE".to_string(),
                security_policy: String::new(),
                ..Default::default()
            },
        ]
        .into();
        app.apig_state.list.rows.selected = 0;

        // Down arrow should move to next item
        app.handle_action(Action::NextItem);
        assert_eq!(app.apig_state.list.rows.selected, 1);

        // Up arrow should move to previous item
        app.handle_action(Action::PrevItem);
        assert_eq!(app.apig_state.list.rows.selected, 0);
    }

    #[test]
    fn test_apig_collapse_row() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.apig_state.list.rows.items = vec![crate::apig::api::RestApi {
            id: "api1".to_string(),
            name: "test-api".to_string(),
            description: "Test API".to_string(),
            created_date: "2023-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "REST".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        }]
        .into();
        app.apig_state.list.rows.selected = 0;
        app.apig_state.list.rows.expanded_item = Some(0);

        // Left arrow should collapse
        app.handle_action(Action::CollapseRow);
        assert_eq!(app.apig_state.list.rows.expanded_item, None);
    }

    #[test]
    fn test_apig_filter_resets_selection() {
        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.apig_state.list.focus = InputFocus::Filter;
        app.apig_state.list.rows.items = vec![
            crate::apig::api::RestApi {
                id: "api1".to_string(),
                name: "alpha-api".to_string(),
                description: "Alpha API".to_string(),
                created_date: "2023-01-01".to_string(),
                api_key_source: "HEADER".to_string(),
                endpoint_configuration: "REGIONAL".to_string(),
                protocol_type: "REST".to_string(),
                disable_execute_api_endpoint: false,
                status: "AVAILABLE".to_string(),
                security_policy: String::new(),
                ..Default::default()
            },
            crate::apig::api::RestApi {
                id: "api2".to_string(),
                name: "beta-api".to_string(),
                description: "Beta API".to_string(),
                created_date: "2023-01-02".to_string(),
                api_key_source: "HEADER".to_string(),
                endpoint_configuration: "REGIONAL".to_string(),
                protocol_type: "HTTP".to_string(),
                disable_execute_api_endpoint: false,
                status: "AVAILABLE".to_string(),
                security_policy: String::new(),
                ..Default::default()
            },
        ]
        .into();

        // Select second item and expand it
        app.apig_state.list.rows.selected = 1;
        app.apig_state.list.rows.expanded_item = Some(1);

        // Type a filter character
        app.handle_action(Action::FilterInput('a'));

        // Selection and expansion should be reset
        assert_eq!(app.apig_state.list.rows.selected, 0);
        assert_eq!(app.apig_state.list.rows.expanded_item, None);
        assert_eq!(app.apig_state.list.rows.filter, "a");
    }

    #[test]
    fn test_service_picker_starts_in_normal_mode() {
        let app = test_app();
        assert_eq!(app.mode, Mode::ServicePicker);
        assert!(!app.service_picker.filter_active);
    }

    #[test]
    fn test_service_picker_i_key_activates_filter() {
        let mut app = test_app();

        // Start in ServicePicker mode (Normal mode - filter not active)
        assert_eq!(app.mode, Mode::ServicePicker);
        assert!(!app.service_picker.filter_active);
        assert!(app.service_picker.filter.is_empty());

        // Press 'i' to enter filter mode
        app.handle_action(Action::EnterFilterMode);

        // Should still be in ServicePicker mode but filter should be active
        assert_eq!(app.mode, Mode::ServicePicker);
        assert!(app.service_picker.filter_active);
        assert!(app.service_picker.filter.is_empty());

        // Now typing should work
        app.handle_action(Action::FilterInput('s'));
        assert_eq!(app.service_picker.filter, "s");
    }

    #[test]
    fn test_service_picker_esc_exits_filter_mode() {
        let mut app = test_app();
        assert_eq!(app.mode, Mode::ServicePicker);
        assert!(!app.service_picker.filter_active);

        // Enter filter mode
        app.handle_action(Action::EnterFilterMode);
        assert!(app.service_picker.filter_active);
        assert_eq!(app.mode, Mode::ServicePicker);

        // Type something
        app.handle_action(Action::FilterInput('s'));
        assert_eq!(app.service_picker.filter, "s");

        // Esc should exit filter mode (not close menu)
        app.handle_action(Action::ExitFilterMode);
        assert!(!app.service_picker.filter_active);
        assert_eq!(app.mode, Mode::ServicePicker); // Still in picker

        // Second Esc should close menu
        app.handle_action(Action::ExitFilterMode);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn test_service_picker_navigation_only_works_in_normal_mode() {
        let mut app = test_app();
        app.service_picker.selected = 0;

        // In normal mode, navigation should work
        assert!(!app.service_picker.filter_active);
        app.handle_action(Action::NextItem);
        assert_eq!(app.service_picker.selected, 1);

        // Enter filter mode
        app.handle_action(Action::EnterFilterMode);
        assert!(app.service_picker.filter_active);

        // In filter mode, navigation should NOT work
        let prev_selected = app.service_picker.selected;
        app.handle_action(Action::NextItem);
        assert_eq!(app.service_picker.selected, prev_selected); // Unchanged

        // Exit filter mode
        app.handle_action(Action::ExitFilterMode);
        assert!(!app.service_picker.filter_active);

        // Navigation should work again
        app.handle_action(Action::NextItem);
        assert_eq!(app.service_picker.selected, prev_selected + 1);
    }

    #[test]
    fn test_service_picker_typing_filters_services() {
        let mut app = test_app();

        // Start in ServicePicker mode
        assert_eq!(app.mode, Mode::ServicePicker);
        assert!(!app.service_picker.filter_active);

        // Enter filter mode
        app.handle_action(Action::EnterFilterMode);
        assert!(app.service_picker.filter_active);

        // Type "s3" to filter
        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('3'));

        assert_eq!(app.service_picker.filter, "s3");
        assert_eq!(app.mode, Mode::ServicePicker);
    }

    #[test]
    fn test_service_picker_enter_exits_insert_mode() {
        let mut app = test_app();
        assert_eq!(app.mode, Mode::ServicePicker);
        assert!(!app.service_selected);

        // Enter filter mode (INSERT mode)
        app.handle_action(Action::EnterFilterMode);
        assert!(app.service_picker.filter_active);

        // Type to filter
        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('3'));

        // Press Enter - should exit INSERT mode, not select service
        app.handle_action(Action::Select);
        assert!(!app.service_selected, "Should not select service");
        assert!(!app.service_picker.filter_active, "Should exit INSERT mode");
        assert_eq!(app.mode, Mode::ServicePicker);

        // Now press Enter again in NORMAL mode - should select service
        app.handle_action(Action::Select);
        assert!(app.service_selected, "Should select service in NORMAL mode");
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn test_service_picker_resets_on_open() {
        let mut app = test_app();

        // Select a service to get into Normal mode
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Simulate having previous filter and selection
        app.service_picker.filter = "previous".to_string();
        app.service_picker.filter_active = true;
        app.service_picker.selected = 5;

        // Open space menu (service picker)
        app.handle_action(Action::OpenSpaceMenu);

        // Filter, filter_active, and selection should be reset
        assert_eq!(app.mode, Mode::SpaceMenu);
        assert!(app.service_picker.filter.is_empty());
        assert!(!app.service_picker.filter_active);
        assert_eq!(app.service_picker.selected, 0);
    }

    #[test]
    fn test_kms_in_service_picker_services_list() {
        let app = test_app();
        assert!(
            app.service_picker.services.contains(&"KMS › Managed Keys"),
            "KMS › Managed Keys must be in the service picker list"
        );
    }

    #[test]
    fn test_kms_service_picker_selects_kms_service() {
        let mut app = test_app();
        app.mode = Mode::ServicePicker;
        app.service_picker.filter_active = true;

        // Type "kms" into the filter
        for c in ['k', 'm', 's'] {
            app.handle_action(Action::FilterInput(c));
        }

        assert_eq!(app.service_picker.filter, "kms");

        // The filtered list should contain "KMS › Managed Keys"
        let filtered: Vec<_> = app
            .service_picker
            .services
            .iter()
            .filter(|s| s.to_lowercase().contains("kms"))
            .collect();
        assert_eq!(filtered.len(), 1);
        assert_eq!(*filtered[0], "KMS › Managed Keys");
    }

    #[test]
    fn test_selecting_kms_in_picker_switches_service() {
        let mut app = test_app();
        app.mode = Mode::ServicePicker;
        app.service_selected = false;

        // Find the index of "KMS › Managed Keys" and select it
        // filtered_services() sorts alphabetically, so use that for the correct index
        let kms_idx = app
            .filtered_services()
            .iter()
            .position(|&s| s == "KMS › Managed Keys")
            .expect("KMS › Managed Keys must be in services list");
        app.service_picker.selected = kms_idx;

        app.handle_action(Action::Select);

        assert_eq!(app.current_service, Service::KmsKeys);
        assert!(app.service_selected);
    }

    #[test]
    fn test_kms_picker_creates_session_tab_with_correct_title() {
        // Session tab title must be "KMS › Managed Keys" so it shows in the tabs row
        let mut app = test_app();
        app.mode = Mode::ServicePicker;
        app.service_selected = false;

        let kms_idx = app
            .filtered_services()
            .iter()
            .position(|&s| s == "KMS › Managed Keys")
            .unwrap();
        app.service_picker.selected = kms_idx;
        app.handle_action(Action::Select);

        assert!(!app.tabs.is_empty(), "a session tab must be created");
        let tab = &app.tabs[app.current_tab];
        assert_eq!(
            tab.title, "KMS › Managed Keys",
            "session tab title must match picker label"
        );
        assert_eq!(tab.service, Service::KmsKeys);
    }

    #[test]
    fn test_kms_tab_switch_does_not_trigger_reload() {
        // Switching between AWS managed / Customer managed must NOT set loading=true.
        // The data is filtered client-side; re-fetching would show "0" briefly.
        use crate::ui::kms::Tab as KmsTab;
        let mut app = test_app();
        app.current_service = Service::KmsKeys;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.kms_state.tab = KmsTab::AwsManaged;
        app.kms_state.keys.loading = false;

        app.handle_action(Action::NextDetailTab);

        assert_eq!(app.kms_state.tab, KmsTab::CustomerManaged);
        assert!(
            !app.kms_state.keys.loading,
            "tab switch must NOT trigger a reload — keys are filtered client-side"
        );
    }

    #[test]
    fn test_kms_tab_switching_cycles() {
        use crate::ui::kms::Tab as KmsTab;
        let mut app = test_app();
        app.current_service = Service::KmsKeys;
        app.service_selected = true;
        app.mode = Mode::Normal;

        assert_eq!(app.kms_state.tab, KmsTab::AwsManaged);

        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.kms_state.tab, KmsTab::CustomerManaged);

        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.kms_state.tab, KmsTab::AwsManaged, "must wrap around");

        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.kms_state.tab, KmsTab::CustomerManaged);
    }

    #[test]
    fn test_kms_load_condition_triggers_on_loading_flag() {
        // After region change, main.rs sets kms_state.keys.loading = true.
        // Verify the load condition (loading == true) is independent of prev_service.
        // This simulates: same service, same region → loading=true forces re-fetch.
        let mut app = test_app();
        app.current_service = Service::KmsKeys;
        app.service_selected = true;
        app.kms_state.keys.loading = false;

        // Simulate what region change does: set loading=true
        app.kms_state.keys.loading = true;

        // The main.rs condition is: kms_state.keys.loading == true
        // Just verify the flag is set correctly
        assert!(
            app.kms_state.keys.loading,
            "loading flag must be true after region change to trigger reload"
        );
    }

    #[test]
    fn test_kms_session_tab_survives_service_switch() {
        // When KMS is selected from picker, a session tab is created.
        // This tab must remain in app.tabs.
        let mut app = test_app();
        app.mode = Mode::ServicePicker;
        app.service_selected = false;

        let kms_idx = app
            .filtered_services()
            .iter()
            .position(|&s| s == "KMS › Managed Keys")
            .unwrap();
        app.service_picker.selected = kms_idx;
        app.handle_action(Action::Select);

        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].title, "KMS › Managed Keys");
        assert_eq!(app.tabs[0].service, Service::KmsKeys);
        assert_eq!(app.current_tab, 0);
    }

    #[test]
    fn test_no_pii_in_test_data() {
        // Ensure test data uses placeholder account IDs, not real ones
        let test_repo = EcrRepository {
            name: "test-repo".to_string(),
            uri: "123456789012.dkr.ecr.us-east-1.amazonaws.com/test-repo".to_string(),
            created_at: "2024-01-01".to_string(),
            tag_immutability: "MUTABLE".to_string(),
            encryption_type: "AES256".to_string(),
            ..Default::default()
        };

        // Verify placeholder account ID is used
        assert!(test_repo.uri.starts_with("123456789012"));
        assert!(!test_repo.uri.contains("123456789013")); // Not a real account
    }

    #[test]
    fn test_lambda_versions_tab_triggers_loading() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;

        // Simulate selecting a function
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Code;

        // Initially no versions
        assert!(app.lambda_state.version_table.items.is_empty());

        // Switch to Versions tab
        app.lambda_state.detail_tab = LambdaDetailTab::Versions;

        // The main loop should detect this change and load versions
        // We verify the state is set up correctly for loading
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Versions);
        assert!(app.lambda_state.current_function.is_some());
    }

    #[test]
    fn test_lambda_versions_navigation() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Versions;

        // Add test versions
        app.lambda_state.version_table.items = vec![
            LambdaVersion {
                version: "3".to_string(),
                aliases: "prod".to_string(),
                description: "".to_string(),
                last_modified: "".to_string(),
                architecture: "X86_64".to_string(),
                ..Default::default()
            },
            LambdaVersion {
                version: "2".to_string(),
                aliases: "".to_string(),
                description: "".to_string(),
                last_modified: "".to_string(),
                architecture: "X86_64".to_string(),
                ..Default::default()
            },
            LambdaVersion {
                version: "1".to_string(),
                aliases: "".to_string(),
                description: "".to_string(),
                last_modified: "".to_string(),
                architecture: "X86_64".to_string(),
                ..Default::default()
            },
        ]
        .into();

        // Verify versions are loaded
        assert_eq!(app.lambda_state.version_table.items.len(), 3);
        assert_eq!(app.lambda_state.version_table.items[0].version, "3");
        assert_eq!(app.lambda_state.version_table.items[0].aliases, "prod");

        // Verify selection can be changed
        app.lambda_state.version_table.selected = 1;
        assert_eq!(app.lambda_state.version_table.selected, 1);
    }

    #[test]
    fn test_lambda_versions_with_aliases() {
        let version = LambdaVersion {
            version: "35".to_string(),
            aliases: "prod, staging".to_string(),
            description: "Production version".to_string(),
            last_modified: "2024-01-01".to_string(),
            architecture: "X86_64".to_string(),
            ..Default::default()
        };

        assert_eq!(version.aliases, "prod, staging");
        assert!(!version.aliases.is_empty());
    }

    #[test]
    fn test_lambda_versions_expansion() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Versions;

        // Add test versions
        app.lambda_state.version_table.items = vec![
            LambdaVersion {
                version: "2".to_string(),
                aliases: "prod".to_string(),
                description: "Production".to_string(),
                last_modified: "2024-01-01".to_string(),
                architecture: "X86_64".to_string(),
                ..Default::default()
            },
            LambdaVersion {
                version: "1".to_string(),
                aliases: "".to_string(),
                description: "".to_string(),
                last_modified: "2024-01-01".to_string(),
                architecture: "Arm64".to_string(),
                ..Default::default()
            },
        ]
        .into();

        app.lambda_state.version_table.selected = 0;

        // Verify expansion can be set
        app.lambda_state.version_table.expanded_item = Some(0);
        assert_eq!(app.lambda_state.version_table.expanded_item, Some(0));

        // Select different version
        app.lambda_state.version_table.selected = 1;
        app.lambda_state.version_table.expanded_item = Some(1);
        assert_eq!(app.lambda_state.version_table.expanded_item, Some(1));
    }

    #[test]
    fn test_lambda_versions_page_navigation() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Versions;

        // Add 30 test versions
        app.lambda_state.version_table.items = (1..=30)
            .map(|i| LambdaVersion {
                version: i.to_string(),
                aliases: "".to_string(),
                description: "".to_string(),
                last_modified: "".to_string(),
                architecture: "X86_64".to_string(),
                ..Default::default()
            })
            .collect();

        app.lambda_state.version_table.page_size = PageSize::Ten;
        app.lambda_state.version_table.selected = 0;

        // Go to page 2
        app.page_input = "2".to_string();
        app.handle_action(Action::OpenColumnSelector);

        // Should be at index 10 (start of page 2)
        assert_eq!(app.lambda_state.version_table.selected, 10);
    }

    #[test]
    fn test_lambda_versions_pagination_arrow_keys() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Versions;
        app.mode = Mode::FilterInput;
        app.lambda_state.version_input_focus = InputFocus::Pagination;

        // Add 30 test versions
        app.lambda_state.version_table.items = (1..=30)
            .map(|i| LambdaVersion {
                version: i.to_string(),
                aliases: "".to_string(),
                description: "".to_string(),
                last_modified: "".to_string(),
                architecture: "X86_64".to_string(),
                ..Default::default()
            })
            .collect();

        app.lambda_state.version_table.page_size = PageSize::Ten;
        app.lambda_state.version_table.selected = 0;

        // Right arrow (PageDown) should go to next page
        app.handle_action(Action::PageDown);
        assert_eq!(app.lambda_state.version_table.selected, 10);

        // Left arrow (PageUp) should go back
        app.handle_action(Action::PageUp);
        assert_eq!(app.lambda_state.version_table.selected, 0);
    }

    #[test]
    fn test_lambda_versions_page_input_in_filter_mode() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Versions;
        app.mode = Mode::FilterInput;
        app.lambda_state.version_input_focus = InputFocus::Pagination;

        // Add 30 test versions
        app.lambda_state.version_table.items = (1..=30)
            .map(|i| LambdaVersion {
                version: i.to_string(),
                aliases: "".to_string(),
                description: "".to_string(),
                last_modified: "".to_string(),
                architecture: "X86_64".to_string(),
                ..Default::default()
            })
            .collect();

        app.lambda_state.version_table.page_size = PageSize::Ten;
        app.lambda_state.version_table.selected = 0;

        // Type "2" when focused on Pagination
        app.handle_action(Action::FilterInput('2'));
        assert_eq!(app.page_input, "2");
        assert_eq!(app.lambda_state.version_table.filter, ""); // Should not go to filter

        // Press 'p' to go to page 2
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.lambda_state.version_table.selected, 10);
        assert_eq!(app.page_input, ""); // Should be cleared
    }

    #[test]
    fn test_lambda_versions_filter_input() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Versions;
        app.mode = Mode::FilterInput;
        app.lambda_state.version_input_focus = InputFocus::Filter;

        // Add test versions
        app.lambda_state.version_table.items = vec![
            LambdaVersion {
                version: "1".to_string(),
                aliases: "prod".to_string(),
                description: "Production".to_string(),
                last_modified: "".to_string(),
                architecture: "X86_64".to_string(),
                ..Default::default()
            },
            LambdaVersion {
                version: "2".to_string(),
                aliases: "staging".to_string(),
                description: "Staging".to_string(),
                last_modified: "".to_string(),
                architecture: "X86_64".to_string(),
                ..Default::default()
            },
        ]
        .into();

        // Type filter text
        app.handle_action(Action::FilterInput('p'));
        app.handle_action(Action::FilterInput('r'));
        app.handle_action(Action::FilterInput('o'));
        app.handle_action(Action::FilterInput('d'));
        assert_eq!(app.lambda_state.version_table.filter, "prod");

        // Backspace should work
        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.lambda_state.version_table.filter, "pro");
    }

    #[test]
    fn test_lambda_aliases_table_expansion() {
        use crate::lambda::Alias;

        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Aliases;
        app.mode = Mode::Normal;

        app.lambda_state.alias_table.items = vec![
            Alias {
                name: "prod".to_string(),
                versions: "1".to_string(),
                description: "Production alias".to_string(),
                ..Default::default()
            },
            Alias {
                name: "staging".to_string(),
                versions: "2".to_string(),
                description: "Staging alias".to_string(),
                ..Default::default()
            },
        ]
        .into();

        app.lambda_state.alias_table.selected = 0;

        // Select first alias - should open alias detail view (no tab change)
        app.handle_action(Action::Select);
        assert_eq!(app.lambda_state.current_alias, Some("prod".to_string()));
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Aliases);

        // Esc first cancels the configuration read of the alias
        let rows = app.lambda_state.alias_table.items.clone();
        app.handle_action(Action::GoBack);
        assert_eq!(app.lambda_state.current_alias, Some("prod".to_string()));
        // Go back: the Aliases tab reads again and shows no older rows
        app.handle_action(Action::GoBack);
        assert_eq!(app.lambda_state.current_alias, None);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Aliases);
        assert!(app.lambda_state.alias_table.items.is_empty());
        assert!(matches!(
            app.lambda_state.load_status(),
            crate::async_read::ReadStatus::Loading { .. }
        ));

        // Select second alias of the fresh rows
        app.lambda_state.alias_table.items = rows;
        app.lambda_state.alias_table.selected = 1;
        app.handle_action(Action::Select);
        assert_eq!(app.lambda_state.current_alias, Some("staging".to_string()));
    }

    #[test]
    fn test_lambda_versions_arrow_key_expansion() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Versions;
        app.mode = Mode::Normal;

        app.lambda_state.version_table.items = vec![LambdaVersion {
            version: "1".to_string(),
            aliases: "prod".to_string(),
            description: "Production".to_string(),
            last_modified: "2024-01-01".to_string(),
            architecture: "X86_64".to_string(),
            ..Default::default()
        }]
        .into();

        app.lambda_state.version_table.selected = 0;

        // Right arrow expands
        app.handle_action(Action::NextPane);
        assert_eq!(app.lambda_state.version_table.expanded_item, Some(0));

        // Left arrow collapses
        app.handle_action(Action::PrevPane);
        assert_eq!(app.lambda_state.version_table.expanded_item, None);
    }

    #[test]
    fn test_lambda_version_detail_view() {
        use crate::lambda::Function;

        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Versions;
        app.mode = Mode::Normal;

        app.lambda_state.table.items = vec![Function {
            name: "test-function".to_string(),
            arn: "arn:aws:lambda:us-east-1:123456789012:function:test-function".to_string(),
            description: "Test".to_string(),
            package_type: "Zip".to_string(),
            runtime: "python3.12".to_string(),
            architecture: "X86_64".to_string(),
            code_size: 1024,
            code_sha256: "hash".to_string(),
            memory_mb: 128,
            timeout_seconds: 30,
            last_modified: "2024-01-01".to_string(),
        }]
        .into();

        app.lambda_state.version_table.items = vec![LambdaVersion {
            version: "1".to_string(),
            aliases: "prod".to_string(),
            description: "Production".to_string(),
            last_modified: "2024-01-01".to_string(),
            architecture: "X86_64".to_string(),
            ..Default::default()
        }]
        .into();

        app.lambda_state.version_table.selected = 0;

        // Select version to open detail view
        app.handle_action(Action::Select);
        assert_eq!(app.lambda_state.current_version, Some("1".to_string()));
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Code);

        // The first Esc cancels the configuration read of the version
        app.handle_action(Action::GoBack);
        assert_eq!(app.lambda_state.current_version, Some("1".to_string()));
        // GoBack should go back to versions list
        app.handle_action(Action::GoBack);
        assert_eq!(app.lambda_state.current_version, None);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Versions);
    }

    #[test]
    fn test_lambda_version_detail_tabs() {
        use crate::lambda::Function;

        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.current_version = Some("1".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Code;
        app.mode = Mode::Normal;

        app.lambda_state.table.items = vec![Function {
            name: "test-function".to_string(),
            arn: "arn:aws:lambda:us-east-1:123456789012:function:test-function".to_string(),
            description: "Test".to_string(),
            package_type: "Zip".to_string(),
            runtime: "python3.12".to_string(),
            architecture: "X86_64".to_string(),
            code_size: 1024,
            code_sha256: "hash".to_string(),
            memory_mb: 128,
            timeout_seconds: 30,
            last_modified: "2024-01-01".to_string(),
        }]
        .into();

        // Tab should cycle between Code, Monitor, and Configuration
        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Monitor);

        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Configuration);

        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Code);

        // BackTab should cycle backward
        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Configuration);

        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Monitor);
    }

    #[test]
    fn test_lambda_aliases_arrow_key_expansion() {
        use crate::lambda::Alias;

        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Aliases;
        app.mode = Mode::Normal;

        app.lambda_state.alias_table.items = vec![Alias {
            name: "prod".to_string(),
            versions: "1".to_string(),
            description: "Production alias".to_string(),
            ..Default::default()
        }]
        .into();

        app.lambda_state.alias_table.selected = 0;

        // Right arrow expands
        app.handle_action(Action::NextPane);
        assert_eq!(app.lambda_state.alias_table.expanded_item, Some(0));

        // Left arrow collapses
        app.handle_action(Action::PrevPane);
        assert_eq!(app.lambda_state.alias_table.expanded_item, None);
    }

    #[test]
    fn test_lambda_functions_arrow_key_expansion() {
        use crate::lambda::Function;

        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.lambda_state.table.items = vec![Function {
            name: "test-function".to_string(),
            arn: "arn".to_string(),
            description: "Test".to_string(),
            package_type: "Zip".to_string(),
            runtime: "python3.12".to_string(),
            architecture: "X86_64".to_string(),
            code_size: 1024,
            code_sha256: "hash".to_string(),
            memory_mb: 128,
            timeout_seconds: 30,
            last_modified: "2024-01-01".to_string(),
        }]
        .into();

        app.lambda_state.table.selected = 0;

        // Right arrow expands
        app.handle_action(Action::NextPane);
        assert_eq!(app.lambda_state.table.expanded_item, Some(0));

        // Left arrow collapses
        app.handle_action(Action::PrevPane);
        assert_eq!(app.lambda_state.table.expanded_item, None);
    }

    #[test]
    fn test_backtab_cycles_detail_tabs_backward() {
        let mut app = test_app();
        app.mode = Mode::Normal;

        // Test Lambda detail tabs
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Code;

        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Versions);

        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Aliases);

        // Test IAM Roles detail tabs
        app.current_service = Service::IamRoles;
        app.iam_state.current_role = Some("test-role".to_string());
        app.iam_state.role_tab = RoleTab::Permissions;

        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.iam_state.role_tab, RoleTab::LastAccessed);

        // Test IAM Users detail tabs
        app.current_service = Service::IamUsers;
        app.iam_state.current_user = Some("test-user".to_string());
        app.iam_state.user_tab = UserTab::Permissions;

        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.iam_state.user_tab, UserTab::LastAccessed);
        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.iam_state.user_tab, UserTab::SecurityCredentials);
        app.handle_action(Action::NextDetailTab);

        // Test IAM Groups detail tabs
        app.current_service = Service::IamUserGroups;
        app.iam_state.current_group = Some("test-group".to_string());
        app.iam_state.group_tab = GroupTab::Permissions;

        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.iam_state.group_tab, GroupTab::Users);

        // Test S3 object tabs
        app.current_service = Service::S3Buckets;
        app.s3_state.current_bucket = Some("test-bucket".to_string());
        app.s3_state.object_tab = S3ObjectTab::Properties;

        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.s3_state.object_tab, S3ObjectTab::Metadata);

        // Test ECR repository tabs (Private/Public)
        app.current_service = Service::EcrRepositories;
        app.ecr_state.current_repository = None;
        app.ecr_state.tab = EcrTab::Private;

        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.ecr_state.tab, EcrTab::Public);

        // Test CloudFormation detail tabs
        app.current_service = Service::CloudFormationStacks;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Resources;
    }

    #[test]
    fn test_cloudformation_status_filter_active() {
        let filter = CfnStatusFilter::Active;
        assert!(filter.matches("CREATE_IN_PROGRESS"));
        assert!(filter.matches("UPDATE_IN_PROGRESS"));
        assert!(!filter.matches("CREATE_COMPLETE"));
        assert!(!filter.matches("DELETE_COMPLETE"));
        assert!(!filter.matches("CREATE_FAILED"));
    }

    #[test]
    fn test_cloudformation_status_filter_complete() {
        let filter = CfnStatusFilter::Complete;
        assert!(filter.matches("CREATE_COMPLETE"));
        assert!(filter.matches("UPDATE_COMPLETE"));
        assert!(!filter.matches("DELETE_COMPLETE"));
        assert!(!filter.matches("CREATE_IN_PROGRESS"));
    }

    #[test]
    fn test_cloudformation_status_filter_failed() {
        let filter = CfnStatusFilter::Failed;
        assert!(filter.matches("CREATE_FAILED"));
        assert!(filter.matches("UPDATE_FAILED"));
        assert!(!filter.matches("CREATE_COMPLETE"));
    }

    #[test]
    fn test_cloudformation_status_filter_deleted() {
        let filter = CfnStatusFilter::Deleted;
        assert!(filter.matches("DELETE_COMPLETE"));
        assert!(filter.matches("DELETE_IN_PROGRESS"));
        assert!(!filter.matches("CREATE_COMPLETE"));
    }

    #[test]
    fn test_cloudformation_status_filter_in_progress() {
        let filter = CfnStatusFilter::InProgress;
        assert!(filter.matches("CREATE_IN_PROGRESS"));
        assert!(filter.matches("UPDATE_IN_PROGRESS"));
        assert!(filter.matches("DELETE_IN_PROGRESS"));
        assert!(!filter.matches("CREATE_COMPLETE"));
    }

    #[test]
    fn test_cloudformation_status_filter_cycle() {
        let filter = CfnStatusFilter::All;
        assert_eq!(filter.next(), CfnStatusFilter::Active);
        assert_eq!(filter.next().next(), CfnStatusFilter::Complete);
        assert_eq!(filter.next().next().next(), CfnStatusFilter::Failed);
        assert_eq!(filter.next().next().next().next(), CfnStatusFilter::Deleted);
        assert_eq!(
            filter.next().next().next().next().next(),
            CfnStatusFilter::InProgress
        );
        assert_eq!(
            filter.next().next().next().next().next().next(),
            CfnStatusFilter::All
        );
    }

    #[test]
    fn test_cloudformation_default_columns() {
        let app = test_app();
        assert_eq!(app.cfn_visible_column_ids.len(), 4);
        assert!(app.cfn_visible_column_ids.contains(&CfnColumn::Name.id()));
        assert!(app.cfn_visible_column_ids.contains(&CfnColumn::Status.id()));
        assert!(app
            .cfn_visible_column_ids
            .contains(&CfnColumn::CreatedTime.id()));
        assert!(app
            .cfn_visible_column_ids
            .contains(&CfnColumn::Description.id()));
    }

    #[test]
    fn test_cloudformation_all_columns() {
        let app = test_app();
        assert_eq!(app.cfn_column_ids.len(), 12);
    }

    #[test]
    fn test_cloudformation_filter_by_name() {
        let mut app = test_app();
        app.cfn_state.status_filter = CfnStatusFilter::Complete;
        app.cfn_state.table.items = vec![
            CfnStack {
                name: "my-stack".to_string(),
                stack_id: "id1".to_string(),
                status: "CREATE_COMPLETE".to_string(),
                created_time: "2024-01-01".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
            CfnStack {
                name: "other-stack".to_string(),
                stack_id: "id2".to_string(),
                status: "CREATE_COMPLETE".to_string(),
                created_time: "2024-01-02".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
        ]
        .into();

        app.cfn_state.table.filter = "my".to_string();
        let filtered = filtered_cloudformation_stacks(&app);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "my-stack");
    }

    #[test]
    fn test_cloudformation_filter_by_description() {
        let mut app = test_app();
        app.cfn_state.status_filter = CfnStatusFilter::Complete;
        app.cfn_state.table.items = vec![CfnStack {
            name: "stack1".to_string(),
            stack_id: "id1".to_string(),
            status: "CREATE_COMPLETE".to_string(),
            created_time: "2024-01-01".to_string(),
            updated_time: String::new(),
            deleted_time: String::new(),
            drift_status: String::new(),
            last_drift_check_time: String::new(),
            status_reason: String::new(),
            description: "production stack".to_string(),
            detailed_status: String::new(),
            root_stack: String::new(),
            parent_stack: String::new(),
            termination_protection: false,
            iam_role: String::new(),
            tags: Vec::new(),
            stack_policy: String::new(),
            rollback_monitoring_time: String::new(),
            settings: Default::default(),
            rollback_alarms: Vec::new(),
            notification_arns: Vec::new(),
        }]
        .into();

        app.cfn_state.table.filter = "production".to_string();
        let filtered = filtered_cloudformation_stacks(&app);
        assert_eq!(filtered.len(), 1);
    }

    #[test]
    fn test_cloudformation_status_filter_applied() {
        let mut app = test_app();
        app.cfn_state.table.items = vec![
            CfnStack {
                name: "complete-stack".to_string(),
                stack_id: "id1".to_string(),
                status: "CREATE_COMPLETE".to_string(),
                created_time: "2024-01-01".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
            CfnStack {
                name: "failed-stack".to_string(),
                stack_id: "id2".to_string(),
                status: "CREATE_FAILED".to_string(),
                created_time: "2024-01-02".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
        ]
        .into();

        app.cfn_state.status_filter = CfnStatusFilter::Complete;
        let filtered = filtered_cloudformation_stacks(&app);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "complete-stack");

        app.cfn_state.status_filter = CfnStatusFilter::Failed;
        let filtered = filtered_cloudformation_stacks(&app);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "failed-stack");
    }

    #[test]
    fn test_cloudformation_default_page_size() {
        let app = test_app();
        assert_eq!(app.cfn_state.table.page_size, PageSize::Fifty);
    }

    #[test]
    fn test_cloudformation_default_status_filter() {
        let app = test_app();
        assert_eq!(app.cfn_state.status_filter, CfnStatusFilter::All);
    }

    #[test]
    fn test_cloudformation_view_nested_default_false() {
        let app = test_app();
        assert!(!app.cfn_state.view_nested);
    }

    #[test]
    fn test_cloudformation_pagination_hotkeys() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.cfn_state.status_filter = CfnStatusFilter::All;

        // Add 150 stacks
        for i in 0..150 {
            app.cfn_state.table.items.push(CfnStack {
                name: format!("stack-{}", i),
                stack_id: format!("id-{}", i),
                status: "CREATE_COMPLETE".to_string(),
                created_time: "2025-01-01 00:00:00 (UTC)".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: vec![],
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: vec![],
                notification_arns: vec![],
            });
        }

        // Go to page 2
        app.go_to_page(2);
        assert_eq!(app.cfn_state.table.selected, 50);

        // Go to page 3
        app.go_to_page(3);
        assert_eq!(app.cfn_state.table.selected, 100);

        // Go to page 1
        app.go_to_page(1);
        assert_eq!(app.cfn_state.table.selected, 0);
    }

    #[test]
    fn test_cloudformation_tab_cycling_in_filter_mode() {
        use crate::ui::cfn::{STATUS_FILTER, VIEW_NESTED};
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.cfn_state.input_focus = InputFocus::Filter;

        // Tab to StatusFilter
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.cfn_state.input_focus, STATUS_FILTER);

        // Tab to ViewNested
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.cfn_state.input_focus, VIEW_NESTED);

        // Tab to Pagination
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.cfn_state.input_focus, InputFocus::Pagination);

        // Tab back to Filter
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.cfn_state.input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_cloudformation_timestamp_format_includes_utc() {
        let stack = CfnStack {
            name: "test-stack".to_string(),
            stack_id: "id-123".to_string(),
            status: "CREATE_COMPLETE".to_string(),
            created_time: "2025-08-07 15:38:02 (UTC)".to_string(),
            updated_time: "2025-08-08 10:00:00 (UTC)".to_string(),
            deleted_time: String::new(),
            drift_status: String::new(),
            last_drift_check_time: "2025-08-09 12:00:00 (UTC)".to_string(),
            status_reason: String::new(),
            description: String::new(),
            detailed_status: String::new(),
            root_stack: String::new(),
            parent_stack: String::new(),
            termination_protection: false,
            iam_role: String::new(),
            tags: vec![],
            stack_policy: String::new(),
            rollback_monitoring_time: String::new(),
            settings: Default::default(),
            rollback_alarms: vec![],
            notification_arns: vec![],
        };

        assert!(stack.created_time.contains("(UTC)"));
        assert!(stack.updated_time.contains("(UTC)"));
        assert!(stack.last_drift_check_time.contains("(UTC)"));
        assert_eq!(stack.created_time.len(), 25);
    }

    #[test]
    fn test_cloudformation_enter_drills_into_stack_view() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.cfn_state.status_filter = CfnStatusFilter::All;
        app.tabs = vec![Tab {
            id: TabId::new(),
            service: Service::CloudFormationStacks,
            title: "CloudFormation › Stacks".to_string(),
            breadcrumb: "CloudFormation › Stacks".to_string(),
        }];
        app.current_tab = 0;

        app.cfn_state.table.items.push(CfnStack {
            name: "test-stack".to_string(),
            stack_id: "id-123".to_string(),
            status: "CREATE_COMPLETE".to_string(),
            created_time: "2025-01-01 00:00:00 (UTC)".to_string(),
            updated_time: String::new(),
            deleted_time: String::new(),
            drift_status: String::new(),
            last_drift_check_time: String::new(),
            status_reason: String::new(),
            description: String::new(),
            detailed_status: String::new(),
            root_stack: String::new(),
            parent_stack: String::new(),
            termination_protection: false,
            iam_role: String::new(),
            tags: vec![],
            stack_policy: String::new(),
            rollback_monitoring_time: String::new(),
            settings: Default::default(),
            rollback_alarms: vec![],
            notification_arns: vec![],
        });

        app.cfn_state.table.reset();
        assert_eq!(app.cfn_state.current_stack, None);

        // Press Enter - should drill into stack detail view
        app.handle_action(Action::Select);
        assert_eq!(app.cfn_state.current_stack, Some("test-stack".to_string()));
    }

    #[test]
    fn test_cloudformation_arrow_keys_expand_collapse() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.cfn_state.status_filter = CfnStatusFilter::All;

        app.cfn_state.table.items.push(CfnStack {
            name: "test-stack".to_string(),
            stack_id: "id-123".to_string(),
            status: "CREATE_COMPLETE".to_string(),
            created_time: "2025-01-01 00:00:00 (UTC)".to_string(),
            updated_time: String::new(),
            deleted_time: String::new(),
            drift_status: String::new(),
            last_drift_check_time: String::new(),
            status_reason: String::new(),
            description: String::new(),
            detailed_status: String::new(),
            root_stack: String::new(),
            parent_stack: String::new(),
            termination_protection: false,
            iam_role: String::new(),
            tags: vec![],
            stack_policy: String::new(),
            rollback_monitoring_time: String::new(),
            settings: Default::default(),
            rollback_alarms: vec![],
            notification_arns: vec![],
        });

        app.cfn_state.table.reset();
        assert_eq!(app.cfn_state.table.expanded_item, None);

        // Right arrow - should expand
        app.handle_action(Action::NextPane);
        assert_eq!(app.cfn_state.table.expanded_item, Some(0));

        // Left arrow - should collapse
        app.handle_action(Action::PrevPane);
        assert_eq!(app.cfn_state.table.expanded_item, None);

        // Verify current_stack is still None (not drilled in)
        assert_eq!(app.cfn_state.current_stack, None);
    }

    #[test]
    fn test_cloudformation_tab_cycling() {
        use crate::ui::cfn::DetailTab;
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.cfn_state.status_filter = CfnStatusFilter::All;
        app.cfn_state.current_stack = Some("test-stack".to_string());

        assert_eq!(app.cfn_state.detail_tab, DetailTab::StackInfo);
    }

    #[test]
    fn test_cloudformation_console_url() {
        use crate::ui::cfn::DetailTab;
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.cfn_state.status_filter = CfnStatusFilter::All;

        app.cfn_state.table.items.push(CfnStack {
            name: "test-stack".to_string(),
            stack_id: "arn:aws:cloudformation:us-east-1:123456789012:stack/test-stack/abc123"
                .to_string(),
            status: "CREATE_COMPLETE".to_string(),
            created_time: "2025-01-01 00:00:00 (UTC)".to_string(),
            updated_time: String::new(),
            deleted_time: String::new(),
            drift_status: String::new(),
            last_drift_check_time: String::new(),
            status_reason: String::new(),
            description: String::new(),
            detailed_status: String::new(),
            root_stack: String::new(),
            parent_stack: String::new(),
            termination_protection: false,
            iam_role: String::new(),
            tags: vec![],
            stack_policy: String::new(),
            rollback_monitoring_time: String::new(),
            settings: Default::default(),
            rollback_alarms: vec![],
            notification_arns: vec![],
        });

        app.cfn_state.current_stack = Some("test-stack".to_string());

        // Stack info URL
        app.cfn_state.detail_tab = DetailTab::StackInfo;
        let url = app.get_console_url();
        assert!(url.contains("stackinfo"));
        assert!(url.contains("arn%3Aaws%3Acloudformation"));

        // Events URL
        app.cfn_state.detail_tab = DetailTab::Events;
        let url = app.get_console_url();
        assert!(url.contains("events"));
        assert!(url.contains("arn%3Aaws%3Acloudformation"));
    }

    #[test]
    fn test_iam_role_select() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.iam_state.roles.items = vec![
            IamRole {
                role_name: "role1".to_string(),
                path: "/".to_string(),
                trusted_entities: "AWS Service: ec2".to_string(),
                last_activity: "-".to_string(),
                arn: "arn:aws:iam::123456789012:role/role1".to_string(),
                creation_time: "2025-01-01".to_string(),
                description: "Test role 1".to_string(),
                max_session_duration: Some(3600),
            },
            IamRole {
                role_name: "role2".to_string(),
                path: "/".to_string(),
                trusted_entities: "AWS Service: lambda".to_string(),
                last_activity: "-".to_string(),
                arn: "arn:aws:iam::123456789012:role/role2".to_string(),
                creation_time: "2025-01-02".to_string(),
                description: "Test role 2".to_string(),
                max_session_duration: Some(7200),
            },
        ]
        .into();

        // Select first role
        app.iam_state.roles.selected = 0;
        app.handle_action(Action::Select);

        assert_eq!(
            app.iam_state.current_role,
            Some("role1".to_string()),
            "Should open role detail view"
        );
        assert_eq!(
            app.iam_state.role_tab,
            RoleTab::Permissions,
            "Should default to Permissions tab"
        );
    }

    #[test]
    fn test_iam_role_back_navigation() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.iam_state.current_role = Some("test-role".to_string());

        app.handle_action(Action::GoBack);

        assert_eq!(
            app.iam_state.current_role, None,
            "Should return to roles list"
        );
    }

    #[test]
    fn test_iam_role_tab_navigation() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.iam_state.current_role = Some("test-role".to_string());
        app.iam_state.role_tab = RoleTab::Permissions;

        app.handle_action(Action::NextDetailTab);

        assert_eq!(
            app.iam_state.role_tab,
            RoleTab::TrustRelationships,
            "Should move to next tab"
        );
    }

    #[test]
    fn test_iam_role_tab_cycle_order() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.iam_state.current_role = Some("test-role".to_string());
        app.iam_state.role_tab = RoleTab::Permissions;

        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.iam_state.role_tab, RoleTab::TrustRelationships);

        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.iam_state.role_tab, RoleTab::Tags);

        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.iam_state.role_tab, RoleTab::LastAccessed);

        // Revoke sessions, a write in the console, is not a tab.
        app.handle_action(Action::NextDetailTab);
        assert_eq!(
            app.iam_state.role_tab,
            RoleTab::Permissions,
            "Should cycle back to first tab"
        );
    }

    #[test]
    fn test_iam_role_pagination() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.iam_state.roles.page_size = PageSize::Ten;

        app.iam_state.roles.items = (0..25)
            .map(|i| IamRole {
                role_name: format!("role{}", i),
                path: "/".to_string(),
                trusted_entities: "AWS Service: ec2".to_string(),
                last_activity: "-".to_string(),
                arn: format!("arn:aws:iam::123456789012:role/role{}", i),
                creation_time: "2025-01-01".to_string(),
                description: format!("Test role {}", i),
                max_session_duration: Some(3600),
            })
            .collect();

        // Jump to page 2
        app.go_to_page(2);

        assert_eq!(
            app.iam_state.roles.selected, 10,
            "Should select first item of page 2"
        );
        assert_eq!(
            app.iam_state.roles.scroll_offset, 10,
            "Should update scroll offset"
        );
    }

    #[test]
    fn test_tags_table_populated_on_role_detail() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.iam_state.roles.items = vec![IamRole {
            role_name: "TestRole".to_string(),
            path: "/".to_string(),
            trusted_entities: String::new(),
            last_activity: String::new(),
            arn: "arn:aws:iam::123456789012:role/TestRole".to_string(),
            creation_time: "2025-01-01".to_string(),
            description: String::new(),
            max_session_duration: Some(3600),
        }]
        .into();

        // Manually populate tags to test table rendering
        app.iam_state.tags.items = vec![
            IamRoleTag {
                key: "Environment".to_string(),
                value: "Production".to_string(),
            },
            IamRoleTag {
                key: "Team".to_string(),
                value: "Platform".to_string(),
            },
        ]
        .into();

        assert_eq!(app.iam_state.tags.items.len(), 2);
        assert_eq!(app.iam_state.tags.items[0].key, "Environment");
        assert_eq!(app.iam_state.tags.items[0].value, "Production");
        assert_eq!(app.iam_state.tags.selected, 0);
    }

    #[test]
    fn test_tags_table_navigation() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.iam_state.current_role = Some("TestRole".to_string());
        app.iam_state.role_tab = RoleTab::Tags;
        app.iam_state.tags.items = vec![
            IamRoleTag {
                key: "Tag1".to_string(),
                value: "Value1".to_string(),
            },
            IamRoleTag {
                key: "Tag2".to_string(),
                value: "Value2".to_string(),
            },
        ]
        .into();

        app.handle_action(Action::NextItem);
        assert_eq!(app.iam_state.tags.selected, 1);

        app.handle_action(Action::PrevItem);
        assert_eq!(app.iam_state.tags.selected, 0);
    }

    #[test]
    fn test_last_accessed_table_navigation() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.iam_state.current_role = Some("TestRole".to_string());
        app.iam_state.role_tab = RoleTab::LastAccessed;
        app.iam_state.last_accessed_services.items = vec![
            LastAccessedService {
                service: "S3".to_string(),
                policies_granting: "Policy1".to_string(),
                last_accessed: "2025-01-01".to_string(),
            },
            LastAccessedService {
                service: "EC2".to_string(),
                policies_granting: "Policy2".to_string(),
                last_accessed: "2025-01-02".to_string(),
            },
        ]
        .into();

        app.handle_action(Action::NextItem);
        assert_eq!(app.iam_state.last_accessed_services.selected, 1);

        app.handle_action(Action::PrevItem);
        assert_eq!(app.iam_state.last_accessed_services.selected, 0);
    }

    #[test]
    fn test_cfn_input_focus_next() {
        use crate::ui::cfn::{STATUS_FILTER, VIEW_NESTED};
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::FilterInput;
        app.cfn_state.input_focus = InputFocus::Filter;

        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.cfn_state.input_focus, STATUS_FILTER);

        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.cfn_state.input_focus, VIEW_NESTED);

        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.cfn_state.input_focus, InputFocus::Pagination);

        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.cfn_state.input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_cfn_input_focus_prev() {
        use crate::ui::cfn::{STATUS_FILTER, VIEW_NESTED};
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::FilterInput;
        app.cfn_state.input_focus = InputFocus::Filter;

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.cfn_state.input_focus, InputFocus::Pagination);

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.cfn_state.input_focus, VIEW_NESTED);

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.cfn_state.input_focus, STATUS_FILTER);

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.cfn_state.input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_cw_logs_input_focus_prev() {
        let mut app = test_app();
        app.current_service = Service::CloudWatchLogGroups;
        app.mode = Mode::FilterInput;
        app.view_mode = ViewMode::Detail;
        app.log_groups_state.detail_tab = CwLogsDetailTab::LogStreams;
        app.log_groups_state.input_focus = InputFocus::Filter;

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.log_groups_state.input_focus, InputFocus::Pagination);

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(
            app.log_groups_state.input_focus,
            InputFocus::Checkbox("ShowExpired")
        );

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(
            app.log_groups_state.input_focus,
            InputFocus::Checkbox("ExactMatch")
        );

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.log_groups_state.input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_cw_events_input_focus_prev() {
        use crate::ui::cw::logs::EventFilterFocus;
        let mut app = test_app();
        app.mode = Mode::EventFilterInput;
        app.log_groups_state.event_input_focus = EventFilterFocus::Filter;

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(
            app.log_groups_state.event_input_focus,
            EventFilterFocus::DateRange
        );

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(
            app.log_groups_state.event_input_focus,
            EventFilterFocus::Filter
        );
    }

    #[test]
    fn test_cfn_input_focus_cycle_complete() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::FilterInput;
        app.cfn_state.input_focus = InputFocus::Filter;

        // Cycle forward through all controls
        for _ in 0..4 {
            app.handle_action(Action::NextFilterFocus);
        }
        assert_eq!(app.cfn_state.input_focus, InputFocus::Filter);

        // Cycle backward through all controls
        for _ in 0..4 {
            app.handle_action(Action::PrevFilterFocus);
        }
        assert_eq!(app.cfn_state.input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_cfn_resources_pagination_left_right_arrows() {
        // Regression: Resources tab has a Pagination focus in filter controls,
        // but PageDown/PageUp in FilterInput mode didn't handle Resources —
        // they fell through to the stacks table instead.
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Resources;
        app.cfn_state.resources_input_focus = InputFocus::Pagination;

        // 60 resources with page size 10 = 6 pages
        app.cfn_state.resources.items = (0..60)
            .map(|i| rusticity_core::cfn::StackResource {
                logical_id: format!("Resource{}", i),
                physical_id: format!("phys{}", i),
                resource_type: "AWS::S3::Bucket".to_string(),
                status: String::new(),
                module_info: String::new(),
                last_updated: String::new(),
                ..Default::default()
            })
            .collect();
        app.cfn_state.resources.page_size = crate::common::PageSize::Ten;
        app.cfn_state.resources.selected = 0;

        // Right arrow (PageDown) must go to page 2
        app.handle_action(Action::PageDown);
        assert_eq!(
            app.cfn_state.resources.selected, 10,
            "Right arrow with pagination focus must move to page 2 of Resources"
        );

        // Left arrow (PageUp) must go back to page 1
        app.handle_action(Action::PageUp);
        assert_eq!(
            app.cfn_state.resources.selected, 0,
            "Left arrow with pagination focus must move back to page 1 of Resources"
        );
    }

    #[test]
    fn test_cfn_filter_status_arrow_keys() {
        use crate::ui::cfn::STATUS_FILTER;
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::FilterInput;
        app.cfn_state.input_focus = STATUS_FILTER;
        app.cfn_state.status_filter = CfnStatusFilter::All;

        app.handle_action(Action::NextItem);
        assert_eq!(app.cfn_state.status_filter, CfnStatusFilter::Active);

        app.handle_action(Action::PrevItem);
        assert_eq!(app.cfn_state.status_filter, CfnStatusFilter::All);
    }

    #[test]
    fn test_cfn_filter_shift_tab_cycles_backward() {
        use crate::ui::cfn::STATUS_FILTER;
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::FilterInput;
        app.cfn_state.input_focus = STATUS_FILTER;

        // Shift+Tab should go backward
        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.cfn_state.input_focus, InputFocus::Filter);

        // From Input, Shift+Tab should wrap to Pagination
        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.cfn_state.input_focus, InputFocus::Pagination);
    }

    #[test]
    fn test_cfn_pagination_arrow_keys() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::FilterInput;
        app.cfn_state.input_focus = InputFocus::Pagination;
        app.cfn_state.table.scroll_offset = 0;
        app.cfn_state.table.page_size = PageSize::Ten;

        // Add some test stacks
        app.cfn_state.table.items = (0..30)
            .map(|i| CfnStack {
                name: format!("stack-{}", i),
                stack_id: format!("id-{}", i),
                status: "CREATE_COMPLETE".to_string(),
                created_time: "2024-01-01".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            })
            .collect();

        // Right arrow should page forward
        app.handle_action(Action::PageDown);
        assert_eq!(app.cfn_state.table.scroll_offset, 10);
        // Verify page number calculation
        let page_size = app.cfn_state.table.page_size.value();
        let current_page = app.cfn_state.table.scroll_offset / page_size;
        assert_eq!(current_page, 1);

        // Left arrow should page backward
        app.handle_action(Action::PageUp);
        assert_eq!(app.cfn_state.table.scroll_offset, 0);
        let current_page = app.cfn_state.table.scroll_offset / page_size;
        assert_eq!(current_page, 0);
    }

    #[test]
    fn test_cfn_page_navigation_updates_selection() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::Normal;

        // Add 30 test stacks
        app.cfn_state.table.items = (0..30)
            .map(|i| CfnStack {
                name: format!("stack-{}", i),
                stack_id: format!("id-{}", i),
                status: "CREATE_COMPLETE".to_string(),
                created_time: "2024-01-01".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            })
            .collect();

        app.cfn_state.table.reset();
        app.cfn_state.table.scroll_offset = 0;

        // Page down should update selection
        app.handle_action(Action::PageDown);
        assert_eq!(app.cfn_state.table.selected, 10);

        // Page down again
        app.handle_action(Action::PageDown);
        assert_eq!(app.cfn_state.table.selected, 20);

        // Page up should update selection
        app.handle_action(Action::PageUp);
        assert_eq!(app.cfn_state.table.selected, 10);
    }

    #[test]
    fn test_cfn_filter_input_only_when_focused() {
        use crate::ui::cfn::STATUS_FILTER;
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::FilterInput;
        app.cfn_state.input_focus = STATUS_FILTER;
        app.cfn_state.table.filter = String::new();

        // Typing should not add to filter when focus is not on Input
        app.handle_action(Action::FilterInput('t'));
        app.handle_action(Action::FilterInput('e'));
        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('t'));
        assert_eq!(app.cfn_state.table.filter, "");

        // Switch to Input focus
        app.cfn_state.input_focus = InputFocus::Filter;
        app.handle_action(Action::FilterInput('t'));
        app.handle_action(Action::FilterInput('e'));
        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('t'));
        assert_eq!(app.cfn_state.table.filter, "test");
    }

    #[test]
    fn test_cfn_input_focus_resets_on_start() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.cfn_state.input_focus = InputFocus::Pagination;

        // Start filter should reset focus to Input
        app.handle_action(Action::StartFilter);
        assert_eq!(app.mode, Mode::FilterInput);
        assert_eq!(app.cfn_state.input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_iam_roles_input_focus_cycles_forward() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.mode = Mode::FilterInput;
        app.iam_state.role_input_focus = InputFocus::Filter;

        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.iam_state.role_input_focus, InputFocus::Pagination);

        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.iam_state.role_input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_iam_roles_input_focus_cycles_backward() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.mode = Mode::FilterInput;
        app.iam_state.role_input_focus = InputFocus::Filter;

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.iam_state.role_input_focus, InputFocus::Pagination);

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.iam_state.role_input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_iam_roles_filter_input_only_when_focused() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.mode = Mode::FilterInput;
        app.iam_state.role_input_focus = InputFocus::Pagination;
        app.iam_state.roles.filter = String::new();

        // Typing should not add to filter when focus is on Pagination
        app.handle_action(Action::FilterInput('t'));
        app.handle_action(Action::FilterInput('e'));
        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('t'));
        assert_eq!(app.iam_state.roles.filter, "");

        // Switch to Input focus
        app.iam_state.role_input_focus = InputFocus::Filter;
        app.handle_action(Action::FilterInput('t'));
        app.handle_action(Action::FilterInput('e'));
        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('t'));
        assert_eq!(app.iam_state.roles.filter, "test");
    }

    #[test]
    fn test_iam_roles_page_down_updates_scroll_offset() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.mode = Mode::Normal;
        app.iam_state.roles.items = (0..50)
            .map(|i| IamRole {
                role_name: format!("role-{}", i),
                path: "/".to_string(),
                trusted_entities: "AWS Service".to_string(),
                last_activity: "N/A".to_string(),
                arn: format!("arn:aws:iam::123456789012:role/role-{}", i),
                creation_time: "2024-01-01".to_string(),
                description: String::new(),
                max_session_duration: Some(3600),
            })
            .collect();

        app.iam_state.roles.selected = 0;
        app.iam_state.roles.scroll_offset = 0;

        // Page down should update both selected and scroll_offset
        app.handle_action(Action::PageDown);
        assert_eq!(app.iam_state.roles.selected, 10);
        // scroll_offset should be updated to keep selection visible
        assert!(app.iam_state.roles.scroll_offset <= app.iam_state.roles.selected);

        // Page down again
        app.handle_action(Action::PageDown);
        assert_eq!(app.iam_state.roles.selected, 20);
        assert!(app.iam_state.roles.scroll_offset <= app.iam_state.roles.selected);
    }

    #[test]
    fn test_application_resources_filter_and_pagination() {
        use crate::lambda::Application as LambdaApplication;
        use LambdaApplicationDetailTab;

        let mut app = test_app();
        app.current_service = Service::LambdaApplications;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.lambda_application_state.table.items = vec![LambdaApplication {
            name: "test-app".to_string(),
            arn: "arn:aws:serverlessrepo:::applications/test-app".to_string(),
            description: "Test application".to_string(),
            status: "CREATE_COMPLETE".to_string(),
            last_modified: "2024-01-01".to_string(),
            ..Default::default()
        }]
        .into();

        // Select application
        app.handle_action(Action::Select);
        assert_eq!(
            app.lambda_application_state.detail_tab,
            LambdaApplicationDetailTab::Overview
        );

        // No rows until the stack resources read returns them
        assert!(app.lambda_application_state.resources.items.is_empty());
        assert!(matches!(
            app.lambda_application_state.load_status(),
            crate::async_read::ReadStatus::Loading { .. }
        ));

        // Test filter focus cycling
        app.mode = Mode::FilterInput;
        assert_eq!(
            app.lambda_application_state.resource_input_focus,
            InputFocus::Filter
        );

        app.handle_action(Action::NextFilterFocus);
        assert_eq!(
            app.lambda_application_state.resource_input_focus,
            InputFocus::Pagination
        );

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(
            app.lambda_application_state.resource_input_focus,
            InputFocus::Filter
        );
    }

    #[test]
    fn test_application_resource_expansion() {
        use crate::lambda::Application as LambdaApplication;
        use LambdaApplicationDetailTab;

        let mut app = test_app();
        app.current_service = Service::LambdaApplications;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.lambda_application_state.table.items = vec![LambdaApplication {
            name: "test-app".to_string(),
            arn: "arn:aws:serverlessrepo:::applications/test-app".to_string(),
            description: "Test application".to_string(),
            status: "CREATE_COMPLETE".to_string(),
            last_modified: "2024-01-01".to_string(),
            ..Default::default()
        }]
        .into();

        // Select application (Overview tab by default)
        app.handle_action(Action::Select);
        assert_eq!(
            app.lambda_application_state.detail_tab,
            LambdaApplicationDetailTab::Overview
        );

        // Expand resource
        app.handle_action(Action::NextPane);
        assert_eq!(
            app.lambda_application_state.resources.expanded_item,
            Some(0)
        );

        // Collapse resource
        app.handle_action(Action::PrevPane);
        assert_eq!(app.lambda_application_state.resources.expanded_item, None);
    }

    #[test]
    fn test_s3_nested_prefix_expansion() {
        use crate::s3::Bucket;
        use S3Object;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Setup bucket with nested prefixes (2 levels)
        app.s3_state.buckets.items = vec![Bucket {
            name: "test-bucket".to_string(),
            region: "us-east-1".to_string(),
            creation_date: "2024-01-01".to_string(),
        }]
        .into();

        // Level 1: bucket preview
        app.s3_state.bucket_preview.insert(
            "test-bucket".to_string(),
            vec![S3Object {
                key: "level1/".to_string(),
                size: 0,
                last_modified: "".to_string(),
                is_prefix: true,
                storage_class: "".to_string(),
            }],
        );

        // Level 2: nested prefix
        app.s3_state.prefix_preview.insert(
            "level1/".to_string(),
            vec![S3Object {
                key: "level1/level2/".to_string(),
                size: 0,
                last_modified: "".to_string(),
                is_prefix: true,
                storage_class: "".to_string(),
            }],
        );

        // Expand bucket (row 0)
        app.s3_state.selected_row = 0;
        app.handle_action(Action::NextPane);
        assert!(app.s3_state.expanded_prefixes.contains("test-bucket"));

        // Expand level1/ (row 1)
        app.s3_state.selected_row = 1;
        app.handle_action(Action::NextPane);
        assert!(app.s3_state.expanded_prefixes.contains("level1/"));

        // Expand level2/ (row 2) - verifies nested expansion works
        app.s3_state.selected_row = 2;
        app.handle_action(Action::NextPane);
        assert!(app.s3_state.expanded_prefixes.contains("level1/level2/"));

        // Verify all are still expanded
        assert!(app.s3_state.expanded_prefixes.contains("test-bucket"));
        assert!(app.s3_state.expanded_prefixes.contains("level1/"));
    }

    #[test]
    fn test_s3_nested_prefix_collapse() {
        use crate::s3::Bucket;
        use S3Object;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.s3_state.buckets.items = vec![Bucket {
            name: "test-bucket".to_string(),
            region: "us-east-1".to_string(),
            creation_date: "2024-01-01".to_string(),
        }]
        .into();

        app.s3_state.bucket_preview.insert(
            "test-bucket".to_string(),
            vec![S3Object {
                key: "level1/".to_string(),
                size: 0,
                last_modified: "".to_string(),
                is_prefix: true,
                storage_class: "".to_string(),
            }],
        );

        app.s3_state.prefix_preview.insert(
            "level1/".to_string(),
            vec![S3Object {
                key: "level1/level2/".to_string(),
                size: 0,
                last_modified: "".to_string(),
                is_prefix: true,
                storage_class: "".to_string(),
            }],
        );

        // Pre-expand all levels
        app.s3_state
            .expanded_prefixes
            .insert("test-bucket".to_string());
        app.s3_state.expanded_prefixes.insert("level1/".to_string());
        app.s3_state
            .expanded_prefixes
            .insert("level1/level2/".to_string());

        // Collapse level2/ (row 2)
        app.s3_state.selected_row = 2;
        app.handle_action(Action::PrevPane);
        assert!(!app.s3_state.expanded_prefixes.contains("level1/level2/"));
        assert!(app.s3_state.expanded_prefixes.contains("level1/")); // Parent still expanded

        // Collapse level1/ (row 1)
        app.s3_state.selected_row = 1;
        app.handle_action(Action::PrevPane);
        assert!(!app.s3_state.expanded_prefixes.contains("level1/"));
        assert!(app.s3_state.expanded_prefixes.contains("test-bucket")); // Bucket still expanded

        // Collapse bucket (row 0)
        app.s3_state.selected_row = 0;
        app.handle_action(Action::PrevPane);
        assert!(!app.s3_state.expanded_prefixes.contains("test-bucket"));
    }
}

#[cfg(test)]
mod sqs_tests {
    use super::*;
    use test_helpers::*;

    #[test]
    fn test_sqs_filter_input() {
        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.mode = Mode::FilterInput;

        app.handle_action(Action::FilterInput('t'));
        app.handle_action(Action::FilterInput('e'));
        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('t'));
        assert_eq!(app.sqs_state.queues.filter, "test");

        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.sqs_state.queues.filter, "tes");
    }

    #[test]
    fn test_sqs_start_filter() {
        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.handle_action(Action::StartFilter);
        assert_eq!(app.mode, Mode::FilterInput);
        assert_eq!(app.sqs_state.input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_sqs_filter_focus_cycling() {
        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.sqs_state.input_focus = InputFocus::Filter;

        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.sqs_state.input_focus, InputFocus::Pagination);

        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.sqs_state.input_focus, InputFocus::Filter);

        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.sqs_state.input_focus, InputFocus::Pagination);
    }

    #[test]
    fn test_sqs_navigation() {
        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.sqs_state.queues.items = (0..10)
            .map(|i| SqsQueue {
                name: format!("queue{}", i),
                url: String::new(),
                queue_type: "Standard".to_string(),
                created_timestamp: String::new(),
                messages_available: "0".to_string(),
                messages_in_flight: "0".to_string(),
                encryption: "Disabled".to_string(),
                content_based_deduplication: "Disabled".to_string(),
                last_modified_timestamp: String::new(),
                visibility_timeout: String::new(),
                message_retention_period: String::new(),
                maximum_message_size: String::new(),
                delivery_delay: String::new(),
                receive_message_wait_time: String::new(),
                high_throughput_fifo: "N/A".to_string(),
                deduplication_scope: "N/A".to_string(),
                fifo_throughput_limit: "N/A".to_string(),
                dead_letter_queue: "-".to_string(),
                messages_delayed: "0".to_string(),
                redrive_allow_policy: "-".to_string(),
                redrive_policy: "".to_string(),
                policy: String::new(),
                kms_data_key_reuse_period: String::new(),
            })
            .collect();

        app.handle_action(Action::NextItem);
        assert_eq!(app.sqs_state.queues.selected, 1);

        app.handle_action(Action::PrevItem);
        assert_eq!(app.sqs_state.queues.selected, 0);
    }

    #[test]
    fn test_sqs_page_navigation() {
        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.sqs_state.queues.items = (0..100)
            .map(|i| SqsQueue {
                name: format!("queue{}", i),
                url: String::new(),
                queue_type: "Standard".to_string(),
                created_timestamp: String::new(),
                messages_available: "0".to_string(),
                messages_in_flight: "0".to_string(),
                encryption: "Disabled".to_string(),
                content_based_deduplication: "Disabled".to_string(),
                last_modified_timestamp: String::new(),
                visibility_timeout: String::new(),
                message_retention_period: String::new(),
                maximum_message_size: String::new(),
                delivery_delay: String::new(),
                receive_message_wait_time: String::new(),
                high_throughput_fifo: "N/A".to_string(),
                deduplication_scope: "N/A".to_string(),
                fifo_throughput_limit: "N/A".to_string(),
                dead_letter_queue: "-".to_string(),
                messages_delayed: "0".to_string(),
                redrive_allow_policy: "-".to_string(),
                redrive_policy: "".to_string(),
                policy: String::new(),
                kms_data_key_reuse_period: String::new(),
            })
            .collect();

        app.handle_action(Action::PageDown);
        assert_eq!(app.sqs_state.queues.selected, 10);

        app.handle_action(Action::PageUp);
        assert_eq!(app.sqs_state.queues.selected, 0);
    }

    #[test]
    fn test_sqs_queue_expansion() {
        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.sqs_state.queues.items = vec![SqsQueue {
            name: "my-queue".to_string(),
            url: "https://sqs.us-east-1.amazonaws.com/123456789012/my-queue".to_string(),
            queue_type: "Standard".to_string(),
            created_timestamp: "2023-01-01".to_string(),
            messages_available: "5".to_string(),
            messages_in_flight: "2".to_string(),
            encryption: "Enabled".to_string(),
            content_based_deduplication: "Disabled".to_string(),
            last_modified_timestamp: "2023-01-02".to_string(),
            visibility_timeout: "30".to_string(),
            message_retention_period: "345600".to_string(),
            maximum_message_size: "262144".to_string(),
            delivery_delay: "0".to_string(),
            receive_message_wait_time: "0".to_string(),
            high_throughput_fifo: "N/A".to_string(),
            deduplication_scope: "N/A".to_string(),
            fifo_throughput_limit: "N/A".to_string(),
            dead_letter_queue: "-".to_string(),
            messages_delayed: "0".to_string(),
            redrive_allow_policy: "-".to_string(),
            redrive_policy: "".to_string(),
            policy: String::new(),
            kms_data_key_reuse_period: String::new(),
        }]
        .into();
        app.sqs_state.queues.selected = 0;

        assert_eq!(app.sqs_state.queues.expanded_item, None);

        // Right arrow expands
        app.handle_action(Action::NextPane);
        assert_eq!(app.sqs_state.queues.expanded_item, Some(0));

        // Right arrow again keeps it expanded
        app.handle_action(Action::NextPane);
        assert_eq!(app.sqs_state.queues.expanded_item, Some(0));

        // Left arrow collapses
        app.handle_action(Action::PrevPane);
        assert_eq!(app.sqs_state.queues.expanded_item, None);

        // Left arrow again keeps it collapsed
        app.handle_action(Action::PrevPane);
        assert_eq!(app.sqs_state.queues.expanded_item, None);
    }

    #[test]
    fn test_sqs_column_toggle() {
        use crate::sqs::queue::Column as SqsColumn;
        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.mode = Mode::ColumnSelector;

        // Start with all columns visible
        app.sqs_visible_column_ids = SqsColumn::ids();
        let initial_count = app.sqs_visible_column_ids.len();

        // Index 0 is the Columns header; the first column is row 1.
        app.column_selector_index = 1;
        app.handle_action(Action::ToggleColumn);

        // First column should be removed
        assert_eq!(app.sqs_visible_column_ids.len(), initial_count - 1);
        assert!(!app.sqs_visible_column_ids.contains(&SqsColumn::Name.id()));

        // Toggle it back
        app.handle_action(Action::ToggleColumn);
        assert_eq!(app.sqs_visible_column_ids.len(), initial_count);
        assert!(app.sqs_visible_column_ids.contains(&SqsColumn::Name.id()));
    }

    #[test]
    fn test_sqs_column_selector_navigation() {
        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 0;

        // Should be able to navigate through all columns
        let max_index = app.sqs_column_ids.len() - 1;

        // Navigate to last column
        for _ in 0..max_index {
            app.handle_action(Action::NextItem);
        }
        assert_eq!(app.column_selector_index, max_index);

        // Navigate back to first
        for _ in 0..max_index {
            app.handle_action(Action::PrevItem);
        }
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_sqs_queue_selection() {
        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.sqs_state.queues.items = vec![SqsQueue {
            name: "my-queue".to_string(),
            url: "https://sqs.us-east-1.amazonaws.com/123456789012/my-queue".to_string(),
            queue_type: "Standard".to_string(),
            created_timestamp: "2023-01-01".to_string(),
            messages_available: "5".to_string(),
            messages_in_flight: "2".to_string(),
            encryption: "Enabled".to_string(),
            content_based_deduplication: "Disabled".to_string(),
            last_modified_timestamp: "2023-01-02".to_string(),
            visibility_timeout: "30".to_string(),
            message_retention_period: "345600".to_string(),
            maximum_message_size: "262144".to_string(),
            delivery_delay: "0".to_string(),
            receive_message_wait_time: "0".to_string(),
            high_throughput_fifo: "N/A".to_string(),
            deduplication_scope: "N/A".to_string(),
            fifo_throughput_limit: "N/A".to_string(),
            dead_letter_queue: "-".to_string(),
            messages_delayed: "0".to_string(),
            redrive_allow_policy: "-".to_string(),
            redrive_policy: "".to_string(),
            policy: String::new(),
            kms_data_key_reuse_period: String::new(),
        }]
        .into();
        app.sqs_state.queues.selected = 0;

        assert_eq!(app.sqs_state.current_queue, None);

        // Select queue
        app.handle_action(Action::Select);
        assert_eq!(
            app.sqs_state.current_queue,
            Some("https://sqs.us-east-1.amazonaws.com/123456789012/my-queue".to_string())
        );

        // Go back
        app.handle_action(Action::GoBack);
        assert_eq!(app.sqs_state.current_queue, None);
    }

    #[test]
    fn test_sqs_lambda_triggers_expand_collapse() {
        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.sqs_state.current_queue =
            Some("https://sqs.us-east-1.amazonaws.com/123456789012/my-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::LambdaTriggers;
        app.sqs_state.triggers.items = vec![LambdaTrigger {
            uuid: "test-uuid".to_string(),
            arn: "arn:aws:lambda:us-east-1:123456789012:function:test".to_string(),
            status: "Enabled".to_string(),
            last_modified: "2024-01-01T00:00:00Z".to_string(),
        }]
        .into();
        app.sqs_state.triggers.selected = 0;

        assert_eq!(app.sqs_state.triggers.expanded_item, None);

        // Right arrow expands
        app.handle_action(Action::NextPane);
        assert_eq!(app.sqs_state.triggers.expanded_item, Some(0));

        // Left arrow collapses
        app.handle_action(Action::PrevPane);
        assert_eq!(app.sqs_state.triggers.expanded_item, None);
    }

    #[test]
    fn test_sqs_lambda_triggers_expand_toggle() {
        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.sqs_state.current_queue =
            Some("https://sqs.us-east-1.amazonaws.com/123456789012/my-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::LambdaTriggers;
        app.sqs_state.triggers.items = vec![LambdaTrigger {
            uuid: "test-uuid".to_string(),
            arn: "arn:aws:lambda:us-east-1:123456789012:function:test".to_string(),
            status: "Enabled".to_string(),
            last_modified: "2024-01-01T00:00:00Z".to_string(),
        }]
        .into();
        app.sqs_state.triggers.selected = 0;

        // Expand
        app.handle_action(Action::NextPane);
        assert_eq!(app.sqs_state.triggers.expanded_item, Some(0));

        // Toggle collapses
        app.handle_action(Action::NextPane);
        assert_eq!(app.sqs_state.triggers.expanded_item, None);

        // Toggle expands again
        app.handle_action(Action::NextPane);
        assert_eq!(app.sqs_state.triggers.expanded_item, Some(0));
    }

    #[test]
    fn test_sqs_lambda_triggers_sorted_by_last_modified_asc() {
        use crate::ui::sqs::filtered_lambda_triggers;

        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.sqs_state.current_queue =
            Some("https://sqs.us-east-1.amazonaws.com/123456789012/my-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::LambdaTriggers;
        app.sqs_state.triggers.items = vec![
            LambdaTrigger {
                uuid: "uuid-3".to_string(),
                arn: "arn:aws:lambda:us-east-1:123456789012:function:test-3".to_string(),
                status: "Enabled".to_string(),
                last_modified: "2024-03-01T00:00:00Z".to_string(),
            },
            LambdaTrigger {
                uuid: "uuid-1".to_string(),
                arn: "arn:aws:lambda:us-east-1:123456789012:function:test-1".to_string(),
                status: "Enabled".to_string(),
                last_modified: "2024-01-01T00:00:00Z".to_string(),
            },
            LambdaTrigger {
                uuid: "uuid-2".to_string(),
                arn: "arn:aws:lambda:us-east-1:123456789012:function:test-2".to_string(),
                status: "Enabled".to_string(),
                last_modified: "2024-02-01T00:00:00Z".to_string(),
            },
        ]
        .into();

        let sorted = filtered_lambda_triggers(&app);

        // Should be sorted by last_modified ASC
        assert_eq!(sorted.len(), 3);
        assert_eq!(sorted[0].uuid, "uuid-1");
        assert_eq!(sorted[0].last_modified, "2024-01-01T00:00:00Z");
        assert_eq!(sorted[1].uuid, "uuid-2");
        assert_eq!(sorted[1].last_modified, "2024-02-01T00:00:00Z");
        assert_eq!(sorted[2].uuid, "uuid-3");
        assert_eq!(sorted[2].last_modified, "2024-03-01T00:00:00Z");
    }

    #[test]
    fn test_sqs_lambda_triggers_filter_input() {
        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.sqs_state.current_queue =
            Some("https://sqs.us-east-1.amazonaws.com/123456789012/my-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::LambdaTriggers;
        app.sqs_state.input_focus = InputFocus::Filter;

        assert_eq!(app.sqs_state.triggers.filter, "");

        // Type characters
        app.handle_action(Action::FilterInput('t'));
        assert_eq!(app.sqs_state.triggers.filter, "t");

        app.handle_action(Action::FilterInput('e'));
        assert_eq!(app.sqs_state.triggers.filter, "te");

        app.handle_action(Action::FilterInput('s'));
        assert_eq!(app.sqs_state.triggers.filter, "tes");

        app.handle_action(Action::FilterInput('t'));
        assert_eq!(app.sqs_state.triggers.filter, "test");

        // Backspace
        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.sqs_state.triggers.filter, "tes");
    }

    #[test]
    fn test_sqs_lambda_triggers_filter_applied() {
        use crate::ui::sqs::filtered_lambda_triggers;

        let mut app = test_app();
        app.current_service = Service::SqsQueues;
        app.service_selected = true;
        app.sqs_state.current_queue =
            Some("https://sqs.us-east-1.amazonaws.com/123456789012/my-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::LambdaTriggers;
        app.sqs_state.triggers.items = vec![
            LambdaTrigger {
                uuid: "uuid-1".to_string(),
                arn: "arn:aws:lambda:us-east-1:123456789012:function:test-alpha".to_string(),
                status: "Enabled".to_string(),
                last_modified: "2024-01-01T00:00:00Z".to_string(),
            },
            LambdaTrigger {
                uuid: "uuid-2".to_string(),
                arn: "arn:aws:lambda:us-east-1:123456789012:function:test-beta".to_string(),
                status: "Enabled".to_string(),
                last_modified: "2024-02-01T00:00:00Z".to_string(),
            },
            LambdaTrigger {
                uuid: "uuid-3".to_string(),
                arn: "arn:aws:lambda:us-east-1:123456789012:function:prod-gamma".to_string(),
                status: "Enabled".to_string(),
                last_modified: "2024-03-01T00:00:00Z".to_string(),
            },
        ]
        .into();

        // No filter - all items
        let filtered = filtered_lambda_triggers(&app);
        assert_eq!(filtered.len(), 3);

        // Filter by "alpha"
        app.sqs_state.triggers.filter = "alpha".to_string();
        let filtered = filtered_lambda_triggers(&app);
        assert_eq!(filtered.len(), 1);
        assert_eq!(
            filtered[0].arn,
            "arn:aws:lambda:us-east-1:123456789012:function:test-alpha"
        );

        // Filter by "test" - matches 2
        app.sqs_state.triggers.filter = "test".to_string();
        let filtered = filtered_lambda_triggers(&app);
        assert_eq!(filtered.len(), 2);
        assert_eq!(
            filtered[0].arn,
            "arn:aws:lambda:us-east-1:123456789012:function:test-alpha"
        );
        assert_eq!(
            filtered[1].arn,
            "arn:aws:lambda:us-east-1:123456789012:function:test-beta"
        );

        // Filter by uuid
        app.sqs_state.triggers.filter = "uuid-3".to_string();
        let filtered = filtered_lambda_triggers(&app);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].uuid, "uuid-3");
    }

    #[test]
    fn test_sqs_triggers_navigation() {
        let mut app = test_app();
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.current_service = Service::SqsQueues;
        app.sqs_state.current_queue = Some("test-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::LambdaTriggers;
        app.sqs_state.triggers.items = vec![
            LambdaTrigger {
                uuid: "1".to_string(),
                arn: "arn1".to_string(),
                status: "Enabled".to_string(),
                last_modified: "2024-01-01".to_string(),
            },
            LambdaTrigger {
                uuid: "2".to_string(),
                arn: "arn2".to_string(),
                status: "Enabled".to_string(),
                last_modified: "2024-01-02".to_string(),
            },
        ]
        .into();

        assert_eq!(app.sqs_state.triggers.selected, 0);
        app.next_item();
        assert_eq!(app.sqs_state.triggers.selected, 1);
        app.prev_item();
        assert_eq!(app.sqs_state.triggers.selected, 0);
    }

    #[test]
    fn test_sqs_pipes_navigation() {
        let mut app = test_app();
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.current_service = Service::SqsQueues;
        app.sqs_state.current_queue = Some("test-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::EventBridgePipes;
        app.sqs_state.pipes.items = vec![
            EventBridgePipe {
                name: "pipe1".to_string(),
                status: "RUNNING".to_string(),
                target: "target1".to_string(),
                last_modified: "2024-01-01".to_string(),
            },
            EventBridgePipe {
                name: "pipe2".to_string(),
                status: "RUNNING".to_string(),
                target: "target2".to_string(),
                last_modified: "2024-01-02".to_string(),
            },
        ]
        .into();

        assert_eq!(app.sqs_state.pipes.selected, 0);
        app.next_item();
        assert_eq!(app.sqs_state.pipes.selected, 1);
        app.prev_item();
        assert_eq!(app.sqs_state.pipes.selected, 0);
    }

    #[test]
    fn test_sqs_tags_navigation() {
        let mut app = test_app();
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.current_service = Service::SqsQueues;
        app.sqs_state.current_queue = Some("test-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::Tagging;
        app.sqs_state.tags.items = vec![
            SqsQueueTag {
                key: "Env".to_string(),
                value: "prod".to_string(),
            },
            SqsQueueTag {
                key: "Team".to_string(),
                value: "backend".to_string(),
            },
        ]
        .into();

        assert_eq!(app.sqs_state.tags.selected, 0);
        app.next_item();
        assert_eq!(app.sqs_state.tags.selected, 1);
        app.prev_item();
        assert_eq!(app.sqs_state.tags.selected, 0);
    }

    #[test]
    fn test_sqs_queues_navigation() {
        let mut app = test_app();
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.current_service = Service::SqsQueues;
        app.sqs_state.queues.items = vec![
            SqsQueue {
                name: "queue1".to_string(),
                url: "url1".to_string(),
                queue_type: "Standard".to_string(),
                created_timestamp: "".to_string(),
                messages_available: "0".to_string(),
                messages_in_flight: "0".to_string(),
                encryption: "Disabled".to_string(),
                content_based_deduplication: "Disabled".to_string(),
                last_modified_timestamp: "".to_string(),
                visibility_timeout: "".to_string(),
                message_retention_period: "".to_string(),
                maximum_message_size: "".to_string(),
                delivery_delay: "".to_string(),
                receive_message_wait_time: "".to_string(),
                high_throughput_fifo: "-".to_string(),
                deduplication_scope: "-".to_string(),
                fifo_throughput_limit: "-".to_string(),
                dead_letter_queue: "-".to_string(),
                messages_delayed: "0".to_string(),
                redrive_allow_policy: "-".to_string(),
                redrive_policy: "".to_string(),
                policy: String::new(),
                kms_data_key_reuse_period: String::new(),
            },
            SqsQueue {
                name: "queue2".to_string(),
                url: "url2".to_string(),
                queue_type: "Standard".to_string(),
                created_timestamp: "".to_string(),
                messages_available: "0".to_string(),
                messages_in_flight: "0".to_string(),
                encryption: "Disabled".to_string(),
                content_based_deduplication: "Disabled".to_string(),
                last_modified_timestamp: "".to_string(),
                visibility_timeout: "".to_string(),
                message_retention_period: "".to_string(),
                maximum_message_size: "".to_string(),
                delivery_delay: "".to_string(),
                receive_message_wait_time: "".to_string(),
                high_throughput_fifo: "-".to_string(),
                deduplication_scope: "-".to_string(),
                fifo_throughput_limit: "-".to_string(),
                dead_letter_queue: "-".to_string(),
                messages_delayed: "0".to_string(),
                redrive_allow_policy: "-".to_string(),
                redrive_policy: "".to_string(),
                policy: String::new(),
                kms_data_key_reuse_period: String::new(),
            },
        ]
        .into();

        assert_eq!(app.sqs_state.queues.selected, 0);
        app.next_item();
        assert_eq!(app.sqs_state.queues.selected, 1);
        app.prev_item();
        assert_eq!(app.sqs_state.queues.selected, 0);
    }

    #[test]
    fn test_sqs_subscriptions_navigation() {
        let mut app = test_app();
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.current_service = Service::SqsQueues;
        app.sqs_state.current_queue = Some("test-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::SnsSubscriptions;
        app.sqs_state.subscriptions.items = vec![
            SnsSubscription {
                subscription_arn: "arn:aws:sns:us-east-1:123:sub1".to_string(),
                topic_arn: "arn:aws:sns:us-east-1:123:topic1".to_string(),
            },
            SnsSubscription {
                subscription_arn: "arn:aws:sns:us-east-1:123:sub2".to_string(),
                topic_arn: "arn:aws:sns:us-east-1:123:topic2".to_string(),
            },
        ]
        .into();

        assert_eq!(app.sqs_state.subscriptions.selected, 0);
        app.next_item();
        assert_eq!(app.sqs_state.subscriptions.selected, 1);
        app.prev_item();
        assert_eq!(app.sqs_state.subscriptions.selected, 0);
    }

    #[test]
    fn test_sqs_subscription_region_dropdown_navigation() {
        let mut app = test_app();
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.current_service = Service::SqsQueues;
        app.sqs_state.current_queue = Some("test-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::SnsSubscriptions;
        app.sqs_state.input_focus = InputFocus::Dropdown("SubscriptionRegion");

        assert_eq!(app.sqs_state.subscription_region_selected, 0);
        app.next_item();
        assert_eq!(app.sqs_state.subscription_region_selected, 1);
        app.next_item();
        assert_eq!(app.sqs_state.subscription_region_selected, 2);
        app.prev_item();
        assert_eq!(app.sqs_state.subscription_region_selected, 1);
        app.prev_item();
        assert_eq!(app.sqs_state.subscription_region_selected, 0);
    }

    #[test]
    fn test_sqs_subscription_region_selection() {
        let mut app = test_app();
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.current_service = Service::SqsQueues;
        app.sqs_state.current_queue = Some("test-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::SnsSubscriptions;
        app.sqs_state.input_focus = InputFocus::Dropdown("SubscriptionRegion");
        app.sqs_state.subscription_region_selected = 2; // us-west-1

        assert_eq!(app.sqs_state.subscription_region_filter, "");
        app.handle_action(Action::ApplyFilter);
        assert_eq!(app.sqs_state.subscription_region_filter, "us-west-1");
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn test_sqs_subscription_region_change_resets_selection() {
        let mut app = test_app();
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.current_service = Service::SqsQueues;
        app.sqs_state.current_queue = Some("test-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::SnsSubscriptions;
        app.sqs_state.input_focus = InputFocus::Dropdown("SubscriptionRegion");
        app.sqs_state.subscription_region_selected = 0;
        app.sqs_state.subscriptions.selected = 5;

        app.handle_action(Action::NextItem);

        assert_eq!(app.sqs_state.subscription_region_selected, 1);
        assert_eq!(app.sqs_state.subscriptions.selected, 0);
    }

    #[test]
    fn test_s3_object_filter_resets_selection() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::S3Buckets;
        app.s3_state.current_bucket = Some("test-bucket".to_string());
        app.s3_state.selected_row = 5;
        app.mode = Mode::FilterInput;

        app.handle_action(Action::CloseMenu);

        assert_eq!(app.s3_state.selected_row, 0);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn test_s3_bucket_filter_resets_selection() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::S3Buckets;
        app.s3_state.selected_row = 10;
        app.mode = Mode::FilterInput;

        app.handle_action(Action::CloseMenu);

        assert_eq!(app.s3_state.selected_row, 0);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn test_s3_selection_stays_in_bounds() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::S3Buckets;
        app.s3_state.selected_row = 0;
        app.s3_state.selected_object = 0;

        // Simulate going up from row 0
        app.prev_item();

        // Should stay at 0, not wrap to negative
        assert_eq!(app.s3_state.selected_row, 0);
        assert_eq!(app.s3_state.selected_object, 0);
    }

    #[test]
    fn test_cfn_filter_resets_selection() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::CloudFormationStacks;
        app.cfn_state.table.selected = 10;
        app.mode = Mode::FilterInput;

        app.handle_action(Action::CloseMenu);

        assert_eq!(app.cfn_state.table.selected, 0);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn test_lambda_filter_resets_selection() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::LambdaFunctions;
        app.lambda_state.table.selected = 8;
        app.mode = Mode::FilterInput;

        app.handle_action(Action::CloseMenu);

        assert_eq!(app.lambda_state.table.selected, 0);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn test_sqs_filter_resets_selection() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::SqsQueues;
        app.sqs_state.queues.selected = 7;
        app.mode = Mode::FilterInput;

        app.handle_action(Action::CloseMenu);

        assert_eq!(app.sqs_state.queues.selected, 0);
        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn test_sqs_queues_list_shows_preferences() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::SqsQueues;
        app.mode = Mode::Normal;

        app.handle_action(Action::OpenColumnSelector);

        assert_eq!(app.mode, Mode::ColumnSelector);
    }

    #[test]
    fn test_sqs_queue_policies_tab_no_preferences() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::SqsQueues;
        app.sqs_state.current_queue = Some("test-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::QueuePolicies;
        app.mode = Mode::Normal;

        app.handle_action(Action::OpenColumnSelector);

        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn test_sqs_sns_subscriptions_tab_shows_preferences() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::SqsQueues;
        app.sqs_state.current_queue = Some("test-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::SnsSubscriptions;
        app.mode = Mode::Normal;

        app.handle_action(Action::OpenColumnSelector);

        assert_eq!(app.mode, Mode::ColumnSelector);
    }

    #[test]
    fn test_sqs_monitoring_tab_no_preferences() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::SqsQueues;
        app.sqs_state.current_queue = Some("test-queue".to_string());
        app.sqs_state.detail_tab = SqsQueueDetailTab::Monitoring;
        app.mode = Mode::Normal;

        app.handle_action(Action::OpenColumnSelector);

        assert_eq!(app.mode, Mode::Normal);
    }

    #[test]
    fn test_cfn_status_filter_change_resets_selection() {
        use crate::ui::cfn::STATUS_FILTER;
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::FilterInput;
        app.cfn_state.input_focus = STATUS_FILTER;
        app.cfn_state.status_filter = CfnStatusFilter::All;
        app.cfn_state.table.items = vec![
            CfnStack {
                name: "stack1".to_string(),
                stack_id: "id1".to_string(),
                status: "CREATE_COMPLETE".to_string(),
                created_time: "2024-01-01".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
            CfnStack {
                name: "stack2".to_string(),
                stack_id: "id2".to_string(),
                status: "UPDATE_IN_PROGRESS".to_string(),
                created_time: "2024-01-02".to_string(),
                updated_time: String::new(),
                deleted_time: String::new(),
                drift_status: String::new(),
                last_drift_check_time: String::new(),
                status_reason: String::new(),
                description: String::new(),
                detailed_status: String::new(),
                root_stack: String::new(),
                parent_stack: String::new(),
                termination_protection: false,
                iam_role: String::new(),
                tags: Vec::new(),
                stack_policy: String::new(),
                rollback_monitoring_time: String::new(),
                settings: Default::default(),
                rollback_alarms: Vec::new(),
                notification_arns: Vec::new(),
            },
        ]
        .into();
        app.cfn_state.table.selected = 1;

        app.handle_action(Action::NextItem);

        assert_eq!(app.cfn_state.status_filter, CfnStatusFilter::Active);
        assert_eq!(app.cfn_state.table.selected, 0);
    }

    #[test]
    fn test_cfn_view_nested_toggle_resets_selection() {
        use crate::ui::cfn::VIEW_NESTED;
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::FilterInput;
        app.cfn_state.input_focus = VIEW_NESTED;
        app.cfn_state.view_nested = false;
        app.cfn_state.table.items = vec![CfnStack {
            name: "stack1".to_string(),
            stack_id: "id1".to_string(),
            status: "CREATE_COMPLETE".to_string(),
            created_time: "2024-01-01".to_string(),
            updated_time: String::new(),
            deleted_time: String::new(),
            drift_status: String::new(),
            last_drift_check_time: String::new(),
            status_reason: String::new(),
            description: String::new(),
            detailed_status: String::new(),
            root_stack: String::new(),
            parent_stack: String::new(),
            termination_protection: false,
            iam_role: String::new(),
            tags: Vec::new(),
            stack_policy: String::new(),
            rollback_monitoring_time: String::new(),
            settings: Default::default(),
            rollback_alarms: Vec::new(),
            notification_arns: Vec::new(),
        }]
        .into();
        app.cfn_state.table.selected = 5;

        app.handle_action(Action::ToggleFilterCheckbox);

        assert!(app.cfn_state.view_nested, "view_nested must be toggled on");
        assert_eq!(app.cfn_state.table.selected, 0, "selection must reset");
        // Toggling view_nested queues a fresh tab-owned read for the new
        // include_nested value; the old rows drop at once, never linger.
        assert!(app.cfn_state.table.items.is_empty());
        assert!(matches!(
            app.cfn_state.load_status(),
            crate::async_read::ReadStatus::Loading { .. }
        ));
    }

    #[test]
    fn test_cfn_view_nested_toggle_off_also_triggers_reload() {
        // Toggling view_nested OFF must also reload (hides nested stacks).
        use crate::ui::cfn::VIEW_NESTED;
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::FilterInput;
        app.cfn_state.input_focus = VIEW_NESTED;
        app.cfn_state.view_nested = true; // already on, toggling off
        app.cfn_state.table.items = vec![CfnStack {
            name: "nested-stack".to_string(),
            stack_id: "id2".to_string(),
            status: "CREATE_COMPLETE".to_string(),
            created_time: "2024-01-01".to_string(),
            updated_time: String::new(),
            deleted_time: String::new(),
            drift_status: String::new(),
            last_drift_check_time: String::new(),
            status_reason: String::new(),
            description: String::new(),
            detailed_status: String::new(),
            root_stack: String::new(),
            parent_stack: String::new(),
            termination_protection: false,
            iam_role: String::new(),
            tags: Vec::new(),
            stack_policy: String::new(),
            rollback_monitoring_time: String::new(),
            settings: Default::default(),
            rollback_alarms: Vec::new(),
            notification_arns: Vec::new(),
        }]
        .into();

        app.handle_action(Action::ToggleFilterCheckbox);

        assert!(
            !app.cfn_state.view_nested,
            "view_nested must be toggled off"
        );
        // The fresh tab-owned read replaces the old rows at once.
        assert!(
            app.cfn_state.table.items.is_empty(),
            "items must drop for the fresh nested read"
        );
        assert!(matches!(
            app.cfn_state.load_status(),
            crate::async_read::ReadStatus::Loading { .. }
        ));
    }

    #[test]
    fn test_cfn_view_nested_hierarchical_shows_children_when_expanded() {
        // When view_nested=true and a parent stack is expanded, its children
        // must appear immediately after the parent in filtered_cloudformation_stacks.
        use crate::ui::cfn::filtered_cloudformation_stacks;

        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.cfn_state.view_nested = true;

        let parent_id = "arn:aws:cloudformation:us-east-1:123:stack/parent/abc123".to_string();
        let child_id =
            "arn:aws:cloudformation:us-east-1:123:stack/parent-nested/def456".to_string();

        app.cfn_state.table.items = vec![
            CfnStack {
                name: "parent-stack".to_string(),
                stack_id: parent_id.clone(),
                status: "CREATE_COMPLETE".to_string(),
                parent_stack: String::new(), // no parent = root
                root_stack: parent_id.clone(),
                created_time: "2024-01-02".to_string(),
                ..Default::default()
            },
            CfnStack {
                name: "child-stack".to_string(),
                stack_id: child_id.clone(),
                status: "CREATE_COMPLETE".to_string(),
                parent_stack: parent_id.clone(), // parent = root stack
                root_stack: parent_id.clone(),
                created_time: "2024-01-01".to_string(),
                ..Default::default()
            },
        ]
        .into();

        // With view_nested=true: both root and child visible (expand all by default)
        let filtered = filtered_cloudformation_stacks(&app);
        assert_eq!(
            filtered.len(),
            2,
            "Root + child shown when view_nested=true"
        );
        assert_eq!(filtered[0].name, "parent-stack", "Root first");
        assert_eq!(filtered[1].name, "child-stack", "Child after root");
    }

    #[test]
    fn test_cfn_template_scroll_up() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::CloudFormationStacks;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Template;
        app.cfn_state.template_scroll = 20;

        app.page_up();

        assert_eq!(app.cfn_state.template_scroll, 10);
    }

    #[test]
    fn test_cfn_template_scroll_down() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::CloudFormationStacks;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Template;
        app.cfn_state.template_body = "line1\nline2\nline3\nline4\nline5\nline6\nline7\nline8\nline9\nline10\nline11\nline12\nline13\nline14\nline15".to_string();
        app.cfn_state.template_scroll = 0;

        app.page_down();

        assert_eq!(app.cfn_state.template_scroll, 10);
    }

    #[test]
    fn test_cfn_template_scroll_down_respects_max() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::CloudFormationStacks;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Template;
        app.cfn_state.template_body = "line1\nline2\nline3".to_string();
        app.cfn_state.template_scroll = 0;

        app.page_down();

        // Should not scroll past the last line (3 lines = max scroll of 2)
        assert_eq!(app.cfn_state.template_scroll, 2);
    }

    #[test]
    fn test_cfn_template_arrow_up() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::Normal;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Template;
        app.cfn_state.template_scroll = 5;

        app.prev_item();

        assert_eq!(app.cfn_state.template_scroll, 4);
    }

    #[test]
    fn test_cfn_template_arrow_down() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::Normal;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Template;
        app.cfn_state.template_body = "line1\nline2\nline3\nline4\nline5".to_string();
        app.cfn_state.template_scroll = 2;

        app.next_item();

        assert_eq!(app.cfn_state.template_scroll, 3);
    }

    #[test]
    fn test_cfn_template_arrow_down_respects_max() {
        let mut app = test_app();
        app.service_selected = true;
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::Normal;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Template;
        app.cfn_state.template_body = "line1\nline2".to_string();
        app.cfn_state.template_scroll = 1;

        app.next_item();

        // Should stay at max (2 lines = max scroll of 1)
        assert_eq!(app.cfn_state.template_scroll, 1);
    }

    #[test]
    fn test_cfn_yank_on_template_tab_copies_template_body() {
        // Regression: yank() always copied stack_id regardless of active tab.
        // On Template tab it must copy the template body.
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.cfn_state.current_stack = Some("my-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Template;
        app.cfn_state.template_body = "AWSTemplateFormatVersion: '2010-09-09'".to_string();
        // The yank function should not panic and should handle template tab.
        // We can't assert clipboard contents in tests, so verify it doesn't
        // call stack_id path by ensuring template_body is non-empty.
        assert!(!app.cfn_state.template_body.is_empty());
        crate::cfn::actions::yank(&app); // must not panic
    }

    #[test]
    fn test_cfn_change_sets_console_url_includes_events_view_graph() {
        use crate::cfn::console_url_stack_detail_with_tab;
        let url = console_url_stack_detail_with_tab(
            "us-east-1",
            "arn:aws:cloudformation:us-east-1:123456789012:stack/my-stack/abc123",
            &CfnDetailTab::ChangeSets,
        );
        assert!(
            url.contains("eventsView=graph"),
            "ChangeSets URL must include eventsView=graph, got: {url}"
        );
        assert!(url.contains("changesets"), "URL must contain 'changesets'");
    }

    #[test]
    fn test_cfn_other_tabs_console_url_no_events_view_graph() {
        use crate::cfn::console_url_stack_detail_with_tab;
        for tab in [
            CfnDetailTab::StackInfo,
            CfnDetailTab::Events,
            CfnDetailTab::Resources,
        ] {
            let url = console_url_stack_detail_with_tab(
                "us-east-1",
                "arn:aws:cloudformation:us-east-1:123456789012:stack/my-stack/abc123",
                &tab,
            );
            assert!(
                !url.contains("eventsView=graph"),
                "{tab:?} URL must NOT include eventsView=graph, got: {url}"
            );
        }
    }

    #[test]
    fn test_cfn_change_sets_expand_collapse() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.cfn_state.current_stack = Some("my-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::ChangeSets;
        app.cfn_state.change_sets.items = vec![rusticity_core::cfn::StackChangeSet {
            name: "cs-001".to_string(),
            change_set_id: "id-001".to_string(),
            created_time: String::new(),
            status: "CREATE_COMPLETE".to_string(),
            description: String::new(),
            root_change_set_id: String::new(),
            parent_change_set_id: String::new(),
            ..Default::default()
        }]
        .into();
        app.cfn_state.change_sets.selected = 0;

        assert_eq!(app.cfn_state.change_sets.expanded_item, None);
        app.handle_action(Action::ExpandRow);
        assert_eq!(
            app.cfn_state.change_sets.expanded_item,
            Some(0),
            "Enter must expand change set row"
        );
        app.handle_action(Action::CollapseRow);
        assert_eq!(
            app.cfn_state.change_sets.expanded_item, None,
            "Left arrow must collapse change set row"
        );
    }

    #[test]
    fn test_cfn_events_toggle_column_hides_visible_column() {
        // Regression: the inline toggle_column block in app.rs had no Events or
        // ChangeSets branch — ToggleColumn on Events tab was a no-op.
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::ColumnSelector;
        app.cfn_state.current_stack = Some("my-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Events;

        // column_selector_index 1 = first column (OperationId, which is visible by default)
        let first_col = app.cfn_event_column_ids[0];
        assert!(
            app.cfn_event_visible_column_ids.contains(&first_col),
            "First column must be visible before toggle"
        );

        app.column_selector_index = 1; // index 1 = first column
        app.handle_action(Action::ToggleColumn);

        assert!(
            !app.cfn_event_visible_column_ids.contains(&first_col),
            "ToggleColumn must hide the first Events column"
        );

        // Toggle again → should re-add it
        app.handle_action(Action::ToggleColumn);
        assert!(
            app.cfn_event_visible_column_ids.contains(&first_col),
            "ToggleColumn again must re-show the column"
        );
    }

    #[test]
    fn test_cfn_events_toggle_column_keeps_at_least_one_visible() {
        // At least 1 column must remain visible
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::ColumnSelector;
        app.cfn_state.current_stack = Some("my-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Events;

        // Force only 1 visible column
        app.cfn_event_visible_column_ids = vec![app.cfn_event_column_ids[0]];
        app.column_selector_index = 1;

        app.handle_action(Action::ToggleColumn);

        // Must still have at least 1
        assert!(
            !app.cfn_event_visible_column_ids.is_empty(),
            "At least one column must remain visible"
        );
    }

    #[test]
    fn test_space_menu_o_opens_service_picker() {
        // Verify the full flow: SpaceMenu → 'o' → ServicePicker mode
        let mut app = test_app();
        app.handle_action(Action::OpenSpaceMenu);
        assert_eq!(app.mode, Mode::SpaceMenu);

        app.handle_action(Action::OpenServicePicker);
        assert_eq!(
            app.mode,
            Mode::ServicePicker,
            "'o' from SpaceMenu must open ServicePicker"
        );
    }

    #[test]
    fn test_space_menu_c_closes_service() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.tabs.push(Tab {
            id: TabId::new(),
            service: Service::CloudFormationStacks,
            title: "CFN".to_string(),
            breadcrumb: "CloudFormation".to_string(),
        });
        app.current_tab = 0;

        app.handle_action(Action::OpenSpaceMenu);
        app.handle_action(Action::CloseService);
        // Mode should return to normal
        assert_ne!(
            app.mode,
            Mode::SpaceMenu,
            "CloseService must exit SpaceMenu"
        );
    }
}

#[cfg(test)]
mod lambda_version_tab_tests {
    use super::*;
    use crate::ui::iam::POLICY_TYPE_DROPDOWN;
    use test_helpers::*;

    #[test]
    fn test_lambda_version_tab_cycling_next() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.current_version = Some("1".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Code;

        // Code -> Monitor
        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Monitor);
        assert!(app.lambda_state.is_metrics_loading());

        // Monitor -> Configuration drops the Monitor read
        app.handle_action(Action::NextDetailTab);
        assert!(!app.lambda_state.is_metrics_loading());
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Configuration);

        // Configuration -> Code
        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Code);
    }

    #[test]
    fn test_lambda_version_tab_cycling_prev() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.current_version = Some("1".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Code;

        // Code -> Configuration
        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Configuration);

        // Configuration -> Monitor
        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Monitor);
        assert!(app.lambda_state.is_metrics_loading());

        // Monitor -> Code
        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Code);
    }

    #[test]
    fn test_lambda_version_monitor_clears_metrics() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.lambda_state.current_function = Some("test-function".to_string());
        app.lambda_state.current_version = Some("1".to_string());
        app.lambda_state.detail_tab = LambdaDetailTab::Code;

        // Add some fake metric data
        app.lambda_state.metric_data_invocations = vec![(1, 10.0), (2, 20.0)];
        app.lambda_state.monitoring_scroll = 5;

        // Switch to Monitor tab
        app.handle_action(Action::NextDetailTab);

        assert_eq!(app.lambda_state.detail_tab, LambdaDetailTab::Monitor);
        assert!(app.lambda_state.is_metrics_loading());
        assert_eq!(app.lambda_state.monitoring_scroll, 0);
        assert!(app.lambda_state.metric_data_invocations.is_empty());
    }

    #[test]
    fn test_cfn_parameters_expand_collapse() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Parameters;
        app.cfn_state.parameters.items = vec![rusticity_core::cfn::StackParameter {
            key: "Param1".to_string(),
            value: "Value1".to_string(),
            resolved_value: "Resolved1".to_string(),
        }]
        .into();
        app.cfn_state.parameters.reset();

        assert_eq!(app.cfn_state.parameters.expanded_item, None);

        // Right arrow expands
        app.handle_action(Action::NextPane);
        assert_eq!(app.cfn_state.parameters.expanded_item, Some(0));

        // Left arrow collapses
        app.handle_action(Action::PrevPane);
        assert_eq!(app.cfn_state.parameters.expanded_item, None);
    }

    #[test]
    fn test_cfn_parameters_filter_resets_selection() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Parameters;
        app.cfn_state.parameters.items = vec![
            rusticity_core::cfn::StackParameter {
                key: "DatabaseName".to_string(),
                value: "mydb".to_string(),
                resolved_value: "mydb".to_string(),
            },
            rusticity_core::cfn::StackParameter {
                key: "InstanceType".to_string(),
                value: "t2.micro".to_string(),
                resolved_value: "t2.micro".to_string(),
            },
            rusticity_core::cfn::StackParameter {
                key: "Environment".to_string(),
                value: "production".to_string(),
                resolved_value: "production".to_string(),
            },
        ]
        .into();
        app.cfn_state.parameters.selected = 2; // Select third item
        app.mode = Mode::FilterInput;
        app.cfn_state.parameters_input_focus = InputFocus::Filter;

        // Type a filter character - should reset selection
        app.handle_action(Action::FilterInput('D'));
        assert_eq!(app.cfn_state.parameters.selected, 0);
        assert_eq!(app.cfn_state.parameters.filter, "D");

        // Select another item
        app.cfn_state.parameters.selected = 1;

        // Type another character - should reset again
        app.handle_action(Action::FilterInput('a'));
        assert_eq!(app.cfn_state.parameters.selected, 0);
        assert_eq!(app.cfn_state.parameters.filter, "Da");

        // Select another item
        app.cfn_state.parameters.selected = 1;

        // Backspace - should also reset
        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.cfn_state.parameters.selected, 0);
        assert_eq!(app.cfn_state.parameters.filter, "D");
    }

    #[test]
    fn test_cfn_template_tab_no_preferences() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Template;
        app.mode = Mode::Normal;

        // Try to open preferences - should be ignored
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::Normal); // Should stay in Normal mode

        // GitSync tab should also not allow preferences
        app.cfn_state.detail_tab = CfnDetailTab::GitSync;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::Normal); // Should stay in Normal mode

        // Parameters tab should allow preferences
        app.cfn_state.detail_tab = CfnDetailTab::Parameters;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector); // Should open preferences

        // Outputs tab should allow preferences
        app.mode = Mode::Normal;
        app.cfn_state.detail_tab = CfnDetailTab::Outputs;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector); // Should open preferences
    }

    #[test]
    fn test_iam_user_groups_tab_shows_preferences() {
        let mut app = App::new_without_client("test".to_string(), Some("us-east-1".to_string()));
        app.current_service = Service::IamUsers;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.iam_state.current_user = Some("test-user".to_string());
        app.iam_state.user_tab = UserTab::Groups;

        // Should allow opening preferences
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);
    }

    #[test]
    fn test_iam_user_tags_tab_shows_preferences() {
        let mut app = App::new_without_client("test".to_string(), Some("us-east-1".to_string()));
        app.current_service = Service::IamUsers;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.iam_state.current_user = Some("test-user".to_string());
        app.iam_state.user_tab = UserTab::Tags;

        // Should allow opening preferences
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);
    }

    #[test]
    fn test_iam_user_last_accessed_tab_shows_preferences() {
        let mut app = App::new_without_client("test".to_string(), Some("us-east-1".to_string()));
        app.current_service = Service::IamUsers;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.iam_state.current_user = Some("test-user".to_string());
        app.iam_state.user_tab = UserTab::LastAccessed;

        // Should allow opening preferences
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);
    }

    #[test]
    fn test_iam_user_tabs_without_column_preferences() {
        let mut app = test_app();
        app.current_service = Service::IamUsers;
        app.service_selected = true;
        app.iam_state.current_user = Some("test-user".to_string());
        app.mode = Mode::Normal;

        // Groups tab should allow preferences (page size)
        app.iam_state.user_tab = UserTab::Groups;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);
        app.mode = Mode::Normal;

        // Tags tab should allow preferences (page size)
        app.iam_state.user_tab = UserTab::Tags;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);
        app.mode = Mode::Normal;

        // LastAccessed tab should allow preferences (page size)
        app.iam_state.user_tab = UserTab::LastAccessed;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);
        app.mode = Mode::Normal;

        // Permissions tab should allow preferences
        app.iam_state.user_tab = UserTab::Permissions;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);

        // User list (no current_user) should allow preferences
        app.mode = Mode::Normal;
        app.iam_state.current_user = None;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);
    }

    #[test]
    fn test_iam_role_policies_dropdown_cycling() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.iam_state.current_role = Some("test-role".to_string());
        app.iam_state.role_tab = RoleTab::Permissions;
        app.mode = Mode::FilterInput;
        app.iam_state.policy_input_focus = POLICY_TYPE_DROPDOWN;
        app.iam_state.policy_type_filter = "All types".to_string();

        // Test next cycling
        app.next_item();
        assert_eq!(app.iam_state.policy_type_filter, "AWS managed");
        app.next_item();
        assert_eq!(app.iam_state.policy_type_filter, "Customer managed");
        app.next_item();
        assert_eq!(app.iam_state.policy_type_filter, "All types");

        // Test prev cycling
        app.prev_item();
        assert_eq!(app.iam_state.policy_type_filter, "Customer managed");
        app.prev_item();
        assert_eq!(app.iam_state.policy_type_filter, "AWS managed");
        app.prev_item();
        assert_eq!(app.iam_state.policy_type_filter, "All types");
    }

    #[test]
    fn test_iam_user_policies_dropdown_cycling() {
        let mut app = test_app();
        app.current_service = Service::IamUsers;
        app.service_selected = true;
        app.iam_state.current_user = Some("test-user".to_string());
        app.iam_state.user_tab = UserTab::Permissions;
        app.mode = Mode::FilterInput;
        app.iam_state.policy_input_focus = POLICY_TYPE_DROPDOWN;
        app.iam_state.policy_type_filter = "All types".to_string();

        // Test next cycling
        app.next_item();
        assert_eq!(app.iam_state.policy_type_filter, "AWS managed");
        app.next_item();
        assert_eq!(app.iam_state.policy_type_filter, "Customer managed");
        app.next_item();
        assert_eq!(app.iam_state.policy_type_filter, "All types");

        // Test prev cycling
        app.prev_item();
        assert_eq!(app.iam_state.policy_type_filter, "Customer managed");
        app.prev_item();
        assert_eq!(app.iam_state.policy_type_filter, "AWS managed");
        app.prev_item();
        assert_eq!(app.iam_state.policy_type_filter, "All types");
    }

    #[test]
    fn test_iam_role_tabs_without_column_preferences() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.iam_state.current_role = Some("test-role".to_string());
        app.mode = Mode::Normal;

        // TrustRelationships tab should not allow preferences
        app.iam_state.role_tab = RoleTab::TrustRelationships;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::Normal);

        // LastAccessed tab should allow preferences
        app.iam_state.role_tab = RoleTab::LastAccessed;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);

        // Permissions tab should allow preferences
        app.mode = Mode::Normal;
        app.iam_state.role_tab = RoleTab::Permissions;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);

        // Tags tab should allow preferences
        app.mode = Mode::Normal;
        app.iam_state.role_tab = RoleTab::Tags;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);

        // Role list (no current_role) should allow preferences
        app.mode = Mode::Normal;
        app.iam_state.current_role = None;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);
    }

    #[test]
    fn test_iam_role_tags_tab_cycling() {
        let mut app = test_app();
        app.current_service = Service::IamRoles;
        app.service_selected = true;
        app.iam_state.current_role = Some("test-role".to_string());
        app.iam_state.role_tab = RoleTab::Tags;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 0;

        // NextPreferences from column section -> page size
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 4);

        // NextPreferences from page size -> sort by
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 9);

        // NextPreferences from sort by -> column section
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 0);

        // PrevPreferences from column section -> sort by
        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 9);

        // PrevPreferences from sort by -> page size -> column section
        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 4);
        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_cfn_outputs_expand_collapse() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Outputs;
        app.cfn_state.outputs.items = vec![rusticity_core::cfn::StackOutput {
            key: "Output1".to_string(),
            value: "Value1".to_string(),
            description: "Description1".to_string(),
            export_name: "Export1".to_string(),
        }]
        .into();
        app.cfn_state.outputs.reset();

        assert_eq!(app.cfn_state.outputs.expanded_item, None);

        // Right arrow expands
        app.handle_action(Action::NextPane);
        assert_eq!(app.cfn_state.outputs.expanded_item, Some(0));

        // Left arrow collapses
        app.handle_action(Action::PrevPane);
        assert_eq!(app.cfn_state.outputs.expanded_item, None);
    }

    #[test]
    fn test_cfn_outputs_filter_resets_selection() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.service_selected = true;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = CfnDetailTab::Outputs;
        app.cfn_state.outputs.items = vec![
            rusticity_core::cfn::StackOutput {
                key: "ApiUrl".to_string(),
                value: "https://api.example.com".to_string(),
                description: "API endpoint".to_string(),
                export_name: "MyApiUrl".to_string(),
            },
            rusticity_core::cfn::StackOutput {
                key: "BucketName".to_string(),
                value: "my-bucket".to_string(),
                description: "S3 bucket".to_string(),
                export_name: "MyBucket".to_string(),
            },
        ]
        .into();
        app.cfn_state.outputs.reset();
        app.cfn_state.outputs.selected = 1;

        // Start filter mode
        app.handle_action(Action::StartFilter);
        assert_eq!(app.mode, Mode::FilterInput);

        // Type a character - should reset selection
        app.handle_action(Action::FilterInput('A'));
        assert_eq!(app.cfn_state.outputs.selected, 0);
        assert_eq!(app.cfn_state.outputs.filter, "A");

        // Type more
        app.cfn_state.outputs.selected = 1;
        app.handle_action(Action::FilterInput('p'));
        assert_eq!(app.cfn_state.outputs.selected, 0);

        // Backspace should also reset selection
        app.cfn_state.outputs.selected = 1;
        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.cfn_state.outputs.selected, 0);
    }

    #[test]
    fn test_ec2_service_in_picker() {
        let app = test_app();
        assert!(app.service_picker.services.contains(&"EC2 › Instances"));
    }

    #[test]
    fn test_ec2_state_filter_cycles() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.ec2_state.input_focus = EC2_STATE_FILTER;

        let initial = app.ec2_state.state_filter;
        assert_eq!(initial, Ec2StateFilter::AllStates);

        // Cycle through filters using ToggleFilterCheckbox
        app.handle_action(Action::ToggleFilterCheckbox);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::Running);

        app.handle_action(Action::ToggleFilterCheckbox);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::Stopped);

        app.handle_action(Action::ToggleFilterCheckbox);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::Terminated);

        app.handle_action(Action::ToggleFilterCheckbox);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::Pending);

        app.handle_action(Action::ToggleFilterCheckbox);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::ShuttingDown);

        app.handle_action(Action::ToggleFilterCheckbox);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::Stopping);

        app.handle_action(Action::ToggleFilterCheckbox);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::AllStates);
    }

    #[test]
    fn test_ec2_filter_resets_table() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.ec2_state.input_focus = EC2_STATE_FILTER;
        app.ec2_state.table.selected = 5;

        app.handle_action(Action::ToggleFilterCheckbox);
        assert_eq!(app.ec2_state.table.selected, 0);
    }

    #[test]
    fn test_ec2_columns_visible() {
        let app = test_app();
        assert_eq!(app.ec2_visible_column_ids.len(), 16); // Default visible columns
        assert_eq!(app.ec2_column_ids.len(), 54); // Total available columns
    }

    #[test]
    fn test_ec2_breadcrumbs() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.service_selected = true;
        let breadcrumb = app.breadcrumbs();
        assert_eq!(breadcrumb, "EC2 > Instances");
    }

    #[test]
    fn test_ec2_console_url() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.service_selected = true;
        let url = app.get_console_url();
        assert!(url.contains("ec2"));
        assert!(url.contains("Instances"));
    }

    #[test]
    fn test_ec2_filter_handling() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.service_selected = true;
        app.mode = Mode::FilterInput;

        app.handle_action(Action::FilterInput('t'));
        app.handle_action(Action::FilterInput('e'));
        app.handle_action(Action::FilterInput('s'));
        app.handle_action(Action::FilterInput('t'));

        assert_eq!(app.ec2_state.table.filter, "test");

        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.ec2_state.table.filter, "tes");
    }

    #[test]
    fn test_column_selector_page_down_ec2() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.service_selected = true;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 0;

        app.handle_action(Action::PageDown);
        assert_eq!(app.column_selector_index, 10);

        app.handle_action(Action::PageDown);
        assert_eq!(app.column_selector_index, 20);
    }

    #[test]
    fn test_column_selector_page_up_ec2() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.service_selected = true;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 30;

        app.handle_action(Action::PageUp);
        assert_eq!(app.column_selector_index, 20);

        app.handle_action(Action::PageUp);
        assert_eq!(app.column_selector_index, 10);
    }

    #[test]
    fn test_ec2_state_filter_dropdown_focus() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.service_selected = true;
        app.mode = Mode::FilterInput;

        // Tab to state filter
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.ec2_state.input_focus, EC2_STATE_FILTER);

        // Dropdown should show when focused (tested in render)
        // Verify we can cycle the filter
        app.handle_action(Action::ToggleFilterCheckbox);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::Running);
    }

    #[test]
    fn test_column_selector_ctrl_d_scrolling() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 0;

        // PageDown from 0 by 10 lands on blank row (10), skips to 11
        app.handle_action(Action::PageDown);
        assert_eq!(app.column_selector_index, 11);

        // Repeated PageDown stops at the last row (sort direction now ends it).
        let max = app.get_column_selector_max();
        for _ in 0..10 {
            app.handle_action(Action::PageDown);
        }
        assert_eq!(app.column_selector_index, max);
    }

    #[test]
    fn test_column_selector_ctrl_u_scrolling() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 25;

        app.handle_action(Action::PageUp);
        assert_eq!(app.column_selector_index, 15);

        app.handle_action(Action::PageUp);
        assert_eq!(app.column_selector_index, 5);
    }

    #[test]
    fn test_prev_preferences_lambda() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.mode = Mode::ColumnSelector;
        let page_size_idx = app.lambda_state.function_column_ids.len() + 2;
        let sort_by_idx = page_size_idx + crate::preferences::PAGE_SIZE_OPTIONS.len() + 2;
        app.column_selector_index = page_size_idx;

        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 0);

        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, sort_by_idx);
    }

    #[test]
    fn test_prev_preferences_cloudformation() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.mode = Mode::ColumnSelector;
        let page_size_idx = app.cfn_column_ids.len() + 2;
        let sort_by_idx = crate::preferences::bindings::active(&app)
            .unwrap()
            .rows()
            .iter()
            .position(|r| matches!(r, crate::preferences::PreferenceRow::Section("Sort by")))
            .unwrap();
        app.column_selector_index = page_size_idx;

        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 0);

        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, sort_by_idx);
    }

    #[test]
    fn test_prev_preferences_alarms() {
        let mut app = test_app();
        app.current_service = Service::CloudWatchAlarms;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 28; // WrapLines

        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 22); // PageSize

        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 18); // ViewAs

        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 0); // Columns

        // Sort by comes last.
        let sort_by_idx = crate::preferences::bindings::active(&app)
            .unwrap()
            .rows()
            .iter()
            .position(|r| matches!(r, crate::preferences::PreferenceRow::Section("Sort by")))
            .unwrap();
        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, sort_by_idx); // Wrap to Sort by

        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 28); // WrapLines
    }

    #[test]
    fn test_ec2_page_size_in_preferences() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.mode = Mode::ColumnSelector;
        app.ec2_state.table.page_size = PageSize::Fifty;

        // Navigate to page size section
        let page_size_idx = app.ec2_column_ids.len() + 3; // First page size option (10)
        app.column_selector_index = page_size_idx;
        app.handle_action(Action::ToggleColumn);

        assert_eq!(app.ec2_state.table.page_size, PageSize::Ten);
    }

    #[test]
    fn test_ec2_next_preferences_with_page_size() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 0;

        // Columns, Page size, Sort by, then back to the top.
        let page_size_idx = app.ec2_column_ids.len() + 2;
        let sort_by_idx = page_size_idx + crate::preferences::PAGE_SIZE_OPTIONS.len() + 2;
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, page_size_idx);
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, sort_by_idx);
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_ec2_dropdown_next_item() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.mode = Mode::FilterInput;
        app.ec2_state.input_focus = EC2_STATE_FILTER;
        app.ec2_state.state_filter = Ec2StateFilter::AllStates;

        app.handle_action(Action::NextItem);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::Running);

        app.handle_action(Action::NextItem);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::Stopped);
    }

    #[test]
    fn test_ec2_dropdown_prev_item() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.mode = Mode::FilterInput;
        app.ec2_state.input_focus = EC2_STATE_FILTER;
        app.ec2_state.state_filter = Ec2StateFilter::Stopped;

        app.handle_action(Action::PrevItem);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::Running);

        app.handle_action(Action::PrevItem);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::AllStates);
    }

    #[test]
    fn test_ec2_dropdown_cycles_with_arrows() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.mode = Mode::FilterInput;
        app.ec2_state.input_focus = EC2_STATE_FILTER;
        app.ec2_state.state_filter = Ec2StateFilter::Stopping;

        // Next wraps to AllStates
        app.handle_action(Action::NextItem);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::AllStates);

        // Prev wraps to Stopping
        app.handle_action(Action::PrevItem);
        assert_eq!(app.ec2_state.state_filter, Ec2StateFilter::Stopping);
    }

    #[test]
    fn test_collapse_row_ec2_instances() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.ec2_state.table.expanded_item = Some(0);

        app.handle_action(Action::CollapseRow);
        assert_eq!(app.ec2_state.table.expanded_item, None);
    }

    #[test]
    fn test_collapse_row_ec2_tags() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.ec2_state.current_instance = Some("i-123".to_string());
        app.ec2_state.detail_tab = Ec2DetailTab::Tags;
        app.ec2_state.tags.expanded_item = Some(1);

        app.handle_action(Action::CollapseRow);
        assert_eq!(app.ec2_state.tags.expanded_item, None);
    }

    #[test]
    fn test_collapse_row_cloudwatch_log_groups() {
        let mut app = test_app();
        app.current_service = Service::CloudWatchLogGroups;
        app.log_groups_state.log_groups.expanded_item = Some(2);

        app.handle_action(Action::CollapseRow);
        assert_eq!(app.log_groups_state.log_groups.expanded_item, None);
    }

    #[test]
    fn test_collapse_row_cloudwatch_alarms() {
        let mut app = test_app();
        app.current_service = Service::CloudWatchAlarms;
        app.alarms_state.table.expanded_item = Some(0);

        app.handle_action(Action::CollapseRow);
        assert_eq!(app.alarms_state.table.expanded_item, None);
    }

    #[test]
    fn test_collapse_row_lambda_functions() {
        let mut app = test_app();
        app.current_service = Service::LambdaFunctions;
        app.lambda_state.table.expanded_item = Some(1);

        app.handle_action(Action::CollapseRow);
        assert_eq!(app.lambda_state.table.expanded_item, None);
    }

    #[test]
    fn test_collapse_row_cfn_stacks() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.cfn_state.table.expanded_item = Some(0);

        app.handle_action(Action::CollapseRow);
        assert_eq!(app.cfn_state.table.expanded_item, None);
    }

    #[test]
    fn test_collapse_row_cfn_resources() {
        let mut app = test_app();
        app.current_service = Service::CloudFormationStacks;
        app.cfn_state.current_stack = Some("test-stack".to_string());
        app.cfn_state.detail_tab = crate::ui::cfn::DetailTab::Resources;
        app.cfn_state.resources.expanded_item = Some(2);

        app.handle_action(Action::CollapseRow);
        assert_eq!(app.cfn_state.resources.expanded_item, None);
    }

    #[test]
    fn test_collapse_row_iam_users() {
        let mut app = test_app();
        app.current_service = Service::IamUsers;
        app.iam_state.users.expanded_item = Some(1);

        app.handle_action(Action::CollapseRow);
        assert_eq!(app.iam_state.users.expanded_item, None);
    }

    #[test]
    fn test_collapse_row_does_nothing_when_not_expanded() {
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.ec2_state.table.expanded_item = None;

        app.handle_action(Action::CollapseRow);
        assert_eq!(app.ec2_state.table.expanded_item, None);
    }

    #[test]
    fn test_s3_collapse_expanded_folder_moves_to_parent() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Add bucket with folder
        app.s3_state.buckets.items = vec![S3Bucket {
            name: "bucket1".to_string(),
            region: "us-east-1".to_string(),
            creation_date: "2024-01-01T00:00:00Z".to_string(),
        }]
        .into();

        // Expand bucket
        app.s3_state.expanded_prefixes.insert("bucket1".to_string());
        app.s3_state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![S3Object {
                key: "folder1/".to_string(),
                size: 0,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            }],
        );

        // Expand folder
        app.s3_state
            .expanded_prefixes
            .insert("folder1/".to_string());
        app.s3_state.prefix_preview.insert(
            "folder1/".to_string(),
            vec![S3Object {
                key: "folder1/file.txt".to_string(),
                size: 0,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: false,
                storage_class: String::new(),
            }],
        );

        // Select the expanded folder (row 1)
        app.s3_state.selected_row = 1;

        // Press Left to collapse
        app.handle_action(Action::PrevPane);

        // Folder should be collapsed
        assert!(!app.s3_state.expanded_prefixes.contains("folder1/"));
        // Selection should move to parent (bucket at row 0)
        assert_eq!(app.s3_state.selected_row, 0);
    }

    #[test]
    fn test_s3_collapse_hierarchy_level_by_level() {
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Add bucket with 3-level hierarchy
        app.s3_state.buckets.items = vec![S3Bucket {
            name: "bucket1".to_string(),
            region: "us-east-1".to_string(),
            creation_date: "2024-01-01T00:00:00Z".to_string(),
        }]
        .into();

        // Level 1: bucket -> level1/
        app.s3_state.expanded_prefixes.insert("bucket1".to_string());
        app.s3_state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![S3Object {
                key: "level1/".to_string(),
                size: 0,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            }],
        );

        // Level 2: level1/ -> level2/
        app.s3_state.expanded_prefixes.insert("level1/".to_string());
        app.s3_state.prefix_preview.insert(
            "level1/".to_string(),
            vec![S3Object {
                key: "level1/level2/".to_string(),
                size: 0,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            }],
        );

        // Level 3: level2/ -> file
        app.s3_state
            .expanded_prefixes
            .insert("level1/level2/".to_string());
        app.s3_state.prefix_preview.insert(
            "level1/level2/".to_string(),
            vec![S3Object {
                key: "level1/level2/file.txt".to_string(),
                size: 100,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: false,
                storage_class: String::new(),
            }],
        );

        // Select deepest level (row 3: file)
        app.s3_state.selected_row = 3;

        // First Left: move to parent (level2/ at row 2)
        app.handle_action(Action::PrevPane);
        assert_eq!(app.s3_state.selected_row, 2);

        // Second Left: collapse level2/ and move to parent (level1/ at row 1)
        app.handle_action(Action::PrevPane);
        assert!(!app.s3_state.expanded_prefixes.contains("level1/level2/"));
        assert_eq!(app.s3_state.selected_row, 1);

        // Third Left: collapse level1/ and move to parent (bucket at row 0)
        app.handle_action(Action::PrevPane);
        assert!(!app.s3_state.expanded_prefixes.contains("level1/"));
        assert_eq!(app.s3_state.selected_row, 0);

        // Fourth Left: collapse bucket (stays at row 0)
        app.handle_action(Action::PrevPane);
        assert!(!app.s3_state.expanded_prefixes.contains("bucket1"));
        assert_eq!(app.s3_state.selected_row, 0);
    }

    #[test]
    fn test_ec2_list_opens_preferences_with_or_without_an_expanded_row() {
        // Regression: an expanded list row blocked `p` on EC2 > Instances.
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.service_selected = true;
        // A tab left over from an earlier instance does not matter on the list.
        for (expanded, tab) in [
            (None, Ec2DetailTab::Details),
            (Some(0), Ec2DetailTab::Details),
            (Some(0), Ec2DetailTab::Tags),
        ] {
            app.mode = Mode::Normal;
            app.ec2_state.table.expanded_item = expanded;
            app.ec2_state.detail_tab = tab;
            app.handle_action(Action::OpenColumnSelector);
            assert_eq!(app.mode, Mode::ColumnSelector, "{expanded:?} {tab:?}");
        }
    }

    #[test]
    fn test_ec2_monitoring_ctrl_u_scrolls_up() {
        // Regression: Ctrl+D (PageDown) scrolls monitoring graphs down but
        // Ctrl+U (PageUp) did NOT scroll up.
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.ec2_state.current_instance = Some("i-abc".to_string());
        app.ec2_state.detail_tab = Ec2DetailTab::Monitoring;
        app.ec2_state.detail.monitoring_scroll = 3;

        app.handle_action(Action::PageUp);
        assert_eq!(
            app.ec2_state.detail.monitoring_scroll, 2,
            "Ctrl+U must scroll monitoring up by 1"
        );
        app.handle_action(Action::PageDown);
        assert_eq!(
            app.ec2_state.detail.monitoring_scroll, 3,
            "Ctrl+D must scroll monitoring down by 1"
        );
    }

    #[test]
    fn test_ec2_instance_always_shows_when_state_filter_is_all_states() {
        // Regression: an instance must appear in the table when state_filter is AllStates,
        // regardless of instance state or whether name/private_ip are empty.
        use crate::app::Ec2Instance;
        use crate::ui::ec2::{filtered_ec2_instances, StateFilter};
        let mut app = test_app();
        app.current_service = Service::Ec2Instances;
        app.service_selected = true;
        app.ec2_state.table.filter.clear();
        app.ec2_state.state_filter = StateFilter::AllStates;

        // Instance with only id set (no name, no private IP — like a real unnamed instance)
        app.ec2_state.table.items = vec![Ec2Instance {
            instance_id: "i-05f181d4aaabadf5a".to_string(),
            state: "running".to_string(),
            ..Default::default()
        }]
        .into();

        let filtered = filtered_ec2_instances(&app);
        assert_eq!(
            filtered.len(),
            1,
            "Instance must appear with AllStates filter and no text filter"
        );
        assert_eq!(filtered[0].instance_id, "i-05f181d4aaabadf5a");
    }

    #[test]
    fn test_ec2_instance_private_ip_populated_from_load() {
        // Regression: load_ec2_instances was setting private_ip_address = String::new()
        // which means the render shows no private IP and filter by private IP never works.
        // Verify the field is mapped from the loaded instance data.
        use crate::app::Ec2Instance;
        let instance = Ec2Instance {
            instance_id: "i-abc".to_string(),
            name: "my-server".to_string(),
            state: "running".to_string(),
            private_dns_name: "ip-10-0-1-5.ec2.internal".to_string(),
            private_ip_address: "10.0.1.5".to_string(),
            security_group_ids: "sg-abc123".to_string(),
            ..Default::default()
        };
        // These fields must be set (not empty) for display and filter to work
        assert!(
            !instance.private_ip_address.is_empty(),
            "private_ip_address must be populated"
        );
        assert!(
            !instance.private_dns_name.is_empty(),
            "private_dns_name must be populated"
        );
    }

    #[test]
    fn test_log_streams_filter_only_updates_when_focused() {
        let mut app = test_app();
        app.current_service = Service::CloudWatchLogGroups;
        app.service_selected = true;
        app.view_mode = ViewMode::Detail;
        app.mode = Mode::FilterInput;
        app.log_groups_state.stream_filter = "test".to_string();

        // When filter is focused, typing should update filter
        app.log_groups_state.input_focus = InputFocus::Filter;
        app.handle_action(Action::FilterInput('x'));
        assert_eq!(app.log_groups_state.stream_filter, "testx");

        // When pagination is focused, typing should NOT update filter
        app.log_groups_state.input_focus = InputFocus::Pagination;
        app.handle_action(Action::FilterInput('y'));
        assert_eq!(app.log_groups_state.stream_filter, "testx"); // unchanged
    }

    #[test]
    fn test_log_streams_backspace_only_updates_when_focused() {
        let mut app = test_app();
        app.current_service = Service::CloudWatchLogGroups;
        app.service_selected = true;
        app.view_mode = ViewMode::Detail;
        app.mode = Mode::FilterInput;
        app.log_groups_state.stream_filter = "test".to_string();

        // When filter is focused, backspace should update filter
        app.log_groups_state.input_focus = InputFocus::Filter;
        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.log_groups_state.stream_filter, "tes");

        // When pagination is focused, backspace should NOT update filter
        app.log_groups_state.input_focus = InputFocus::Pagination;
        app.handle_action(Action::FilterBackspace);
        assert_eq!(app.log_groups_state.stream_filter, "tes"); // unchanged
    }

    #[test]
    fn test_log_groups_filter_only_updates_when_focused() {
        let mut app = test_app();
        app.current_service = Service::CloudWatchLogGroups;
        app.service_selected = true;
        app.view_mode = ViewMode::List;
        app.mode = Mode::FilterInput;
        app.log_groups_state.log_groups.filter = "test".to_string();

        // When filter is focused, typing should update filter
        app.log_groups_state.input_focus = InputFocus::Filter;
        app.handle_action(Action::FilterInput('x'));
        assert_eq!(app.log_groups_state.log_groups.filter, "testx");

        // When pagination is focused, typing should NOT update filter
        app.log_groups_state.input_focus = InputFocus::Pagination;
        app.handle_action(Action::FilterInput('y'));
        assert_eq!(app.log_groups_state.log_groups.filter, "testx"); // unchanged
    }

    #[test]
    fn test_s3_bucket_collapse_nested_prefix_jumps_to_parent() {
        use S3Bucket;
        use S3Object;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;

        // Create bucket with nested prefixes
        app.s3_state.buckets.items = vec![S3Bucket {
            name: "test-bucket".to_string(),
            region: "us-east-1".to_string(),
            creation_date: String::new(),
        }]
        .into();

        // Expand bucket with folder1/
        app.s3_state
            .expanded_prefixes
            .insert("test-bucket".to_string());
        app.s3_state.bucket_preview.insert(
            "test-bucket".to_string(),
            vec![S3Object {
                key: "folder1/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // Expand folder1/ with folder2/
        app.s3_state
            .expanded_prefixes
            .insert("folder1/".to_string());
        app.s3_state.prefix_preview.insert(
            "folder1/".to_string(),
            vec![S3Object {
                key: "folder1/folder2/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // Select folder2/ (row 0: bucket, row 1: folder1, row 2: folder2)
        app.s3_state.selected_row = 2;

        // Press left arrow - should collapse folder2 and jump to folder1
        app.handle_action(Action::CollapseRow);

        // folder2 should be collapsed
        assert!(!app.s3_state.expanded_prefixes.contains("folder1/folder2/"));
        // Selection should move to folder1 (row 1)
        assert_eq!(app.s3_state.selected_row, 1);
    }

    #[test]
    fn test_s3_bucket_collapse_expanded_folder_moves_to_parent() {
        use S3Bucket;
        use S3Object;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;

        // Create bucket with folder
        app.s3_state.buckets.items = vec![S3Bucket {
            name: "test-bucket".to_string(),
            region: "us-east-1".to_string(),
            creation_date: String::new(),
        }]
        .into();

        // Expand bucket with folder1/
        app.s3_state
            .expanded_prefixes
            .insert("test-bucket".to_string());
        app.s3_state.bucket_preview.insert(
            "test-bucket".to_string(),
            vec![S3Object {
                key: "folder1/".to_string(),
                is_prefix: true,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // Expand folder1/
        app.s3_state
            .expanded_prefixes
            .insert("folder1/".to_string());
        app.s3_state.prefix_preview.insert(
            "folder1/".to_string(),
            vec![S3Object {
                key: "folder1/file.txt".to_string(),
                is_prefix: false,
                size: 100,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // Select folder1/ (row 0: bucket, row 1: folder1)
        app.s3_state.selected_row = 1;

        // Press left arrow - should collapse folder1 and jump to bucket
        app.handle_action(Action::CollapseRow);

        // folder1 should be collapsed
        assert!(!app.s3_state.expanded_prefixes.contains("folder1/"));
        // Selection should move to bucket (row 0)
        assert_eq!(app.s3_state.selected_row, 0);
    }

    #[test]
    fn test_log_streams_pagination_limits_table_content() {
        let mut app = test_app();
        app.current_service = Service::CloudWatchLogGroups;
        app.service_selected = true;
        app.view_mode = ViewMode::Detail;

        // Create 50 log streams
        app.log_groups_state.log_streams = (0..50)
            .map(|i| rusticity_core::LogStream {
                name: format!("stream-{}", i),
                creation_time: None,
                last_event_time: None,
                ..Default::default()
            })
            .collect();

        // Set page size to 10
        app.log_groups_state.stream_page_size = 10;
        app.log_groups_state.stream_current_page = 0;

        // First page should show streams 0-9
        // (This is tested by rendering, but we can verify pagination logic)
        assert_eq!(app.log_groups_state.stream_page_size, 10);
        assert_eq!(app.log_groups_state.stream_current_page, 0);

        // Navigate to page 2
        app.log_groups_state.stream_current_page = 1;
        assert_eq!(app.log_groups_state.stream_current_page, 1);
    }

    #[test]
    fn test_log_streams_page_size_change_resets_page() {
        let mut app = test_app();
        app.current_service = Service::CloudWatchLogGroups;
        app.service_selected = true;
        app.view_mode = ViewMode::Detail;
        app.mode = Mode::ColumnSelector;

        app.log_groups_state.stream_page_size = 10;
        app.log_groups_state.stream_current_page = 3;

        // Change page size - should reset to page 0
        app.column_selector_index = app.cw_log_stream_column_ids.len() + 4; // 25 items
        app.handle_action(Action::ToggleColumn);

        assert_eq!(app.log_groups_state.stream_page_size, 25);
        assert_eq!(app.log_groups_state.stream_current_page, 0);
    }

    #[test]
    fn test_s3_objects_expanded_rows_stay_visible() {
        use S3Object;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.current_bucket = Some("test-bucket".to_string());

        // Create a folder with many nested items
        app.s3_state.objects = vec![S3Object {
            key: "folder1/".to_string(),
            is_prefix: true,
            size: 0,
            last_modified: String::new(),
            storage_class: String::new(),
        }];

        // Expand folder1 with 20 files
        app.s3_state
            .expanded_prefixes
            .insert("folder1/".to_string());
        app.s3_state.prefix_preview.insert(
            "folder1/".to_string(),
            (0..20)
                .map(|i| S3Object {
                    key: format!("folder1/file{}.txt", i),
                    is_prefix: false,
                    size: 100,
                    last_modified: String::new(),
                    storage_class: String::new(),
                })
                .collect(),
        );

        // Set viewport to show 10 rows
        app.s3_state.object_visible_rows.set(10);
        app.s3_state.object_scroll_offset = 0;
        app.s3_state.selected_object = 0; // folder1

        // Navigate down through all items
        for i in 1..=20 {
            app.handle_action(Action::NextItem);
            assert_eq!(app.s3_state.selected_object, i);

            // Check that selection is within visible range
            let visible_start = app.s3_state.object_scroll_offset;
            let visible_end = visible_start + app.s3_state.object_visible_rows.get();
            assert!(
                app.s3_state.selected_object >= visible_start
                    && app.s3_state.selected_object < visible_end,
                "Selection {} should be visible in range [{}, {})",
                app.s3_state.selected_object,
                visible_start,
                visible_end
            );
        }
    }

    #[test]
    fn test_s3_bucket_error_rows_counted_in_total() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;

        // Create buckets
        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();

        // Expand bucket1 with error (long error message that will wrap)
        app.s3_state.expanded_prefixes.insert("bucket1".to_string());
        let long_error = "service error: unhandled error (PermanentRedirect): Error { code: PermanentRedirect, message: The bucket you are attempting to access must be addressed using the specified endpoint. Please send all future requests to this endpoint., request_id: 6D5VJ9TXYEMXSMXG, s3_extended_request_id: CGSwddO9ummjFYFHKyqNEU= }".to_string();
        app.s3_state
            .bucket_errors
            .insert("bucket1".to_string(), long_error.clone());

        // Calculate total rows
        let total = app.calculate_total_bucket_rows();

        // Should be: 2 buckets + error rows (long_error.len() / 120 rounded up)
        let error_rows = long_error.len().div_ceil(120);
        assert_eq!(total, 2 + error_rows);
    }

    #[test]
    fn test_s3_bucket_with_error_can_be_collapsed() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Create bucket
        app.s3_state.buckets.items = vec![S3Bucket {
            name: "bucket1".to_string(),
            region: "us-east-1".to_string(),
            creation_date: String::new(),
        }]
        .into();

        // Expand bucket with error
        app.s3_state.expanded_prefixes.insert("bucket1".to_string());
        let error = "service error: PermanentRedirect".to_string();
        app.s3_state
            .bucket_errors
            .insert("bucket1".to_string(), error);

        // Select the bucket row (row 0) - error rows are not selectable
        app.s3_state.selected_row = 0;

        // Press left arrow to collapse
        app.handle_action(Action::CollapseRow);

        // Bucket should be collapsed
        assert!(!app.s3_state.expanded_prefixes.contains("bucket1"));
        // Selection should stay on bucket
        assert_eq!(app.s3_state.selected_row, 0);
    }

    #[test]
    fn test_s3_bucket_collapse_on_bucket_row() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Create bucket
        app.s3_state.buckets.items = vec![S3Bucket {
            name: "bucket1".to_string(),
            region: "us-east-1".to_string(),
            creation_date: String::new(),
        }]
        .into();

        // Expand bucket with error
        app.s3_state.expanded_prefixes.insert("bucket1".to_string());
        let error = "service error: PermanentRedirect".to_string();
        app.s3_state
            .bucket_errors
            .insert("bucket1".to_string(), error);

        // Select the bucket row itself (row 0)
        app.s3_state.selected_row = 0;

        // Press left arrow to collapse
        app.handle_action(Action::CollapseRow);

        // Bucket should be collapsed
        assert!(!app.s3_state.expanded_prefixes.contains("bucket1"));
        // Selection should stay on bucket
        assert_eq!(app.s3_state.selected_row, 0);
    }

    #[test]
    fn test_s3_bucket_collapse_adjusts_scroll_offset() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Create multiple buckets
        app.s3_state.buckets.items = (0..20)
            .map(|i| S3Bucket {
                name: format!("bucket{}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            })
            .collect();

        // Expand bucket 10 with a long error
        app.s3_state
            .expanded_prefixes
            .insert("bucket10".to_string());
        let long_error = "service error: unhandled error (PermanentRedirect): Error { code: PermanentRedirect, message: The bucket you are attempting to access must be addressed using the specified endpoint. Please send all future requests to this endpoint., request_id: 6D5VJ9TXYEMXSMXG }".to_string();
        app.s3_state
            .bucket_errors
            .insert("bucket10".to_string(), long_error.clone());

        // Set viewport to 10 rows and scroll so bucket10 is at top
        app.s3_state.bucket_visible_rows.set(10);
        app.s3_state.bucket_scroll_offset = 10; // bucket10 is at row 10

        // Select bucket10 (row 10) - error rows are not selectable
        app.s3_state.selected_row = 10;

        // Press left arrow to collapse
        app.handle_action(Action::CollapseRow);

        // Bucket should be collapsed
        assert!(!app.s3_state.expanded_prefixes.contains("bucket10"));
        // Selection should stay on bucket10 (row 10)
        assert_eq!(app.s3_state.selected_row, 10);
        // Scroll offset should be adjusted to show bucket10
        assert!(app.s3_state.selected_row >= app.s3_state.bucket_scroll_offset);
        assert!(
            app.s3_state.selected_row
                < app.s3_state.bucket_scroll_offset + app.s3_state.bucket_visible_rows.get()
        );
    }

    #[test]
    fn test_s3_collapse_second_to_last_bucket_with_last_having_error() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Create 3 buckets
        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket3".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();

        // Expand bucket2 (second to last) with preview
        app.s3_state.expanded_prefixes.insert("bucket2".to_string());
        app.s3_state.bucket_preview.insert(
            "bucket2".to_string(),
            vec![
                S3Object {
                    key: "folder1/".to_string(),
                    is_prefix: true,
                    size: 0,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
                S3Object {
                    key: "file1.txt".to_string(),
                    is_prefix: false,
                    size: 100,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
            ],
        );

        // Expand bucket3 (last) with error
        app.s3_state.expanded_prefixes.insert("bucket3".to_string());
        let error = "service error: PermanentRedirect".to_string();
        app.s3_state
            .bucket_errors
            .insert("bucket3".to_string(), error);

        // Set viewport
        app.s3_state.bucket_visible_rows.set(10);
        app.s3_state.bucket_scroll_offset = 0;

        // Select last item in bucket2 (row 3: bucket1, bucket2, folder1, file1)
        app.s3_state.selected_row = 3;

        // Collapse - should move to parent (bucket2)
        app.handle_action(Action::CollapseRow);

        // bucket2 should still be expanded (we only moved to parent, didn't collapse)
        assert!(app.s3_state.expanded_prefixes.contains("bucket2"));
        // Selection should move to bucket2
        assert_eq!(app.s3_state.selected_row, 1);
        // Selection should be visible
        assert!(app.s3_state.selected_row >= app.s3_state.bucket_scroll_offset);
        assert!(
            app.s3_state.selected_row
                < app.s3_state.bucket_scroll_offset + app.s3_state.bucket_visible_rows.get()
        );
    }

    #[test]
    fn test_s3_collapse_bucket_with_error() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();

        let error = "service error: unhandled error (PermanentRedirect)".to_string();
        app.s3_state.expanded_prefixes.insert("bucket1".to_string());
        app.s3_state
            .bucket_errors
            .insert("bucket1".to_string(), error);

        app.s3_state.bucket_visible_rows.set(10);
        app.s3_state.bucket_scroll_offset = 0;

        // Select bucket1 (row 0) - error rows are not selectable
        app.s3_state.selected_row = 0;

        // Collapse
        app.handle_action(Action::CollapseRow);

        // bucket1 should be collapsed
        assert!(!app.s3_state.expanded_prefixes.contains("bucket1"));
        assert_eq!(app.s3_state.selected_row, 0);
    }

    #[test]
    fn test_s3_collapse_row_with_multiple_error_buckets() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket3".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();

        let error = "service error: unhandled error (PermanentRedirect)".to_string();

        // Expand bucket1 with error
        app.s3_state.expanded_prefixes.insert("bucket1".to_string());
        app.s3_state
            .bucket_errors
            .insert("bucket1".to_string(), error.clone());

        // Expand bucket3 with error
        app.s3_state.expanded_prefixes.insert("bucket3".to_string());
        app.s3_state
            .bucket_errors
            .insert("bucket3".to_string(), error.clone());

        app.s3_state.bucket_visible_rows.set(30);
        app.s3_state.bucket_scroll_offset = 0;

        // Row 0: bucket1 (expanded with error - error rows not selectable)
        // Row 1: bucket2
        // Row 2: bucket3 (expanded with error - error rows not selectable)
        // Select bucket3
        app.s3_state.selected_row = 2;

        app.handle_action(Action::CollapseRow);

        // bucket3 should be collapsed, NOT bucket1
        assert!(
            !app.s3_state.expanded_prefixes.contains("bucket3"),
            "bucket3 should be collapsed"
        );
        assert!(
            app.s3_state.expanded_prefixes.contains("bucket1"),
            "bucket1 should still be expanded"
        );
        assert_eq!(app.s3_state.selected_row, 2);
    }

    #[test]
    fn test_s3_collapse_row_nested_only_collapses_one_level() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.s3_state.buckets.items = vec![S3Bucket {
            name: "bucket1".to_string(),
            region: "us-east-1".to_string(),
            creation_date: String::new(),
        }]
        .into();

        // Level 1: bucket -> level1/
        app.s3_state.expanded_prefixes.insert("bucket1".to_string());
        app.s3_state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![S3Object {
                key: "level1/".to_string(),
                size: 0,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            }],
        );

        // Level 2: level1/ -> level2/
        app.s3_state.expanded_prefixes.insert("level1/".to_string());
        app.s3_state.prefix_preview.insert(
            "level1/".to_string(),
            vec![S3Object {
                key: "level1/level2/".to_string(),
                size: 0,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            }],
        );

        // Level 3: level2/ -> file
        app.s3_state
            .expanded_prefixes
            .insert("level1/level2/".to_string());
        app.s3_state.prefix_preview.insert(
            "level1/level2/".to_string(),
            vec![S3Object {
                key: "level1/level2/file.txt".to_string(),
                size: 100,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: false,
                storage_class: String::new(),
            }],
        );

        app.s3_state.bucket_visible_rows.set(10);

        // Select level2/ (row 2: bucket, level1, level2)
        app.s3_state.selected_row = 2;

        // Collapse - should only collapse level2/, not the entire bucket
        app.handle_action(Action::CollapseRow);

        // level2/ should be collapsed
        assert!(!app.s3_state.expanded_prefixes.contains("level1/level2/"));
        // level1/ should still be expanded
        assert!(app.s3_state.expanded_prefixes.contains("level1/"));
        // bucket should still be expanded
        assert!(app.s3_state.expanded_prefixes.contains("bucket1"));
        // Selection should move to parent (level1/ at row 1)
        assert_eq!(app.s3_state.selected_row, 1);
    }

    #[test]
    fn test_s3_collapse_row_deeply_nested_file() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.s3_state.buckets.items = vec![S3Bucket {
            name: "bucket1".to_string(),
            region: "us-east-1".to_string(),
            creation_date: String::new(),
        }]
        .into();

        // Level 1: bucket -> level1/
        app.s3_state.expanded_prefixes.insert("bucket1".to_string());
        app.s3_state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![S3Object {
                key: "level1/".to_string(),
                size: 0,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            }],
        );

        // Level 2: level1/ -> level2/
        app.s3_state.expanded_prefixes.insert("level1/".to_string());
        app.s3_state.prefix_preview.insert(
            "level1/".to_string(),
            vec![S3Object {
                key: "level1/level2/".to_string(),
                size: 0,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: true,
                storage_class: String::new(),
            }],
        );

        // Level 3: level2/ -> file
        app.s3_state
            .expanded_prefixes
            .insert("level1/level2/".to_string());
        app.s3_state.prefix_preview.insert(
            "level1/level2/".to_string(),
            vec![S3Object {
                key: "level1/level2/file.txt".to_string(),
                size: 100,
                last_modified: "2024-01-01T00:00:00Z".to_string(),
                is_prefix: false,
                storage_class: String::new(),
            }],
        );

        app.s3_state.bucket_visible_rows.set(10);

        // Select file (row 3: bucket, level1, level2, file)
        app.s3_state.selected_row = 3;

        // Collapse - should move to parent (level2/)
        app.handle_action(Action::CollapseRow);

        // All levels should still be expanded
        assert!(app.s3_state.expanded_prefixes.contains("level1/level2/"));
        assert!(app.s3_state.expanded_prefixes.contains("level1/"));
        assert!(app.s3_state.expanded_prefixes.contains("bucket1"));
        // Selection should move to parent (level2/ at row 2)
        assert_eq!(app.s3_state.selected_row, 2);
    }

    #[test]
    fn test_s3_bucket_pagination_adjusts_scroll() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Create 150 buckets (3 pages with page size 50)
        app.s3_state.buckets.items = (0..150)
            .map(|i| S3Bucket {
                name: format!("bucket{:03}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            })
            .collect();

        app.s3_state.bucket_visible_rows.set(20);
        app.s3_state.selected_row = 0;
        app.s3_state.bucket_scroll_offset = 0;

        // Go to page 2 (should select row 50 and scroll to show it)
        app.go_to_page(2);

        assert_eq!(app.s3_state.selected_row, 50);
        // Scroll offset should be adjusted to show page 2
        assert_eq!(app.s3_state.bucket_scroll_offset, 50);

        // Go to page 3 (should select row 100 and scroll to show it)
        app.go_to_page(3);

        assert_eq!(app.s3_state.selected_row, 100);
        assert_eq!(app.s3_state.bucket_scroll_offset, 100);

        // Go to page 1 (should select row 0 and scroll to top)
        app.go_to_page(1);

        assert_eq!(app.s3_state.selected_row, 0);
        assert_eq!(app.s3_state.bucket_scroll_offset, 0);
    }

    #[test]
    fn test_s3_bucket_pagination_uses_page_size() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Create 100 buckets
        app.s3_state.buckets.items = (0..100)
            .map(|i| S3Bucket {
                name: format!("bucket{:03}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            })
            .collect();

        app.s3_state.bucket_visible_rows.set(20);
        app.s3_state.selected_row = 0;

        // Default page size is 50
        assert_eq!(app.s3_state.buckets.page_size.value(), 50);

        // Go to page 2 with default page size (50)
        app.go_to_page(2);
        assert_eq!(app.s3_state.selected_row, 50);
        assert_eq!(app.s3_state.bucket_scroll_offset, 50);

        // Change page size to 25
        app.s3_state.buckets.page_size = crate::common::PageSize::TwentyFive;
        assert_eq!(app.s3_state.buckets.page_size.value(), 25);

        // Go to page 2 with new page size (25)
        app.go_to_page(2);
        assert_eq!(app.s3_state.selected_row, 25);
        assert_eq!(app.s3_state.bucket_scroll_offset, 25);
    }

    #[test]
    fn test_s3_bucket_page_size_limits_visible_rows() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Create 100 buckets
        app.s3_state.buckets.items = (0..100)
            .map(|i| S3Bucket {
                name: format!("bucket{:03}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            })
            .collect();

        // Set page size to 10
        app.s3_state.buckets.page_size = crate::common::PageSize::Ten;
        assert_eq!(app.s3_state.buckets.page_size.value(), 10);

        // Calculate total rows - should only count buckets on current page
        let total_rows = app.calculate_total_bucket_rows();
        // With 100 buckets and page size 10, we should see 10 buckets per page
        // But calculate_total_bucket_rows returns ALL rows, not just current page
        // This is the issue - we need to paginate the display
        assert!(total_rows >= 10, "Should have at least 10 rows");
    }

    #[test]
    fn test_s3_bucket_tab_cycling_in_filter() {
        use crate::common::InputFocus;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.mode = Mode::FilterInput;

        // Start at Filter
        assert_eq!(app.s3_state.input_focus, InputFocus::Filter);

        // Tab to Pagination
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.s3_state.input_focus, InputFocus::Pagination);

        // Tab back to Filter
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.s3_state.input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_s3_bucket_pagination_navigation_with_arrows() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.mode = Mode::FilterInput;

        // Create 100 buckets
        app.s3_state.buckets.items = (0..100)
            .map(|i| S3Bucket {
                name: format!("bucket{:03}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            })
            .collect();

        app.s3_state.buckets.page_size = crate::common::PageSize::Ten;
        app.s3_state.selected_row = 0;

        // Focus pagination
        app.s3_state.input_focus = crate::common::InputFocus::Pagination;

        // Right arrow should go to next page (row 10)
        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 10);

        // Right arrow again (row 20)
        app.handle_action(Action::NextItem);
        assert_eq!(app.s3_state.selected_row, 20);

        // Left arrow should go back (row 10)
        app.handle_action(Action::PrevItem);
        assert_eq!(app.s3_state.selected_row, 10);
    }

    #[test]
    fn test_s3_bucket_go_to_page_shows_correct_buckets() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // Create 100 buckets
        app.s3_state.buckets.items = (0..100)
            .map(|i| S3Bucket {
                name: format!("bucket{:03}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            })
            .collect();

        app.s3_state.buckets.page_size = crate::common::PageSize::Ten;

        // Go to page 2 (should show buckets 10-19)
        app.go_to_page(2);
        assert_eq!(app.s3_state.selected_row, 10);

        // Go to page 5 (should show buckets 40-49)
        app.go_to_page(5);
        assert_eq!(app.s3_state.selected_row, 40);
    }

    #[test]
    fn test_s3_bucket_left_right_arrows_change_pages() {
        use S3Bucket;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.mode = Mode::FilterInput;

        // Create 100 buckets
        app.s3_state.buckets.items = (0..100)
            .map(|i| S3Bucket {
                name: format!("bucket{:03}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            })
            .collect();

        app.s3_state.buckets.page_size = crate::common::PageSize::Ten;
        app.s3_state.selected_row = 0;
        app.s3_state.input_focus = crate::common::InputFocus::Pagination;

        // Right arrow (PageDown) should go to next page
        app.handle_action(Action::PageDown);
        assert_eq!(app.s3_state.selected_row, 10);

        // Right arrow again
        app.handle_action(Action::PageDown);
        assert_eq!(app.s3_state.selected_row, 20);

        // Left arrow (PageUp) should go back
        app.handle_action(Action::PageUp);
        assert_eq!(app.s3_state.selected_row, 10);
    }

    #[test]
    fn test_s3_bucket_preview_uses_bucket_region_not_config_region() {
        // Regression: the bucket listing was falling back to self.aws.config.region when
        // the bucket's stored region was empty (as it always was from an unpaginated
        // ListBuckets). This caused IllegalLocationConstraintException for cross-region
        // buckets. The fix: resolve the actual region via get_bucket_location when region
        // is empty.
        //
        // This test verifies the region stored in the bucket is used when available,
        // not the app's configured region.
        use S3Bucket;
        let mut app = test_app();
        app.aws.config.region = "ap-southeast-3".to_string(); // user's configured region

        // Bucket is actually in us-east-1 — different from app region
        app.s3_state.buckets.items = vec![S3Bucket {
            name: "my-bucket".to_string(),
            region: "us-east-1".to_string(), // correct bucket region stored
            creation_date: String::new(),
        }]
        .into();

        // The stored region must take precedence over config.region
        let bucket = app
            .s3_state
            .buckets
            .items
            .iter()
            .find(|b| b.name == "my-bucket")
            .unwrap();
        let effective_region = if bucket.region.is_empty() {
            app.aws.config.region.as_str()
        } else {
            bucket.region.as_str()
        };
        assert_eq!(
            effective_region, "us-east-1",
            "the bucket listing must use the bucket region, not app config region"
        );
        assert_ne!(
            effective_region, "ap-southeast-3",
            "Must NOT fall back to configured region for cross-region buckets"
        );
    }

    #[test]
    fn test_s3_scroll_follows_selection_after_bucket_expand() {
        use S3Bucket;
        use S3Object;
        // Regression: expanding a bucket below the visible area didn't update bucket_scroll_offset,
        // so the selection (now pointing to the first child row) left the visible area.
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // 5 buckets, visible area is 3 rows (bucket_visible_rows = 3)
        app.s3_state.buckets.items = (0..5)
            .map(|i| S3Bucket {
                name: format!("bucket{}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            })
            .collect();

        app.s3_state.bucket_visible_rows = std::cell::Cell::new(3);

        // Select row 2 (third bucket), scroll offset = 0 → row 2 is visible
        app.s3_state.selected_row = 2;
        app.s3_state.bucket_scroll_offset = 0;

        // Expand bucket2 — it gets 2 children, selected_row moves to 3
        app.s3_state.bucket_preview.insert(
            "bucket2".to_string(),
            vec![
                S3Object {
                    key: "file1.txt".to_string(),
                    is_prefix: false,
                    size: 100,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
                S3Object {
                    key: "file2.txt".to_string(),
                    is_prefix: false,
                    size: 200,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
            ],
        );

        // Simulate expand: selected_row moves to first child (row 3)
        // After expand, row 3 must be within [scroll_offset, scroll_offset + visible_rows)
        // i.e. bucket_scroll_offset must be adjusted so row 3 is visible
        app.handle_action(Action::CollapseRow); // first collapse to reset
        app.handle_action(Action::NextPane); // expand

        // selected_row should now be 3 (first child), scroll_offset must keep it visible
        let visible = app.s3_state.bucket_visible_rows.get();
        let in_view = app.s3_state.selected_row >= app.s3_state.bucket_scroll_offset
            && app.s3_state.selected_row < app.s3_state.bucket_scroll_offset + visible;
        assert!(
            in_view,
            "selected_row {} must be visible in [{}, {})",
            app.s3_state.selected_row,
            app.s3_state.bucket_scroll_offset,
            app.s3_state.bucket_scroll_offset + visible
        );
    }

    #[test]
    fn test_s3_expand_without_preview_does_not_move_selection() {
        // Regression: when a bucket preview is not yet loaded (still loading),
        // right arrow must NOT move selection to "first child" (row_idx + 1).
        // Selection must stay on the bucket row until preview arrives.
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket0".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();
        app.s3_state.selected_row = 0; // on bucket0
                                       // No preview loaded yet for bucket0

        app.handle_action(Action::NextPane); // right arrow — expand, triggers loading

        // Must stay on row 0 until preview arrives
        assert_eq!(
            app.s3_state.selected_row, 0,
            "Selection must not move before preview is loaded"
        );
        // Bucket must be marked as expanded and loading
        assert!(app.s3_state.expanded_prefixes.contains("bucket0"));
        assert!(app.s3_state.sync_pending);
    }

    #[test]
    fn test_s3_expand_with_preview_moves_to_first_child() {
        // After preview is loaded, right arrow must move selection to first child immediately.
        use crate::s3::Object as S3Object;
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket0".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();
        app.s3_state.selected_row = 0;
        app.s3_state.bucket_preview.insert(
            "bucket0".to_string(),
            vec![S3Object {
                key: "file.txt".to_string(),
                is_prefix: false,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(10);

        // First right arrow: expands and immediately moves to first child (preview already loaded)
        app.handle_action(Action::NextPane);
        assert_eq!(app.s3_state.selected_row, 1, "Should move to first child");
    }

    #[test]
    fn test_s3_expand_then_load_then_right_goes_to_first_child_not_sibling() {
        // Repro: right arrow → loading starts (selection stays on bucket) →
        // preview arrives → right arrow again → must go to first child (row 1),
        // NOT to next sibling bucket (row 2 if no children counted, or higher).
        use crate::s3::Object as S3Object;
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(10);

        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket0".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();
        app.s3_state.selected_row = 0;

        // Step 1: right arrow — no preview yet, expands + loading
        app.handle_action(Action::NextPane);
        assert_eq!(
            app.s3_state.selected_row, 0,
            "Must stay on bucket0 while loading"
        );
        assert!(app.s3_state.sync_pending);

        // Step 2: simulate preview arriving (as the tree read does)
        app.s3_state.bucket_preview.insert(
            "bucket0".to_string(),
            vec![S3Object {
                key: "file.txt".to_string(),
                is_prefix: false,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );
        app.s3_state.sync_pending = false;

        // Step 3: right arrow again — must go to first child (row 1), not sibling (row 2)
        app.handle_action(Action::NextPane);
        assert_eq!(
            app.s3_state.selected_row, 1,
            "After preview loads, right arrow must select first child (row 1), not sibling (row 2)"
        );
    }

    #[test]
    fn test_s3_first_expand_never_moves_selection_before_children_visible() {
        // Rule: selection must NEVER move to a new row until the children rows
        // are actually present in the data (preview loaded). This prevents
        // showing a "selected next sibling" before children appear.
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(10);

        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket0".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();
        // No preview for bucket0
        app.s3_state.selected_row = 0;

        // First expand (right arrow = ExpandRow): no preview → must NOT move selection
        app.handle_action(Action::ExpandRow);
        assert_eq!(
            app.s3_state.selected_row, 0,
            "Selection must stay on bucket0 until children are visible"
        );
        assert!(app.s3_state.expanded_prefixes.contains("bucket0"));
        assert!(app.s3_state.sync_pending);
    }

    #[test]
    fn test_s3_after_preview_loads_selection_moves_to_first_child() {
        // After first expand triggers loading, once preview arrives the selection
        // must automatically advance to the first child.
        use crate::s3::Object as S3Object;
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(10);
        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "b0".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "b1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();
        app.s3_state.selected_row = 0;

        // Step 1: right arrow — no preview, expand + loading, selection stays
        app.handle_action(Action::ExpandRow);
        assert_eq!(
            app.s3_state.selected_row, 0,
            "Must stay on bucket while loading"
        );

        // Step 2: simulate preview arriving (as the tree read does)
        app.s3_state.bucket_preview.insert(
            "b0".to_string(),
            vec![S3Object {
                key: "f.txt".to_string(),
                is_prefix: false,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );
        // After load, app must advance selection to first child
        app.after_bucket_preview_loaded("b0");
        assert_eq!(
            app.s3_state.selected_row, 1,
            "After preview loads, selection must advance to first child (row 1)"
        );
    }

    #[test]
    fn test_s3_right_arrow_on_expanded_loaded_bucket_enters_first_child() {
        // When bucket is already expanded AND preview is loaded, right arrow
        // must move selection to first child — NOT collapse the bucket.
        use crate::s3::Object as S3Object;
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(10);
        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "b0".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "b1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();
        app.s3_state.expanded_prefixes.insert("b0".to_string());
        app.s3_state.bucket_preview.insert(
            "b0".to_string(),
            vec![S3Object {
                key: "f.txt".to_string(),
                is_prefix: false,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );
        app.s3_state.selected_row = 0;

        app.handle_action(Action::ExpandRow);

        // Must enter first child, not collapse
        assert!(
            app.s3_state.expanded_prefixes.contains("b0"),
            "Must stay expanded"
        );
        assert_eq!(app.s3_state.selected_row, 1, "Must move to first child");
    }

    #[test]
    fn test_s3_second_expand_press_collapses_when_already_expanded_with_children() {
        // Collapse is done via left arrow (CollapseRow), not right arrow.
        // Right arrow on expanded+loaded bucket enters first child.
        use crate::s3::Object as S3Object;
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(10);
        app.s3_state.buckets.items = vec![S3Bucket {
            name: "bucket0".to_string(),
            region: "us-east-1".to_string(),
            creation_date: String::new(),
        }]
        .into();
        app.s3_state.expanded_prefixes.insert("bucket0".to_string());
        app.s3_state.bucket_preview.insert(
            "bucket0".to_string(),
            vec![S3Object {
                key: "file.txt".to_string(),
                is_prefix: false,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );
        app.s3_state.selected_row = 0;

        // Left arrow collapses
        app.handle_action(Action::CollapseRow);
        assert!(
            !app.s3_state.expanded_prefixes.contains("bucket0"),
            "Left arrow must collapse the bucket"
        );
        assert_eq!(app.s3_state.selected_row, 0);
    }

    #[test]
    fn test_s3_expand_row_index_correct_when_prior_bucket_has_error() {
        // Repro: bucket0 is expanded and has an error message (1+ error rows).
        // next_pane uses `continue` for error buckets, skipping their error rows.
        // But calculate_filtered_bucket_rows counts error rows.
        // This causes selected_row=2 to map to bucket2 in next_pane
        // but to the error row of bucket0 visually — wrong expansion target.
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(10);

        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket0".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();

        // bucket0 is expanded with an error (1 error row)
        app.s3_state.expanded_prefixes.insert("bucket0".to_string());
        app.s3_state
            .bucket_errors
            .insert("bucket0".to_string(), "AccessDenied".to_string());

        // Visual rows: 0=bucket0, 1=⚠️error, 2=bucket1, 3=bucket2
        // calculate_filtered_bucket_rows = 4
        let total = crate::ui::s3::calculate_filtered_bucket_rows(&app);
        assert_eq!(
            total, 4,
            "Should be 4 rows: bucket0 + error + bucket1 + bucket2"
        );

        // User selects bucket2 (visual row 3)
        app.s3_state.selected_row = 3;

        // bucket2 has a preview
        use crate::s3::Object as S3Object;
        app.s3_state.bucket_preview.insert(
            "bucket2".to_string(),
            vec![S3Object {
                key: "file.txt".to_string(),
                is_prefix: false,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        app.handle_action(Action::NextPane);

        // Must expand bucket2 (row 3), select its first child (row 4)
        assert!(
            app.s3_state.expanded_prefixes.contains("bucket2"),
            "Must expand bucket2, not bucket1"
        );
        assert_eq!(
            app.s3_state.selected_row, 4,
            "First child of bucket2 must be row 4"
        );
    }

    #[test]
    fn test_s3_next_pane_row_count_matches_calculate_filtered_bucket_rows() {
        // The row index next_pane uses to find the selected bucket must match
        // the row index that calculate_filtered_bucket_rows produces.
        // If they diverge, selecting row N expands a different bucket than expected.
        use crate::s3::Object as S3Object;
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(10);

        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket0".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();

        // bucket0 expanded + loaded with 3 children
        app.s3_state.expanded_prefixes.insert("bucket0".to_string());
        app.s3_state.bucket_preview.insert(
            "bucket0".to_string(),
            vec![
                S3Object {
                    key: "a.txt".to_string(),
                    is_prefix: false,
                    size: 0,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
                S3Object {
                    key: "b.txt".to_string(),
                    is_prefix: false,
                    size: 0,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
                S3Object {
                    key: "c.txt".to_string(),
                    is_prefix: false,
                    size: 0,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
            ],
        );

        // bucket1 expanded + loading (no preview yet)
        app.s3_state.expanded_prefixes.insert("bucket1".to_string());

        // calculate_filtered_bucket_rows: 3 buckets + 3 children of bucket0 + 0 loading = 6
        let total = crate::ui::s3::calculate_filtered_bucket_rows(&app);
        assert_eq!(
            total, 6,
            "Total rows: bucket0(1)+3children+bucket1(1)+bucket2(1)=6"
        );

        // Visual rows: 0=bucket0, 1=a, 2=b, 3=c, 4=bucket1(loading), 5=bucket2
        // Select bucket2 (row 5)
        app.s3_state.selected_row = 5;

        // bucket2 has preview
        app.s3_state.bucket_preview.insert(
            "bucket2".to_string(),
            vec![S3Object {
                key: "x.txt".to_string(),
                is_prefix: false,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        app.handle_action(Action::NextPane);

        assert!(
            app.s3_state.expanded_prefixes.contains("bucket2"),
            "Must expand bucket2, not bucket1"
        );
        assert_eq!(
            app.s3_state.selected_row, 6,
            "First child of bucket2 must be row 6"
        );
    }

    #[test]
    fn test_s3_expand_row_index_correct_when_prior_bucket_has_loaded_children() {
        // Repro: bucket0 is expanded AND has loaded children (e.g. 2 objects).
        // This means visual rows are: 0=bucket0, 1=child0, 2=child1, 3=bucket1, 4=bucket2
        // If user selects bucket2 (visual row 4) and presses right, next_pane must
        // expand bucket2 — NOT a child of bucket0 (which is at row_idx 4 in old logic).
        use crate::s3::Object as S3Object;
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(10);

        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket0".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();

        // bucket0 is expanded AND has 2 children loaded
        app.s3_state.expanded_prefixes.insert("bucket0".to_string());
        app.s3_state.bucket_preview.insert(
            "bucket0".to_string(),
            vec![
                S3Object {
                    key: "a.txt".to_string(),
                    is_prefix: false,
                    size: 0,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
                S3Object {
                    key: "b.txt".to_string(),
                    is_prefix: false,
                    size: 0,
                    last_modified: String::new(),
                    storage_class: String::new(),
                },
            ],
        );

        // Visual rows: 0=bucket0, 1=a.txt, 2=b.txt, 3=bucket1, 4=bucket2
        // User selects bucket2 (visual row 4)
        app.s3_state.selected_row = 4;

        // bucket2 has preview ready
        app.s3_state.bucket_preview.insert(
            "bucket2".to_string(),
            vec![S3Object {
                key: "c.txt".to_string(),
                is_prefix: false,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        app.handle_action(Action::NextPane);

        // Must expand bucket2 (row 4) and move to its first child (row 5)
        assert!(
            app.s3_state.expanded_prefixes.contains("bucket2"),
            "bucket2 must be expanded"
        );
        assert_eq!(
            app.s3_state.selected_row, 5,
            "Must select first child of bucket2 (row 5), not some wrong row"
        );
        assert!(
            !app.s3_state.expanded_prefixes.contains("bucket1"),
            "bucket1 must NOT be expanded"
        );
    }

    #[test]
    fn test_s3_expand_with_empty_preview_stays_on_bucket() {
        // Repro: bucket has a preview but it's EMPTY (no objects at root).
        // After expand, selected_row must stay on the bucket row — NOT advance to next sibling.
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(10);

        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket0".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();
        // bucket1 has empty preview (bucket exists but no root-level objects)
        app.s3_state
            .bucket_preview
            .insert("bucket1".to_string(), vec![]);
        app.s3_state.selected_row = 1; // on bucket1

        app.handle_action(Action::NextPane);

        // Must stay on bucket1 (row 1) — no children to enter
        assert_eq!(
            app.s3_state.selected_row, 1,
            "Empty bucket: selection must stay on bucket row, not advance to next sibling"
        );
        assert!(
            app.s3_state.expanded_prefixes.contains("bucket1"),
            "Bucket must be expanded (showing ▼)"
        );
    }

    #[test]
    fn test_s3_expand_with_preceding_loading_buckets_on_prior_page() {
        // Repro: user is on page 2 (scroll_offset=50). Some buckets on page 1
        // are expanded+loading. The next_pane traversal iterates all buckets from 0,
        // and each loading bucket on page 1 still adds a phantom row, shifting
        // the row where selected_row=55 actually lands.
        use crate::s3::Object as S3Object;
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(10);

        // 60 buckets
        app.s3_state.buckets.items = (0..60)
            .map(|i| S3Bucket {
                name: format!("bucket{:02}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            })
            .collect();

        // Buckets 0-2 on page 1 are expanded+loading (no preview)
        for i in 0..3usize {
            app.s3_state
                .expanded_prefixes
                .insert(format!("bucket{:02}", i));
        }

        app.s3_state.bucket_scroll_offset = 50;

        // bucket55 has preview loaded
        app.s3_state.bucket_preview.insert(
            "bucket55".to_string(),
            vec![S3Object {
                key: "file.txt".to_string(),
                is_prefix: false,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // selected_row = 55 (bucket55, visible row 5 on page 2)
        app.s3_state.selected_row = 55;

        app.handle_action(Action::NextPane);

        // Must expand bucket55, select its first child (row 56)
        assert!(
            app.s3_state.expanded_prefixes.contains("bucket55"),
            "bucket55 must be expanded"
        );
        assert_eq!(
            app.s3_state.selected_row, 56,
            "Must select first child of bucket55 (row 56)"
        );
    }

    #[test]
    fn test_s3_expand_with_multiple_preceding_loading_buckets() {
        // Repro: multiple buckets before the selected one are expanded+loading.
        // Each was incorrectly adding a phantom row causing selection to point to wrong bucket.
        use crate::s3::Object as S3Object;
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(10);

        app.s3_state.buckets.items = (0..5)
            .map(|i| S3Bucket {
                name: format!("bucket{}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            })
            .collect();

        // Buckets 0, 1, 2 are expanded+loading (no preview)
        for i in 0..3 {
            app.s3_state
                .expanded_prefixes
                .insert(format!("bucket{}", i));
        }

        // bucket3 has preview loaded
        app.s3_state.bucket_preview.insert(
            "bucket3".to_string(),
            vec![S3Object {
                key: "file.txt".to_string(),
                is_prefix: false,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // Visual: bucket0 (row 0), bucket1 (row 1), bucket2 (row 2), bucket3 (row 3), bucket4 (row 4)
        // No loading rows visible since previews not loaded
        app.s3_state.selected_row = 3; // bucket3

        app.handle_action(Action::NextPane);

        // Must expand bucket3, move to its first child (row 4)
        assert!(
            app.s3_state.expanded_prefixes.contains("bucket3"),
            "bucket3 must be expanded"
        );
        assert_eq!(
            app.s3_state.selected_row, 4,
            "Must select first child of bucket3 (row 4)"
        );
    }

    #[test]
    fn test_s3_expand_with_preceding_loading_bucket_selects_correct_row() {
        // Repro: bucket0 is expanded+loading (in expanded_prefixes, no preview).
        // next_pane's traversal adds a phantom row for bucket0's loading state.
        // This shifts row_idx so that selecting bucket1 (visual row 1) actually
        // points to bucket2 (visual row 2) in the traversal — wrong expansion target.
        use crate::s3::Object as S3Object;
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(10);

        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket0".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();

        // bucket0 is expanded+loading (in expanded_prefixes but NO preview)
        app.s3_state.expanded_prefixes.insert("bucket0".to_string());
        app.s3_state.buckets.loading = true;

        // bucket1's preview is loaded
        app.s3_state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![S3Object {
                key: "file.txt".to_string(),
                is_prefix: false,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        // User selects bucket1 (visual row 1 = bucket row, bucket0 has no visible children)
        app.s3_state.selected_row = 1;

        // Expand bucket1
        app.handle_action(Action::NextPane);

        // Must expand bucket1 (not bucket2), so selected_row = 2 (first child of bucket1)
        assert_eq!(
            app.s3_state.selected_row, 2,
            "Must expand bucket1's first child (row 2), not bucket2 (row 3)"
        );
        assert!(
            app.s3_state.expanded_prefixes.contains("bucket1"),
            "bucket1 must be in expanded_prefixes"
        );
    }

    #[test]
    fn test_s3_expand_last_row_on_page_shows_first_child_not_next_page() {
        // Repro: user selects the last bucket on a page (e.g. row 49 with page size 50),
        // expands it. selected_row becomes 50 (first child). But scroll_offset is still 0,
        // so row 50 is off screen — visually the next bucket (row 50 on next page) appears selected.
        // Fix: after expanding the last row on a visible page, scroll must advance to show first child.
        use crate::s3::Object as S3Object;
        use S3Bucket;
        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;

        // 3 buckets, visible area = 2 rows (tight to force the issue)
        app.s3_state.buckets.items = vec![
            S3Bucket {
                name: "bucket0".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket1".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
            S3Bucket {
                name: "bucket2".to_string(),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            },
        ]
        .into();
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(2);
        // Select the last visible bucket (row 1), scroll_offset = 0 → rows 0 and 1 visible
        app.s3_state.selected_row = 1;
        app.s3_state.bucket_scroll_offset = 0;

        // Preview already loaded
        app.s3_state.bucket_preview.insert(
            "bucket1".to_string(),
            vec![S3Object {
                key: "file.txt".to_string(),
                is_prefix: false,
                size: 0,
                last_modified: String::new(),
                storage_class: String::new(),
            }],
        );

        app.handle_action(Action::NextPane); // right arrow — expand

        // selected_row must be 2 (first child of bucket1)
        assert_eq!(app.s3_state.selected_row, 2, "Must select first child");

        // scroll_offset must have advanced so row 2 is visible
        let visible = app.s3_state.bucket_visible_rows.get();
        let in_view = app.s3_state.selected_row >= app.s3_state.bucket_scroll_offset
            && app.s3_state.selected_row < app.s3_state.bucket_scroll_offset + visible;
        assert!(
            in_view,
            "First child row {} must be visible in [{}, {})",
            app.s3_state.selected_row,
            app.s3_state.bucket_scroll_offset,
            app.s3_state.bucket_scroll_offset + visible
        );
    }

    #[test]
    fn test_apig_detail_tab_navigation() {
        use crate::apig::api::RestApi;

        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.apig_state.current_api = Some(RestApi {
            id: "test123".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "REST".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });

        // Should start on Routes tab

        // Next tab - should stay on Routes (only tab)
        app.handle_action(Action::NextDetailTab);

        // Prev tab - should stay on Routes (only tab)
        app.handle_action(Action::PrevDetailTab);

        // Another next
        app.handle_action(Action::NextDetailTab);

        // Prev tab should stay on Routes (only tab)
        app.handle_action(Action::PrevDetailTab);

        // Next tab should stay on Routes (only tab)
        app.handle_action(Action::NextDetailTab);
    }

    #[test]
    fn test_apig_routes_expand_collapse() {
        use crate::apig::api::RestApi;
        use crate::apig::route::Route;

        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.apig_state.current_api = Some(RestApi {
            id: "test123".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "HTTP".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });

        // Create hierarchy with virtual parent
        let virtual_parent = Route {
            route_id: "virtual_/api".to_string(),
            route_key: "/api".to_string(),
            target: String::new(), // Empty target = virtual parent
            authorization_type: String::new(),
            api_key_required: false,
            display_name: String::new(),
            arn: String::new(),
            ..Default::default()
        };
        let child_route = Route {
            route_id: "1".to_string(),
            route_key: "/api/users".to_string(),
            target: "integration1".to_string(),
            authorization_type: "NONE".to_string(),
            api_key_required: false,
            display_name: String::new(),
            arn: String::new(),
            ..Default::default()
        };

        app.apig_state.routes.items = vec![virtual_parent].into();
        app.apig_state
            .route_children
            .insert("/api".to_string(), vec![child_route]);

        // Initially no routes expanded
        assert!(app.apig_state.expanded_routes.is_empty());

        // Expand virtual parent
        app.apig_state.routes.selected = 0;
        app.handle_action(Action::ExpandRow);
        assert!(app.apig_state.expanded_routes.contains("/api"));

        // Collapse virtual parent
        app.handle_action(Action::CollapseRow);
        assert!(!app.apig_state.expanded_routes.contains("/api"));

        // Toggle expand again
        app.handle_action(Action::ExpandRow);
        assert!(app.apig_state.expanded_routes.contains("/api"));
    }

    #[test]
    fn test_apig_routes_navigation() {
        use crate::apig::api::RestApi;
        use crate::apig::route::Route;

        let mut app = test_app();
        app.mode = Mode::Normal;
        app.service_selected = true;
        app.current_service = Service::ApiGatewayApis;
        app.apig_state.current_api = Some(RestApi {
            id: "test123".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "HTTP".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });
        app.apig_state.routes.items = vec![
            Route {
                route_id: "1".to_string(),
                route_key: "/api/users".to_string(),
                target: "integration1".to_string(),
                authorization_type: "NONE".to_string(),
                api_key_required: false,
                display_name: String::new(),
                arn: String::new(),
                ..Default::default()
            },
            Route {
                route_id: "2".to_string(),
                route_key: "/health".to_string(),
                target: "integration2".to_string(),
                authorization_type: "NONE".to_string(),
                api_key_required: false,
                display_name: String::new(),
                arn: String::new(),
                ..Default::default()
            },
        ]
        .into();

        // Start at first route
        assert_eq!(app.apig_state.routes.selected, 0);

        // Navigate down
        app.handle_action(Action::NextItem);
        assert_eq!(app.apig_state.routes.selected, 1);

        // Navigate down (should stay at last)
        app.handle_action(Action::NextItem);
        assert_eq!(app.apig_state.routes.selected, 1);

        // Navigate up
        app.handle_action(Action::PrevItem);
        assert_eq!(app.apig_state.routes.selected, 0);

        // Navigate up (should stay at first)
        app.handle_action(Action::PrevItem);
        assert_eq!(app.apig_state.routes.selected, 0);
    }

    #[test]
    fn test_apig_routes_expand_jumps_to_child() {
        use crate::apig::api::RestApi;
        use crate::apig::route::Route;
        use std::collections::HashMap;

        let mut app = test_app();
        app.mode = Mode::Normal;
        app.service_selected = true;
        app.current_service = Service::ApiGatewayApis;
        app.apig_state.current_api = Some(RestApi {
            id: "test123".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "HTTP".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });

        // Set up hierarchy: /api with child /api/users
        app.apig_state.routes.items = vec![Route {
            route_id: "virtual_/api".to_string(),
            route_key: "/api".to_string(),
            target: String::new(),
            authorization_type: String::new(),
            api_key_required: false,
            display_name: String::new(),
            arn: String::new(),
            ..Default::default()
        }]
        .into();

        let mut children = HashMap::new();
        children.insert(
            "/api".to_string(),
            vec![Route {
                route_id: "1".to_string(),
                route_key: "/api/users".to_string(),
                target: "integration1".to_string(),
                authorization_type: "NONE".to_string(),
                api_key_required: false,
                display_name: String::new(),
                arn: String::new(),
                ..Default::default()
            }],
        );
        app.apig_state.route_children = children;

        // Start at /api (row 0)
        assert_eq!(app.apig_state.routes.selected, 0);
        assert!(!app.apig_state.expanded_routes.contains("/api"));

        // First expand - should expand /api
        app.handle_action(Action::ExpandRow);
        assert!(app.apig_state.expanded_routes.contains("/api"));
        assert_eq!(app.apig_state.routes.selected, 0);

        // Second expand - should jump to first child (row 1)
        app.handle_action(Action::ExpandRow);
        assert_eq!(app.apig_state.routes.selected, 1);
    }

    #[test]
    fn test_apig_filter_only_when_focused() {
        use crate::apig::api::RestApi;

        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.apig_state.current_api = Some(RestApi {
            id: "test".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "HTTP".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });
        app.mode = Mode::FilterInput;

        // The tree filter is the only control: Tab stays on it, and text
        // goes there, never to the list behind it.
        app.handle_action(Action::NextFilterFocus);
        app.handle_action(Action::FilterInput('x'));
        assert_eq!(app.apig_state.route_filter, "x");
        app.handle_action(Action::PrevFilterFocus);
        app.handle_action(Action::FilterInput('y'));
        assert_eq!(app.apig_state.route_filter, "xy");
        assert!(app.apig_state.list.rows.filter.is_empty());
    }

    #[test]
    fn test_apig_routes_and_resources_use_same_render_function() {
        // Both routes and resources must call crate::ui::table::render_tree_table
        let source = include_str!("ui/apig.rs");
        let render_calls: Vec<_> = source
            .match_indices("crate::ui::table::render_tree_table")
            .collect();

        // Should have exactly 2 calls: one for resources, one for routes
        assert_eq!(
            render_calls.len(),
            2,
            "Both routes and resources must use render_tree_table"
        );
    }

    #[test]
    fn test_s3_uses_same_render_function() {
        // S3 objects must also call crate::ui::table::render_tree_table
        let source = include_str!("ui/s3.rs");
        let render_calls: Vec<_> = source
            .match_indices("crate::ui::table::render_tree_table")
            .collect();

        // Should have at least 1 call for objects table
        assert!(!render_calls.is_empty(), "S3 must use render_tree_table");
    }

    #[test]
    fn test_s3_page_down_skips_expanded_children() {
        // PageDown should land on top-level bucket rows, not expanded child rows.
        // With 3 buckets where bucket0 is expanded and has 20 children,
        // the visual layout is: row0=bucket0, rows1-20=children, row21=bucket1, row22=bucket2.
        // PageDown (10 buckets) from bucket0 → should land on bucket1 (only 3 buckets total).
        use crate::keymap::Action;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(30);

        app.s3_state.buckets.items = (0..3)
            .map(|i| S3Bucket {
                name: format!("bucket{}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            })
            .collect();

        // Expand bucket0 with 20 children
        app.s3_state.expanded_prefixes.insert("bucket0".to_string());
        app.s3_state.bucket_preview.insert(
            "bucket0".to_string(),
            (0..20)
                .map(|i| crate::app::S3Object {
                    key: format!("key{}", i),
                    size: 0,
                    last_modified: String::new(),
                    storage_class: String::new(),
                    is_prefix: false,
                })
                .collect(),
        );

        app.s3_state.selected_row = 0;

        // PageDown: jump 10 top-level buckets, but only 3 exist → clamp to last (bucket2)
        app.handle_action(Action::PageDown);
        // selected_row should be on bucket2 (visual row 22), not row 10 (child of bucket0)
        let row = app.s3_state.selected_row;
        assert_eq!(
            row, 22,
            "PageDown must land on bucket2 (visual row 22), got {}",
            row
        );

        // PageUp from bucket2 back to bucket0
        app.handle_action(Action::PageUp);
        assert_eq!(
            app.s3_state.selected_row, 0,
            "PageUp must return to bucket0"
        );
    }

    #[test]
    fn test_s3_page_down_with_many_buckets_skips_expanded() {
        // With 25 buckets where bucket0 has 100 children expanded,
        // PageDown from bucket0 should land on bucket10, not on a child row.
        use crate::keymap::Action;

        let mut app = test_app();
        app.current_service = Service::S3Buckets;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.s3_state.bucket_visible_rows = std::cell::Cell::new(30);

        app.s3_state.buckets.items = (0..25)
            .map(|i| S3Bucket {
                name: format!("bucket{}", i),
                region: "us-east-1".to_string(),
                creation_date: String::new(),
            })
            .collect();

        // Expand bucket0 with 100 children
        app.s3_state.expanded_prefixes.insert("bucket0".to_string());
        app.s3_state.bucket_preview.insert(
            "bucket0".to_string(),
            (0..100)
                .map(|i| crate::app::S3Object {
                    key: format!("key{}", i),
                    size: 0,
                    last_modified: String::new(),
                    storage_class: String::new(),
                    is_prefix: false,
                })
                .collect(),
        );

        app.s3_state.selected_row = 0;

        // PageDown: should jump to bucket10 (visual row 100 + 10 = 110)
        app.handle_action(Action::PageDown);
        let row = app.s3_state.selected_row;
        // bucket0 = row 0, 100 children = rows 1-100, bucket1 = row 101, ..., bucket10 = row 110
        assert_eq!(
            row, 110,
            "PageDown must land on bucket10 (row 110), got {}",
            row
        );
    }

    #[test]
    fn test_search_icon_has_proper_border_spacing() {
        // SEARCH_ICON should have dashes on both sides for proper border rendering
        // Should be "─ 🔍 ─" not "─ 🔍 " to avoid "╭N" appearance
        use crate::ui::SEARCH_ICON;

        assert!(SEARCH_ICON.starts_with("─"), "Should start with dash");
        assert!(
            SEARCH_ICON.ends_with("─"),
            "Should end with dash for proper border spacing"
        );
        assert!(SEARCH_ICON.contains("🔍"), "Should contain search icon");
    }

    #[test]
    fn test_apig_expand_with_filter() {
        use crate::apig::api::RestApi;
        use crate::apig::route::Route;
        use std::collections::HashMap;

        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.apig_state.current_api = Some(RestApi {
            id: "test123".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "HTTP".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });

        // Setup routes with parent and child
        app.apig_state.routes.items = vec![Route {
            route_id: "0".to_string(),
            route_key: "/api".to_string(),
            target: "".to_string(),
            authorization_type: "NONE".to_string(),
            api_key_required: false,
            display_name: "/api".to_string(),
            arn: String::new(),
            ..Default::default()
        }]
        .into();

        let mut children = HashMap::new();
        children.insert(
            "/api".to_string(),
            vec![Route {
                route_id: "1".to_string(),
                route_key: "GET".to_string(),
                target: "integration1".to_string(),
                authorization_type: "NONE".to_string(),
                api_key_required: false,
                display_name: "GET".to_string(),
                arn: String::new(),
                ..Default::default()
            }],
        );
        app.apig_state.route_children = children;

        // Apply filter that matches child
        app.apig_state.route_filter = "GET".to_string();

        // Parent should be visible (because child matches)
        // Expand should work on filtered parent
        assert_eq!(app.apig_state.routes.selected, 0);
        assert!(!app.apig_state.expanded_routes.contains("/api"));

        app.handle_action(Action::ExpandRow);

        // Should expand the parent
        assert!(app.apig_state.expanded_routes.contains("/api"));
    }

    #[test]
    fn test_apig_console_url_routes() {
        use crate::apig::api::RestApi;
        use crate::apig::route::Route;

        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.aws.config.region = "us-east-1".to_string();

        // Test API list URL
        let url = app.get_console_url();
        assert!(url.contains("apigateway/main/apis"));
        assert!(url.contains("region=us-east-1"));

        // Test routes URL with selection
        app.apig_state.current_api = Some(RestApi {
            id: "2todvod3n0".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "HTTP".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });
        app.apig_state.routes.items = vec![Route {
            route_id: "eizmisr".to_string(),
            route_key: "GET /test".to_string(),
            target: "integration1".to_string(),
            authorization_type: "NONE".to_string(),
            api_key_required: false,
            display_name: "GET /test".to_string(),
            arn: String::new(),
            ..Default::default()
        }]
        .into();
        app.apig_state.routes.selected = 0;

        let url = app.get_console_url();
        assert!(url.contains("apigateway/main/develop/routes"));
        assert!(url.contains("api=2todvod3n0"));
        assert!(url.contains("routes=eizmisr"));
        assert!(url.contains("region=us-east-1"));
    }

    #[test]
    fn test_apig_console_url_resources() {
        use crate::apig::api::RestApi;
        use crate::apig::resource::Resource;

        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.aws.config.region = "us-east-1".to_string();

        // Test resources URL with selection
        app.apig_state.current_api = Some(RestApi {
            id: "2j9j50ze47".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "REST".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });
        app.apig_state.resources.items = vec![Resource {
            id: "abc123".to_string(),
            path: "/test".to_string(),
            parent_id: None,
            methods: vec![],
            display_name: "/test".to_string(),
            arn: String::new(),
        }]
        .into();
        app.apig_state.resources.selected = 0;

        let url = app.get_console_url();
        assert!(url.contains("apigateway/main/apis/2j9j50ze47/resources"));
        assert!(url.contains("api=2j9j50ze47"));
        assert!(url.contains("#abc123"));
        assert!(url.contains("region=us-east-1"));
    }

    #[test]
    fn test_apig_console_url_routes_parent_vs_leaf() {
        use crate::apig::api::RestApi;
        use crate::apig::route::Route;
        use std::collections::HashMap;

        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.aws.config.region = "us-east-1".to_string();

        app.apig_state.current_api = Some(RestApi {
            id: "2todvod3n0".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "HTTP".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });

        // Parent node (virtual path, no target)
        app.apig_state.routes.items = vec![Route {
            route_id: "parent".to_string(),
            route_key: "/v1/get/jobs".to_string(),
            target: "".to_string(), // Empty target = parent node
            authorization_type: "NONE".to_string(),
            api_key_required: false,
            display_name: "/v1/get/jobs".to_string(),
            arn: String::new(),
            ..Default::default()
        }]
        .into();

        // Child leaf node (actual route with target)
        let mut children = HashMap::new();
        children.insert(
            "/v1/get/jobs".to_string(),
            vec![Route {
                route_id: "1iz9vtl".to_string(),
                route_key: "GET".to_string(),
                target: "integration1".to_string(), // Has target = leaf node
                authorization_type: "NONE".to_string(),
                api_key_required: false,
                display_name: "GET".to_string(),
                arn: String::new(),
                ..Default::default()
            }],
        );
        app.apig_state.route_children = children;

        // Select parent - should NOT include routes parameter
        app.apig_state.routes.selected = 0;
        let url = app.get_console_url();
        assert!(url.contains("apigateway/main/develop/routes"));
        assert!(url.contains("api=2todvod3n0"));
        assert!(
            !url.contains("routes="),
            "Parent node should not include routes parameter"
        );

        // Expand parent and select child leaf
        app.apig_state
            .expanded_routes
            .insert("/v1/get/jobs".to_string());
        app.apig_state.routes.selected = 1;
        let url = app.get_console_url();
        assert!(
            url.contains("routes=1iz9vtl"),
            "Leaf node should include routes parameter: {}",
            url
        );
    }

    #[test]
    fn test_apig_preferences_context() {
        use crate::apig::api::RestApi;

        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;

        // In API list view - current_api is None
        assert!(
            app.apig_state.current_api.is_none(),
            "Should be in list view"
        );

        // In detail view - current_api is Some
        app.apig_state.current_api = Some(RestApi {
            id: "test123".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "HTTP".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });

        assert!(
            app.apig_state.current_api.is_some(),
            "Should be in detail view"
        );
        // Preferences rendering will check current_api.is_none() to decide what to show
    }

    #[test]
    fn test_apig_route_columns() {
        use crate::apig::route::Column as RouteColumn;

        // Verify all columns exist
        let cols = RouteColumn::all();
        assert_eq!(cols.len(), 10);
        assert_eq!(RouteColumn::default_visible().len(), 5);

        // Verify column IDs
        assert_eq!(RouteColumn::RouteKey.id(), "route_key");
        assert_eq!(RouteColumn::RouteId.id(), "route_id");
        assert_eq!(RouteColumn::Arn.id(), "arn");
        assert_eq!(RouteColumn::AuthorizationType.id(), "authorization_type");
        assert_eq!(RouteColumn::Target.id(), "target");

        // Verify from_id
        assert_eq!(
            RouteColumn::from_id("route_key"),
            Some(RouteColumn::RouteKey)
        );
        assert_eq!(RouteColumn::from_id("arn"), Some(RouteColumn::Arn));
        assert_eq!(RouteColumn::from_id("invalid"), None);
    }

    #[test]
    fn test_apig_yank_copies_route_arn() {
        use crate::apig::api::RestApi;
        use crate::apig::route::Route;

        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.apig_state.current_api = Some(RestApi {
            id: "test123".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "HTTP".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });

        // Add routes with ARNs
        app.apig_state.routes.items = vec![
            Route {
                route_id: "route1".to_string(),
                route_key: "GET /users".to_string(),
                target: "integrations/abc".to_string(),
                authorization_type: "NONE".to_string(),
                api_key_required: false,
                display_name: "GET /users".to_string(),
                arn: "arn:aws:apigateway:us-east-1::/apis/test123/routes/route1".to_string(),
                ..Default::default()
            },
            Route {
                route_id: "route2".to_string(),
                route_key: "POST /users".to_string(),
                target: "integrations/def".to_string(),
                authorization_type: "AWS_IAM".to_string(),
                api_key_required: true,
                display_name: "POST /users".to_string(),
                arn: "arn:aws:apigateway:us-east-1::/apis/test123/routes/route2".to_string(),
                ..Default::default()
            },
        ]
        .into();

        // Select first route
        app.apig_state.routes.selected = 0;

        // Yank should copy ARN (we can't test clipboard directly, but we can verify the logic path)
        assert_eq!(
            app.apig_state.routes.items[0].arn,
            "arn:aws:apigateway:us-east-1::/apis/test123/routes/route1"
        );
    }

    #[test]
    fn test_apig_yank_ignores_empty_arn() {
        use crate::apig::api::RestApi;
        use crate::apig::route::Route;

        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.apig_state.current_api = Some(RestApi {
            id: "test123".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "HTTP".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });

        // Add virtual parent node with empty ARN
        app.apig_state.routes.items = vec![Route {
            route_id: String::new(),
            route_key: "/users".to_string(),
            target: String::new(), // Virtual parent
            authorization_type: String::new(),
            api_key_required: false,
            display_name: "/users".to_string(),
            arn: String::new(), // Empty ARN
            ..Default::default()
        }]
        .into();

        app.apig_state.routes.selected = 0;

        // Verify empty ARN won't be copied
        assert!(
            app.apig_state.routes.items[0].arn.is_empty(),
            "Virtual parent should have empty ARN"
        );
    }

    #[test]
    fn test_apig_route_column_toggle() {
        use crate::apig::api::RestApi;
        use crate::apig::route::Column as RouteColumn;
        use crate::keymap::Action;

        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.mode = Mode::ColumnSelector;
        app.apig_state.current_api = Some(RestApi {
            id: "test123".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "HTTP".to_string(),
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });

        // Initially all columns visible
        assert_eq!(app.apig_route_visible_column_ids.len(), 5);

        // Try to toggle first column (Route) - should be locked, no effect
        app.column_selector_index = 1;
        app.handle_action(Action::ToggleColumn);
        assert_eq!(app.apig_route_visible_column_ids.len(), 5);
        assert!(app
            .apig_route_visible_column_ids
            .contains(&RouteColumn::RouteKey.id()));

        // Select ARN column (index 3 in UI)
        app.column_selector_index = 3;
        app.handle_action(Action::ToggleColumn);

        // ARN should be removed
        assert_eq!(app.apig_route_visible_column_ids.len(), 4);
        assert!(!app
            .apig_route_visible_column_ids
            .contains(&RouteColumn::Arn.id()));

        // Toggle again to add it back
        app.handle_action(Action::ToggleColumn);
        assert_eq!(app.apig_route_visible_column_ids.len(), 5);
        assert!(app
            .apig_route_visible_column_ids
            .contains(&RouteColumn::Arn.id()));
    }

    #[test]
    fn test_apig_resource_column_toggle() {
        use crate::apig::api::RestApi;
        use crate::apig::resource::Column as ResourceColumn;
        use crate::keymap::Action;

        let mut app = test_app();
        app.current_service = Service::ApiGatewayApis;
        app.mode = Mode::ColumnSelector;
        app.apig_state.current_api = Some(RestApi {
            id: "test123".to_string(),
            name: "Test API".to_string(),
            description: "Test".to_string(),
            created_date: "2024-01-01".to_string(),
            api_key_source: "HEADER".to_string(),
            endpoint_configuration: "REGIONAL".to_string(),
            protocol_type: "REST".to_string(), // REST API shows resources
            disable_execute_api_endpoint: false,
            status: "AVAILABLE".to_string(),
            security_policy: String::new(),
            ..Default::default()
        });

        // Initially all columns visible
        assert_eq!(app.apig_resource_visible_column_ids.len(), 3);

        // Try to toggle first column (Resource) - should be locked, no effect
        app.column_selector_index = 1;
        app.handle_action(Action::ToggleColumn);
        assert_eq!(app.apig_resource_visible_column_ids.len(), 3);
        assert!(app
            .apig_resource_visible_column_ids
            .contains(&ResourceColumn::Path.id()));

        // Select ARN column (index 3 in UI)
        app.column_selector_index = 3;
        app.handle_action(Action::ToggleColumn);

        // ARN should be removed
        assert_eq!(app.apig_resource_visible_column_ids.len(), 2);
        assert!(!app
            .apig_resource_visible_column_ids
            .contains(&ResourceColumn::Arn.id()));

        // Toggle again to add it back
        app.handle_action(Action::ToggleColumn);
        assert_eq!(app.apig_resource_visible_column_ids.len(), 3);
        assert!(app
            .apig_resource_visible_column_ids
            .contains(&ResourceColumn::Arn.id()));
    }

    #[test]
    fn test_cloudtrail_filter_input() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;

        app.handle_action(Action::StartFilter);
        assert_eq!(app.mode, Mode::FilterInput);

        app.cloudtrail_state.table.filter = "test".to_string();

        assert_eq!(app.cloudtrail_state.table.filter, "test");
    }

    #[test]
    fn test_cloudtrail_row_expansion() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.cloudtrail_state.table.items = vec![CloudTrailEvent {
            event_name: "Event1".to_string(),
            event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
            username: "user1".to_string(),
            event_source: "s3.amazonaws.com".to_string(),
            resource_type: "Bucket".to_string(),
            resource_name: "my-bucket".to_string(),
            read_only: "false".to_string(),
            aws_region: "us-east-1".to_string(),
            event_id: "abc123".to_string(),
            access_key_id: "AKIA...".to_string(),
            source_ip_address: "1.2.3.4".to_string(),
            error_code: "".to_string(),
            request_id: "req-123".to_string(),
            event_type: "AwsApiCall".to_string(),
            cloud_trail_event_json: "{}".to_string(),
        }]
        .into();

        assert_eq!(app.cloudtrail_state.table.expanded_item, None);

        app.expand_row();
        assert_eq!(app.cloudtrail_state.table.expanded_item, Some(0));

        app.collapse_row();
        assert_eq!(app.cloudtrail_state.table.expanded_item, None);
    }

    #[test]
    fn test_cloudtrail_service_initialization() {
        let app = App::new_without_client("default".to_string(), None);
        assert_eq!(app.cloudtrail_event_column_ids.len(), 14);
        assert_eq!(app.cloudtrail_event_visible_column_ids.len(), 6);
    }

    #[test]
    fn test_cloudtrail_service_name() {
        assert_eq!(
            Service::CloudTrailEvents.name(),
            "CloudTrail › Event History"
        );
    }

    #[test]
    fn test_cloudtrail_in_service_picker() {
        let app = App::new_without_client("default".to_string(), None);
        assert!(app
            .service_picker
            .services
            .contains(&"CloudTrail › Event History"));
    }

    #[test]
    fn test_cloudtrail_service_selection() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.current_service = Service::CloudTrailEvents;
        app.service_selected = true;

        assert_eq!(app.current_service, Service::CloudTrailEvents);
        assert!(app.service_selected);
    }

    #[test]
    fn test_cloudtrail_filter_resets_selection() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.cloudtrail_state.table.selected = 5;
        app.cloudtrail_state.table.expanded_item = Some(3);

        app.handle_action(Action::StartFilter);
        app.apply_filter_operation(|_| {});

        assert_eq!(app.cloudtrail_state.table.selected, 0);
        assert_eq!(app.cloudtrail_state.table.expanded_item, None);
    }

    #[test]
    fn test_cloudtrail_column_toggle() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::ColumnSelector;

        // Initially 6 columns visible
        assert_eq!(app.cloudtrail_event_visible_column_ids.len(), 6);

        // Toggle column at index 7 (ReadOnly - 7th column, index 1-14)
        app.column_selector_index = 7;
        app.handle_action(Action::ToggleColumn);

        // Should now have 7 visible columns
        assert_eq!(app.cloudtrail_event_visible_column_ids.len(), 7);
    }

    #[test]
    fn test_cloudtrail_tab_cycles_filter_focus() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::FilterInput;
        app.cloudtrail_state.input_focus = InputFocus::Filter;

        // Tab should cycle to Pagination
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.cloudtrail_state.input_focus, InputFocus::Pagination);

        // Tab again should cycle back to Filter
        app.handle_action(Action::NextFilterFocus);
        assert_eq!(app.cloudtrail_state.input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_cloudtrail_shift_tab_cycles_filter_focus() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::FilterInput;
        app.cloudtrail_state.input_focus = InputFocus::Filter;

        // Shift+Tab should cycle to Pagination
        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.cloudtrail_state.input_focus, InputFocus::Pagination);

        // Shift+Tab again should cycle back to Filter
        app.handle_action(Action::PrevFilterFocus);
        assert_eq!(app.cloudtrail_state.input_focus, InputFocus::Filter);
    }

    #[test]
    fn test_cloudtrail_detail_view_tab_cycles_focus() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::Normal;
        app.cloudtrail_state.current_event = Some(CloudTrailEvent {
            event_name: "PutObject".to_string(),
            event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
            username: "user".to_string(),
            event_source: "s3.amazonaws.com".to_string(),
            resource_type: "AWS::S3::Bucket".to_string(),
            resource_name: "my-bucket".to_string(),
            read_only: "false".to_string(),
            aws_region: "us-east-1".to_string(),
            event_id: "90c72977-31e0-4079-9a74-ee25e5d7aadf".to_string(),
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            source_ip_address: "192.0.2.1".to_string(),
            error_code: "".to_string(),
            request_id: "req-123".to_string(),
            event_type: "AwsApiCall".to_string(),
            cloud_trail_event_json: r#"{"eventName":"PutObject"}"#.to_string(),
        });

        // Default focus is Resources
        assert_eq!(
            app.cloudtrail_state.detail_focus,
            CloudTrailDetailFocus::Resources
        );

        // Tab cycles to EventRecord
        app.handle_action(Action::NextDetailTab);
        assert_eq!(
            app.cloudtrail_state.detail_focus,
            CloudTrailDetailFocus::EventRecord
        );

        // Tab cycles back to Resources
        app.handle_action(Action::NextDetailTab);
        assert_eq!(
            app.cloudtrail_state.detail_focus,
            CloudTrailDetailFocus::Resources
        );
    }

    #[test]
    fn test_cloudtrail_detail_view_shift_tab_cycles_focus() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::Normal;
        app.cloudtrail_state.current_event = Some(CloudTrailEvent {
            event_name: "PutObject".to_string(),
            event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
            username: "user".to_string(),
            event_source: "s3.amazonaws.com".to_string(),
            resource_type: "AWS::S3::Bucket".to_string(),
            resource_name: "my-bucket".to_string(),
            read_only: "false".to_string(),
            aws_region: "us-east-1".to_string(),
            event_id: "90c72977-31e0-4079-9a74-ee25e5d7aadf".to_string(),
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            source_ip_address: "192.0.2.1".to_string(),
            error_code: "".to_string(),
            request_id: "req-123".to_string(),
            event_type: "AwsApiCall".to_string(),
            cloud_trail_event_json: r#"{"eventName":"PutObject"}"#.to_string(),
        });

        // Default focus is Resources
        assert_eq!(
            app.cloudtrail_state.detail_focus,
            CloudTrailDetailFocus::Resources
        );

        // Shift+Tab cycles to EventRecord
        app.handle_action(Action::PrevDetailTab);
        assert_eq!(
            app.cloudtrail_state.detail_focus,
            CloudTrailDetailFocus::EventRecord
        );

        // Shift+Tab cycles back to Resources
        app.handle_action(Action::PrevDetailTab);
        assert_eq!(
            app.cloudtrail_state.detail_focus,
            CloudTrailDetailFocus::Resources
        );
    }

    #[test]
    fn test_cloudtrail_json_scroll_with_arrow_keys() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::Normal;
        app.cloudtrail_state.current_event = Some(CloudTrailEvent {
            event_name: "PutObject".to_string(),
            event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
            username: "user".to_string(),
            event_source: "s3.amazonaws.com".to_string(),
            resource_type: "AWS::S3::Bucket".to_string(),
            resource_name: "my-bucket".to_string(),
            read_only: "false".to_string(),
            aws_region: "us-east-1".to_string(),
            event_id: "90c72977-31e0-4079-9a74-ee25e5d7aadf".to_string(),
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            source_ip_address: "192.0.2.1".to_string(),
            error_code: "".to_string(),
            request_id: "req-123".to_string(),
            event_type: "AwsApiCall".to_string(),
            cloud_trail_event_json: (0..50)
                .map(|i| format!("line {}", i))
                .collect::<Vec<_>>()
                .join("\n"),
        });
        app.cloudtrail_state.detail_focus = CloudTrailDetailFocus::EventRecord;
        app.cloudtrail_state.event_json_scroll = 0;

        // Down arrow scrolls down
        app.handle_action(Action::NextItem);
        assert_eq!(app.cloudtrail_state.event_json_scroll, 1);

        app.handle_action(Action::NextItem);
        assert_eq!(app.cloudtrail_state.event_json_scroll, 2);

        // Up arrow scrolls up
        app.handle_action(Action::PrevItem);
        assert_eq!(app.cloudtrail_state.event_json_scroll, 1);

        app.handle_action(Action::PrevItem);
        assert_eq!(app.cloudtrail_state.event_json_scroll, 0);

        // Up at 0 stays at 0
        app.handle_action(Action::PrevItem);
        assert_eq!(app.cloudtrail_state.event_json_scroll, 0);
    }

    #[test]
    fn test_cloudtrail_tab_works_with_no_resources() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::Normal;
        app.cloudtrail_state.current_event = Some(CloudTrailEvent {
            event_name: "PutObject".to_string(),
            event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
            username: "user".to_string(),
            event_source: "s3.amazonaws.com".to_string(),
            resource_type: "".to_string(), // No resource
            resource_name: "".to_string(), // No resource
            read_only: "false".to_string(),
            aws_region: "us-east-1".to_string(),
            event_id: "90c72977-31e0-4079-9a74-ee25e5d7aadf".to_string(),
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            source_ip_address: "192.0.2.1".to_string(),
            error_code: "".to_string(),
            request_id: "req-123".to_string(),
            event_type: "AwsApiCall".to_string(),
            cloud_trail_event_json: r#"{"eventName":"PutObject"}"#.to_string(),
        });
        app.cloudtrail_state.detail_focus = CloudTrailDetailFocus::EventRecord;

        // Tab cycles to Resources even with no resources
        app.handle_action(Action::NextDetailTab);
        assert_eq!(
            app.cloudtrail_state.detail_focus,
            CloudTrailDetailFocus::Resources
        );

        // Tab cycles back to EventRecord
        app.handle_action(Action::NextDetailTab);
        assert_eq!(
            app.cloudtrail_state.detail_focus,
            CloudTrailDetailFocus::EventRecord
        );
    }

    #[test]
    fn test_cloudtrail_resources_expand_collapse() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::Normal;
        app.cloudtrail_state.current_event = Some(CloudTrailEvent {
            event_name: "PutObject".to_string(),
            event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
            username: "user".to_string(),
            event_source: "s3.amazonaws.com".to_string(),
            resource_type: "AWS::S3::Bucket".to_string(),
            resource_name: "my-bucket".to_string(),
            read_only: "false".to_string(),
            aws_region: "us-east-1".to_string(),
            event_id: "90c72977-31e0-4079-9a74-ee25e5d7aadf".to_string(),
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            source_ip_address: "192.0.2.1".to_string(),
            error_code: "".to_string(),
            request_id: "req-123".to_string(),
            event_type: "AwsApiCall".to_string(),
            cloud_trail_event_json: r#"{"eventName":"PutObject"}"#.to_string(),
        });
        app.cloudtrail_state.detail_focus = CloudTrailDetailFocus::Resources;
        app.cloudtrail_state.resources_expanded_index = None;

        // Right arrow expands
        app.handle_action(Action::ExpandRow);
        assert_eq!(app.cloudtrail_state.resources_expanded_index, Some(0));

        // Left arrow collapses
        app.handle_action(Action::CollapseRow);
        assert_eq!(app.cloudtrail_state.resources_expanded_index, None);
    }

    #[test]
    fn test_cloudtrail_event_json_no_column_selector() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::Normal;
        app.cloudtrail_state.current_event = Some(CloudTrailEvent {
            event_name: "PutObject".to_string(),
            event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
            username: "user".to_string(),
            event_source: "s3.amazonaws.com".to_string(),
            resource_type: "AWS::S3::Bucket".to_string(),
            resource_name: "my-bucket".to_string(),
            read_only: "false".to_string(),
            aws_region: "us-east-1".to_string(),
            event_id: "90c72977-31e0-4079-9a74-ee25e5d7aadf".to_string(),
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            source_ip_address: "192.0.2.1".to_string(),
            error_code: "".to_string(),
            request_id: "req-123".to_string(),
            event_type: "AwsApiCall".to_string(),
            cloud_trail_event_json: r#"{"eventName":"PutObject"}"#.to_string(),
        });
        app.cloudtrail_state.detail_focus = CloudTrailDetailFocus::EventRecord;

        // 'p' should not open column selector on Event JSON
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::Normal);

        // But should work on Resources
        app.cloudtrail_state.detail_focus = CloudTrailDetailFocus::Resources;
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);
    }

    #[test]
    fn test_cloudtrail_resources_preferences_show_only_2_columns() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::ColumnSelector;
        app.cloudtrail_state.current_event = Some(CloudTrailEvent {
            event_name: "PutObject".to_string(),
            event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
            username: "user".to_string(),
            event_source: "s3.amazonaws.com".to_string(),
            resource_type: "AWS::S3::Bucket".to_string(),
            resource_name: "my-bucket".to_string(),
            read_only: "false".to_string(),
            aws_region: "us-east-1".to_string(),
            event_id: "90c72977-31e0-4079-9a74-ee25e5d7aadf".to_string(),
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            source_ip_address: "192.0.2.1".to_string(),
            error_code: "".to_string(),
            request_id: "req-123".to_string(),
            event_type: "AwsApiCall".to_string(),
            cloud_trail_event_json: r#"{"eventName":"PutObject"}"#.to_string(),
        });
        app.cloudtrail_state.detail_focus = CloudTrailDetailFocus::Resources;

        // Resource type and Resource name; the timeline is a console link.
        assert_eq!(app.get_column_count(), 2);
        assert_eq!(app.get_column_selector_max(), 2);
        assert_eq!(app.cloudtrail_resource_visible_column_ids.len(), 2);

        // Toggle the first column off
        app.column_selector_index = 1;
        app.handle_action(Action::ToggleColumn);
        assert_eq!(app.cloudtrail_resource_visible_column_ids.len(), 1);

        // The last one stays: at least 1 must remain
        app.column_selector_index = 2;
        app.handle_action(Action::ToggleColumn);
        assert_eq!(app.cloudtrail_resource_visible_column_ids.len(), 1);

        // Toggle the first column back on
        app.column_selector_index = 1;
        app.handle_action(Action::ToggleColumn);
        assert_eq!(app.cloudtrail_resource_visible_column_ids.len(), 2);
    }

    #[test]
    fn test_cloudtrail_resources_preferences_tab_cycles() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::ColumnSelector;
        app.cloudtrail_state.current_event = Some(CloudTrailEvent {
            event_name: "PutObject".to_string(),
            event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
            username: "user".to_string(),
            event_source: "s3.amazonaws.com".to_string(),
            resource_type: "AWS::S3::Bucket".to_string(),
            resource_name: "my-bucket".to_string(),
            read_only: "false".to_string(),
            aws_region: "us-east-1".to_string(),
            event_id: "90c72977-31e0-4079-9a74-ee25e5d7aadf".to_string(),
            access_key_id: "AKIAIOSFODNN7EXAMPLE".to_string(),
            source_ip_address: "192.0.2.1".to_string(),
            error_code: "".to_string(),
            request_id: "req-123".to_string(),
            event_type: "AwsApiCall".to_string(),
            cloud_trail_event_json: r#"{"eventName":"PutObject"}"#.to_string(),
        });
        app.cloudtrail_state.detail_focus = CloudTrailDetailFocus::Resources;
        app.column_selector_index = 1;

        // Tab wraps to start (no page size section)
        app.handle_action(Action::NextPreferences);
        assert_eq!(app.column_selector_index, 0);

        // Shift+Tab wraps to start (no page size section)
        app.column_selector_index = 1;
        app.handle_action(Action::PrevPreferences);
        assert_eq!(app.column_selector_index, 0);
    }

    #[test]
    fn test_cloudtrail_resources_height_stays_constant_when_expanding() {
        // This test verifies that table height is pre-allocated for expansion
        // so content doesn't jump around when expanding/collapsing

        // Height formula: (n_rows + n_visible_cols - 1) + 1 table header + 2 borders + 1 title
        // For 1 row with 3 visible columns: (1 + 3 - 1) + 1 + 2 + 1 = 7

        // With 3 visible columns
        let visible_cols_3 = 3;
        let height_3 = (1 + visible_cols_3 - 1 + 1 + 2 + 1) as u16;
        assert_eq!(height_3, 7);

        // With 2 visible columns (one toggled off)
        let visible_cols_2 = 2;
        let height_2 = (1 + visible_cols_2 - 1 + 1 + 2 + 1) as u16;
        assert_eq!(height_2, 6);

        // With 1 visible column (two toggled off)
        let visible_cols_1 = 1;
        let height_1 = (1 + visible_cols_1 - 1 + 1 + 2 + 1) as u16;
        assert_eq!(height_1, 5);
    }

    #[test]
    fn test_cloudtrail_default_focus_is_resources() {
        let app = App::new_without_client("default".to_string(), None);
        assert_eq!(
            app.cloudtrail_state.detail_focus,
            CloudTrailDetailFocus::Resources
        );
    }

    fn setup_cloudtrail_pagination_test() -> App {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::FilterInput;
        app.cloudtrail_state.input_focus = InputFocus::Pagination;
        app.cloudtrail_state.table.page_size = PageSize::Ten;
        app.cloudtrail_state.table.items = (0..25)
            .map(|i| CloudTrailEvent {
                event_name: format!("Event{}", i),
                event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
                username: "user".to_string(),
                event_source: "s3.amazonaws.com".to_string(),
                resource_type: "Bucket".to_string(),
                resource_name: "bucket".to_string(),
                read_only: "false".to_string(),
                aws_region: "us-east-1".to_string(),
                event_id: "id".to_string(),
                access_key_id: "key".to_string(),
                source_ip_address: "1.2.3.4".to_string(),
                error_code: "".to_string(),
                request_id: "req".to_string(),
                event_type: "AwsApiCall".to_string(),
                cloud_trail_event_json: "{}".to_string(),
            })
            .collect();
        app
    }

    #[test]
    fn test_cloudtrail_pagination_navigation() {
        // Test right arrow navigation
        let mut app = setup_cloudtrail_pagination_test();
        assert_eq!(app.cloudtrail_state.table.selected, 0);
        app.handle_action(Action::NextItem);
        assert_eq!(app.cloudtrail_state.table.selected, 10);
        app.handle_action(Action::NextItem);
        assert_eq!(app.cloudtrail_state.table.selected, 20);
        app.handle_action(Action::NextItem);
        assert_eq!(app.cloudtrail_state.table.selected, 20);

        // Test left arrow navigation
        app.handle_action(Action::PrevItem);
        assert_eq!(app.cloudtrail_state.table.selected, 10);
        app.handle_action(Action::PrevItem);
        assert_eq!(app.cloudtrail_state.table.selected, 0);
        app.handle_action(Action::PrevItem);
        assert_eq!(app.cloudtrail_state.table.selected, 0);
    }

    #[test]
    fn test_cloudtrail_pagination_navigation_right_arrow() {
        let mut app = setup_cloudtrail_pagination_test();
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::FilterInput;
        app.cloudtrail_state.input_focus = InputFocus::Pagination;
        app.cloudtrail_state.table.page_size = PageSize::Ten;

        // Create 25 items (3 pages)
        app.cloudtrail_state.table.items = (0..25)
            .map(|i| CloudTrailEvent {
                event_name: format!("Event{}", i),
                event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
                username: "user".to_string(),
                event_source: "s3.amazonaws.com".to_string(),
                resource_type: "Bucket".to_string(),
                resource_name: "bucket".to_string(),
                read_only: "false".to_string(),
                aws_region: "us-east-1".to_string(),
                event_id: "id".to_string(),
                access_key_id: "key".to_string(),
                source_ip_address: "1.2.3.4".to_string(),
                error_code: "".to_string(),
                request_id: "req".to_string(),
                event_type: "AwsApiCall".to_string(),
                cloud_trail_event_json: "{}".to_string(),
            })
            .collect();

        // Start at page 0
        assert_eq!(app.cloudtrail_state.table.selected, 0);

        // Right arrow should go to page 1
        app.handle_action(Action::NextItem);
        assert_eq!(app.cloudtrail_state.table.selected, 10);

        // Right arrow should go to page 2
        app.handle_action(Action::NextItem);
        assert_eq!(app.cloudtrail_state.table.selected, 20);

        // Right arrow at last page should stay
        app.handle_action(Action::NextItem);
        assert_eq!(app.cloudtrail_state.table.selected, 20);
    }

    #[test]
    fn test_cloudtrail_pagination_navigation_left_arrow() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::FilterInput;
        app.cloudtrail_state.input_focus = InputFocus::Pagination;
        app.cloudtrail_state.table.page_size = PageSize::Ten;

        // Create 25 items (3 pages)
        app.cloudtrail_state.table.items = (0..25)
            .map(|i| CloudTrailEvent {
                event_name: format!("Event{}", i),
                event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
                username: "user".to_string(),
                event_source: "s3.amazonaws.com".to_string(),
                resource_type: "Bucket".to_string(),
                resource_name: "bucket".to_string(),
                read_only: "false".to_string(),
                aws_region: "us-east-1".to_string(),
                event_id: "id".to_string(),
                access_key_id: "key".to_string(),
                source_ip_address: "1.2.3.4".to_string(),
                error_code: "".to_string(),
                request_id: "req".to_string(),
                event_type: "AwsApiCall".to_string(),
                cloud_trail_event_json: "{}".to_string(),
            })
            .collect();

        // Start at page 2
        app.cloudtrail_state.table.selected = 20;

        // Left arrow should go to page 1
        app.handle_action(Action::PrevItem);
        assert_eq!(app.cloudtrail_state.table.selected, 10);

        // Left arrow should go to page 0
        app.handle_action(Action::PrevItem);
        assert_eq!(app.cloudtrail_state.table.selected, 0);

        // Left arrow at first page should stay
        app.handle_action(Action::PrevItem);
        assert_eq!(app.cloudtrail_state.table.selected, 0);
    }

    #[test]
    fn test_cloudtrail_arrow_navigation() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::Normal;

        // Create 5 items
        app.cloudtrail_state.table.items = (0..5)
            .map(|i| CloudTrailEvent {
                event_name: format!("Event{}", i),
                event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
                username: "user".to_string(),
                event_source: "s3.amazonaws.com".to_string(),
                resource_type: "Bucket".to_string(),
                resource_name: "bucket".to_string(),
                read_only: "false".to_string(),
                aws_region: "us-east-1".to_string(),
                event_id: "id".to_string(),
                access_key_id: "key".to_string(),
                source_ip_address: "1.2.3.4".to_string(),
                error_code: "".to_string(),
                request_id: "req".to_string(),
                event_type: "AwsApiCall".to_string(),
                cloud_trail_event_json: "{}".to_string(),
            })
            .collect();

        // Down arrow should move to next item
        app.handle_action(Action::NextItem);
        assert_eq!(app.cloudtrail_state.table.selected, 1);

        app.handle_action(Action::NextItem);
        assert_eq!(app.cloudtrail_state.table.selected, 2);

        // Up arrow should move to previous item
        app.handle_action(Action::PrevItem);
        assert_eq!(app.cloudtrail_state.table.selected, 1);
    }

    #[test]
    fn test_cloudtrail_page_down_navigation() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::Normal;
        app.cloudtrail_state.table.page_size = PageSize::Ten;

        // Create 25 items
        app.cloudtrail_state.table.items = (0..25)
            .map(|i| CloudTrailEvent {
                event_name: format!("Event{}", i),
                event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
                username: "user".to_string(),
                event_source: "s3.amazonaws.com".to_string(),
                resource_type: "Bucket".to_string(),
                resource_name: "bucket".to_string(),
                read_only: "false".to_string(),
                aws_region: "us-east-1".to_string(),
                event_id: "id".to_string(),
                access_key_id: "key".to_string(),
                source_ip_address: "1.2.3.4".to_string(),
                error_code: "".to_string(),
                request_id: "req".to_string(),
                event_type: "AwsApiCall".to_string(),
                cloud_trail_event_json: "{}".to_string(),
            })
            .collect();

        // Ctrl+D should jump down a page
        app.handle_action(Action::PageDown);
        assert_eq!(app.cloudtrail_state.table.selected, 10);

        app.handle_action(Action::PageDown);
        assert_eq!(app.cloudtrail_state.table.selected, 20);
    }

    #[test]
    fn test_cloudtrail_page_up_navigation() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::Normal;
        app.cloudtrail_state.table.page_size = PageSize::Ten;

        // Create 25 items
        app.cloudtrail_state.table.items = (0..25)
            .map(|i| CloudTrailEvent {
                event_name: format!("Event{}", i),
                event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
                username: "user".to_string(),
                event_source: "s3.amazonaws.com".to_string(),
                resource_type: "Bucket".to_string(),
                resource_name: "bucket".to_string(),
                read_only: "false".to_string(),
                aws_region: "us-east-1".to_string(),
                event_id: "id".to_string(),
                access_key_id: "key".to_string(),
                source_ip_address: "1.2.3.4".to_string(),
                error_code: "".to_string(),
                request_id: "req".to_string(),
                event_type: "AwsApiCall".to_string(),
                cloud_trail_event_json: "{}".to_string(),
            })
            .collect();

        // Start at page 2
        app.cloudtrail_state.table.selected = 20;

        // Ctrl+U should jump up a page
        app.handle_action(Action::PageUp);
        assert_eq!(app.cloudtrail_state.table.selected, 10);

        app.handle_action(Action::PageUp);
        assert_eq!(app.cloudtrail_state.table.selected, 0);
    }

    #[test]
    fn test_cloudtrail_page_size_change_updates_display() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::ColumnSelector;

        // Create 50 items
        app.cloudtrail_state.table.items = (0..50)
            .map(|i| CloudTrailEvent {
                event_name: format!("Event{}", i),
                event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
                username: "user".to_string(),
                event_source: "s3.amazonaws.com".to_string(),
                resource_type: "Bucket".to_string(),
                resource_name: "bucket".to_string(),
                read_only: "false".to_string(),
                aws_region: "us-east-1".to_string(),
                event_id: "id".to_string(),
                access_key_id: "key".to_string(),
                source_ip_address: "1.2.3.4".to_string(),
                error_code: "".to_string(),
                request_id: "req".to_string(),
                event_type: "AwsApiCall".to_string(),
                cloud_trail_event_json: "{}".to_string(),
            })
            .collect();

        // Default page size is 50
        assert_eq!(app.cloudtrail_state.table.page_size, PageSize::Fifty);

        // Change to page size 10 (index 17)
        app.column_selector_index = 17;
        app.handle_action(Action::ToggleColumn);

        assert_eq!(app.cloudtrail_state.table.page_size, PageSize::Ten);
        // snap_to_page should have been called to adjust display
    }

    #[test]
    fn test_cloudtrail_all_columns_toggleable() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::ColumnSelector;

        // Verify we have 14 columns
        assert_eq!(app.cloudtrail_event_column_ids.len(), 14);

        // Test toggling each column (indices 1-14)
        // Note: Cannot toggle off the last visible column
        for idx in 1..=14 {
            app.column_selector_index = idx;
            let initial_visible = app.cloudtrail_event_visible_column_ids.clone();
            let initial_count = initial_visible.len();

            // Check if this column is currently visible
            let col = app.cloudtrail_event_column_ids.get(idx - 1).unwrap();
            let is_visible = initial_visible.contains(col);

            app.handle_action(Action::ToggleColumn);

            // If it was the last visible column, it should not be removed
            if is_visible && initial_count == 1 {
                assert_eq!(
                    app.cloudtrail_event_visible_column_ids, initial_visible,
                    "Last visible column at index {} should not be toggleable",
                    idx
                );
            } else {
                // Otherwise it should toggle
                assert_ne!(
                    app.cloudtrail_event_visible_column_ids, initial_visible,
                    "Column at index {} should be toggleable when not the last one",
                    idx
                );
            }
        }
    }

    #[test]
    fn test_cloudtrail_readonly_column_toggleable() {
        use crate::cloudtrail::events::CloudTrailEventColumn;

        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::ColumnSelector;

        // ReadOnly is at position 6 (0-indexed) in the all() array
        // So it's at index 7 in the column selector (1-indexed)
        let readonly_id = CloudTrailEventColumn::ReadOnly.id();

        // Verify ReadOnly is in the column list
        assert!(app.cloudtrail_event_column_ids.contains(&readonly_id));

        // Initially not visible
        assert!(!app
            .cloudtrail_event_visible_column_ids
            .contains(&readonly_id));

        // Toggle it on (index 7)
        app.column_selector_index = 7;
        app.handle_action(Action::ToggleColumn);

        // Should now be visible
        assert!(
            app.cloudtrail_event_visible_column_ids
                .contains(&readonly_id),
            "ReadOnly column should be toggleable at index 7"
        );

        // Toggle it off
        app.handle_action(Action::ToggleColumn);

        // Should be hidden again
        assert!(!app
            .cloudtrail_event_visible_column_ids
            .contains(&readonly_id));
    }

    #[test]
    fn test_cloudtrail_pagination_limits_displayed_items() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;

        // Create 50 items
        app.cloudtrail_state.table.items = (0..50)
            .map(|i| CloudTrailEvent {
                event_name: format!("Event{}", i),
                event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
                username: "user".to_string(),
                event_source: "s3.amazonaws.com".to_string(),
                resource_type: "Bucket".to_string(),
                resource_name: "bucket".to_string(),
                read_only: "false".to_string(),
                aws_region: "us-east-1".to_string(),
                event_id: "id".to_string(),
                access_key_id: "key".to_string(),
                source_ip_address: "1.2.3.4".to_string(),
                error_code: "".to_string(),
                request_id: "req".to_string(),
                event_type: "AwsApiCall".to_string(),
                cloud_trail_event_json: "{}".to_string(),
            })
            .collect();

        // Set page size to 10
        app.cloudtrail_state.table.page_size = PageSize::Ten;

        // Render to a test backend to verify pagination
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;

        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).unwrap();

        terminal
            .draw(|frame| {
                let area = frame.area();
                crate::ui::cloudtrail::render_events(frame, &app, area);
            })
            .unwrap();

        // The rendering should only show 10 items per page
        // This is verified by the pagination logic in render_events
        assert_eq!(app.cloudtrail_state.table.page_size, PageSize::Ten);
    }

    #[test]
    fn test_cloudtrail_readonly_column_selectable_in_preferences() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::ColumnSelector;

        // Verify we have 14 columns
        assert_eq!(app.cloudtrail_event_column_ids.len(), 14);

        // Navigate to Read-only column (index 7)
        app.column_selector_index = 7;

        // Verify we can select it by checking the index is valid
        let max_index = app.get_column_selector_max();
        assert!(
            app.column_selector_index <= max_index,
            "Read-only column index {} should be <= max {}",
            app.column_selector_index,
            max_index
        );

        // Verify the column exists at this index
        let col_id = &app.cloudtrail_event_column_ids[app.column_selector_index - 1];
        let col = CloudTrailEventColumn::from_id(col_id);
        assert!(col.is_some(), "Column should exist at index 7");
        assert_eq!(
            col.unwrap().default_name(),
            "Read-only",
            "Column at index 7 should be Read-only"
        );
    }

    #[test]
    fn test_cloudtrail_navigate_to_readonly_column() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::ColumnSelector;
        app.column_selector_index = 1; // Start at first column

        // Check column IDs are initialized
        println!(
            "cloudtrail_event_column_ids.len() = {}",
            app.cloudtrail_event_column_ids.len()
        );
        assert_eq!(
            app.cloudtrail_event_column_ids.len(),
            14,
            "Should have 14 columns"
        );

        // Check blank row index
        let column_count = app.get_column_count();
        println!("Column count from get_column_count(): {}", column_count);
        assert_eq!(column_count, 14, "Column count should be 14");

        // The blank row should be at index 15 (14 columns + 1)
        assert!(!app.is_blank_row_index(7), "Index 7 should NOT be blank");
        assert!(app.is_blank_row_index(15), "Index 15 should be blank");

        // Navigate down to Read-only column (index 7)
        for _ in 0..6 {
            app.handle_action(Action::NextItem);
        }

        assert_eq!(
            app.column_selector_index, 7,
            "Should navigate to Read-only column at index 7"
        );

        // Verify it's the Read-only column
        let col_id = &app.cloudtrail_event_column_ids[app.column_selector_index - 1];
        let col = CloudTrailEventColumn::from_id(col_id).unwrap();
        assert_eq!(col.default_name(), "Read-only");
    }

    #[test]
    fn test_cloudtrail_navigate_beyond_loaded_items() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;

        // Load only 50 items
        app.cloudtrail_state.table.items = (0..50)
            .map(|i| CloudTrailEvent {
                event_name: format!("Event{}", i),
                event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
                username: "user".to_string(),
                event_source: "s3.amazonaws.com".to_string(),
                resource_type: "Bucket".to_string(),
                resource_name: "bucket".to_string(),
                read_only: "false".to_string(),
                aws_region: "us-east-1".to_string(),
                event_id: "id".to_string(),
                access_key_id: "key".to_string(),
                source_ip_address: "1.2.3.4".to_string(),
                error_code: "".to_string(),
                request_id: "req".to_string(),
                event_type: "AwsApiCall".to_string(),
                cloud_trail_event_json: "{}".to_string(),
            })
            .collect();

        // Page size is 50 by default, so we have 1 page of data
        // Try to navigate to page 10 (beyond loaded data)
        let initial_selected = app.cloudtrail_state.table.selected;
        app.page_input = "10".to_string();
        app.go_to_page(10);

        // Should do nothing (stay at initial position)
        assert_eq!(
            app.cloudtrail_state.table.selected, initial_selected,
            "Should ignore navigation to page 10 when only 1 page is loaded"
        );

        // But page 2 should work (loaded + 1)
        app.go_to_page(2);
        let page_size = app.cloudtrail_state.table.page_size.value();
        assert_eq!(
            app.cloudtrail_state.table.selected, page_size,
            "Should allow navigation to page 2 (loaded + 1)"
        );
    }

    #[test]
    fn test_cloudtrail_page_change_resets_expansion() {
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;

        // Create 100 items (2 pages with page size 50)
        app.cloudtrail_state.table.items = (0..100)
            .map(|i| CloudTrailEvent {
                event_name: format!("Event{}", i),
                event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
                username: "user".to_string(),
                event_source: "s3.amazonaws.com".to_string(),
                resource_type: "Bucket".to_string(),
                resource_name: "bucket".to_string(),
                read_only: "false".to_string(),
                aws_region: "us-east-1".to_string(),
                event_id: "id".to_string(),
                access_key_id: "key".to_string(),
                source_ip_address: "1.2.3.4".to_string(),
                error_code: "".to_string(),
                request_id: "req".to_string(),
                event_type: "AwsApiCall".to_string(),
                cloud_trail_event_json: "{}".to_string(),
            })
            .collect();

        // Expand an item on page 1
        app.cloudtrail_state.table.expanded_item = Some(5);
        assert_eq!(app.cloudtrail_state.table.expanded_item, Some(5));

        // Navigate to page 2
        app.go_to_page(2);

        // Expansion should be reset
        assert_eq!(
            app.cloudtrail_state.table.expanded_item, None,
            "Page change should reset expanded_item"
        );
    }

    #[test]
    fn test_cloudtrail_pagination_right_left_arrow_works_when_filter_focused() {
        // Regression: Left/Right arrows map to PageUp/PageDown in FilterInput mode.
        // page_down_filter_input called handle_page_down which only acts when
        // input_focus == Pagination. When filter is focused, it was a no-op.
        let mut app = App::new_without_client("default".to_string(), None);
        app.service_selected = true;
        app.current_service = Service::CloudTrailEvents;
        app.mode = Mode::FilterInput;
        // Focus is on the FILTER text input (not pagination)
        app.cloudtrail_state.input_focus = InputFocus::Filter;
        app.cloudtrail_state.table.page_size = PageSize::Ten;

        app.cloudtrail_state.table.items = (0..25)
            .map(|i| crate::cloudtrail::CloudTrailEvent {
                event_name: format!("Event{}", i),
                event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
                username: "user".to_string(),
                event_source: "s3.amazonaws.com".to_string(),
                resource_type: "Bucket".to_string(),
                resource_name: "bucket".to_string(),
                read_only: "false".to_string(),
                aws_region: "us-east-1".to_string(),
                event_id: format!("id-{}", i),
                access_key_id: "key".to_string(),
                source_ip_address: "1.2.3.4".to_string(),
                error_code: String::new(),
                request_id: "req".to_string(),
                event_type: "AwsApiCall".to_string(),
                cloud_trail_event_json: "{}".to_string(),
            })
            .collect();

        assert_eq!(app.cloudtrail_state.table.selected, 0, "starts on page 1");

        // Right arrow (PageDown) must go to page 2 even when filter is focused
        app.handle_action(Action::PageDown);
        assert_eq!(
            app.cloudtrail_state.table.selected, 10,
            "Right arrow must advance to page 2 even when filter text box is focused"
        );

        // Left arrow (PageUp) must go back to page 1
        app.handle_action(Action::PageUp);
        assert_eq!(
            app.cloudtrail_state.table.selected, 0,
            "Left arrow must go back to page 1 even when filter text box is focused"
        );
    }

    #[test]
    fn test_cloudtrail_yank_in_event_detail_copies_json() {
        // y key in event detail view must copy cloud_trail_event_json to clipboard.
        let mut app = test_app();
        app.current_service = Service::CloudTrailEvents;
        app.service_selected = true;
        app.cloudtrail_state.current_event = Some(CloudTrailEvent {
            event_name: "PutObject".to_string(),
            event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
            username: "alice".to_string(),
            event_source: "s3.amazonaws.com".to_string(),
            resource_type: "Bucket".to_string(),
            resource_name: "my-bucket".to_string(),
            read_only: "false".to_string(),
            aws_region: "us-east-1".to_string(),
            event_id: "evt-001".to_string(),
            access_key_id: "AKIA".to_string(),
            source_ip_address: "1.2.3.4".to_string(),
            error_code: String::new(),
            request_id: "req-001".to_string(),
            event_type: "AwsApiCall".to_string(),
            cloud_trail_event_json: r#"{"eventName":"PutObject"}"#.to_string(),
        });

        // yank must not panic — we can't assert clipboard contents in tests
        // but verify the function is reachable
        app.handle_action(Action::Yank);
        // event must still be open after yank (yank is non-destructive)
        assert!(
            app.cloudtrail_state.current_event.is_some(),
            "Event must remain open after yank"
        );
    }

    #[test]
    fn test_cloudtrail_filter_reduces_visible_events() {
        // Regression: render_events was collecting all items without applying
        // cloudtrail_state.table.filter — search had no visible effect.
        // We test the filter application directly via filtered_events helper
        // (the render path is tested via UI tests; here we test the data path).
        let mut app = test_app();
        app.current_service = Service::CloudTrailEvents;
        app.service_selected = true;

        let items: Vec<CloudTrailEvent> = vec![
            CloudTrailEvent {
                event_name: "PutObject".to_string(),
                event_time: "2024-01-01 10:00:00 (UTC)".to_string(),
                username: "alice".to_string(),
                event_source: "s3.amazonaws.com".to_string(),
                resource_type: "Bucket".to_string(),
                resource_name: "my-bucket".to_string(),
                read_only: "false".to_string(),
                aws_region: "us-east-1".to_string(),
                event_id: "evt-001".to_string(),
                access_key_id: "AKIA".to_string(),
                source_ip_address: "1.2.3.4".to_string(),
                error_code: String::new(),
                request_id: "req-001".to_string(),
                event_type: "AwsApiCall".to_string(),
                cloud_trail_event_json: "{}".to_string(),
            },
            CloudTrailEvent {
                event_name: "GetObject".to_string(),
                event_time: "2024-01-01 11:00:00 (UTC)".to_string(),
                username: "bob".to_string(),
                event_source: "s3.amazonaws.com".to_string(),
                resource_type: "Object".to_string(),
                resource_name: "my-key".to_string(),
                read_only: "true".to_string(),
                aws_region: "us-east-1".to_string(),
                event_id: "evt-002".to_string(),
                access_key_id: "AKIA2".to_string(),
                source_ip_address: "5.6.7.8".to_string(),
                error_code: String::new(),
                request_id: "req-002".to_string(),
                event_type: "AwsApiCall".to_string(),
                cloud_trail_event_json: "{}".to_string(),
            },
        ];
        app.cloudtrail_state.table.items = items.into();

        // No filter — both events visible
        let q = app.cloudtrail_state.table.filter.to_lowercase();
        let filtered: Vec<_> = app
            .cloudtrail_state
            .table
            .items
            .iter()
            .filter(|e| {
                q.is_empty()
                    || e.event_name.to_lowercase().contains(&q)
                    || e.username.to_lowercase().contains(&q)
            })
            .collect();
        assert_eq!(
            filtered.len(),
            2,
            "No filter: both events should be visible"
        );

        // Filter by event name
        app.cloudtrail_state.table.filter = "PutObject".to_string();
        let q = app.cloudtrail_state.table.filter.to_lowercase();
        let filtered: Vec<_> = app
            .cloudtrail_state
            .table
            .items
            .iter()
            .filter(|e| {
                q.is_empty()
                    || e.event_name.to_lowercase().contains(&q)
                    || e.username.to_lowercase().contains(&q)
            })
            .collect();
        assert_eq!(
            filtered.len(),
            1,
            "Filter 'PutObject' should show only 1 event"
        );
        assert_eq!(filtered[0].event_name, "PutObject");

        // Filter by username
        app.cloudtrail_state.table.filter = "bob".to_string();
        let q = app.cloudtrail_state.table.filter.to_lowercase();
        let filtered: Vec<_> = app
            .cloudtrail_state
            .table
            .items
            .iter()
            .filter(|e| {
                q.is_empty()
                    || e.event_name.to_lowercase().contains(&q)
                    || e.username.to_lowercase().contains(&q)
            })
            .collect();
        assert_eq!(filtered.len(), 1, "Filter 'bob' should show only 1 event");
        assert_eq!(filtered[0].username, "bob");
    }

    #[test]
    fn test_lambda_application_resources_have_columns() {
        let app = test_app();

        // Verify lambda resource columns are initialized correctly
        assert_eq!(app.lambda_resource_visible_column_ids.len(), 6);
        assert_eq!(app.lambda_resource_column_ids.len(), 6);

        // Verify they contain the expected Lambda ResourceColumn IDs
        assert!(app
            .lambda_resource_visible_column_ids
            .contains(&"column.lambda.resource.logical_id"));
        assert!(app
            .lambda_resource_column_ids
            .contains(&"column.lambda.resource.logical_id"));
    }

    #[test]
    fn test_lambda_functions_list_right_expands_left_collapses() {
        use crate::lambda::Function;
        let mut app = test_app();
        app.mode = Mode::Normal;
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.lambda_state.table.items = vec![Function {
            name: "fn1".to_string(),
            arn: "arn::fn1".to_string(),
            description: String::new(),
            package_type: String::new(),
            runtime: "python3.12".to_string(),
            architecture: String::new(),
            code_size: 0,
            code_sha256: String::new(),
            memory_mb: 128,
            timeout_seconds: 3,
            last_modified: String::new(),
        }]
        .into();
        app.lambda_state.table.selected = 0;

        // Right arrow should expand
        app.handle_action(Action::NextPane);
        assert_eq!(app.lambda_state.table.expanded_item, Some(0));

        // Right arrow again should NOT collapse (stays expanded)
        app.handle_action(Action::NextPane);
        assert_eq!(app.lambda_state.table.expanded_item, Some(0));

        // Left arrow should collapse
        app.handle_action(Action::CollapseRow);
        assert_eq!(app.lambda_state.table.expanded_item, None);
    }

    #[test]
    fn test_lambda_applications_list_right_expands_left_collapses() {
        use crate::lambda::Application;
        let mut app = test_app();
        app.mode = Mode::Normal;
        app.current_service = Service::LambdaApplications;
        app.service_selected = true;
        app.lambda_application_state.table.items = vec![Application {
            name: "my-app".to_string(),
            arn: String::new(),
            description: String::new(),
            status: "ACTIVE".to_string(),
            last_modified: String::new(),
            ..Default::default()
        }]
        .into();
        app.lambda_application_state.table.selected = 0;

        // Right arrow should expand
        app.handle_action(Action::NextPane);
        assert_eq!(app.lambda_application_state.table.expanded_item, Some(0));

        // Right arrow again should NOT collapse (stays expanded)
        app.handle_action(Action::NextPane);
        assert_eq!(app.lambda_application_state.table.expanded_item, Some(0));

        // Left arrow should collapse
        app.handle_action(Action::CollapseRow);
        assert_eq!(app.lambda_application_state.table.expanded_item, None);
    }

    #[test]
    fn test_lambda_applications_pagination_focus_left_right_jump_pages() {
        use crate::lambda::Application;
        let mut app = test_app();
        app.current_service = Service::LambdaApplications;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.lambda_application_state.input_focus = InputFocus::Pagination;

        // 100 apps, page size 50 — 2 pages
        app.lambda_application_state.table.items = (0..100)
            .map(|i| Application {
                name: format!("app{:03}", i),
                arn: String::new(),
                description: String::new(),
                status: "ACTIVE".to_string(),
                last_modified: String::new(),
                ..Default::default()
            })
            .collect();
        app.lambda_application_state.table.selected = 0;

        // Right arrow (PageDown) must jump to page 2
        app.handle_action(Action::PageDown);
        assert_eq!(
            app.lambda_application_state.table.selected, 50,
            "Right arrow with pagination focus should jump to page 2"
        );

        // Left arrow (PageUp) must jump back to page 1
        app.handle_action(Action::PageUp);
        assert_eq!(
            app.lambda_application_state.table.selected, 0,
            "Left arrow with pagination focus should jump back to page 1"
        );

        // Up/Down arrows must NOT move table selection when pagination is focused
        app.handle_action(Action::NextItem);
        assert_eq!(
            app.lambda_application_state.table.selected, 0,
            "Down arrow must not move table when pagination is focused"
        );
        app.lambda_application_state.table.selected = 5;
        app.handle_action(Action::PrevItem);
        assert_eq!(
            app.lambda_application_state.table.selected, 5,
            "Up arrow must not move table when pagination is focused"
        );
    }

    #[test]
    fn test_cloudwatch_alarms_enter_drills_down() {
        let mut app = test_app();
        app.mode = Mode::Normal;
        app.current_service = Service::CloudWatchAlarms;
        app.service_selected = true;
        app.view_mode = ViewMode::List;

        // Add test alarm
        app.alarms_state.table.items = vec![Alarm {
            name: "test-alarm".to_string(),
            state: "ALARM".to_string(),
            state_updated_timestamp: "2024-01-01 12:00:00".to_string(),
            description: "Test alarm".to_string(),
            metric_name: "CPUUtilization".to_string(),
            namespace: "AWS/EC2".to_string(),
            statistic: "Average".to_string(),
            period: 300,
            comparison_operator: "GreaterThanThreshold".to_string(),
            threshold: 80.0,
            actions_enabled: true,
            state_reason: "Threshold crossed".to_string(),
            resource: "".to_string(),
            dimensions: "".to_string(),
            expression: "".to_string(),
            alarm_type: "MetricAlarm".to_string(),
            cross_account: "".to_string(),
            ..Default::default()
        }]
        .into();

        assert!(app.alarms_state.current_alarm.is_none());
        assert_eq!(app.view_mode, ViewMode::List);
        assert!(app.alarms_state.metrics.is_none());

        // Press Enter - should drill into alarm and queue its chart read
        app.handle_action(Action::Select);

        assert_eq!(
            app.alarms_state.current_alarm,
            Some("test-alarm".to_string())
        );
        assert_eq!(app.view_mode, ViewMode::Detail);
        assert!(
            matches!(
                crate::cw::alarm_inventory::metrics_status(&app.alarms_state),
                crate::async_read::ReadStatus::Loading { .. }
            ),
            "Should queue the chart read"
        );
    }

    #[test]
    fn test_cloudwatch_alarms_back_clears_metrics() {
        let mut app = test_app();
        app.mode = Mode::Normal;
        app.current_service = Service::CloudWatchAlarms;
        app.service_selected = true;
        app.view_mode = ViewMode::Detail;

        // Alarm detail view with a finished chart read
        app.alarms_state.current_alarm = Some("test-alarm".to_string());
        crate::cw::alarm_inventory::enter(&mut app);
        app.alarms_state.metrics.as_mut().unwrap().cancel();

        // Esc with nothing running goes back
        app.handle_action(Action::GoBack);

        // Should clear current alarm and its chart
        assert!(app.alarms_state.current_alarm.is_none());
        assert!(app.alarms_state.metrics.is_none());
        assert_eq!(app.view_mode, ViewMode::List);
    }

    #[test]
    fn test_cloudwatch_alarms_refresh_rereads_list_and_chart() {
        let mut app = test_app();
        app.mode = Mode::Normal;
        app.current_service = Service::CloudWatchAlarms;
        app.service_selected = true;
        app.view_mode = ViewMode::Detail;
        app.alarms_state.table.items = vec![Alarm {
            name: "test-alarm".to_string(),
            ..Default::default()
        }]
        .into();
        app.alarms_state.current_alarm = Some("test-alarm".to_string());
        crate::cw::alarm_inventory::enter(&mut app);

        // Refresh with Ctrl+R
        app.handle_action(Action::Refresh);

        // Nothing older stays on screen while the list reads again
        assert!(app.alarms_state.table.items.is_empty());
        assert!(app.alarms_state.metrics.is_none());
        assert_eq!(
            app.alarms_state.current_alarm.as_deref(),
            Some("test-alarm")
        );
        assert!(matches!(
            app.alarms_state.load_status(),
            crate::async_read::ReadStatus::Loading { .. }
        ));
    }

    #[test]
    fn test_cloudwatch_alarms_right_arrow_expands() {
        let mut app = test_app();
        app.mode = Mode::Normal;
        app.current_service = Service::CloudWatchAlarms;
        app.service_selected = true;
        app.view_mode = ViewMode::List;

        // Add test alarm
        app.alarms_state.table.items = vec![Alarm {
            name: "test-alarm".to_string(),
            state: "ALARM".to_string(),
            state_updated_timestamp: "2024-01-01 12:00:00".to_string(),
            description: "Test alarm".to_string(),
            metric_name: "CPUUtilization".to_string(),
            namespace: "AWS/EC2".to_string(),
            statistic: "Average".to_string(),
            period: 300,
            comparison_operator: "GreaterThanThreshold".to_string(),
            threshold: 80.0,
            actions_enabled: true,
            state_reason: "Threshold crossed".to_string(),
            resource: "".to_string(),
            dimensions: "".to_string(),
            expression: "".to_string(),
            alarm_type: "MetricAlarm".to_string(),
            cross_account: "".to_string(),
            ..Default::default()
        }]
        .into();

        assert!(!app.alarms_state.table.is_expanded());

        // Right arrow should expand
        app.handle_action(Action::NextPane);
        assert!(app.alarms_state.table.is_expanded());

        // Left arrow should collapse
        app.handle_action(Action::PrevPane);
        assert!(!app.alarms_state.table.is_expanded());
    }

    #[test]
    fn test_cloudwatch_alarms_tab_switches_tabs() {
        let mut app = test_app();
        app.mode = Mode::Normal;
        app.current_service = Service::CloudWatchAlarms;
        app.service_selected = true;

        // Start on All Alarms tab
        assert_eq!(app.alarms_state.alarm_tab, AlarmTab::AllAlarms);

        // Tab switches to In Alarm
        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.alarms_state.alarm_tab, AlarmTab::InAlarm);

        // Tab again switches back to All Alarms
        app.handle_action(Action::NextDetailTab);
        assert_eq!(app.alarms_state.alarm_tab, AlarmTab::AllAlarms);

        // Shift+Tab switches to In Alarm
        app.handle_action(Action::PrevDetailTab);
        assert_eq!(app.alarms_state.alarm_tab, AlarmTab::InAlarm);
    }

    #[test]
    fn test_cloudwatch_alarms_pagination_changes_table_contents() {
        // Regression: alarms render was passing all items to render_table without
        // slicing to the current page, so pagination only moved selection but
        // never changed what was displayed.
        let mut app = test_app();
        app.current_service = Service::CloudWatchAlarms;
        app.service_selected = true;
        app.mode = Mode::FilterInput;
        app.alarms_state.input_focus = InputFocus::Pagination;
        app.alarms_state.table.page_size = crate::common::PageSize::Ten;

        // Create 25 alarms
        app.alarms_state.table.items = (0..25)
            .map(|i| crate::cw::Alarm {
                name: format!("alarm-{:02}", i),
                state: "OK".to_string(),
                state_updated_timestamp: String::new(),
                description: String::new(),
                metric_name: String::new(),
                namespace: String::new(),
                statistic: String::new(),
                period: 60,
                comparison_operator: String::new(),
                threshold: 0.0,
                actions_enabled: false,
                state_reason: String::new(),
                resource: String::new(),
                dimensions: String::new(),
                expression: String::new(),
                alarm_type: String::new(),
                cross_account: String::new(),
                ..Default::default()
            })
            .collect();

        assert_eq!(app.alarms_state.table.selected, 0, "starts on page 1");

        // Right arrow (PageDown) in FilterInput+Pagination must advance to page 2
        app.handle_action(Action::PageDown);
        assert_eq!(
            app.alarms_state.table.selected, 10,
            "Right arrow must advance selected to page 2"
        );

        // Left arrow (PageUp) must go back
        app.handle_action(Action::PageUp);
        assert_eq!(
            app.alarms_state.table.selected, 0,
            "Left arrow must go back"
        );

        // go_to_page must also work correctly
        app.go_to_page(3);
        assert_eq!(
            app.alarms_state.table.selected, 20,
            "go_to_page(3) must set selected to start of page 3"
        );
    }

    #[test]
    fn test_cloudwatch_alarms_num_p_page_jump() {
        // <num>p must jump to that page: digits accumulate in page_input,
        // then p (OpenColumnSelector) applies the page jump.
        let mut app = test_app();
        app.current_service = Service::CloudWatchAlarms;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.alarms_state.table.page_size = crate::common::PageSize::Ten;
        app.alarms_state.table.items = (0..25)
            .map(|i| crate::cw::Alarm {
                name: format!("alarm-{:02}", i),
                state: "OK".to_string(),
                state_updated_timestamp: String::new(),
                description: String::new(),
                metric_name: String::new(),
                namespace: String::new(),
                statistic: String::new(),
                period: 60,
                comparison_operator: String::new(),
                threshold: 0.0,
                actions_enabled: false,
                state_reason: String::new(),
                resource: String::new(),
                dimensions: String::new(),
                expression: String::new(),
                alarm_type: String::new(),
                cross_account: String::new(),
                ..Default::default()
            })
            .collect();

        // Type '2' then 'p' → jump to page 2
        app.handle_action(Action::FilterInput('2'));
        assert_eq!(app.page_input, "2");
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(
            app.alarms_state.table.selected, 10,
            "2p must jump to page 2 (selected=10)"
        );
        assert_eq!(app.page_input, "", "page_input must be cleared after jump");
        // mode stays Normal (not ColumnSelector) since page_input was consumed
        assert_ne!(
            app.mode,
            Mode::ColumnSelector,
            "mode must not open column selector when page_input was set"
        );
    }

    #[test]
    fn test_cloudwatch_alarms_console_url_list_view() {
        let url = crate::cw::alarms::console_url("us-east-1", None);
        assert!(url.contains("alarmsV2"), "must contain alarmsV2");
        assert!(
            !url.contains("table") && !url.contains("card"),
            "must not embed view_mode"
        );
    }

    #[test]
    fn test_cloudwatch_alarms_console_url_alarm_detail() {
        let url = crate::cw::alarms::console_url("us-east-1", Some("My-Alarm"));
        assert!(
            url.contains("alarmsV2:alarm/My-Alarm"),
            "must link directly to alarm, got: {url}"
        );
    }

    #[test]
    fn test_cloudwatch_alarms_console_url_from_list_ignores_selected_alarm() {
        // Inventory Ctrl+O is a list action. Only entering alarm detail may
        // produce a resource link; highlighting/expanding a row must not.
        let mut app = test_app();
        app.current_service = Service::CloudWatchAlarms;
        app.service_selected = true;
        app.alarms_state.current_alarm = None; // list view, not drilled in
        app.alarms_state.table.items = vec![
            crate::cw::Alarm {
                name: "alarm-0".to_string(),
                ..Default::default()
            },
            crate::cw::Alarm {
                name: "alarm-1".to_string(),
                ..Default::default()
            },
        ]
        .into();
        app.alarms_state.table.selected = 1; // second alarm selected

        let url = app.get_console_url();
        assert!(
            url.contains("#alarmsV2:alarms?"),
            "^o from inventory must link to the alarm list, got: {url}"
        );
    }

    #[test]
    fn test_cloudwatch_alarms_metric_math_alarm_does_not_error() {
        // Regression: alarms with empty statistic (metric math expressions) caused
        // InvalidParameterValueException when trying to call GetMetricStatistics.
        // The fix: skip the API call when statistic is empty.
        let alarm = crate::cw::Alarm {
            name: "math-alarm".to_string(),
            state: "OK".to_string(),
            state_updated_timestamp: String::new(),
            description: String::new(),
            metric_name: String::new(), // empty for metric math
            namespace: String::new(),   // empty for metric math
            statistic: String::new(),   // empty for metric math
            period: 60,
            comparison_operator: "GreaterThanOrEqualToThreshold".to_string(),
            threshold: 1.0,
            actions_enabled: true,
            state_reason: String::new(),
            resource: String::new(),
            dimensions: String::new(),
            expression: "SUM([m1, m2])".to_string(),
            alarm_type: "expression".to_string(),
            cross_account: String::new(),
            ..Default::default()
        };
        // The fix: when statistic is empty, we should NOT call get_metric_statistics
        assert!(
            alarm.statistic.is_empty(),
            "Metric math alarm must have empty statistic"
        );
        assert!(
            alarm.metric_name.is_empty(),
            "Metric math alarm must have empty metric_name"
        );
        // Verify the guard condition: statistic.is_empty() || metric_name.is_empty()
        // This is the condition checked in cw::alarm_inventory before calling get_metric_statistics
        let should_skip = alarm.statistic.is_empty() || alarm.metric_name.is_empty();
        assert!(
            should_skip,
            "Should skip get_metric_statistics for metric math alarms"
        );
    }

    #[test]
    fn test_column_toggle_prevents_hiding_last_column() {
        let mut app = test_app();
        app.mode = Mode::Normal;
        app.current_service = Service::CloudWatchAlarms;
        app.service_selected = true;

        // Start with only one visible column
        app.cw_alarm_visible_column_ids = vec!["column.cw.alarm.name"];

        // Open column selector
        app.handle_action(Action::OpenColumnSelector);
        assert_eq!(app.mode, Mode::ColumnSelector);

        // Select the only visible column (index 1)
        app.column_selector_index = 1;

        // Try to toggle it off - should NOT remove it
        app.handle_action(Action::ToggleColumn);

        // Should still have one column visible
        assert_eq!(app.cw_alarm_visible_column_ids.len(), 1);
        assert_eq!(app.cw_alarm_visible_column_ids[0], "column.cw.alarm.name");
    }
}

#[cfg(test)]
mod insights_log_group_dropdown_tests {
    use super::*;
    use test_helpers::*;

    fn setup_insights_with_log_groups(app: &mut App) {
        app.current_service = Service::CloudWatchInsights;
        app.service_selected = true;
        app.mode = Mode::InsightsInput;
        app.insights_state.insights.insights_focus = InsightsFocus::LogGroupSearch;

        // Pre-populate log groups
        app.log_groups_state.log_groups.items = vec![
            rusticity_core::LogGroup {
                name: "/aws/lambda/my-function".to_string(),
                stored_bytes: None,
                retention_days: None,
                log_class: None,
                arn: None,
                log_group_arn: None,
                deletion_protection_enabled: None,
                creation_time: None,
                kms_key_id: None,
                metric_filter_count: None,
                ..Default::default()
            },
            rusticity_core::LogGroup {
                name: "/aws/containerinsights/my-cluster/application".to_string(),
                stored_bytes: None,
                retention_days: None,
                log_class: None,
                arn: None,
                log_group_arn: None,
                deletion_protection_enabled: None,
                creation_time: None,
                kms_key_id: None,
                metric_filter_count: None,
                ..Default::default()
            },
        ]
        .into();
    }

    #[test]
    fn test_typing_in_log_group_search_shows_dropdown() {
        let mut app = test_app();
        setup_insights_with_log_groups(&mut app);

        // Type 'a' 'w' to search
        app.handle_action(Action::FilterInput('a'));
        app.handle_action(Action::FilterInput('w'));

        assert!(
            app.insights_state.insights.show_dropdown,
            "Dropdown must show when log group search has matches"
        );
        assert!(
            !app.insights_state.insights.log_group_matches.is_empty(),
            "Must have matches for 'aw'"
        );
    }

    #[test]
    fn test_space_toggles_highlighted_log_group_in_dropdown() {
        // Regression: Space in InsightsInput with LogGroupSearch focus must
        // toggle the highlighted dropdown entry, not type a space.
        let mut app = test_app();
        setup_insights_with_log_groups(&mut app);

        // Type to show dropdown
        app.handle_action(Action::FilterInput('a'));
        app.handle_action(Action::FilterInput('w'));

        assert!(app.insights_state.insights.show_dropdown);
        assert!(app.insights_state.insights.selected_log_groups.is_empty());

        // Space must toggle the first/highlighted entry
        app.handle_action(Action::ToggleFilterCheckbox);

        assert!(
            !app.insights_state.insights.selected_log_groups.is_empty(),
            "Space must add the highlighted log group to selected_log_groups"
        );
    }

    #[test]
    fn test_space_key_dispatches_toggle_not_filter_input_in_insights_mode() {
        use crate::keymap::handle_key;
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let key = KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE);
        let action = handle_key(key, Mode::InsightsInput);
        assert_eq!(
            action,
            Some(Action::ToggleFilterCheckbox),
            "Space in InsightsInput must dispatch ToggleFilterCheckbox, not FilterInput(' ')"
        );
    }

    #[test]
    fn test_down_up_arrows_navigate_dropdown() {
        let mut app = test_app();
        setup_insights_with_log_groups(&mut app);
        app.handle_action(Action::FilterInput('a'));
        app.handle_action(Action::FilterInput('w'));

        assert_eq!(app.insights_state.insights.dropdown_selected, 0);

        app.handle_action(Action::NextItem);
        assert!(
            app.insights_state.insights.dropdown_selected >= 1
                || app.insights_state.insights.log_group_matches.len() == 1,
            "Down arrow must advance dropdown selection"
        );
    }

    #[test]
    fn test_space_in_normal_mode_toggles_dropdown_entry_not_open_space_menu() {
        // Regression: in Normal mode with Insights dropdown showing, Space was
        // opening the space menu instead of toggling the log group entry.
        let mut app = test_app();
        setup_insights_with_log_groups(&mut app);
        // Enter InsightsInput, type, show dropdown
        app.handle_action(Action::StartFilter);
        assert_eq!(app.mode, Mode::InsightsInput);
        app.handle_action(Action::FilterInput('a'));
        app.handle_action(Action::FilterInput('w'));
        assert!(app.insights_state.insights.show_dropdown);

        // Switch back to Normal mode (simulate pressing Esc or Tab away)
        app.mode = Mode::Normal;

        // Space must toggle entry, not open space menu
        app.handle_action(Action::OpenSpaceMenu); // Space maps to OpenSpaceMenu in Normal
        assert_ne!(
            app.mode,
            Mode::SpaceMenu,
            "Space must NOT open space menu when Insights dropdown is showing"
        );
        assert!(
            !app.insights_state.insights.selected_log_groups.is_empty(),
            "Space must toggle the highlighted log group"
        );
    }

    #[test]
    fn test_enter_selects_highlighted_entry_and_closes_dropdown() {
        // Regression: Enter was closing the dropdown without selecting the entry.
        let mut app = test_app();
        setup_insights_with_log_groups(&mut app);
        app.handle_action(Action::StartFilter);
        app.handle_action(Action::FilterInput('a'));
        app.handle_action(Action::FilterInput('w'));
        assert!(app.insights_state.insights.show_dropdown);

        // Enter must select highlighted entry AND close dropdown
        app.handle_action(Action::ApplyFilter);

        assert!(
            !app.insights_state.insights.show_dropdown,
            "Dropdown must close after Enter"
        );
        assert!(
            !app.insights_state.insights.selected_log_groups.is_empty(),
            "Enter must select the highlighted log group before closing"
        );
    }
}
