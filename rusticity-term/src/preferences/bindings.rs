//! Bind the shared row model to service state. No row-index arithmetic lives here.
use super::{panels::Panel, PreferenceAction, PreferenceColumn, Preferences};
use crate::app::{App, Service};
use crate::common::{ColumnId, PageSize};
use crate::rds::instance::Column as RdsColumn;
use crate::tags;
use crate::ui::{dynamodb, ec2, efs, fsx, iam};
use std::borrow::Cow;

#[derive(Clone, Copy)]
enum Source {
    EcrRepositories,
    EcrImages,
    EcrImageDetails,
    EfsFiles,
    EfsTags,
    VpcTags,
    VpcFlowLogs,
    EfsAccessPoints,
    EfsMountTargets,
    FsxFiles,
    FsxTags,
    FsxUpdates,
    FsxBackups,
    FsxRelated,
    DdbTables,
    DdbItems,
    DdbIndexes,
    DdbReplicas,
    DdbBackups,
    DdbTags,
    Ec2Tags,
    IamUserTags,
    IamRoleTags,
    KmsKeys,
    KmsKeyDetails,
    RdsInstances,
    VpcVpcs,
    SnsTopics,
    SnsSubscriptions,
    SnsTags,
    SfnStateMachines,
    SfnExecutions,
    SfnMachineTab,
    CwFilters,
    SecretsManagerSecrets,
    SecretsManagerSecretDetails,
    AcmCertificates,
    RdsInstanceDetails,
    Ec2InstanceDetails,
    Ec2LoadBalancers,
    Ec2TargetGroups,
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
    ConfigTimeline,
    VpcNatGateways,
    VpcNetworkAcls,
    ResourceExplorerResources,
    ApiGatewayApis,
    EventBridge,
    /// The shared tags table of a page whose other tabs keep their own.
    Tags,
}

fn columns(
    ids: &[ColumnId],
    visible: &[ColumnId],
    name: impl Fn(&str) -> Option<String>,
    locked: Option<ColumnId>,
) -> Vec<PreferenceColumn> {
    ids.iter()
        .filter_map(|&id| {
            name(id).map(|label| PreferenceColumn {
                id: Cow::Borrowed(id),
                label,
                visible: visible.contains(&id),
                locked: locked == Some(id),
            })
        })
        .collect()
}

fn fixed(names: &[&'static str]) -> Vec<PreferenceColumn> {
    names
        .iter()
        .map(|&label| PreferenceColumn {
            id: Cow::Borrowed(label),
            label: label.into(),
            visible: true,
            locked: true,
        })
        .collect()
}

impl Source {
    fn for_service(app: &App, service: Service) -> Option<Self> {
        if crate::ui::tags::on_screen(app).is_some() {
            return Some(Self::Tags);
        }
        Some(match service {
            Service::EcrRepositories => {
                if app.ecr_state.current_repository.is_some() && app.ecr_state.scan.view.is_some() {
                    Self::EcrImageDetails
                } else if app.ecr_state.current_repository.is_some() {
                    Self::EcrImages
                } else {
                    Self::EcrRepositories
                }
            }
            Service::EfsFileSystems => {
                if app.efs_state.current_file_system.is_some() {
                    match app.efs_state.detail_tab {
                        efs::DetailTab::Tags => Self::EfsTags,
                        efs::DetailTab::AccessPoints => Self::EfsAccessPoints,
                        efs::DetailTab::Network => Self::EfsMountTargets,
                        _ => Self::EfsFiles,
                    }
                } else {
                    Self::EfsFiles
                }
            }
            Service::FsxFileSystems => {
                if app.fsx_state.current_file_system.is_some() {
                    match app.fsx_state.detail_tab {
                        fsx::DetailTab::Tags => Self::FsxTags,
                        fsx::DetailTab::Updates => Self::FsxUpdates,
                        fsx::DetailTab::Backups => Self::FsxBackups,
                        fsx::DetailTab::DataRepository
                        | fsx::DetailTab::StorageVirtualMachines
                        | fsx::DetailTab::Volumes => Self::FsxRelated,
                        _ => Self::FsxFiles,
                    }
                } else {
                    Self::FsxFiles
                }
            }
            Service::DynamoDbTables => {
                if app.dynamodb_state.current_table.is_some() {
                    match app.dynamodb_state.detail_tab {
                        dynamodb::DetailTab::Items => Self::DdbItems,
                        dynamodb::DetailTab::Indexes => Self::DdbIndexes,
                        dynamodb::DetailTab::GlobalTables => Self::DdbReplicas,
                        dynamodb::DetailTab::Backups => Self::DdbBackups,
                        dynamodb::DetailTab::Tags => Self::DdbTags,
                        _ => Self::DdbTables,
                    }
                } else {
                    Self::DdbTables
                }
            }
            Service::Ec2Instances
                if app.ec2_state.current_instance.is_some()
                    && app.ec2_state.detail_tab == ec2::DetailTab::Tags =>
            {
                Self::Ec2Tags
            }
            Service::Ec2Instances if crate::ec2::detail::active(app) => Self::Ec2InstanceDetails,
            Service::IamUsers
                if app.iam_state.current_user.is_some()
                    && app.iam_state.user_tab == iam::UserTab::Tags =>
            {
                Self::IamUserTags
            }
            Service::IamRoles
                if app.iam_state.current_role.is_some()
                    && app.iam_state.role_tab == iam::RoleTab::Tags =>
            {
                Self::IamRoleTags
            }
            Service::KmsKeys if crate::kms::detail::active(app) => Self::KmsKeyDetails,
            Service::KmsKeys => Self::KmsKeys,
            Service::RdsInstances if crate::rds::detail::active(app) => Self::RdsInstanceDetails,
            Service::RdsInstances => Self::RdsInstances,
            Service::VpcVpcs
                if app.vpc_state.current_vpc.is_some()
                    && app.vpc_state.detail_tab == crate::ui::vpc::DetailTab::Tags =>
            {
                Self::VpcTags
            }
            Service::VpcVpcs
                if app.vpc_state.current_vpc.is_some()
                    && app.vpc_state.detail_tab == crate::ui::vpc::DetailTab::FlowLogs =>
            {
                Self::VpcFlowLogs
            }
            Service::VpcVpcs => Self::VpcVpcs,
            Service::CloudWatchLogGroups if crate::cw::filters::table(app).is_some() => {
                Self::CwFilters
            }
            Service::SnsTopics if app.sns_state.subscriptions.topic.is_some() => {
                use crate::sns::subscriptions::Tab;
                match app.sns_state.subscriptions.tab {
                    Tab::Subscriptions => Self::SnsSubscriptions,
                    Tab::Tags => Self::SnsTags,
                    // A document and a pane: no table to set up.
                    Tab::AccessPolicy
                    | Tab::DataProtectionPolicy
                    | Tab::DeliveryPolicy
                    | Tab::DeliveryStatusLogging
                    | Tab::Encryption => return None,
                }
            }
            Service::SnsTopics => Self::SnsTopics,
            // A tab beside Executions: a spec table, or a document with none.
            Service::StepFunctionsStateMachines
                if app.stepfunctions_state.executions.machine.is_some()
                    && (app.stepfunctions_state.executions.execution.is_some()
                        || app.stepfunctions_state.executions.tables.tab
                            != crate::stepfunctions::machine::Tab::Executions) =>
            {
                Self::SfnMachineTab
            }
            Service::StepFunctionsStateMachines
                if app.stepfunctions_state.executions.machine.is_some() =>
            {
                Self::SfnExecutions
            }
            Service::StepFunctionsStateMachines => Self::SfnStateMachines,
            Service::SecretsManagerSecrets if crate::secretsmanager::detail::active(app) => {
                Self::SecretsManagerSecretDetails
            }
            Service::SecretsManagerSecrets => Self::SecretsManagerSecrets,
            Service::AcmCertificates => Self::AcmCertificates,
            Service::EventBridgeEventBuses => Self::EventBridge,
            Service::Ec2LoadBalancers => Self::Ec2LoadBalancers,
            Service::Ec2TargetGroups => Self::Ec2TargetGroups,
            Service::VpcSubnets => Self::VpcSubnets,
            Service::VpcSecurityGroups => Self::VpcSecurityGroups,
            Service::VpcRouteTables => Self::VpcRouteTables,
            Service::VpcInternetGateways => Self::VpcInternetGateways,
            Service::VpcEndpoints => Self::VpcEndpoints,
            Service::VpcTransitGateways => Self::VpcTransitGateways,
            Service::SsmParameters => Self::SsmParameters,
            Service::CloudFrontDistributions => Self::CloudFrontDistributions,
            Service::CodeConnectionsConnections => Self::CodeConnectionsConnections,
            Service::CodeArtifactRepositories => Self::CodeArtifactRepositories,
            Service::CodeDeployApplications => Self::CodeDeployApplications,
            Service::CodeCommitRepositories => Self::CodeCommitRepositories,
            Service::MskClusters => Self::MskClusters,
            Service::EmrClusters => Self::EmrClusters,
            Service::MqBrokers => Self::MqBrokers,
            Service::AppRunnerServices => Self::AppRunnerServices,
            Service::AppSyncApis => Self::AppSyncApis,
            Service::BatchJobQueues => Self::BatchJobQueues,
            Service::IamPolicies => Self::IamPolicies,
            Service::LambdaLayers => Self::LambdaLayers,
            Service::EcsTaskDefinitions => Self::EcsTaskDefinitions,
            Service::GuardDutyFindings => Self::GuardDutyFindings,
            Service::SecurityHubFindings => Self::SecurityHubFindings,
            Service::SsmManagedNodes => Self::SsmManagedNodes,
            Service::CloudWatchDashboards => Self::CloudWatchDashboards,
            Service::CloudWatchMetrics => Self::CloudWatchMetrics,
            Service::OrganizationsAccounts => Self::OrganizationsAccounts,
            Service::HyperPodClusters => Self::HyperPodClusters,
            Service::SageMakerEndpoints => Self::SageMakerEndpoints,
            Service::SesIdentities => Self::SesIdentities,
            Service::RedshiftClusters => Self::RedshiftClusters,
            Service::GlueJobs => Self::GlueJobs,
            Service::AthenaWorkgroups => Self::AthenaWorkgroups,
            Service::OpenSearchDomains => Self::OpenSearchDomains,
            Service::WafWebAcls => Self::WafWebAcls,
            Service::FirehoseStreams => Self::FirehoseStreams,
            Service::CodeBuildProjects => Self::CodeBuildProjects,
            Service::Ec2Volumes => Self::Ec2Volumes,
            Service::Ec2Images => Self::Ec2Images,
            Service::Ec2Snapshots => Self::Ec2Snapshots,
            Service::RdsSnapshots => Self::RdsSnapshots,
            Service::CodePipelinePipelines => Self::CodePipelinePipelines,
            Service::KinesisDataStreams => Self::KinesisDataStreams,
            Service::CognitoUserPools => Self::CognitoUserPools,
            Service::ElastiCacheCaches => Self::ElastiCacheCaches,
            Service::Ec2AutoScalingGroups => Self::Ec2AutoScalingGroups,
            Service::VpcElasticIps => Self::VpcElasticIps,
            Service::BedrockFoundationModels => Self::BedrockFoundationModels,
            Service::EcsClusters => Self::EcsClusters,
            Service::EksClusters => Self::EksClusters,
            Service::Route53HostedZones => Self::Route53HostedZones,
            Service::ConfigTimeline => Self::ConfigTimeline,
            Service::VpcNatGateways => Self::VpcNatGateways,
            Service::VpcNetworkAcls => Self::VpcNetworkAcls,
            Service::ResourceExplorerResources => Self::ResourceExplorerResources,
            Service::ApiGatewayApis if app.apig_state.current_api.is_none() => Self::ApiGatewayApis,
            _ => return None,
        })
    }

    fn model(self, app: &App) -> Preferences {
        let cols = match self {
            Self::EcrImageDetails => {
                let view = app
                    .ecr_state
                    .scan
                    .view
                    .as_ref()
                    .expect("image detail source");
                if view.tab.columns().is_empty() {
                    return Preferences::columns_only(Vec::new(), false).read_only();
                }
                let ids: Vec<_> = view.tab.columns().iter().map(|(id, _)| *id).collect();
                columns(
                    &ids,
                    &view.data().visible_column_ids,
                    |id| Some(id.into()),
                    None,
                )
            }
            Self::EcrRepositories => columns(
                &app.ecr_repo_column_ids,
                &app.ecr_repo_visible_column_ids,
                |id| crate::ecr::repo::Column::from_id(id).map(|c| c.name()),
                None,
            ),
            Self::EcrImages => columns(
                &app.ecr_image_column_ids,
                &app.ecr_image_visible_column_ids,
                |id| crate::ecr::image::Column::from_id(id).map(|c| c.name()),
                None,
            ),
            Self::EfsFiles => columns(
                &app.efs_column_ids,
                &app.efs_visible_column_ids,
                |id| crate::efs::fs::Column::from_id(id).map(|c| c.name()),
                None,
            ),
            Self::EfsAccessPoints => columns(
                &app.efs_state.ap_column_ids,
                &app.efs_state.ap_visible_column_ids,
                |id| crate::efs::access_point::Column::from_id(id).map(|c| c.name()),
                None,
            ),
            Self::EfsMountTargets => columns(
                &app.efs_state.mt_column_ids,
                &app.efs_state.mt_visible_column_ids,
                |id| crate::efs::mount_target::Column::from_id(id).map(|c| c.name()),
                None,
            ),
            Self::EfsTags => tags::fixed_columns(),
            Self::VpcTags => tags::fixed_columns(),
            Self::FsxFiles => columns(
                &app.fsx_column_ids,
                &app.fsx_visible_column_ids,
                |id| crate::fsx::fs::Column::from_id(id).map(|c| c.name()),
                None,
            ),
            Self::FsxTags => tags::fixed_columns(),
            Self::FsxUpdates => fixed(&fsx::UPDATES_COLUMNS),
            Self::FsxBackups => fixed(&fsx::BACKUPS_COLUMNS),
            Self::FsxRelated => {
                fixed(fsx::detail_fixed_columns(app.fsx_state.detail_tab).unwrap_or(&[]))
            }
            Self::DdbTables => columns(
                &app.dynamodb_column_ids,
                &app.dynamodb_visible_column_ids,
                |id| crate::dynamodb::table::Column::from_id(id).map(|c| c.name()),
                None,
            ),
            Self::DdbItems => dynamodb::current_table(app)
                .map(|table| {
                    let visible = dynamodb::item_visible_column_names(table, app);
                    dynamodb::item_column_names(table, app)
                        .into_iter()
                        .map(|name| PreferenceColumn {
                            visible: visible.contains(&name),
                            label: name.clone(),
                            id: Cow::Owned(name),
                            locked: false,
                        })
                        .collect()
                })
                .unwrap_or_default(),
            Self::DdbIndexes => fixed(&dynamodb::INDEXES_COLUMNS),
            Self::DdbReplicas => fixed(&dynamodb::REPLICAS_COLUMNS),
            Self::DdbBackups => fixed(&dynamodb::BACKUPS_COLUMNS),
            Self::DdbTags => tags::fixed_columns(),
            Self::IamUserTags | Self::IamRoleTags | Self::SnsTags => tags::fixed_columns(),
            Self::Ec2Tags => app
                .ec2_state
                .tag_column_ids
                .iter()
                .filter_map(|id| {
                    crate::ec2::tag::Column::from_id(id).map(|column| PreferenceColumn {
                        id: Cow::Owned(id.clone()),
                        label: column.name(),
                        visible: app.ec2_state.tag_visible_column_ids.contains(id),
                        locked: false,
                    })
                })
                .collect(),
            Self::VpcVpcs => columns(
                &app.vpc_state.column_ids,
                &app.vpc_state.visible_column_ids,
                |id| crate::vpc::columns::Column::from_id(id).map(|c| c.name()),
                Some(crate::vpc::columns::Column::VpcId.id()),
            ),
            Self::RdsInstances => columns(
                &app.rds_state.column_ids,
                &app.rds_state.visible_column_ids,
                |id| crate::rds::instance::Column::from_id(id).map(|c| c.name()),
                None,
            ),
            Self::KmsKeys => columns(
                &app.kms_state.tab_column_ids(),
                app.kms_state.visible_column_ids(),
                |id| crate::kms::key::Column::from_id(id).map(|c| c.name()),
                Some(crate::kms::key::Column::Alias.id()),
            ),
            Self::KmsKeyDetails => {
                let view = app.kms_state.detail.view().expect("kms key detail source");
                // General/Rotation/Policy carry no columns — a read-only empty
                // model so no inventory column preferences leak into them.
                if view.tab.columns().is_empty() {
                    return Preferences::columns_only(Vec::new(), false).read_only();
                }
                let ids: Vec<_> = view.tab.columns().iter().map(|(id, _)| *id).collect();
                columns(
                    &ids,
                    &view.data().visible_column_ids,
                    |id| Some(id.into()),
                    None,
                )
            }
            Self::SnsSubscriptions => columns(
                &app.sns_state.subscriptions.column_ids,
                &app.sns_state.subscriptions.visible_column_ids,
                |id| crate::sns::subscription::Column::from_id(id).map(|c| c.name()),
                None,
            ),
            Self::SnsTopics => columns(
                &app.sns_state.column_ids,
                &app.sns_state.visible_column_ids,
                |id| crate::sns::columns::Column::from_id(id).map(|c| c.name()),
                None,
            ),
            Self::SfnExecutions => columns(
                &app.stepfunctions_state.executions.column_ids,
                &app.stepfunctions_state.executions.visible_column_ids,
                |id| crate::stepfunctions::executions::Column::from_id(id).map(|c| c.name()),
                None,
            ),
            Self::SfnStateMachines => columns(
                &app.stepfunctions_state.column_ids,
                &app.stepfunctions_state.visible_column_ids,
                |id| crate::stepfunctions::columns::Column::from_id(id).map(|c| c.name()),
                None,
            ),
            Self::SecretsManagerSecrets => columns(
                &app.secretsmanager_state.column_ids,
                &app.secretsmanager_state.visible_column_ids,
                |id| crate::secretsmanager::columns::Column::from_id(id).map(|c| c.name()),
                None,
            ),
            Self::RdsInstanceDetails => {
                let view = rds_detail(app);
                // Summary panes carry no columns and leak no inventory preferences.
                if !view.tab.is_table() {
                    return Preferences::columns_only(Vec::new(), false).read_only();
                }
                let ids: Vec<_> = view.active_columns().iter().map(|(id, _)| *id).collect();
                columns(
                    &ids,
                    &view.active_table().visible_column_ids,
                    |id| Some(id.into()),
                    None,
                )
            }
            Self::Ec2InstanceDetails => {
                // Summary panes carry no columns and leak no list preferences.
                let Some(slot) = crate::ec2::detail::slot(&app.ec2_state) else {
                    return Preferences::columns_only(Vec::new(), false).read_only();
                };
                let ids: Vec<_> = slot.columns().iter().map(|(id, _)| *id).collect();
                columns(
                    &ids,
                    &app.ec2_state.detail.table(slot).visible_column_ids,
                    |id| Some(id.into()),
                    None,
                )
            }
            Self::AcmCertificates
            | Self::Ec2LoadBalancers
            | Self::Ec2TargetGroups
            | Self::VpcSubnets
            | Self::VpcSecurityGroups
            | Self::VpcRouteTables
            | Self::VpcInternetGateways
            | Self::VpcEndpoints
            | Self::VpcTransitGateways
            | Self::SsmParameters
            | Self::CloudFrontDistributions
            | Self::CodeConnectionsConnections
            | Self::CodeArtifactRepositories
            | Self::CodeDeployApplications
            | Self::CodeCommitRepositories
            | Self::MskClusters
            | Self::EmrClusters
            | Self::MqBrokers
            | Self::AppRunnerServices
            | Self::AppSyncApis
            | Self::BatchJobQueues
            | Self::IamPolicies
            | Self::LambdaLayers
            | Self::EcsTaskDefinitions
            | Self::GuardDutyFindings
            | Self::SecurityHubFindings
            | Self::SsmManagedNodes
            | Self::CloudWatchDashboards
            | Self::CloudWatchMetrics
            | Self::OrganizationsAccounts
            | Self::HyperPodClusters
            | Self::SageMakerEndpoints
            | Self::SesIdentities
            | Self::RedshiftClusters
            | Self::GlueJobs
            | Self::AthenaWorkgroups
            | Self::OpenSearchDomains
            | Self::WafWebAcls
            | Self::FirehoseStreams
            | Self::CodeBuildProjects
            | Self::Ec2Volumes
            | Self::Ec2Images
            | Self::Ec2Snapshots
            | Self::RdsSnapshots
            | Self::CodePipelinePipelines
            | Self::KinesisDataStreams
            | Self::CognitoUserPools
            | Self::ElastiCacheCaches
            | Self::Ec2AutoScalingGroups
            | Self::VpcElasticIps
            | Self::BedrockFoundationModels
            | Self::EcsClusters
            | Self::EksClusters
            | Self::Route53HostedZones
            | Self::ConfigTimeline
            | Self::VpcNatGateways
            | Self::VpcNetworkAcls
            | Self::VpcFlowLogs
            | Self::ResourceExplorerResources
            | Self::SfnMachineTab
            | Self::CwFilters
            | Self::Tags
            | Self::ApiGatewayApis => {
                // Panes carry no columns.
                let Some(table) = spec_table_of(app, self) else {
                    return Preferences::columns_only(Vec::new(), false).read_only();
                };
                let (ids, visible) = table.columns();
                columns(&ids, &visible, |id| Some(table.label(id)), None)
            }
            Self::EventBridge => {
                // Summary tabs carry no columns.
                if !crate::eventbridge::is_table(app) {
                    return Preferences::columns_only(Vec::new(), false).read_only();
                }
                let (ids, visible) = crate::eventbridge::columns(app);
                columns(&ids, &visible, |id| Some(id.into()), None)
            }
            Self::SecretsManagerSecretDetails => {
                let view = secret_detail(app);
                // Summary panes carry no columns and leak no inventory preferences.
                if !view.tab.is_table() {
                    return Preferences::columns_only(Vec::new(), false).read_only();
                }
                let ids: Vec<_> = view.tab.columns().iter().map(|(id, _)| *id).collect();
                columns(
                    &ids,
                    &view.data().visible_column_ids,
                    |id| Some(id.into()),
                    None,
                )
            }
        };
        let prefs = match self {
            Self::EfsTags
            | Self::FsxTags
            | Self::DdbTags
            | Self::Ec2Tags
            | Self::IamUserTags
            | Self::IamRoleTags
            | Self::SnsTags => tags::preferences(
                cols,
                self.page_size(app),
                matches!(self, Self::IamUserTags | Self::IamRoleTags | Self::SnsTags),
            ),
            _ => Preferences::table(cols, self.page_size(app)),
        };

        // Existing non-table panes show the parent schema, but cannot mutate it.
        let read_only = match self {
            Self::EfsFiles => app.efs_state.current_file_system.is_some(),
            Self::FsxFiles => app.fsx_state.current_file_system.is_some(),
            Self::DdbTables => app.dynamodb_state.current_table.is_some(),
            _ => false,
        };
        if read_only {
            prefs.read_only()
        } else {
            prefs
        }
    }

    fn page_size(self, app: &App) -> PageSize {
        match self {
            Self::EcrRepositories => app.ecr_state.repositories.page_size,
            Self::EcrImages => app.ecr_state.images.page_size,
            Self::EcrImageDetails => {
                app.ecr_state
                    .scan
                    .view
                    .as_ref()
                    .expect("image detail source")
                    .data()
                    .table
                    .page_size
            }
            Self::EfsFiles => app.efs_state.file_systems.page_size,
            Self::EfsTags => app.efs_state.tags_table.page_size,
            Self::VpcTags => app.vpc_state.tags.page_size,
            Self::EfsAccessPoints => app.efs_state.access_points.page_size,
            Self::EfsMountTargets => app.efs_state.mount_targets.page_size,
            Self::FsxFiles => app.fsx_state.file_systems.page_size,
            Self::FsxTags => app.fsx_state.tags_table.page_size,
            Self::FsxUpdates => app.fsx_state.updates_table.page_size,
            Self::FsxBackups => app.fsx_state.backups.page_size,
            Self::FsxRelated => app.fsx_state.related.page_size,
            Self::DdbTables => app.dynamodb_state.tables.page_size,
            Self::DdbItems => app.dynamodb_state.items.page_size,
            Self::DdbIndexes => app.dynamodb_state.indexes_table.page_size,
            Self::DdbReplicas => app.dynamodb_state.replicas_table.page_size,
            Self::DdbBackups => app.dynamodb_state.backups.page_size,
            Self::DdbTags => app.dynamodb_state.tags_table.page_size,
            Self::KmsKeys => app.kms_state.keys.page_size,
            Self::KmsKeyDetails => {
                app.kms_state
                    .detail
                    .view()
                    .expect("kms key detail source")
                    .data()
                    .table
                    .page_size
            }
            Self::RdsInstances => app.rds_state.instances.page_size,
            Self::VpcVpcs => app.vpc_state.vpcs.page_size,
            Self::SnsSubscriptions => app.sns_state.subscriptions.table.page_size,
            Self::SnsTopics => app.sns_state.topics.page_size,
            Self::SfnExecutions => app.stepfunctions_state.executions.table.page_size,
            Self::SfnStateMachines => app.stepfunctions_state.machines.page_size,
            Self::SecretsManagerSecrets => app.secretsmanager_state.secrets.page_size,
            Self::SecretsManagerSecretDetails => secret_detail(app).data().table.page_size,
            Self::AcmCertificates => crate::acm::table(app).page_size(),
            Self::EventBridge => crate::eventbridge::page_size(app),
            Self::Ec2LoadBalancers => spec_table_of(app, self)
                .map(|t| t.page_size())
                .unwrap_or(app.load_balancers_state.list.rows.page_size),
            Self::Ec2TargetGroups => spec_table_of(app, self)
                .map(|t| t.page_size())
                .unwrap_or(app.target_groups_state.list.rows.page_size),
            Self::VpcSubnets => crate::vpc::subnets::table(app).page_size(),
            Self::VpcSecurityGroups => crate::vpc::security_groups::table(app).page_size(),
            Self::VpcRouteTables => crate::vpc::route_tables::table(app).page_size(),
            Self::VpcInternetGateways => crate::vpc::internet_gateways::table(app).page_size(),
            Self::VpcEndpoints => crate::vpc::endpoints::table(app).page_size(),
            Self::VpcTransitGateways => crate::vpc::transit_gateways::table(app).page_size(),
            Self::SsmParameters => crate::ssm::table(app).page_size(),
            Self::CloudFrontDistributions => crate::cloudfront::table(app).page_size(),
            Self::CodeConnectionsConnections => crate::codeconnections::table(app).page_size(),
            Self::CodeArtifactRepositories => crate::codeartifact::table(app).page_size(),
            Self::CodeDeployApplications => crate::codedeploy::table(app).page_size(),
            Self::CodeCommitRepositories => crate::codecommit::table(app).page_size(),
            Self::MskClusters => crate::msk::table(app).page_size(),
            Self::EmrClusters => crate::emr::table(app).page_size(),
            Self::MqBrokers => crate::mq::table(app).page_size(),
            Self::AppRunnerServices => crate::apprunner::table(app).page_size(),
            Self::AppSyncApis => crate::appsync::table(app).page_size(),
            Self::BatchJobQueues => crate::batch::table(app).page_size(),
            Self::IamPolicies => crate::iam::policies::table(app).page_size(),
            Self::LambdaLayers => crate::lambda::layers::table(app).page_size(),
            Self::EcsTaskDefinitions => crate::ecs::task_definitions::table(app).page_size(),
            Self::GuardDutyFindings => crate::guardduty::table(app).page_size(),
            Self::SecurityHubFindings => crate::securityhub::table(app).page_size(),
            Self::SsmManagedNodes => crate::ssm::nodes::table(app).page_size(),
            Self::CloudWatchDashboards => crate::cw::dashboards::table(app).page_size(),
            Self::CloudWatchMetrics => crate::cw::metrics::table(app).page_size(),
            Self::OrganizationsAccounts => crate::organizations::table(app).page_size(),
            Self::HyperPodClusters => crate::hyperpod::table(app).page_size(),
            Self::SageMakerEndpoints => crate::sagemaker::table(app).page_size(),
            Self::SesIdentities => crate::ses::table(app).page_size(),
            Self::RedshiftClusters => crate::redshift::table(app).page_size(),
            Self::GlueJobs => crate::glue::table(app).page_size(),
            Self::AthenaWorkgroups => crate::athena::table(app).page_size(),
            Self::OpenSearchDomains => crate::opensearch::table(app).page_size(),
            Self::WafWebAcls => crate::waf::table(app).page_size(),
            Self::FirehoseStreams => crate::firehose::table(app).page_size(),
            Self::CodeBuildProjects => crate::codebuild::table(app).page_size(),
            Self::Ec2Volumes => crate::ebs::table(app).page_size(),
            Self::Ec2Images => crate::ami::table(app).page_size(),
            Self::Ec2Snapshots => crate::snapshots::table(app).page_size(),
            Self::RdsSnapshots => crate::rds::snapshots::table(app).page_size(),
            Self::CwFilters => crate::cw::filters::table(app)
                .map(|t| t.page_size())
                .expect("cw filters source"),
            Self::SfnMachineTab => crate::stepfunctions::machine::table(app)
                .map(|t| t.page_size())
                .unwrap_or(app.stepfunctions_state.executions.table.page_size),
            Self::CodePipelinePipelines => crate::codepipeline::table(app).page_size(),
            Self::KinesisDataStreams => crate::kinesis::table(app).page_size(),
            Self::CognitoUserPools => crate::cognito::table(app).page_size(),
            Self::ElastiCacheCaches => crate::elasticache::table(app).page_size(),
            Self::Ec2AutoScalingGroups => crate::autoscaling::table(app).page_size(),
            Self::VpcElasticIps => crate::vpc::elastic_ips::table(app).page_size(),
            Self::BedrockFoundationModels => app.bedrock_state.list.rows.page_size,
            Self::EcsClusters => crate::ecs::table(app).page_size(),
            Self::EksClusters => crate::eks::table(app).page_size(),
            Self::Route53HostedZones => crate::route53::table(app).page_size(),
            Self::ConfigTimeline => crate::config_timeline::table(app).page_size(),
            Self::VpcNatGateways => crate::vpc::nat_gateways::table(app).page_size(),
            Self::VpcFlowLogs => app.vpc_state.flow_logs.rows.page_size,
            Self::VpcNetworkAcls => crate::vpc::network_acls::table(app).page_size(),
            Self::ResourceExplorerResources => app.resource_explorer_state.list.rows.page_size,
            Self::ApiGatewayApis => app.apig_state.list.rows.page_size,
            Self::Tags => spec_table_of(app, self)
                .map(|t| t.page_size())
                .expect("tags table source"),
            Self::RdsInstanceDetails => rds_detail(app).active_table().rows.page_size,
            Self::Ec2InstanceDetails => ec2_detail(app).rows.page_size,
            Self::Ec2Tags => app.ec2_state.tags.page_size,
            Self::IamUserTags => app.iam_state.user_tags.page_size,
            Self::IamRoleTags => app.iam_state.tags.page_size,
            Self::SnsTags => app.sns_state.subscriptions.tags.page_size,
        }
    }

    fn set_page_size(self, app: &mut App, size: PageSize) {
        match self {
            Self::EcrRepositories => app.ecr_state.repositories.set_page_size(size),
            Self::EcrImages => app.ecr_state.images.set_page_size(size),
            Self::EcrImageDetails => app
                .ecr_state
                .scan
                .view
                .as_mut()
                .expect("image detail source")
                .data_mut()
                .table
                .set_page_size(size),
            Self::EfsFiles => app.efs_state.file_systems.set_page_size(size),
            Self::EfsTags => app.efs_state.tags_table.set_page_size(size),
            Self::VpcTags => app.vpc_state.tags.set_page_size(size),
            Self::EfsAccessPoints => app.efs_state.access_points.set_page_size(size),
            Self::EfsMountTargets => app.efs_state.mount_targets.set_page_size(size),
            Self::FsxFiles => app.fsx_state.file_systems.set_page_size(size),
            Self::FsxTags => app.fsx_state.tags_table.set_page_size(size),
            Self::FsxUpdates => app.fsx_state.updates_table.set_page_size(size),
            Self::FsxBackups => app.fsx_state.backups.set_page_size(size),
            Self::FsxRelated => app.fsx_state.related.set_page_size(size),
            Self::DdbTables => app.dynamodb_state.tables.set_page_size(size),
            Self::DdbItems => app.dynamodb_state.items.set_page_size(size),
            Self::DdbIndexes => app.dynamodb_state.indexes_table.set_page_size(size),
            Self::DdbReplicas => app.dynamodb_state.replicas_table.set_page_size(size),
            Self::DdbBackups => app.dynamodb_state.backups.set_page_size(size),
            Self::DdbTags => app.dynamodb_state.tags_table.set_page_size(size),
            Self::KmsKeys => app.kms_state.keys.set_page_size(size),
            Self::KmsKeyDetails => app
                .kms_state
                .detail
                .view_mut()
                .expect("kms key detail source")
                .data_mut()
                .table
                .set_page_size(size),
            Self::RdsInstances => app.rds_state.instances.set_page_size(size),
            Self::VpcVpcs => app.vpc_state.vpcs.set_page_size(size),
            Self::SnsSubscriptions => app.sns_state.subscriptions.table.set_page_size(size),
            Self::SnsTopics => app.sns_state.topics.set_page_size(size),
            Self::SfnExecutions => app.stepfunctions_state.executions.table.set_page_size(size),
            Self::SfnStateMachines => app.stepfunctions_state.machines.set_page_size(size),
            Self::SecretsManagerSecrets => app.secretsmanager_state.secrets.set_page_size(size),
            Self::SecretsManagerSecretDetails => {
                secret_detail_mut(app).data_mut().table.set_page_size(size)
            }
            Self::EventBridge => crate::eventbridge::set_page_size(app, size),
            Self::AcmCertificates
            | Self::Ec2LoadBalancers
            | Self::Ec2TargetGroups
            | Self::VpcSubnets
            | Self::VpcSecurityGroups
            | Self::VpcRouteTables
            | Self::VpcInternetGateways
            | Self::VpcEndpoints
            | Self::VpcTransitGateways
            | Self::SsmParameters
            | Self::CloudFrontDistributions
            | Self::CodeConnectionsConnections
            | Self::CodeArtifactRepositories
            | Self::CodeDeployApplications
            | Self::CodeCommitRepositories
            | Self::MskClusters
            | Self::EmrClusters
            | Self::MqBrokers
            | Self::AppRunnerServices
            | Self::AppSyncApis
            | Self::BatchJobQueues
            | Self::IamPolicies
            | Self::LambdaLayers
            | Self::EcsTaskDefinitions
            | Self::GuardDutyFindings
            | Self::SecurityHubFindings
            | Self::SsmManagedNodes
            | Self::CloudWatchDashboards
            | Self::CloudWatchMetrics
            | Self::OrganizationsAccounts
            | Self::HyperPodClusters
            | Self::SageMakerEndpoints
            | Self::SesIdentities
            | Self::RedshiftClusters
            | Self::GlueJobs
            | Self::AthenaWorkgroups
            | Self::OpenSearchDomains
            | Self::WafWebAcls
            | Self::FirehoseStreams
            | Self::CodeBuildProjects
            | Self::Ec2Volumes
            | Self::Ec2Images
            | Self::Ec2Snapshots
            | Self::RdsSnapshots
            | Self::CodePipelinePipelines
            | Self::KinesisDataStreams
            | Self::CognitoUserPools
            | Self::ElastiCacheCaches
            | Self::Ec2AutoScalingGroups
            | Self::VpcElasticIps
            | Self::BedrockFoundationModels
            | Self::EcsClusters
            | Self::EksClusters
            | Self::Route53HostedZones
            | Self::ConfigTimeline
            | Self::VpcNatGateways
            | Self::VpcNetworkAcls
            | Self::VpcFlowLogs
            | Self::ResourceExplorerResources
            | Self::SfnMachineTab
            | Self::CwFilters
            | Self::Tags
            | Self::ApiGatewayApis => {
                if let Some(table) = spec_table_mut(app, self) {
                    table.set_page_size(size);
                }
            }
            Self::RdsInstanceDetails => rds_detail_mut(app)
                .active_table_mut()
                .rows
                .set_page_size(size),
            Self::Ec2InstanceDetails => ec2_detail_mut(app).rows.set_page_size(size),
            Self::Ec2Tags => app.ec2_state.tags.set_page_size(size),
            Self::IamUserTags => app.iam_state.user_tags.set_page_size(size),
            Self::IamRoleTags => app.iam_state.tags.set_page_size(size),
            Self::SnsTags => app.sns_state.subscriptions.tags.set_page_size(size),
        }
    }

    fn visible_columns(self, app: &mut App) -> Option<&mut Vec<ColumnId>> {
        Some(match self {
            Self::EcrRepositories => &mut app.ecr_repo_visible_column_ids,
            Self::EcrImages => &mut app.ecr_image_visible_column_ids,
            Self::EcrImageDetails => {
                &mut app
                    .ecr_state
                    .scan
                    .view
                    .as_mut()
                    .expect("image detail source")
                    .data_mut()
                    .visible_column_ids
            }
            Self::EfsFiles => &mut app.efs_visible_column_ids,
            Self::EfsAccessPoints => &mut app.efs_state.ap_visible_column_ids,
            Self::EfsMountTargets => &mut app.efs_state.mt_visible_column_ids,
            Self::FsxFiles => &mut app.fsx_visible_column_ids,
            Self::DdbTables => &mut app.dynamodb_visible_column_ids,
            Self::KmsKeys => app.kms_state.visible_column_ids_mut(),
            Self::KmsKeyDetails => {
                &mut app
                    .kms_state
                    .detail
                    .view_mut()
                    .expect("kms key detail source")
                    .data_mut()
                    .visible_column_ids
            }
            Self::RdsInstances => &mut app.rds_state.visible_column_ids,
            Self::VpcVpcs => &mut app.vpc_state.visible_column_ids,
            Self::SnsSubscriptions => &mut app.sns_state.subscriptions.visible_column_ids,
            Self::SnsTopics => &mut app.sns_state.visible_column_ids,
            Self::SfnExecutions => &mut app.stepfunctions_state.executions.visible_column_ids,
            Self::SfnStateMachines => &mut app.stepfunctions_state.visible_column_ids,
            Self::SecretsManagerSecrets => &mut app.secretsmanager_state.visible_column_ids,
            Self::SecretsManagerSecretDetails => {
                &mut secret_detail_mut(app).data_mut().visible_column_ids
            }
            Self::EventBridge => crate::eventbridge::visible_mut(app),
            Self::AcmCertificates
            | Self::Ec2LoadBalancers
            | Self::Ec2TargetGroups
            | Self::VpcSubnets
            | Self::VpcSecurityGroups
            | Self::VpcRouteTables
            | Self::VpcInternetGateways
            | Self::VpcEndpoints
            | Self::VpcTransitGateways
            | Self::SsmParameters
            | Self::CloudFrontDistributions
            | Self::CodeConnectionsConnections
            | Self::CodeArtifactRepositories
            | Self::CodeDeployApplications
            | Self::CodeCommitRepositories
            | Self::MskClusters
            | Self::EmrClusters
            | Self::MqBrokers
            | Self::AppRunnerServices
            | Self::AppSyncApis
            | Self::BatchJobQueues
            | Self::IamPolicies
            | Self::LambdaLayers
            | Self::EcsTaskDefinitions
            | Self::GuardDutyFindings
            | Self::SecurityHubFindings
            | Self::SsmManagedNodes
            | Self::CloudWatchDashboards
            | Self::CloudWatchMetrics
            | Self::OrganizationsAccounts
            | Self::HyperPodClusters
            | Self::SageMakerEndpoints
            | Self::SesIdentities
            | Self::RedshiftClusters
            | Self::GlueJobs
            | Self::AthenaWorkgroups
            | Self::OpenSearchDomains
            | Self::WafWebAcls
            | Self::FirehoseStreams
            | Self::CodeBuildProjects
            | Self::Ec2Volumes
            | Self::Ec2Images
            | Self::Ec2Snapshots
            | Self::RdsSnapshots
            | Self::CodePipelinePipelines
            | Self::KinesisDataStreams
            | Self::CognitoUserPools
            | Self::ElastiCacheCaches
            | Self::Ec2AutoScalingGroups
            | Self::VpcElasticIps
            | Self::BedrockFoundationModels
            | Self::EcsClusters
            | Self::EksClusters
            | Self::Route53HostedZones
            | Self::ConfigTimeline
            | Self::VpcNatGateways
            | Self::VpcNetworkAcls
            | Self::VpcFlowLogs
            | Self::ResourceExplorerResources
            | Self::SfnMachineTab
            | Self::CwFilters
            | Self::Tags
            | Self::ApiGatewayApis => return spec_table_mut(app, self).map(|t| t.visible_mut()),
            Self::RdsInstanceDetails => {
                &mut rds_detail_mut(app).active_table_mut().visible_column_ids
            }
            Self::Ec2InstanceDetails => &mut ec2_detail_mut(app).visible_column_ids,
            _ => return None,
        })
    }
}

/// The spec table on screen for a spec table source; none on a pane tab.
fn spec_table_of(app: &App, source: Source) -> Option<&dyn crate::spec_table::AnyTable> {
    match source {
        Source::AcmCertificates => Some(crate::acm::table(app)),
        Source::Ec2LoadBalancers => crate::elb::load_balancers::table(app),
        Source::VpcSubnets => Some(crate::vpc::subnets::table(app)),
        Source::VpcSecurityGroups => Some(crate::vpc::security_groups::table(app)),
        Source::VpcRouteTables => Some(crate::vpc::route_tables::table(app)),
        Source::VpcInternetGateways => Some(crate::vpc::internet_gateways::table(app)),
        Source::VpcEndpoints => Some(crate::vpc::endpoints::table(app)),
        Source::VpcTransitGateways => Some(crate::vpc::transit_gateways::table(app)),
        Source::SsmParameters => Some(crate::ssm::table(app)),
        Source::CloudFrontDistributions => Some(crate::cloudfront::table(app)),
        Source::CodeConnectionsConnections => Some(crate::codeconnections::table(app)),
        Source::CodeArtifactRepositories => Some(crate::codeartifact::table(app)),
        Source::CodeDeployApplications => Some(crate::codedeploy::table(app)),
        Source::CodeCommitRepositories => Some(crate::codecommit::table(app)),
        Source::MskClusters => Some(crate::msk::table(app)),
        Source::EmrClusters => Some(crate::emr::table(app)),
        Source::MqBrokers => Some(crate::mq::table(app)),
        Source::AppRunnerServices => Some(crate::apprunner::table(app)),
        Source::AppSyncApis => Some(crate::appsync::table(app)),
        Source::BatchJobQueues => Some(crate::batch::table(app)),
        Source::IamPolicies => Some(crate::iam::policies::table(app)),
        Source::LambdaLayers => Some(crate::lambda::layers::table(app)),
        Source::EcsTaskDefinitions => Some(crate::ecs::task_definitions::table(app)),
        Source::GuardDutyFindings => Some(crate::guardduty::table(app)),
        Source::SecurityHubFindings => Some(crate::securityhub::table(app)),
        Source::SsmManagedNodes => Some(crate::ssm::nodes::table(app)),
        Source::CloudWatchDashboards => Some(crate::cw::dashboards::table(app)),
        Source::CloudWatchMetrics => Some(crate::cw::metrics::table(app)),
        Source::OrganizationsAccounts => Some(crate::organizations::table(app)),
        Source::HyperPodClusters => Some(crate::hyperpod::table(app)),
        Source::SageMakerEndpoints => Some(crate::sagemaker::table(app)),
        Source::SesIdentities => Some(crate::ses::table(app)),
        Source::RedshiftClusters => Some(crate::redshift::table(app)),
        Source::GlueJobs => Some(crate::glue::table(app)),
        Source::AthenaWorkgroups => Some(crate::athena::table(app)),
        Source::OpenSearchDomains => Some(crate::opensearch::table(app)),
        Source::WafWebAcls => Some(crate::waf::table(app)),
        Source::FirehoseStreams => Some(crate::firehose::table(app)),
        Source::CodeBuildProjects => Some(crate::codebuild::table(app)),
        Source::Ec2Volumes => Some(crate::ebs::table(app)),
        Source::Ec2Images => Some(crate::ami::table(app)),
        Source::Ec2Snapshots => Some(crate::snapshots::table(app)),
        Source::RdsSnapshots => Some(crate::rds::snapshots::table(app)),
        Source::SfnMachineTab => crate::stepfunctions::machine::table(app),
        Source::CwFilters => crate::cw::filters::table(app),
        Source::CodePipelinePipelines => Some(crate::codepipeline::table(app)),
        Source::KinesisDataStreams => Some(crate::kinesis::table(app)),
        Source::CognitoUserPools => Some(crate::cognito::table(app)),
        Source::ElastiCacheCaches => Some(crate::elasticache::table(app)),
        Source::Ec2AutoScalingGroups => Some(crate::autoscaling::table(app)),
        Source::VpcElasticIps => Some(crate::vpc::elastic_ips::table(app)),
        Source::BedrockFoundationModels => crate::bedrock::table(app),
        Source::EcsClusters => Some(crate::ecs::table(app)),
        Source::EksClusters => Some(crate::eks::table(app)),
        Source::Route53HostedZones => Some(crate::route53::table(app)),
        Source::ConfigTimeline => Some(crate::config_timeline::table(app)),
        Source::VpcNatGateways => Some(crate::vpc::nat_gateways::table(app)),
        Source::VpcNetworkAcls => Some(crate::vpc::network_acls::table(app)),
        Source::VpcFlowLogs => Some(&app.vpc_state.flow_logs),
        Source::ResourceExplorerResources => Some(&app.resource_explorer_state.list),
        Source::ApiGatewayApis => Some(&app.apig_state.list),
        Source::Tags => crate::ui::tags::on_screen(app),
        _ => crate::elb::target_groups::table(app),
    }
}

fn spec_table_mut(app: &mut App, source: Source) -> Option<&mut dyn crate::spec_table::AnyTable> {
    match source {
        Source::AcmCertificates => Some(crate::acm::table_mut(app)),
        Source::Ec2LoadBalancers => crate::elb::load_balancers::table_mut(app),
        Source::VpcSubnets => Some(crate::vpc::subnets::table_mut(app)),
        Source::VpcSecurityGroups => Some(crate::vpc::security_groups::table_mut(app)),
        Source::VpcRouteTables => Some(crate::vpc::route_tables::table_mut(app)),
        Source::VpcInternetGateways => Some(crate::vpc::internet_gateways::table_mut(app)),
        Source::VpcEndpoints => Some(crate::vpc::endpoints::table_mut(app)),
        Source::VpcTransitGateways => Some(crate::vpc::transit_gateways::table_mut(app)),
        Source::SsmParameters => Some(crate::ssm::table_mut(app)),
        Source::CloudFrontDistributions => Some(crate::cloudfront::table_mut(app)),
        Source::CodeConnectionsConnections => Some(crate::codeconnections::table_mut(app)),
        Source::CodeArtifactRepositories => Some(crate::codeartifact::table_mut(app)),
        Source::CodeDeployApplications => Some(crate::codedeploy::table_mut(app)),
        Source::CodeCommitRepositories => Some(crate::codecommit::table_mut(app)),
        Source::MskClusters => Some(crate::msk::table_mut(app)),
        Source::EmrClusters => Some(crate::emr::table_mut(app)),
        Source::MqBrokers => Some(crate::mq::table_mut(app)),
        Source::AppRunnerServices => Some(crate::apprunner::table_mut(app)),
        Source::AppSyncApis => Some(crate::appsync::table_mut(app)),
        Source::BatchJobQueues => Some(crate::batch::table_mut(app)),
        Source::IamPolicies => Some(crate::iam::policies::table_mut(app)),
        Source::LambdaLayers => Some(crate::lambda::layers::table_mut(app)),
        Source::EcsTaskDefinitions => Some(crate::ecs::task_definitions::table_mut(app)),
        Source::GuardDutyFindings => Some(crate::guardduty::table_mut(app)),
        Source::SecurityHubFindings => Some(crate::securityhub::table_mut(app)),
        Source::SsmManagedNodes => Some(crate::ssm::nodes::table_mut(app)),
        Source::CloudWatchDashboards => Some(crate::cw::dashboards::table_mut(app)),
        Source::CloudWatchMetrics => Some(crate::cw::metrics::table_mut(app)),
        Source::OrganizationsAccounts => Some(crate::organizations::table_mut(app)),
        Source::HyperPodClusters => Some(crate::hyperpod::table_mut(app)),
        Source::SageMakerEndpoints => Some(crate::sagemaker::table_mut(app)),
        Source::SesIdentities => Some(crate::ses::table_mut(app)),
        Source::RedshiftClusters => Some(crate::redshift::table_mut(app)),
        Source::GlueJobs => Some(crate::glue::table_mut(app)),
        Source::AthenaWorkgroups => Some(crate::athena::table_mut(app)),
        Source::OpenSearchDomains => Some(crate::opensearch::table_mut(app)),
        Source::WafWebAcls => Some(crate::waf::table_mut(app)),
        Source::FirehoseStreams => Some(crate::firehose::table_mut(app)),
        Source::CodeBuildProjects => Some(crate::codebuild::table_mut(app)),
        Source::Ec2Volumes => Some(crate::ebs::table_mut(app)),
        Source::Ec2Images => Some(crate::ami::table_mut(app)),
        Source::Ec2Snapshots => Some(crate::snapshots::table_mut(app)),
        Source::RdsSnapshots => Some(crate::rds::snapshots::table_mut(app)),
        Source::SfnMachineTab => crate::stepfunctions::machine::table_mut(app),
        Source::CwFilters => crate::cw::filters::table_mut(app),
        Source::CodePipelinePipelines => Some(crate::codepipeline::table_mut(app)),
        Source::KinesisDataStreams => Some(crate::kinesis::table_mut(app)),
        Source::CognitoUserPools => Some(crate::cognito::table_mut(app)),
        Source::ElastiCacheCaches => Some(crate::elasticache::table_mut(app)),
        Source::Ec2AutoScalingGroups => Some(crate::autoscaling::table_mut(app)),
        Source::VpcElasticIps => Some(crate::vpc::elastic_ips::table_mut(app)),
        Source::BedrockFoundationModels => crate::bedrock::table_mut(app),
        Source::EcsClusters => Some(crate::ecs::table_mut(app)),
        Source::EksClusters => Some(crate::eks::table_mut(app)),
        Source::Route53HostedZones => Some(crate::route53::table_mut(app)),
        Source::ConfigTimeline => Some(crate::config_timeline::table_mut(app)),
        Source::VpcNatGateways => Some(crate::vpc::nat_gateways::table_mut(app)),
        Source::VpcNetworkAcls => Some(crate::vpc::network_acls::table_mut(app)),
        Source::VpcFlowLogs => Some(&mut app.vpc_state.flow_logs),
        Source::ResourceExplorerResources => Some(&mut app.resource_explorer_state.list),
        Source::ApiGatewayApis => Some(&mut app.apig_state.list),
        Source::Tags => crate::ui::tags::on_screen_mut(app),
        _ => crate::elb::target_groups::table_mut(app),
    }
}

fn rds_detail(app: &App) -> &crate::rds::detail::View {
    app.rds_state.detail.view().expect("rds detail source")
}

fn rds_detail_mut(app: &mut App) -> &mut crate::rds::detail::View {
    app.rds_state.detail.view_mut().expect("rds detail source")
}

/// The current EC2 detail table; Alarms on a pane-only tab, so preferences
/// that carry no columns still read a page size.
fn ec2_detail(app: &App) -> &crate::ec2::detail::Table {
    let slot = crate::ec2::detail::slot(&app.ec2_state).unwrap_or(crate::ec2::detail::Slot::Alarms);
    app.ec2_state.detail.table(slot)
}

fn ec2_detail_mut(app: &mut App) -> &mut crate::ec2::detail::Table {
    let slot = crate::ec2::detail::slot(&app.ec2_state).unwrap_or(crate::ec2::detail::Slot::Alarms);
    app.ec2_state.detail.table_mut(slot)
}

fn secret_detail(app: &App) -> &crate::secretsmanager::detail::View {
    app.secretsmanager_state
        .detail
        .view()
        .expect("secret detail source")
}

fn secret_detail_mut(app: &mut App) -> &mut crate::secretsmanager::detail::View {
    app.secretsmanager_state
        .detail
        .view_mut()
        .expect("secret detail source")
}

pub(crate) fn active(app: &App) -> Option<Preferences> {
    Some(model_for(app, app.current_service))
}

/// Explicit service routing also supports legacy service entry points used by callers/tests.
pub(crate) fn model_for(app: &App, service: Service) -> Preferences {
    let prefs = Source::for_service(app, service)
        .map(|source| source.model(app))
        .unwrap_or_else(|| Panel::for_service(app, service).model(app));
    crate::sort::tables::extend(app, service, prefs)
}

pub(crate) fn activate_active(app: &mut App) -> bool {
    let service = app.current_service;
    activate_for(app, service)
}

pub(crate) fn activate_for(app: &mut App, service: Service) -> bool {
    if let Some(PreferenceAction::SetSort { value }) =
        model_for(app, service).action(app.column_selector_index)
    {
        crate::sort::tables::choose(app, service, value);
        return true;
    }
    let Some(source) = Source::for_service(app, service) else {
        Panel::for_service(app, service).activate(app);
        return true;
    };
    let model = source.model(app);
    let previous_rds_options = RdsColumn::inventory_options(&app.rds_state.visible_column_ids);
    match model.action(app.column_selector_index) {
        Some(PreferenceAction::SetPageSize(size)) => source.set_page_size(app, size),
        Some(PreferenceAction::SetColumnVisibility { id, visible }) => {
            if matches!(source, Source::DdbItems) {
                let hidden = &mut app.dynamodb_state.item_hidden_columns;
                // The renderer falls back to all visible if a changed result set
                // contains only hidden attributes. Normalize those effective rows
                // before applying this action, but retain unrelated preferences.
                hidden.retain(|name| !model.columns().any(|c| c.visible && c.id.as_ref() == name));
                hidden.retain(|name| name != id.as_ref());
                if !visible {
                    hidden.push(id.into_owned());
                }
            } else if matches!(source, Source::Ec2Tags) {
                app.ec2_state
                    .tag_visible_column_ids
                    .retain(|column| column != id.as_ref());
                if visible {
                    app.ec2_state.tag_visible_column_ids.push(id.into_owned());
                }
            } else if let (Some(columns), Cow::Borrowed(id)) = (source.visible_columns(app), id) {
                columns.retain(|column| *column != id);
                if visible {
                    columns.push(id);
                }
                if visible
                    && matches!(source, Source::RdsInstances)
                    && RdsColumn::inventory_options(&app.rds_state.visible_column_ids)
                        != previous_rds_options
                {
                    crate::rds::inventory::request(app);
                }
            }
        }
        _ => {}
    }
    true
}

pub(crate) fn move_section_active(app: &mut App, forward: bool) -> bool {
    let service = app.current_service;
    move_section_for(app, service, forward)
}

pub(crate) fn move_section_for(app: &mut App, service: Service, forward: bool) -> bool {
    app.column_selector_index =
        model_for(app, service).move_section(app.column_selector_index, forward);
    true
}

#[cfg(test)]
mod tests;
