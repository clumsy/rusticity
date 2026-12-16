//! Open finder results through existing service loaders and views.
use crate::app::{App, Service, Tab, ViewMode};
use crate::aws_context::AwsContext;
use crate::keymap::{Action, Mode};
use crate::{ui, vpc};
use anyhow::{bail, Result};
use rusticity_core::finder::{Resource, ResourceKind};
use rusticity_core::LogGroup;

/// Views whose Enter hands the resource of a row to the event loop, which
/// opens it as it opens a finder result: Resource Explorer results, the
/// resources that use an ACM certificate, the buckets of CloudFront
/// origins and the log group of a CodeBuild build.
const OPENERS: &[fn(&App, Option<Action>) -> bool] = &[
    crate::resource_explorer::opens,
    crate::acm::opens,
    crate::cloudfront::opens,
    crate::codebuild::opens,
];

/// The key opens the resource of a row through the event loop.
pub fn opens(app: &App, action: Option<Action>) -> bool {
    OPENERS.iter().any(|opens| opens(app, action.clone()))
}

/// The resource `arn` opens, when its type has a Rusticity view.
pub(crate) fn openable(arn: &str) -> Option<Resource> {
    Resource::from_arn(arn).filter(|r| r.kind != ResourceKind::Reference)
}

/// Enter on a row: hand `target` to the event loop, which opens it in its
/// view in a new tab. A row with no view expands instead, and says why.
pub(crate) fn open_row<T>(
    pending: &mut Option<Resource>,
    rows: &mut crate::table::TableState<T>,
    target: Option<Resource>,
) {
    match target {
        Some(resource) => *pending = Some(resource),
        None => rows.toggle_expand(),
    }
}

/// Only kinds with a dedicated resource view can be bookmarked.
pub fn has_detail(kind: ResourceKind) -> bool {
    match kind {
        ResourceKind::Reference => false,
        ResourceKind::InternetGateway
        | ResourceKind::VpcEndpoint
        | ResourceKind::ElasticIp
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
        | ResourceKind::BatchJobQueue
        | ResourceKind::BatchJob
        | ResourceKind::IamPolicy
        | ResourceKind::GuardDutyFinding
        | ResourceKind::SecurityHubFinding
        | ResourceKind::CodeConnection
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
        | ResourceKind::Execution
        | ResourceKind::Subnet
        | ResourceKind::SecurityGroup
        | ResourceKind::RouteTable
        | ResourceKind::NatGateway
        | ResourceKind::NetworkAcl
        | ResourceKind::TransitGateway => true,
        ResourceKind::Database
        | ResourceKind::Secret
        | ResourceKind::Api
        | ResourceKind::Stack
        | ResourceKind::Alarm
        | ResourceKind::LogGroup
        | ResourceKind::Instance
        | ResourceKind::Table
        | ResourceKind::Repository
        | ResourceKind::PublicRepository
        | ResourceKind::Efs
        | ResourceKind::Fsx
        | ResourceKind::User
        | ResourceKind::Role
        | ResourceKind::Group
        | ResourceKind::Key
        | ResourceKind::Function
        | ResourceKind::Bucket
        | ResourceKind::Queue
        | ResourceKind::Topic
        | ResourceKind::StateMachine
        | ResourceKind::Vpc => true,
    }
}

/// Called while the owning tab's state is hydrated. Do not use App's wrapper:
/// its tab synchronization would interfere with a background owner's snapshot.
pub(crate) fn enter_loaded(app: &mut App) {
    let mode = app.mode;
    let page_input = std::mem::take(&mut app.page_input);
    app.mode = Mode::Normal;
    match app.current_service {
        Service::SnsTopics => {
            crate::sns::subscriptions::handle_action(app, &crate::keymap::Action::Select);
        }
        Service::KmsKeys => {
            crate::kms::detail::handle_action(app, &crate::keymap::Action::Select);
        }
        Service::StepFunctionsStateMachines => {
            crate::stepfunctions::executions::handle_action(app, &crate::keymap::Action::Select);
        }
        Service::RdsInstances => {
            crate::rds::detail::handle_action(app, &crate::keymap::Action::Select);
        }
        Service::SecretsManagerSecrets => {
            crate::secretsmanager::detail::handle_action(app, &crate::keymap::Action::Select);
        }
        Service::Ec2Instances => crate::ec2::actions::select_item(app),
        _ => unreachable!("only managed inventory completions enter here"),
    }
    app.mode = mode;
    app.page_input = page_input;
}

pub fn service(kind: ResourceKind) -> Service {
    match kind {
        ResourceKind::Reference => unreachable!("unsupported references have no service view"),
        ResourceKind::Api => Service::ApiGatewayApis,
        ResourceKind::Stack => Service::CloudFormationStacks,
        ResourceKind::Alarm => Service::CloudWatchAlarms,
        ResourceKind::LogGroup => Service::CloudWatchLogGroups,
        ResourceKind::Instance => Service::Ec2Instances,
        ResourceKind::Table => Service::DynamoDbTables,
        ResourceKind::Repository | ResourceKind::PublicRepository => Service::EcrRepositories,
        ResourceKind::Efs => Service::EfsFileSystems,
        ResourceKind::Fsx => Service::FsxFileSystems,
        ResourceKind::User => Service::IamUsers,
        ResourceKind::Role => Service::IamRoles,
        ResourceKind::Group => Service::IamUserGroups,
        ResourceKind::Key => Service::KmsKeys,
        ResourceKind::Function => Service::LambdaFunctions,
        ResourceKind::Database => Service::RdsInstances,
        ResourceKind::Vpc => Service::VpcVpcs,
        ResourceKind::Bucket => Service::S3Buckets,
        ResourceKind::Queue => Service::SqsQueues,
        ResourceKind::Topic => Service::SnsTopics,
        ResourceKind::Secret => Service::SecretsManagerSecrets,
        ResourceKind::StateMachine | ResourceKind::Execution => Service::StepFunctionsStateMachines,
        ResourceKind::Subnet => Service::VpcSubnets,
        ResourceKind::SecurityGroup => Service::VpcSecurityGroups,
        ResourceKind::RouteTable => Service::VpcRouteTables,
        ResourceKind::InternetGateway => Service::VpcInternetGateways,
        ResourceKind::VpcEndpoint => Service::VpcEndpoints,
        ResourceKind::ElasticIp => Service::VpcElasticIps,
        ResourceKind::EksCluster => Service::EksClusters,
        ResourceKind::EcsCluster => Service::EcsClusters,
        ResourceKind::Parameter => Service::SsmParameters,
        ResourceKind::Certificate => Service::AcmCertificates,
        ResourceKind::LoadBalancer => Service::Ec2LoadBalancers,
        ResourceKind::Distribution => Service::CloudFrontDistributions,
        ResourceKind::TargetGroup => Service::Ec2TargetGroups,
        ResourceKind::AutoScalingGroup => Service::Ec2AutoScalingGroups,
        ResourceKind::Cache => Service::ElastiCacheCaches,
        ResourceKind::UserPool => Service::CognitoUserPools,
        ResourceKind::DataStream => Service::KinesisDataStreams,
        ResourceKind::Pipeline => Service::CodePipelinePipelines,
        ResourceKind::CodeCommitRepository => Service::CodeCommitRepositories,
        ResourceKind::IamPolicy => Service::IamPolicies,
        ResourceKind::GuardDutyFinding => Service::GuardDutyFindings,
        ResourceKind::SecurityHubFinding => Service::SecurityHubFindings,
        ResourceKind::CodeConnection => Service::CodeConnectionsConnections,
        ResourceKind::BatchJobQueue | ResourceKind::BatchJob => Service::BatchJobQueues,
        ResourceKind::CodeArtifactRepository => Service::CodeArtifactRepositories,
        ResourceKind::CodeDeployApplication => Service::CodeDeployApplications,
        ResourceKind::MskCluster => Service::MskClusters,
        ResourceKind::EcsTaskDefinition => Service::EcsTaskDefinitions,
        ResourceKind::AppSyncApi => Service::AppSyncApis,
        ResourceKind::LambdaLayer => Service::LambdaLayers,
        ResourceKind::AppRunnerService => Service::AppRunnerServices,
        ResourceKind::CloudWatchDashboard => Service::CloudWatchDashboards,
        ResourceKind::MqBroker => Service::MqBrokers,
        ResourceKind::RdsSnapshot => Service::RdsSnapshots,
        ResourceKind::EmrCluster => Service::EmrClusters,
        ResourceKind::ManagedNode => Service::SsmManagedNodes,
        ResourceKind::Volume => Service::Ec2Volumes,
        ResourceKind::Image => Service::Ec2Images,
        ResourceKind::Snapshot => Service::Ec2Snapshots,
        ResourceKind::BuildProject => Service::CodeBuildProjects,
        ResourceKind::DeliveryStream => Service::FirehoseStreams,
        ResourceKind::WebAcl => Service::WafWebAcls,
        ResourceKind::OpenSearchDomain => Service::OpenSearchDomains,
        ResourceKind::Workgroup => Service::AthenaWorkgroups,
        ResourceKind::GlueJob => Service::GlueJobs,
        ResourceKind::RedshiftCluster => Service::RedshiftClusters,
        ResourceKind::SesIdentity => Service::SesIdentities,
        ResourceKind::SageMakerEndpoint => Service::SageMakerEndpoints,
        ResourceKind::HyperPodCluster => Service::HyperPodClusters,
        ResourceKind::HostedZone => Service::Route53HostedZones,
        ResourceKind::NatGateway => Service::VpcNatGateways,
        ResourceKind::NetworkAcl => Service::VpcNetworkAcls,
        ResourceKind::TransitGateway => Service::VpcTransitGateways,
    }
}

/// The Region a resource must be opened in, when it is not the current one.
/// Global resources, S3 buckets and public ECR repositories open anywhere.
pub fn other_region<'a>(
    config: &rusticity_core::AwsConfig,
    resource: &'a Resource,
) -> Option<&'a str> {
    (resource.region != config.region
        && resource.region != "global"
        && !resource.region.is_empty()
        && !matches!(
            resource.kind,
            ResourceKind::Bucket | ResourceKind::PublicRepository
        ))
    .then_some(resource.region.as_str())
}

/// Everything `validate_scope` checks except the Region: what must hold
/// before switching the app to the resource Region.
pub fn validate_account(config: &rusticity_core::AwsConfig, resource: &Resource) -> Result<()> {
    if resource.kind == ResourceKind::Reference {
        bail!("This resource type has no Rusticity view yet");
    }
    if let Some(account) = resource
        .arn
        .split(':')
        .nth(4)
        .filter(|account| !account.is_empty())
        // An AWS managed policy names the account `aws`: it is in every one.
        .filter(|account| !(resource.kind == ResourceKind::IamPolicy && *account == "aws"))
    {
        if !config.account_id.is_empty() && account != config.account_id {
            bail!("Resource is in account {account}; switch profile before opening it");
        }
    }
    Ok(())
}

pub fn validate_scope(config: &rusticity_core::AwsConfig, resource: &Resource) -> Result<()> {
    validate_account(config, resource)?;
    // `open_resource` gives a resource in another Region its own tab there.
    if let Some(region) = other_region(config, resource) {
        bail!("Resource is in {region}, not {}", config.region);
    }
    Ok(())
}

/// Replace the AWS context of every tab: connect off-screen (bounded by
/// 30s), check the new context with `check`, and only then swap it in, so a
/// failed sign-in or a wrong account leaves the current app untouched. Tabs
/// and the bookmark store carry over; every tab reloads, each in its own
/// Region.
pub async fn switch_context<Fut>(
    app: &mut App,
    connect: Fut,
    check: impl FnOnce(&AwsContext) -> Result<()>,
) -> Result<()>
where
    Fut: std::future::Future<Output = Result<AwsContext>>,
{
    let timeout = crate::aws_context::CONNECT_TIMEOUT;
    let next = tokio::time::timeout(timeout, connect).await.map_err(|_| {
        anyhow::anyhow!("Connecting to the new Region timed out after {timeout:?}")
    })??;
    check(&next)?;
    app.replace_context(next);
    Ok(())
}

fn isolate_resource<T>(
    table: &mut crate::table::TableState<T>,
    target: &str,
    identity: impl Fn(&T) -> &str,
) -> Result<()> {
    if table
        .items
        .iter()
        .filter(|row| identity(row) == target)
        .count()
        != 1
    {
        bail!("Resource not found, inaccessible, or ambiguous: {target}");
    }
    table.items.retain(|row| identity(row) == target);
    table.reset();
    table.filter.clear();
    Ok(())
}

/// Open `kind` in a new tab: see [`start_view`].
fn start_resource_view(app: &mut App, kind: ResourceKind, target: Option<AwsContext>) {
    start_view(app, service(kind), target);
}

/// `service` in a new tab, in `target` when given (another Region), else in
/// a copy of the current tab's context.
pub(crate) fn start_view(app: &mut App, service: Service, target: Option<AwsContext>) {
    crate::tab_runtime::sync_active(app);
    if let Some(aws) = target {
        crate::tab_runtime::open_next_tab_in(app, aws);
    }
    app.current_service = service;
    app.service_selected = true;
    app.view_mode = ViewMode::List;
    app.mode = Mode::Normal;
    app.page_input.clear();
    app.tabs.push(Tab {
        id: crate::tab_runtime::TabId::new(),
        service,
        title: service.name().into(),
        breadcrumb: service.name().into(),
    });
    app.current_tab = app.tabs.len() - 1;
    crate::tab_runtime::sync_active(app);
}

fn open_log_group(
    app: &mut App,
    name: &str,
    lookup: Result<Option<LogGroup>>,
    target: Option<AwsContext>,
) -> Result<()> {
    // Resolve errors before changing tabs, selection, or the current service.
    let group = lookup?
        .filter(|group| group.name == name)
        .ok_or_else(|| anyhow::anyhow!("Log group not found or not visible: {name}"))?;
    let page_size = app.log_groups_state.log_groups.page_size;
    let stream_page_size = app.log_groups_state.stream_page_size;
    let mut state = ui::cw::logs::CloudWatchLogGroupsState::new();
    state.log_groups.page_size = page_size;
    state.stream_page_size = stream_page_size;
    state.log_groups.items = vec![group].into();
    state.log_groups.filter.clear();
    state.exact_match = true;
    start_resource_view(app, ResourceKind::LogGroup, target);
    app.log_groups_state = state;
    crate::cw::log_group_inventory::mark_loaded(app);
    app.tabs[app.current_tab].breadcrumb = app.breadcrumbs();
    Ok(())
}

/// Open the resource a finder result or a Resource Explorer row handed to the
/// event loop. True when the ordinary Enter path should run in its view; a
/// failure shows in the error dialog.
pub async fn open_pending(app: &mut App) -> bool {
    let Some(resource) = app.resource_finder.pending_open.take() else {
        return false;
    };
    let enter = match open_resource(app, resource).await {
        Ok(enter) => enter,
        Err(error) => {
            app.error_message = Some(format!("Failed to open resource: {error:#}"));
            app.error_scroll = 0;
            app.mode = Mode::ErrorModal;
            false
        }
    };
    app.resource_finder.opening = false;
    enter
}

/// Returns true when the event loop should run its ordinary Enter path, including
/// that resource view's existing loaders. Managed inventories enter on completion.
///
/// A resource in another Region opens in a new tab in that Region, with the
/// same sign-in; every other tab keeps its own Region.
pub async fn open_resource(app: &mut App, resource: Resource) -> Result<bool> {
    let target = other_region(&app.aws.config, &resource).map(|region| app.aws.in_region(region));
    let config = target.as_ref().map_or(&app.aws.config, |aws| &aws.config);
    validate_scope(config, &resource)?;
    if resource.kind == ResourceKind::LogGroup {
        let client = &target.as_ref().unwrap_or(&app.aws).cloudwatch_client;
        let lookup = client.get_log_group(&resource.id).await;
        open_log_group(app, &resource.id, lookup, target)?;
        return Ok(true);
    }
    start_resource_view(app, resource.kind, target);
    // No search filter is reused accidentally from an older visit to this service.
    macro_rules! focus {
        ($table:expr, $field:ident, $arn:ident) => {{
            if !resource.arn.is_empty() {
                $table.items.retain(|row| row.$arn == resource.arn);
            }
            focus!($table, $field);
        }};
        ($table:expr, $field:ident) => {{
            let table = &mut $table;
            if !table.items.iter().any(|row| row.$field == resource.id) {
                bail!(
                    "Resource no longer appears in the accessible inventory: {}",
                    resource.id
                );
            }
            table.reset();
            if has_detail(resource.kind) {
                // This new tab owns the resolved resource, not a name search.
                isolate_resource(table, &resource.id, |row| row.$field.as_str())?;
            } else {
                table.filter = resource.id.clone();
                table.selected = table
                    .items
                    .iter()
                    .filter(|row| {
                        row.$field
                            .to_lowercase()
                            .contains(&resource.id.to_lowercase())
                    })
                    .position(|row| row.$field == resource.id)
                    .unwrap_or(0);
            }
        }};
    }
    match resource.kind {
        ResourceKind::Reference => unreachable!("scope validation rejects unsupported references"),
        ResourceKind::Table => {
            app.dynamodb_state = ui::dynamodb::State::new();
            app.load_dynamodb_tables().await?;
            crate::dynamodb::inventory::mark_loaded(app);
            focus!(app.dynamodb_state.tables, name, table_arn);
            app.dynamodb_state.tables.selected = ui::dynamodb::filtered_dynamodb_tables(app)
                .iter()
                .position(|row| row.name == resource.id)
                .unwrap_or(0);
            crate::dynamodb::actions::select_item(app);
            app.load_dynamodb_items().await?;
        }
        ResourceKind::Bucket => {
            app.s3_state = ui::s3::State::new();
            let config = app.aws.config.clone();
            app.s3_state.buckets.items = crate::s3::inventory::fetch(config).await?.into();
            crate::s3::inventory::mark_loaded(app);
            focus!(app.s3_state.buckets, name);
            app.s3_state.current_bucket = Some(resource.id.clone());
            if resource.region != "global" && !resource.region.is_empty() {
                if let Some(bucket) = app
                    .s3_state
                    .buckets
                    .items
                    .iter_mut()
                    .find(|b| b.name == resource.id)
                {
                    bucket.region = resource.region.clone();
                }
            }
            app.load_s3_objects().await?;
        }
        ResourceKind::Vpc => {
            // The dedicated detail view: seeded from the finder identity, tags
            // loaded by the inline detail loader.
            app.vpc_state.pending_focus = None;
            app.vpc_state.vpcs.filter.clear();
            app.vpc_state.current_vpc = Some(resource.id.clone());
            app.vpc_state.detail = None;
            app.vpc_state.detail_tab = ui::vpc::DetailTab::Cidrs;
            app.vpc_state.tags.items.clear();
            app.vpc_state.tags.reset();
            app.vpc_state.clear_sections();
            app.vpc_state.detail_loading = true;
            app.vpc_state.detail_error = None;
            app.update_current_tab_breadcrumb();
        }
        ResourceKind::Database => {
            app.rds_state.detail.close();
            crate::rds::inventory::request(app);
            app.rds_state.pending_focus = Some(if resource.arn.is_empty() {
                resource.id.clone()
            } else {
                resource.arn.clone()
            });
        }
        ResourceKind::Instance => {
            app.ec2_state.current_instance = None;
            app.ec2_state.state_filter = ui::ec2::StateFilter::AllStates;
            crate::ec2::inventory::request(app);
            app.ec2_state.pending_focus = Some(resource.id.clone());
        }
        ResourceKind::Repository | ResourceKind::PublicRepository => {
            app.ecr_state.current_repository = None;
            app.ecr_state.tab = if resource.kind == ResourceKind::PublicRepository {
                ui::ecr::Tab::Public
            } else {
                ui::ecr::Tab::Private
            };
            app.load_ecr_repositories().await?;
            focus!(app.ecr_state.repositories, name);
        }
        ResourceKind::Efs => {
            app.efs_state.current_file_system = None;
            app.load_efs_file_systems().await?;
            focus!(app.efs_state.file_systems, file_system_id, file_system_arn);
        }
        ResourceKind::Fsx => {
            app.fsx_state.current_file_system = None;
            app.load_fsx_file_systems().await?;
            focus!(app.fsx_state.file_systems, file_system_id, file_system_arn);
        }
        ResourceKind::Key => {
            app.kms_state.detail.close();
            crate::kms::inventory::request(app);
            app.kms_state.pending_focus = Some(if resource.arn.is_empty() {
                resource.id.clone()
            } else {
                resource.arn.clone()
            });
            app.kms_state.open_after_load = true;
            app.kms_state.keys.filter.clear();
        }
        ResourceKind::Function => {
            app.lambda_state.current_function = None;
            ui::lambda::load_lambda_functions(app).await?;
            crate::lambda::inventory::mark_loaded(app);
            focus!(app.lambda_state.table, name);
            app.lambda_state.table.selected = ui::lambda::filtered_lambda_functions(app)
                .iter()
                .position(|row| row.name == resource.id)
                .unwrap_or(0);
        }
        ResourceKind::Stack => {
            app.cfn_state.current_stack = None;
            app.cfn_state.view_nested = true;
            app.cfn_state.status_filter = ui::cfn::StatusFilter::All;
            app.load_cloudformation_stacks().await?;
            focus!(app.cfn_state.table, name, stack_id);
            app.cfn_state.table.selected = ui::cfn::filtered_cloudformation_stacks(app)
                .iter()
                .position(|row| row.name == resource.id)
                .unwrap_or(0);
        }
        ResourceKind::Api => {
            app.apig_state.current_api = None;
            app.load_apis().await?;
            crate::apig::inventory::mark_loaded(app);
            focus!(app.apig_state.list.rows, id);
        }
        ResourceKind::Queue => {
            app.sqs_state.current_queue = None;
            ui::sqs::load_sqs_queues(app, &resource.id).await?;
            crate::sqs::inventory::mark_loaded(app);
            focus!(app.sqs_state.queues, name);
            app.sqs_state.queues.selected =
                ui::sqs::filtered_queues(&app.sqs_state.queues.items, &resource.id)
                    .iter()
                    .position(|row| row.name == resource.id)
                    .unwrap_or(0);
        }
        ResourceKind::Topic => {
            app.sns_state.subscriptions.close();
            crate::sns::inventory::request(app);
            app.sns_state.pending_focus = Some(if resource.arn.is_empty() {
                resource.id.clone()
            } else {
                resource.arn.clone()
            });
            app.sns_state.open_after_load = true;
            app.sns_state.topics.filter.clear();
        }
        ResourceKind::StateMachine => {
            app.stepfunctions_state.executions.close();
            crate::stepfunctions::inventory::request(app);
            app.stepfunctions_state.pending_focus = Some(if resource.arn.is_empty() {
                resource.id.clone()
            } else {
                resource.arn.clone()
            });
            app.stepfunctions_state.open_after_load = true;
            app.stepfunctions_state.machines.filter.clear();
        }
        ResourceKind::Execution => {
            // The machine's list first; its page, then the execution's, open
            // once the list is in.
            let machine = crate::stepfunctions::inventory::machine_of(&resource.id);
            app.stepfunctions_state.executions.close();
            crate::stepfunctions::inventory::request(app);
            app.stepfunctions_state.pending_focus = Some(machine);
            app.stepfunctions_state.pending_execution = Some(resource.id.clone());
            app.stepfunctions_state.open_after_load = true;
            app.stepfunctions_state.machines.filter.clear();
        }
        ResourceKind::Secret => {
            // The id is the full ARN. Isolate that exact row so same-named
            // secrets stay distinct; the ordinary Enter path opens its detail.
            app.secretsmanager_state.detail.close();
            crate::secretsmanager::inventory::request(app);
            app.secretsmanager_state.pending_focus = Some(if resource.arn.is_empty() {
                resource.id.clone()
            } else {
                resource.arn.clone()
            });
        }
        ResourceKind::User => {
            app.iam_state.current_user = None;
            ui::iam::load_iam_users(app).await?;
            focus!(app.iam_state.users, user_name, arn);
        }
        ResourceKind::Role => {
            app.iam_state.current_role = None;
            ui::iam::load_iam_roles(app).await?;
            focus!(app.iam_state.roles, role_name, arn);
        }
        ResourceKind::Group => {
            app.iam_state.current_group = None;
            ui::iam::load_iam_user_groups(app).await?;
            focus!(app.iam_state.groups, group_name);
        }
        ResourceKind::LogGroup => {
            unreachable!("exact log-group lookup is handled before opening a view")
        }
        ResourceKind::Alarm => {
            app.alarms_state.current_alarm = None;
            app.alarms_state.alarm_tab = ui::cw::alarms::AlarmTab::AllAlarms;
            app.load_alarms().await?;
            crate::cw::alarm_inventory::mark_loaded(app);
            focus!(app.alarms_state.table, name, alarm_arn);
        }
        // The list reads in the new tab; once it is in, the page opens (or
        // the row alone shows, for a list without pages).
        ResourceKind::Subnet => vpc::page::request_focus::<vpc::subnets::Tables>(app, &resource.id),
        ResourceKind::SecurityGroup => {
            vpc::page::request_focus::<vpc::security_groups::Tables>(app, &resource.id)
        }
        ResourceKind::RouteTable => {
            vpc::page::request_focus::<vpc::route_tables::Tables>(app, &resource.id)
        }
        ResourceKind::NatGateway => {
            vpc::page::request_focus::<vpc::nat_gateways::Tables>(app, &resource.id)
        }
        ResourceKind::NetworkAcl => {
            vpc::page::request_focus::<vpc::network_acls::Tables>(app, &resource.id)
        }
        ResourceKind::TransitGateway => {
            vpc::page::request_focus::<vpc::transit_gateways::Tables>(app, &resource.id)
        }
        ResourceKind::InternetGateway => {
            vpc::page::request_focus::<vpc::internet_gateways::Tables>(app, &resource.id)
        }
        ResourceKind::VpcEndpoint => {
            vpc::page::request_focus::<vpc::endpoints::Tables>(app, &resource.id)
        }
        ResourceKind::ElasticIp => {
            vpc::page::request_focus::<vpc::elastic_ips::Tables>(app, &resource.id)
        }
        ResourceKind::EksCluster => {
            vpc::page::request_focus::<crate::eks::Tables>(app, &resource.id)
        }
        ResourceKind::EcsCluster => {
            vpc::page::request_focus::<crate::ecs::Tables>(app, &resource.id)
        }
        ResourceKind::HostedZone => {
            vpc::page::request_focus::<crate::route53::Tables>(app, &resource.id)
        }
        ResourceKind::Parameter => {
            vpc::page::request_focus::<crate::ssm::Tables>(app, &resource.id)
        }
        ResourceKind::Certificate => {
            vpc::page::request_focus::<crate::acm::Tables>(app, &resource.id)
        }
        // The ID is the ARN.
        ResourceKind::LoadBalancer => crate::elb::load_balancers::request_focus(app, &resource.id),
        ResourceKind::Distribution => {
            vpc::page::request_focus::<crate::cloudfront::Tables>(app, &resource.id)
        }
        // The ID is the ARN.
        ResourceKind::TargetGroup => crate::elb::target_groups::request_focus(app, &resource.id),
        ResourceKind::AutoScalingGroup => {
            vpc::page::request_focus::<crate::autoscaling::Tables>(app, &resource.id)
        }
        ResourceKind::Cache => {
            vpc::page::request_focus::<crate::elasticache::Tables>(app, &resource.id)
        }
        ResourceKind::UserPool => {
            vpc::page::request_focus::<crate::cognito::Tables>(app, &resource.id)
        }
        ResourceKind::DataStream => {
            vpc::page::request_focus::<crate::kinesis::Tables>(app, &resource.id)
        }
        ResourceKind::Pipeline => {
            vpc::page::request_focus::<crate::codepipeline::Tables>(app, &resource.id)
        }
        ResourceKind::CodeCommitRepository => {
            vpc::page::request_focus::<crate::codecommit::Tables>(app, &resource.id)
        }
        ResourceKind::IamPolicy => {
            vpc::page::request_focus::<crate::iam::policies::Tables>(app, &resource.id)
        }
        ResourceKind::GuardDutyFinding => {
            vpc::page::request_focus::<crate::guardduty::Tables>(app, &resource.id)
        }
        ResourceKind::SecurityHubFinding => {
            vpc::page::request_focus::<crate::securityhub::Tables>(app, &resource.id)
        }
        ResourceKind::CodeConnection => {
            vpc::page::request_focus::<crate::codeconnections::Tables>(app, &resource.id)
        }
        ResourceKind::BatchJobQueue => {
            vpc::page::request_focus::<crate::batch::Tables>(app, &resource.id)
        }
        // The job's queue opens, then the job: the queue is the job's own.
        ResourceKind::BatchJob => {
            let job = rusticity_core::BatchClient::new(app.aws.config.clone())
                .job_details(&resource.id)
                .await?;
            let queue = rusticity_core::batch::resource_name(&job.queue);
            vpc::page::request_focus::<crate::batch::Tables>(app, queue);
            app.batch_open_job = Some(resource.id.clone());
        }
        ResourceKind::CodeArtifactRepository => {
            vpc::page::request_focus::<crate::codeartifact::Tables>(app, &resource.id)
        }
        ResourceKind::CodeDeployApplication => {
            vpc::page::request_focus::<crate::codedeploy::Tables>(app, &resource.id)
        }
        ResourceKind::MskCluster => {
            vpc::page::request_focus::<crate::msk::Tables>(app, &resource.id)
        }
        ResourceKind::EcsTaskDefinition => {
            vpc::page::request_focus::<crate::ecs::task_definitions::Tables>(app, &resource.id)
        }
        ResourceKind::AppSyncApi => {
            vpc::page::request_focus::<crate::appsync::Tables>(app, &resource.id)
        }
        ResourceKind::LambdaLayer => {
            vpc::page::request_focus::<crate::lambda::layers::Tables>(app, &resource.id)
        }
        ResourceKind::AppRunnerService => {
            vpc::page::request_focus::<crate::apprunner::Tables>(app, &resource.id)
        }
        ResourceKind::CloudWatchDashboard => {
            vpc::page::request_focus::<crate::cw::dashboards::Tables>(app, &resource.id)
        }
        ResourceKind::MqBroker => vpc::page::request_focus::<crate::mq::Tables>(app, &resource.id),
        ResourceKind::RdsSnapshot => {
            vpc::page::request_focus::<crate::rds::snapshots::Tables>(app, &resource.id)
        }
        ResourceKind::EmrCluster => {
            vpc::page::request_focus::<crate::emr::Tables>(app, &resource.id)
        }
        ResourceKind::ManagedNode => {
            vpc::page::request_focus::<crate::ssm::nodes::Tables>(app, &resource.id)
        }
        ResourceKind::Volume => vpc::page::request_focus::<crate::ebs::Tables>(app, &resource.id),
        ResourceKind::Image => vpc::page::request_focus::<crate::ami::Tables>(app, &resource.id),
        ResourceKind::Snapshot => {
            vpc::page::request_focus::<crate::snapshots::Tables>(app, &resource.id)
        }
        ResourceKind::BuildProject => {
            vpc::page::request_focus::<crate::codebuild::Tables>(app, &resource.id)
        }
        ResourceKind::DeliveryStream => {
            vpc::page::request_focus::<crate::firehose::Tables>(app, &resource.id)
        }
        ResourceKind::WebAcl => vpc::page::request_focus::<crate::waf::Tables>(app, &resource.id),
        ResourceKind::OpenSearchDomain => {
            vpc::page::request_focus::<crate::opensearch::Tables>(app, &resource.id)
        }
        ResourceKind::Workgroup => {
            vpc::page::request_focus::<crate::athena::Tables>(app, &resource.id)
        }
        ResourceKind::GlueJob => vpc::page::request_focus::<crate::glue::Tables>(app, &resource.id),
        ResourceKind::RedshiftCluster => {
            vpc::page::request_focus::<crate::redshift::Tables>(app, &resource.id)
        }
        ResourceKind::SesIdentity => {
            vpc::page::request_focus::<crate::ses::Tables>(app, &resource.id)
        }
        ResourceKind::SageMakerEndpoint => {
            vpc::page::request_focus::<crate::sagemaker::Tables>(app, &resource.id)
        }
        ResourceKind::HyperPodCluster => {
            vpc::page::request_focus::<crate::hyperpod::Tables>(app, &resource.id)
        }
    }
    app.tabs[app.current_tab].breadcrumb = app.breadcrumbs();
    Ok(has_detail(resource.kind)
        && !matches!(
            resource.kind,
            ResourceKind::Table
                | ResourceKind::Bucket
                | ResourceKind::Key
                | ResourceKind::Topic
                | ResourceKind::StateMachine
                | ResourceKind::Database
                | ResourceKind::Secret
                | ResourceKind::Instance
                | ResourceKind::Subnet
                | ResourceKind::SecurityGroup
                | ResourceKind::RouteTable
                | ResourceKind::NatGateway
                | ResourceKind::NetworkAcl
                | ResourceKind::TransitGateway
                | ResourceKind::ElasticIp
                | ResourceKind::InternetGateway
                | ResourceKind::VpcEndpoint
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
                | ResourceKind::BatchJobQueue
                | ResourceKind::BatchJob
                | ResourceKind::IamPolicy
                | ResourceKind::GuardDutyFinding
                | ResourceKind::SecurityHubFinding
                | ResourceKind::CodeConnection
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
                | ResourceKind::Execution
        ))
}

#[cfg(test)]
mod log_group_navigation_tests {
    use super::*;
    use crate::common::PageSize;

    fn group(name: &str) -> LogGroup {
        LogGroup {
            name: name.into(),
            creation_time: None,
            stored_bytes: Some(13529),
            retention_days: Some(30),
            log_class: Some("STANDARD".into()),
            arn: None,
            log_group_arn: None,
            deletion_protection_enabled: Some(true),
            kms_key_id: None,
            metric_filter_count: None,
            ..Default::default()
        }
    }

    #[test]
    fn exact_identity_isolation_ignores_duplicate_display_names() {
        #[derive(Clone)]
        struct Row {
            id: String,
            name: String,
        }
        let mut table = crate::table::TableState::new();
        table.items = vec![
            Row {
                id: "api-a".into(),
                name: "same name".into(),
            },
            Row {
                id: "api-b".into(),
                name: "same name".into(),
            },
            Row {
                id: "api-b-suffix".into(),
                name: "same name".into(),
            },
        ]
        .into();
        table.filter = "same name".into();
        let source = table.clone();
        isolate_resource(&mut table, "api-b", |row| &row.id).unwrap();
        assert_eq!(table.items.len(), 1);
        assert_eq!(table.items[0].id, "api-b");
        assert_eq!(table.items[0].name, "same name");
        assert!(table.filter.is_empty());
        assert_eq!(source.filter, "same name");
        assert_eq!(source.items.len(), 3);
        assert!(isolate_resource(&mut table, "missing", |row| &row.id).is_err());
        let first = table.items[0].clone();
        table.items.push(first);
        assert!(isolate_resource(&mut table, "api-b", |row| &row.id).is_err());
    }

    #[test]
    fn linked_log_group_outside_first_fifty_rows_opens_exact_target() {
        let mut app = App::new_without_client("test".into(), Some("us-east-1".into()));
        app.current_service = Service::LambdaFunctions;
        app.service_selected = true;
        app.mode = Mode::ResourceFinder;
        app.log_groups_state.log_groups.items = (0..50)
            .map(|i| group(&format!("/aws/earlier/{i}")))
            .collect();
        app.log_groups_state.log_groups.selected = 49;
        app.log_groups_state.log_groups.scroll_offset = 40;
        app.log_groups_state.log_groups.expanded_item = Some(49);
        app.log_groups_state.log_groups.page_size = PageSize::TwentyFive;
        app.log_groups_state.stream_filter = "previous-stream".into();
        app.log_groups_state.stream_page_size = 10;
        app.log_groups_state.loading = true;
        app.page_input = "9".into();
        let tabs = app.tabs.len();
        let name = "/aws/lambda/GrantFn";
        open_log_group(&mut app, name, Ok(Some(group(name))), None).unwrap();
        assert_eq!(app.current_service, Service::CloudWatchLogGroups);
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.view_mode, ViewMode::List);
        assert_eq!(app.tabs.len(), tabs + 1);
        assert_eq!(app.log_groups_state.log_groups.selected, 0);
        assert_eq!(app.log_groups_state.log_groups.scroll_offset, 0);
        assert_eq!(app.log_groups_state.log_groups.expanded_item, None);
        assert_eq!(
            app.log_groups_state.log_groups.page_size,
            PageSize::TwentyFive
        );
        assert_eq!(app.log_groups_state.stream_page_size, 10);
        assert!(app.page_input.is_empty());
        assert!(app.log_groups_state.exact_match);
        assert!(app.log_groups_state.stream_filter.is_empty());
        assert!(!app.log_groups_state.loading);
        let rows = ui::cw::logs::filtered_log_groups(&app);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, name);
        assert_eq!(rows[0].stored_bytes, Some(13529));
    }

    #[test]
    fn opening_log_group_parks_old_tab_before_installing_lookup_result() {
        let mut app = App::new_without_client("test".into(), None);
        app.current_service = Service::CloudWatchLogGroups;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.tabs.push(Tab {
            id: crate::tab_runtime::TabId::new(),
            service: Service::CloudWatchLogGroups,
            title: Service::CloudWatchLogGroups.name().into(),
            breadcrumb: Service::CloudWatchLogGroups.name().into(),
        });
        app.log_groups_state.log_groups.items = vec![group("old")].into();
        crate::tab_runtime::sync_active(&mut app);
        open_log_group(&mut app, "new", Ok(Some(group("new"))), None).unwrap();
        assert_eq!(app.log_groups_state.log_groups.items[0].name, "new");
        app.handle_action(crate::keymap::Action::PrevTab);
        assert_eq!(app.log_groups_state.log_groups.items[0].name, "old");
        app.handle_action(crate::keymap::Action::NextTab);
        assert_eq!(app.log_groups_state.log_groups.items[0].name, "new");
    }

    #[test]
    fn failed_log_group_lookup_preserves_the_original_view_and_tabs() {
        for lookup in [
            Ok(None),
            Err(anyhow::anyhow!("AccessDenied")),
            Ok(Some(group("/aws/lambda/GrantFn-other"))),
        ] {
            let mut app = App::new_without_client("test".into(), None);
            app.current_service = Service::LambdaFunctions;
            app.service_selected = true;
            app.mode = Mode::ResourceFinder;
            app.log_groups_state.log_groups.items = vec![group("old")].into();
            app.log_groups_state.log_groups.filter = "old-filter".into();
            app.page_input = "2".into();
            let tabs = app.tabs.len();
            let current_tab = app.current_tab;
            assert!(open_log_group(&mut app, "/aws/lambda/GrantFn", lookup, None).is_err());
            assert_eq!(app.current_service, Service::LambdaFunctions);
            assert_eq!(app.mode, Mode::ResourceFinder);
            assert_eq!(app.tabs.len(), tabs);
            assert_eq!(app.current_tab, current_tab);
            assert_eq!(app.log_groups_state.log_groups.items[0].name, "old");
            assert_eq!(app.log_groups_state.log_groups.filter, "old-filter");
            assert_eq!(app.page_input, "2");
        }
    }
}

#[cfg(test)]
mod open_row_tests {
    use super::*;

    #[test]
    fn an_arn_with_a_view_opens_and_one_without_expands_its_row() {
        let lb = "arn:aws:elasticloadbalancing:us-east-1:123456789012:loadbalancer/app/web/1";
        let classic = "arn:aws:elasticloadbalancing:us-east-1:123456789012:loadbalancer/web";
        assert_eq!(
            openable(lb).map(|r| r.kind),
            Some(ResourceKind::LoadBalancer)
        );
        assert_eq!(openable(classic), None, "no view");
        assert_eq!(openable("not an arn"), None);

        let mut rows = crate::table::TableState::<String>::new();
        rows.items = vec![lb.to_string(), classic.to_string()].into();
        let mut pending = None;
        open_row(&mut pending, &mut rows, openable(lb));
        assert_eq!(pending.as_ref().map(|r| r.arn.as_str()), Some(lb));
        assert_eq!(rows.expanded_item, None);
        pending = None;
        rows.selected = 1;
        open_row(&mut pending, &mut rows, openable(classic));
        assert!(pending.is_none(), "nothing to open");
        assert_eq!(rows.expanded_item, Some(1), "it expands instead");
    }

    #[test]
    fn a_plain_list_keeps_enter_for_itself() {
        let mut app = App::new_without_client("beta".into(), Some("us-east-1".into()));
        app.current_service = Service::CloudFrontDistributions;
        app.service_selected = true;
        app.mode = Mode::Normal;
        assert!(!opens(&app, Some(Action::Select)));
        assert!(!opens(&app, None));
    }
}
