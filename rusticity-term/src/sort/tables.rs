//! Every table that offers the sort chooser, and where each keeps its
//! order. Preferences reads `extend` to draw "Sort by" and calls `choose`
//! when Space is pressed on one of its rows.
//!
//! Every table has a fixed default order, and Sort by always marks the
//! column in effect. Some tables keep a `SortOrder` that starts at the
//! default; the others keep a `Choice` that is empty until a column is
//! chosen. S3 buckets (a prefix tree), CloudTrail events (time-ordered pages)
//! and the CloudFormation nested view keep their own structure and are not
//! offered.
use super::{Choice, SortOrder};
use crate::app::{App, Service};
use crate::common::ColumnId;
use crate::preferences::Preferences;

/// The visible columns of a table, in column order, with their labels.
fn columns(
    all: &[ColumnId],
    visible: &[ColumnId],
    label: impl Fn(ColumnId) -> Option<&'static str>,
) -> Vec<(ColumnId, &'static str)> {
    all.iter()
        .filter(|id| visible.contains(id))
        .filter_map(|id| label(id).map(|l| (*id, l)))
        .collect()
}

/// One sortable table on screen.
struct Described {
    columns: Vec<(ColumnId, &'static str)>,
    visible: Vec<ColumnId>,
    /// The order in effect.
    order: SortOrder,
    default: SortOrder,
}

impl Described {
    /// A table that keeps a `SortOrder`.
    fn order(
        columns: Vec<(ColumnId, &'static str)>,
        visible: &[ColumnId],
        order: SortOrder,
        default: SortOrder,
    ) -> Self {
        Self {
            columns,
            visible: visible.to_vec(),
            order: order.effective(default, visible),
            default,
        }
    }

    /// A table that keeps a `Choice`.
    fn choice(
        columns: Vec<(ColumnId, &'static str)>,
        visible: &[ColumnId],
        choice: Choice,
        default: SortOrder,
    ) -> Self {
        Self {
            columns,
            visible: visible.to_vec(),
            order: choice.order(default, visible),
            default,
        }
    }
}

fn spec_dyn(t: &dyn crate::spec_table::AnyTable) -> Described {
    let (all, visible) = t.columns();
    Described::choice(
        columns(&all, &visible, Some),
        &visible,
        t.sort(),
        t.default_sort(),
    )
}

/// The Tags tab of an entered SNS topic is on screen.
fn sns_tags(app: &App) -> bool {
    let page = &app.sns_state.subscriptions;
    page.topic.is_some() && page.tab == crate::sns::subscriptions::Tab::Tags
}

/// The sortable table on screen for `service`, if any.
fn describe(app: &App, service: Service) -> Option<Described> {
    use crate::eventbridge::{BusTab, Level, Tab};
    if let Some(table) = crate::ui::tags::on_screen(app) {
        return Some(spec_dyn(table));
    }
    Some(match service {
        Service::RdsInstances if crate::rds::detail::active(app) => {
            let view = app.rds_state.detail.view()?;
            view.slot()?;
            let table = view.active_table();
            let all: Vec<ColumnId> = view.active_columns().iter().map(|(id, _)| *id).collect();
            Described::choice(
                columns(&all, &table.visible_column_ids, Some),
                &table.visible_column_ids,
                table.sort,
                table.default_sort(),
            )
        }
        Service::RdsInstances => {
            let s = &app.rds_state;
            use crate::rds::instance::Column;
            Described::order(
                columns(&s.column_ids, &s.visible_column_ids, |id| {
                    Column::from_id(id).map(|c| c.default_name())
                }),
                &s.visible_column_ids,
                s.sort,
                crate::ui::rds::default_sort(),
            )
        }
        Service::VpcVpcs if app.vpc_state.current_vpc.is_some() => {
            if app.vpc_state.detail_tab == crate::ui::vpc::DetailTab::FlowLogs {
                return Some(spec_dyn(&app.vpc_state.flow_logs));
            }
            if app.vpc_state.detail_tab != crate::ui::vpc::DetailTab::Tags {
                return None;
            }
            // Tags always have an order (Key, ascending), so Sort by marks
            // it instead of offering a "Default order" row.
            let visible: Vec<ColumnId> = vec!["Key", "Value"];
            Described::order(
                vec![("Key", "Key"), ("Value", "Value")],
                &visible,
                app.vpc_state.tags_sort,
                crate::ui::vpc::tags_default_sort(),
            )
        }
        Service::VpcVpcs => {
            let s = &app.vpc_state;
            use crate::vpc::columns::Column;
            Described::order(
                columns(&s.column_ids, &s.visible_column_ids, |id| {
                    Column::from_id(id).map(|c| c.default_name())
                }),
                &s.visible_column_ids,
                s.sort,
                crate::ui::vpc::default_sort(),
            )
        }
        Service::SecretsManagerSecrets if !crate::secretsmanager::detail::active(app) => {
            let s = &app.secretsmanager_state;
            use crate::secretsmanager::columns::Column;
            Described::order(
                columns(&s.column_ids, &s.visible_column_ids, |id| {
                    Column::from_id(id).map(|c| c.default_name())
                }),
                &s.visible_column_ids,
                s.sort,
                crate::ui::secretsmanager::default_sort(),
            )
        }
        Service::AcmCertificates => spec_dyn(crate::acm::table(app)),
        Service::Ec2Instances if crate::ec2::detail::active(app) => {
            let slot = crate::ec2::detail::slot(&app.ec2_state)?;
            let table = app.ec2_state.detail.table(slot);
            let all: Vec<ColumnId> = slot.columns().iter().map(|(id, _)| *id).collect();
            Described::choice(
                columns(&all, &table.visible_column_ids, Some),
                &table.visible_column_ids,
                table.sort,
                table.default_sort(),
            )
        }
        Service::Ec2Instances if app.ec2_state.current_instance.is_none() => Described::order(
            columns(&app.ec2_column_ids, &app.ec2_visible_column_ids, |id| {
                crate::ec2::Column::from_id(id).map(|c| c.default_name())
            }),
            &app.ec2_visible_column_ids,
            app.ec2_state.sort,
            crate::ui::ec2::default_sort(),
        ),
        Service::EcrRepositories if app.ecr_state.current_repository.is_none() => {
            Described::choice(
                columns(
                    &app.ecr_repo_column_ids,
                    &app.ecr_repo_visible_column_ids,
                    |id| crate::ecr::repo::Column::from_id(id).map(|c| c.default_name()),
                ),
                &app.ecr_repo_visible_column_ids,
                app.ecr_state.sort,
                crate::ui::ecr::default_sort(),
            )
        }
        Service::EfsFileSystems if app.efs_state.current_file_system.is_none() => {
            Described::choice(
                columns(&app.efs_column_ids, &app.efs_visible_column_ids, |id| {
                    crate::efs::fs::Column::from_id(id).map(|c| c.default_name())
                }),
                &app.efs_visible_column_ids,
                app.efs_state.sort,
                crate::ui::efs::default_sort(),
            )
        }
        Service::FsxFileSystems if app.fsx_state.current_file_system.is_none() => {
            Described::choice(
                columns(&app.fsx_column_ids, &app.fsx_visible_column_ids, |id| {
                    crate::fsx::fs::Column::from_id(id).map(|c| c.default_name())
                }),
                &app.fsx_visible_column_ids,
                app.fsx_state.sort,
                crate::ui::fsx::default_sort(),
            )
        }
        Service::CloudWatchLogGroups if crate::cw::filters::table(app).is_some() => {
            spec_dyn(crate::cw::filters::table(app)?)
        }
        Service::CloudWatchLogGroups if app.view_mode == crate::app::ViewMode::List => {
            Described::choice(
                columns(
                    &app.cw_log_group_column_ids,
                    &app.cw_log_group_visible_column_ids,
                    |id| crate::cw::logs::LogGroupColumn::from_id(id).map(|c| c.default_name()),
                ),
                &app.cw_log_group_visible_column_ids,
                app.log_groups_state.sort,
                crate::ui::cw::logs::default_sort(),
            )
        }
        Service::ApiGatewayApis if app.apig_state.current_api.is_none() => {
            spec_dyn(&app.apig_state.list)
        }
        Service::CloudFormationStacks
            if app.cfn_state.current_stack.is_none() && !app.cfn_state.view_nested =>
        {
            Described::choice(
                columns(&app.cfn_column_ids, &app.cfn_visible_column_ids, |id| {
                    crate::cfn::Column::from_id(id).map(|c| c.default_name())
                }),
                &app.cfn_visible_column_ids,
                app.cfn_state.sort,
                crate::ui::cfn::default_sort(),
            )
        }
        Service::IamUsers if app.iam_state.current_user.is_none() => Described::choice(
            columns(
                &app.iam_user_column_ids,
                &app.iam_user_visible_column_ids,
                |id| crate::iam::UserColumn::from_id(id).map(|c| c.default_name()),
            ),
            &app.iam_user_visible_column_ids,
            app.iam_state.users_sort,
            crate::ui::iam::users_default_sort(),
        ),
        Service::IamRoles if app.iam_state.current_role.is_none() => Described::choice(
            columns(
                &app.iam_role_column_ids,
                &app.iam_role_visible_column_ids,
                |id| crate::iam::RoleColumn::from_id(id).map(|c| c.default_name()),
            ),
            &app.iam_role_visible_column_ids,
            app.iam_state.roles_sort,
            crate::ui::iam::roles_default_sort(),
        ),
        Service::IamUserGroups if app.iam_state.current_group.is_none() => Described::choice(
            columns(
                &app.iam_group_column_ids,
                &app.iam_group_visible_column_ids,
                |id| crate::iam::GroupColumn::from_name(id).map(|_| id),
            ),
            &app.iam_group_visible_column_ids,
            app.iam_state.groups_sort,
            crate::ui::iam::groups_default_sort(),
        ),
        Service::IamUserGroups if app.iam_state.group_tab == crate::ui::iam::GroupTab::Users => {
            let all = crate::ui::iam::GROUP_USER_COLUMNS;
            Described::choice(
                columns(all, all, Some),
                all,
                app.iam_state.group_users_sort,
                crate::ui::iam::group_users_default_sort(),
            )
        }
        Service::IamUsers | Service::IamRoles | Service::IamUserGroups
            if crate::ui::iam::shows_policies(app) =>
        {
            Described::choice(
                columns(
                    &app.iam_policy_column_ids,
                    &app.iam_policy_visible_column_ids,
                    |id| crate::iam::PolicyColumn::from_name(id).map(|_| id),
                ),
                &app.iam_policy_visible_column_ids,
                app.iam_state.policies_sort,
                crate::ui::iam::policies_default_sort(),
            )
        }
        Service::IamUsers if crate::ui::iam::shows_memberships(app) => {
            let all = crate::ui::iam::MEMBERSHIP_COLUMNS;
            Described::choice(
                columns(all, all, Some),
                all,
                app.iam_state.memberships_sort,
                crate::ui::iam::memberships_default_sort(),
            )
        }
        Service::IamUsers if crate::ui::iam::shows_credentials(app) => {
            let all = crate::ui::iam::CREDENTIAL_COLUMNS;
            Described::choice(
                columns(all, all, Some),
                all,
                app.iam_state.credentials_sort,
                crate::ui::iam::credentials_default_sort(),
            )
        }
        Service::IamUsers | Service::IamRoles | Service::IamUserGroups
            if crate::ui::iam::shows_last_accessed(app) =>
        {
            let all = crate::ui::iam::LAST_ACCESSED_COLUMNS;
            Described::choice(
                columns(all, all, Some),
                all,
                app.iam_state.last_accessed_sort,
                crate::ui::iam::last_accessed_default_sort(),
            )
        }
        Service::IamUsers if app.iam_state.user_tab == crate::ui::iam::UserTab::Tags => {
            let all = &crate::tags::COLUMN_NAMES;
            Described::order(
                columns(all, all, Some),
                all,
                app.iam_state.user_tags_sort,
                crate::tags::default_sort(),
            )
        }
        Service::IamRoles if app.iam_state.role_tab == crate::ui::iam::RoleTab::Tags => {
            let all = &crate::tags::COLUMN_NAMES;
            Described::order(
                columns(all, all, Some),
                all,
                app.iam_state.role_tags_sort,
                crate::tags::default_sort(),
            )
        }
        Service::CloudWatchAlarms if app.alarms_state.current_alarm.is_none() => Described::choice(
            columns(
                &app.cw_alarm_column_ids,
                &app.cw_alarm_visible_column_ids,
                |id| crate::cw::alarms::AlarmColumn::from_id(id).map(|c| c.default_name()),
            ),
            &app.cw_alarm_visible_column_ids,
            app.alarms_state.sort,
            crate::ui::cw::alarms::default_sort(),
        ),
        Service::SqsQueues if app.sqs_state.current_queue.is_none() => Described::choice(
            columns(&app.sqs_column_ids, &app.sqs_visible_column_ids, |id| {
                crate::sqs::queue::Column::from_id(id).map(|c| c.default_name())
            }),
            &app.sqs_visible_column_ids,
            app.sqs_state.sort,
            crate::ui::sqs::default_sort(),
        ),
        Service::LambdaFunctions if app.lambda_state.current_function.is_none() => {
            let s = &app.lambda_state;
            Described::choice(
                columns(
                    &s.function_column_ids,
                    &s.function_visible_column_ids,
                    |id| crate::lambda::FunctionColumn::from_id(id).map(|c| c.default_name()),
                ),
                &s.function_visible_column_ids,
                s.sort,
                crate::ui::lambda::default_sort(),
            )
        }
        Service::LambdaApplications
            if app.lambda_application_state.current_application.is_none() =>
        {
            Described::choice(
                columns(
                    &app.lambda_application_column_ids,
                    &app.lambda_application_visible_column_ids,
                    |id| crate::lambda::ApplicationColumn::from_id(id).map(|c| c.default_name()),
                ),
                &app.lambda_application_visible_column_ids,
                app.lambda_application_state.sort,
                crate::ui::lambda::applications_default_sort(),
            )
        }
        Service::DynamoDbTables if app.dynamodb_state.current_table.is_none() => Described::choice(
            columns(
                &app.dynamodb_column_ids,
                &app.dynamodb_visible_column_ids,
                |id| crate::dynamodb::table::Column::from_id(id).map(|c| c.default_name()),
            ),
            &app.dynamodb_visible_column_ids,
            app.dynamodb_state.sort,
            crate::ui::dynamodb::default_sort(),
        ),
        Service::KmsKeys if !crate::kms::detail::active(app) => {
            let s = &app.kms_state;
            Described::choice(
                columns(
                    &crate::kms::key::Column::ids(),
                    s.visible_column_ids(),
                    |id| crate::kms::key::Column::from_id(id).map(|c| c.default_name()),
                ),
                s.visible_column_ids(),
                s.sort,
                crate::ui::kms::default_sort(),
            )
        }
        Service::SnsTopics if app.sns_state.subscriptions.topic.is_none() => {
            let s = &app.sns_state;
            Described::choice(
                columns(&s.column_ids, &s.visible_column_ids, |id| {
                    crate::sns::columns::Column::from_id(id).map(|c| c.default_name())
                }),
                &s.visible_column_ids,
                s.sort,
                crate::ui::sns::default_sort(),
            )
        }
        Service::SnsTopics if sns_tags(app) => {
            let all = &crate::tags::COLUMN_NAMES;
            Described::order(
                columns(all, all, Some),
                all,
                app.sns_state.tags_sort,
                crate::tags::default_sort(),
            )
        }
        Service::StepFunctionsStateMachines
            if app.stepfunctions_state.executions.machine.is_none() =>
        {
            let s = &app.stepfunctions_state;
            Described::choice(
                columns(&s.column_ids, &s.visible_column_ids, |id| {
                    crate::stepfunctions::columns::Column::from_id(id).map(|c| c.default_name())
                }),
                &s.visible_column_ids,
                s.sort,
                crate::ui::stepfunctions::default_sort(),
            )
        }
        // The States table of an entered machine.
        Service::StepFunctionsStateMachines => spec_dyn(crate::stepfunctions::machine::table(app)?),
        Service::Ec2LoadBalancers => spec_dyn(crate::elb::load_balancers::table(app)?),
        Service::Ec2TargetGroups => spec_dyn(crate::elb::target_groups::table(app)?),
        Service::VpcSubnets => spec_dyn(crate::vpc::subnets::table(app)),
        Service::VpcSecurityGroups => spec_dyn(crate::vpc::security_groups::table(app)),
        Service::VpcRouteTables => spec_dyn(crate::vpc::route_tables::table(app)),
        Service::VpcInternetGateways => spec_dyn(crate::vpc::internet_gateways::table(app)),
        Service::VpcEndpoints => spec_dyn(crate::vpc::endpoints::table(app)),
        Service::VpcTransitGateways => spec_dyn(crate::vpc::transit_gateways::table(app)),
        Service::SsmParameters => spec_dyn(crate::ssm::table(app)),
        Service::CloudFrontDistributions => spec_dyn(crate::cloudfront::table(app)),
        Service::CodeConnectionsConnections => spec_dyn(crate::codeconnections::table(app)),
        Service::CodeArtifactRepositories => spec_dyn(crate::codeartifact::table(app)),
        Service::CodeDeployApplications => spec_dyn(crate::codedeploy::table(app)),
        Service::CodeCommitRepositories => spec_dyn(crate::codecommit::table(app)),
        Service::MskClusters => spec_dyn(crate::msk::table(app)),
        Service::EmrClusters => spec_dyn(crate::emr::table(app)),
        Service::MqBrokers => spec_dyn(crate::mq::table(app)),
        Service::AppRunnerServices => spec_dyn(crate::apprunner::table(app)),
        Service::AppSyncApis => spec_dyn(crate::appsync::table(app)),
        Service::BatchJobQueues => spec_dyn(crate::batch::table(app)),
        Service::IamPolicies => spec_dyn(crate::iam::policies::table(app)),
        Service::LambdaLayers => spec_dyn(crate::lambda::layers::table(app)),
        Service::EcsTaskDefinitions => spec_dyn(crate::ecs::task_definitions::table(app)),
        Service::GuardDutyFindings => spec_dyn(crate::guardduty::table(app)),
        Service::SecurityHubFindings => spec_dyn(crate::securityhub::table(app)),
        Service::SsmManagedNodes => spec_dyn(crate::ssm::nodes::table(app)),
        Service::CloudWatchDashboards => spec_dyn(crate::cw::dashboards::table(app)),
        Service::CloudWatchMetrics => spec_dyn(crate::cw::metrics::table(app)),
        Service::OrganizationsAccounts => spec_dyn(crate::organizations::table(app)),
        Service::HyperPodClusters => spec_dyn(crate::hyperpod::table(app)),
        Service::SageMakerEndpoints => spec_dyn(crate::sagemaker::table(app)),
        Service::SesIdentities => spec_dyn(crate::ses::table(app)),
        Service::RedshiftClusters => spec_dyn(crate::redshift::table(app)),
        Service::GlueJobs => spec_dyn(crate::glue::table(app)),
        Service::AthenaWorkgroups => spec_dyn(crate::athena::table(app)),
        Service::OpenSearchDomains => spec_dyn(crate::opensearch::table(app)),
        Service::WafWebAcls => spec_dyn(crate::waf::table(app)),
        Service::FirehoseStreams => spec_dyn(crate::firehose::table(app)),
        Service::CodeBuildProjects => spec_dyn(crate::codebuild::table(app)),
        Service::Ec2Volumes => spec_dyn(crate::ebs::table(app)),
        Service::Ec2Images => spec_dyn(crate::ami::table(app)),
        Service::Ec2Snapshots => spec_dyn(crate::snapshots::table(app)),
        Service::RdsSnapshots => spec_dyn(crate::rds::snapshots::table(app)),
        Service::CodePipelinePipelines => spec_dyn(crate::codepipeline::table(app)),
        Service::KinesisDataStreams => spec_dyn(crate::kinesis::table(app)),
        Service::CognitoUserPools => spec_dyn(crate::cognito::table(app)),
        Service::ElastiCacheCaches => spec_dyn(crate::elasticache::table(app)),
        Service::Ec2AutoScalingGroups => spec_dyn(crate::autoscaling::table(app)),
        Service::VpcElasticIps => spec_dyn(crate::vpc::elastic_ips::table(app)),
        Service::BedrockFoundationModels => spec_dyn(crate::bedrock::table(app)?),
        Service::EcsClusters => spec_dyn(crate::ecs::table(app)),
        Service::EksClusters => spec_dyn(crate::eks::table(app)),
        Service::Route53HostedZones => spec_dyn(crate::route53::table(app)),
        Service::ConfigTimeline => spec_dyn(crate::config_timeline::table(app)),
        Service::VpcNatGateways => spec_dyn(crate::vpc::nat_gateways::table(app)),
        Service::VpcNetworkAcls => spec_dyn(crate::vpc::network_acls::table(app)),
        Service::ResourceExplorerResources => spec_dyn(&app.resource_explorer_state.list),
        Service::EventBridgeEventBuses => {
            let state = &app.eventbridge_state;
            match (crate::eventbridge::level(app), &state.bus) {
                (Level::Buses, _) => spec_dyn(&state.buses),
                (Level::Rules, Some(bus)) => spec_dyn(&bus.rules),
                (Level::Bus(BusTab::Archives), Some(bus)) => spec_dyn(&bus.archives),
                (Level::Bus(BusTab::Replays), Some(bus)) => spec_dyn(&bus.replays),
                (Level::Rule(Tab::Targets), Some(bus)) => spec_dyn(&bus.rule.as_ref()?.targets),
                (Level::Rule(Tab::Tags), Some(bus)) => spec_dyn(&bus.rule.as_ref()?.tags),
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// Add "Sort by" to an enabled table's preferences.
pub(crate) fn extend(app: &App, service: Service, prefs: Preferences) -> Preferences {
    if !prefs.is_enabled() {
        return prefs;
    }
    let Some(table) = describe(app, service) else {
        return prefs;
    };
    if table.columns.is_empty() {
        return prefs;
    }
    super::with_sort(prefs, &table.columns, table.order)
}

/// Space on a "Sort by" row of the table on screen; shows the first row of
/// the new order. Returns false when `service` has no sortable table here.
pub(crate) fn choose(app: &mut App, service: Service, value: &'static str) -> bool {
    let Some(table) = describe(app, service) else {
        return false;
    };
    let visible = table.visible;
    let toggle_order = |order: &mut SortOrder, default: SortOrder| {
        order.toggle(value, default, &visible);
    };
    let toggle_choice = |choice: &mut Choice| choice.toggle(value, table.default, &visible);
    use crate::eventbridge::{BusTab, Level, Tab};
    if let Some(table) = crate::ui::tags::on_screen_mut(app) {
        table.toggle_sort(value);
        table.reset();
        return true;
    }
    let level = crate::eventbridge::level(app);
    match service {
        Service::RdsInstances if crate::rds::detail::active(app) => {
            let t = app.rds_state.detail.view_mut().unwrap().active_table_mut();
            toggle_choice(&mut t.sort);
            t.rows.reset();
        }
        Service::RdsInstances => {
            toggle_order(&mut app.rds_state.sort, crate::ui::rds::default_sort());
            app.rds_state.instances.reset();
        }
        Service::VpcVpcs if app.vpc_state.current_vpc.is_some() => {
            if app.vpc_state.detail_tab == crate::ui::vpc::DetailTab::FlowLogs {
                let table = &mut app.vpc_state.flow_logs;
                table.toggle_sort(value);
                table.rows.reset();
                return true;
            }
            if app.vpc_state.detail_tab != crate::ui::vpc::DetailTab::Tags {
                return false;
            }
            toggle_order(
                &mut app.vpc_state.tags_sort,
                crate::ui::vpc::tags_default_sort(),
            );
            app.vpc_state.tags.reset();
        }
        Service::VpcVpcs => {
            toggle_order(&mut app.vpc_state.sort, crate::ui::vpc::default_sort());
            app.vpc_state.vpcs.reset();
        }
        Service::SecretsManagerSecrets => {
            toggle_order(
                &mut app.secretsmanager_state.sort,
                crate::ui::secretsmanager::default_sort(),
            );
            app.secretsmanager_state.secrets.reset();
        }
        Service::Ec2Instances if crate::ec2::detail::active(app) => {
            let slot = crate::ec2::detail::slot(&app.ec2_state).unwrap();
            let t = app.ec2_state.detail.table_mut(slot);
            toggle_choice(&mut t.sort);
            t.rows.reset();
        }
        Service::Ec2Instances => {
            toggle_order(&mut app.ec2_state.sort, crate::ui::ec2::default_sort());
            app.ec2_state.table.reset();
        }
        Service::EcrRepositories => {
            toggle_choice(&mut app.ecr_state.sort);
            app.ecr_state.repositories.reset();
        }
        Service::EfsFileSystems => {
            toggle_choice(&mut app.efs_state.sort);
            app.efs_state.file_systems.reset();
        }
        Service::FsxFileSystems => {
            toggle_choice(&mut app.fsx_state.sort);
            app.fsx_state.file_systems.reset();
        }
        Service::CloudWatchLogGroups if crate::cw::filters::table(app).is_some() => {
            let Some(table) = crate::cw::filters::table_mut(app) else {
                return false;
            };
            table.toggle_sort(value);
            table.reset();
        }
        Service::CloudWatchLogGroups => {
            toggle_choice(&mut app.log_groups_state.sort);
            app.log_groups_state.log_groups.reset();
        }
        Service::CloudFormationStacks => {
            toggle_choice(&mut app.cfn_state.sort);
            app.cfn_state.table.reset();
        }
        Service::IamUserGroups if app.iam_state.current_group.is_none() => {
            toggle_choice(&mut app.iam_state.groups_sort);
            app.iam_state.groups.reset();
        }
        Service::IamUserGroups if app.iam_state.group_tab == crate::ui::iam::GroupTab::Users => {
            toggle_choice(&mut app.iam_state.group_users_sort);
            app.iam_state.group_users.reset();
        }
        Service::IamUsers | Service::IamRoles | Service::IamUserGroups
            if crate::ui::iam::shows_policies(app) =>
        {
            toggle_choice(&mut app.iam_state.policies_sort);
            app.iam_state.policies.reset();
        }
        Service::IamUsers if crate::ui::iam::shows_memberships(app) => {
            toggle_choice(&mut app.iam_state.memberships_sort);
            app.iam_state.user_group_memberships.reset();
        }
        Service::IamUsers if crate::ui::iam::shows_credentials(app) => {
            toggle_choice(&mut app.iam_state.credentials_sort);
            app.iam_state.user_credentials.reset();
        }
        Service::IamUsers | Service::IamRoles | Service::IamUserGroups
            if crate::ui::iam::shows_last_accessed(app) =>
        {
            toggle_choice(&mut app.iam_state.last_accessed_sort);
            app.iam_state.last_accessed_services.reset();
        }
        Service::IamUsers
            if app.iam_state.current_user.is_some()
                && app.iam_state.user_tab == crate::ui::iam::UserTab::Tags =>
        {
            toggle_order(
                &mut app.iam_state.user_tags_sort,
                crate::tags::default_sort(),
            );
            app.iam_state.user_tags.reset();
        }
        Service::IamRoles
            if app.iam_state.current_role.is_some()
                && app.iam_state.role_tab == crate::ui::iam::RoleTab::Tags =>
        {
            toggle_order(
                &mut app.iam_state.role_tags_sort,
                crate::tags::default_sort(),
            );
            app.iam_state.tags.reset();
        }
        Service::CloudWatchAlarms => {
            toggle_choice(&mut app.alarms_state.sort);
            app.alarms_state.table.reset();
        }
        Service::IamUsers => {
            toggle_choice(&mut app.iam_state.users_sort);
            app.iam_state.users.reset();
        }
        Service::IamRoles => {
            toggle_choice(&mut app.iam_state.roles_sort);
            app.iam_state.roles.reset();
        }
        Service::SqsQueues => {
            toggle_choice(&mut app.sqs_state.sort);
            app.sqs_state.queues.reset();
        }
        Service::LambdaFunctions => {
            toggle_choice(&mut app.lambda_state.sort);
            app.lambda_state.table.reset();
        }
        Service::LambdaApplications => {
            toggle_choice(&mut app.lambda_application_state.sort);
            app.lambda_application_state.table.reset();
        }
        Service::DynamoDbTables => {
            toggle_choice(&mut app.dynamodb_state.sort);
            app.dynamodb_state.tables.reset();
        }
        Service::KmsKeys => {
            toggle_choice(&mut app.kms_state.sort);
            app.kms_state.keys.reset();
        }
        Service::SnsTopics if sns_tags(app) => {
            toggle_order(&mut app.sns_state.tags_sort, crate::tags::default_sort());
            app.sns_state.subscriptions.tags.reset();
        }
        Service::SnsTopics => {
            toggle_choice(&mut app.sns_state.sort);
            app.sns_state.topics.reset();
        }
        Service::StepFunctionsStateMachines
            if app.stepfunctions_state.executions.machine.is_some() =>
        {
            let Some(table) = crate::stepfunctions::machine::table_mut(app) else {
                return false;
            };
            table.toggle_sort(value);
            table.reset();
        }
        Service::StepFunctionsStateMachines => {
            toggle_choice(&mut app.stepfunctions_state.sort);
            app.stepfunctions_state.machines.reset();
        }
        Service::AcmCertificates
        | Service::ApiGatewayApis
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
        | Service::VpcNatGateways
        | Service::VpcNetworkAcls
        | Service::ResourceExplorerResources => {
            let table: Option<&mut dyn crate::spec_table::AnyTable> = match service {
                Service::AcmCertificates => Some(crate::acm::table_mut(app)),
                Service::ApiGatewayApis => Some(&mut app.apig_state.list),
                Service::Ec2LoadBalancers => crate::elb::load_balancers::table_mut(app),
                Service::Ec2TargetGroups => crate::elb::target_groups::table_mut(app),
                Service::VpcSubnets => Some(crate::vpc::subnets::table_mut(app)),
                Service::VpcRouteTables => Some(crate::vpc::route_tables::table_mut(app)),
                Service::VpcInternetGateways => Some(crate::vpc::internet_gateways::table_mut(app)),
                Service::VpcEndpoints => Some(crate::vpc::endpoints::table_mut(app)),
                Service::VpcTransitGateways => Some(crate::vpc::transit_gateways::table_mut(app)),
                Service::SsmParameters => Some(crate::ssm::table_mut(app)),
                Service::CloudFrontDistributions => Some(crate::cloudfront::table_mut(app)),
                Service::CodeConnectionsConnections => Some(crate::codeconnections::table_mut(app)),
                Service::CodeArtifactRepositories => Some(crate::codeartifact::table_mut(app)),
                Service::CodeDeployApplications => Some(crate::codedeploy::table_mut(app)),
                Service::CodeCommitRepositories => Some(crate::codecommit::table_mut(app)),
                Service::MskClusters => Some(crate::msk::table_mut(app)),
                Service::EmrClusters => Some(crate::emr::table_mut(app)),
                Service::MqBrokers => Some(crate::mq::table_mut(app)),
                Service::AppRunnerServices => Some(crate::apprunner::table_mut(app)),
                Service::AppSyncApis => Some(crate::appsync::table_mut(app)),
                Service::BatchJobQueues => Some(crate::batch::table_mut(app)),
                Service::IamPolicies => Some(crate::iam::policies::table_mut(app)),
                Service::LambdaLayers => Some(crate::lambda::layers::table_mut(app)),
                Service::EcsTaskDefinitions => Some(crate::ecs::task_definitions::table_mut(app)),
                Service::GuardDutyFindings => Some(crate::guardduty::table_mut(app)),
                Service::SecurityHubFindings => Some(crate::securityhub::table_mut(app)),
                Service::SsmManagedNodes => Some(crate::ssm::nodes::table_mut(app)),
                Service::CloudWatchDashboards => Some(crate::cw::dashboards::table_mut(app)),
                Service::CloudWatchMetrics => Some(crate::cw::metrics::table_mut(app)),
                Service::OrganizationsAccounts => Some(crate::organizations::table_mut(app)),
                Service::HyperPodClusters => Some(crate::hyperpod::table_mut(app)),
                Service::SageMakerEndpoints => Some(crate::sagemaker::table_mut(app)),
                Service::SesIdentities => Some(crate::ses::table_mut(app)),
                Service::RedshiftClusters => Some(crate::redshift::table_mut(app)),
                Service::GlueJobs => Some(crate::glue::table_mut(app)),
                Service::AthenaWorkgroups => Some(crate::athena::table_mut(app)),
                Service::OpenSearchDomains => Some(crate::opensearch::table_mut(app)),
                Service::WafWebAcls => Some(crate::waf::table_mut(app)),
                Service::FirehoseStreams => Some(crate::firehose::table_mut(app)),
                Service::CodeBuildProjects => Some(crate::codebuild::table_mut(app)),
                Service::Ec2Volumes => Some(crate::ebs::table_mut(app)),
                Service::Ec2Images => Some(crate::ami::table_mut(app)),
                Service::Ec2Snapshots => Some(crate::snapshots::table_mut(app)),
                Service::RdsSnapshots => Some(crate::rds::snapshots::table_mut(app)),
                Service::CodePipelinePipelines => Some(crate::codepipeline::table_mut(app)),
                Service::KinesisDataStreams => Some(crate::kinesis::table_mut(app)),
                Service::CognitoUserPools => Some(crate::cognito::table_mut(app)),
                Service::ElastiCacheCaches => Some(crate::elasticache::table_mut(app)),
                Service::Ec2AutoScalingGroups => Some(crate::autoscaling::table_mut(app)),
                Service::VpcElasticIps => Some(crate::vpc::elastic_ips::table_mut(app)),
                Service::BedrockFoundationModels => crate::bedrock::table_mut(app),
                Service::EcsClusters => Some(crate::ecs::table_mut(app)),
                Service::EksClusters => Some(crate::eks::table_mut(app)),
                Service::Route53HostedZones => Some(crate::route53::table_mut(app)),
                Service::ConfigTimeline => Some(crate::config_timeline::table_mut(app)),
                Service::VpcNatGateways => Some(crate::vpc::nat_gateways::table_mut(app)),
                Service::VpcNetworkAcls => Some(crate::vpc::network_acls::table_mut(app)),
                Service::ResourceExplorerResources => Some(&mut app.resource_explorer_state.list),
                _ => Some(crate::vpc::security_groups::table_mut(app)),
            };
            let Some(table) = table else {
                return false;
            };
            table.toggle_sort(value);
            table.reset();
        }
        Service::EventBridgeEventBuses => {
            let state = &mut app.eventbridge_state;
            let bus = state.bus.as_mut();
            macro_rules! pick {
                ($t:expr) => {{
                    let t = $t;
                    t.toggle_sort(value);
                    t.rows.reset();
                }};
            }
            match (level, bus) {
                (Level::Buses, _) => pick!(&mut state.buses),
                (Level::Rules, Some(bus)) => pick!(&mut bus.rules),
                (Level::Bus(BusTab::Archives), Some(bus)) => pick!(&mut bus.archives),
                (Level::Bus(BusTab::Replays), Some(bus)) => pick!(&mut bus.replays),
                (Level::Rule(Tab::Targets), Some(bus)) => {
                    pick!(&mut bus.rule.as_mut().unwrap().targets)
                }
                (Level::Rule(Tab::Tags), Some(bus)) => pick!(&mut bus.rule.as_mut().unwrap().tags),
                _ => return false,
            }
        }
        _ => return false,
    }
    true
}
