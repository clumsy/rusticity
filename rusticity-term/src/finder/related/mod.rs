//! Identify the currently selected resource so `related::discover` can find
//! cross-service dependencies. No network calls — pure state inspection.
//!
//! The public API is [`selected`]: it maps the active pane/service to a
//! [`Resource`] by consulting existing filtered/sorted helpers and detail
//! "current_*" pointers. When a detail view is open the detail parent takes
//! precedence over any sub-table selection.
use crate::app::{App, Service};
use crate::vpc::{self, page};
use rusticity_core::finder::{Resource, ResourceKind};

#[cfg(test)]
mod tests;

/// Construct a [`Resource`] with an empty `arn`.  `Resource::new` is
/// `pub(super)` inside `rusticity_core` and therefore not callable from this
/// crate, so we build the struct literal directly here.
fn resource(kind: ResourceKind, id: &str, name: &str, region: &str) -> Resource {
    Resource {
        kind,
        id: id.to_string(),
        name: name.to_string(),
        arn: String::new(),
        region: region.to_string(),
    }
}

/// The currently selected resource, or `None` when there is no meaningful
/// top-level context (no service selected, empty/stale list, or services
/// whose details don't map to a finder resource kind).
///
/// `Resource.arn` is populated only when the underlying data model stores an
/// actual ARN; otherwise it is left empty and `id` + `region` are sufficient
/// for core scoped requests.
pub fn selected(app: &App) -> Option<Resource> {
    if !app.service_selected {
        return None;
    }

    let region = app.aws.config.region.as_str();

    match app.current_service {
        // These have no resource kind, so they are never a bookmark, finder
        // or related-resource target.
        Service::CliOutput(_)
        | Service::ConfigTimeline
        | Service::EventBridgeEventBuses
        | Service::OrganizationsAccounts
        | Service::BedrockFoundationModels
        | Service::CloudWatchMetrics
        | Service::ResourceExplorerResources => None,
        // ── VPC lists: the entered page, else the selected row ──
        Service::VpcSubnets => vpc_row(
            ResourceKind::Subnet,
            page::selected::<vpc::subnets::Tables>(app),
            |s| (&s.subnet_id, &s.name, &s.arn),
            region,
        ),
        Service::VpcSecurityGroups => vpc_row(
            ResourceKind::SecurityGroup,
            page::selected::<vpc::security_groups::Tables>(app),
            // The Name tag, else the group name, as the related reads name it.
            |g| {
                let name = if g.name.is_empty() {
                    &g.group_name
                } else {
                    &g.name
                };
                (&g.group_id, name, &g.arn)
            },
            region,
        ),
        Service::VpcRouteTables => vpc_row(
            ResourceKind::RouteTable,
            page::selected::<vpc::route_tables::Tables>(app),
            |t| (&t.route_table_id, &t.name, &t.arn),
            region,
        ),
        Service::VpcNatGateways => vpc_row(
            ResourceKind::NatGateway,
            page::selected::<vpc::nat_gateways::Tables>(app),
            |n| (&n.nat_gateway_id, &n.name, &n.arn),
            region,
        ),
        Service::VpcNetworkAcls => vpc_row(
            ResourceKind::NetworkAcl,
            page::selected::<vpc::network_acls::Tables>(app),
            |a| (&a.network_acl_id, &a.name, &a.arn),
            region,
        ),
        Service::VpcTransitGateways => vpc_row(
            ResourceKind::TransitGateway,
            page::selected::<vpc::transit_gateways::Tables>(app),
            |g| (&g.transit_gateway_id, &g.name, &g.arn),
            region,
        ),
        Service::VpcInternetGateways => vpc_row(
            ResourceKind::InternetGateway,
            page::selected::<vpc::internet_gateways::Tables>(app),
            |g| (&g.internet_gateway_id, &g.name, &g.arn),
            region,
        ),
        Service::VpcEndpoints => vpc_row(
            ResourceKind::VpcEndpoint,
            page::selected::<vpc::endpoints::Tables>(app),
            |e| (&e.vpc_endpoint_id, &e.name, &e.arn),
            region,
        ),
        Service::VpcElasticIps => vpc_row(
            ResourceKind::ElasticIp,
            page::selected::<vpc::elastic_ips::Tables>(app),
            |a| (&a.allocation_id, &a.name, &a.arn),
            region,
        ),
        // The entered cluster, else the selected row.
        Service::EksClusters => vpc_row(
            ResourceKind::EksCluster,
            page::selected::<crate::eks::Tables>(app),
            |c| (&c.name, &c.name, &c.arn),
            region,
        ),
        // The entered target group, else the selected row; its ID is the ARN.
        Service::Ec2TargetGroups => vpc_row(
            ResourceKind::TargetGroup,
            crate::elb::target_groups::selected(app),
            |t| (&t.arn, &t.name, &t.arn),
            region,
        ),
        // The entered volume, else the selected row; its ID opens it.
        Service::Ec2Volumes => vpc_row(
            ResourceKind::Volume,
            page::selected::<crate::ebs::Tables>(app),
            |v| (&v.id, &v.name, &v.arn),
            region,
        ),
        // The entered AMI, else the selected row; its ID opens it.
        Service::Ec2Images => vpc_row(
            ResourceKind::Image,
            page::selected::<crate::ami::Tables>(app),
            |i| (&i.id, &i.name, &i.arn),
            region,
        ),
        // The entered snapshot, else the selected row; its ID opens it.
        Service::Ec2Snapshots => vpc_row(
            ResourceKind::Snapshot,
            page::selected::<crate::snapshots::Tables>(app),
            |s| (&s.id, &s.name, &s.arn),
            region,
        ),
        // The entered endpoint, else the selected row.
        Service::SageMakerEndpoints => vpc_row(
            ResourceKind::SageMakerEndpoint,
            page::selected::<crate::sagemaker::Tables>(app),
            |e| (&e.name, &e.name, &e.arn),
            region,
        ),
        // The entered cluster, else the selected row: by ARN, as MSK takes
        // it.
        Service::MskClusters => vpc_row(
            ResourceKind::MskCluster,
            page::selected::<crate::msk::Tables>(app),
            |c| (&c.arn, &c.name, &c.arn),
            region,
        ),
        // The entered family, else the selected row: by its family, the ARN
        // of its latest revision.
        Service::EcsTaskDefinitions => vpc_row(
            ResourceKind::EcsTaskDefinition,
            page::selected::<crate::ecs::task_definitions::Tables>(app),
            |t| (&t.family, &t.family, &t.latest_arn),
            region,
        ),
        // The entered API, else the selected row: by its ID, as AppSync takes
        // it.
        Service::AppSyncApis => vpc_row(
            ResourceKind::AppSyncApi,
            page::selected::<crate::appsync::Tables>(app),
            |a| (&a.id, &a.name, &a.arn),
            region,
        ),
        // The entered layer, else the selected row: by its name.
        Service::LambdaLayers => vpc_row(
            ResourceKind::LambdaLayer,
            page::selected::<crate::lambda::layers::Tables>(app),
            |l| (&l.name, &l.name, &l.arn),
            region,
        ),
        // The entered service, else the selected row: by ARN, as App Runner
        // takes it.
        Service::AppRunnerServices => vpc_row(
            ResourceKind::AppRunnerService,
            page::selected::<crate::apprunner::Tables>(app),
            |s| (&s.arn, &s.name, &s.arn),
            region,
        ),
        // The entered dashboard, else the selected row: by its name, as
        // CloudWatch takes it.
        Service::CloudWatchDashboards => vpc_row(
            ResourceKind::CloudWatchDashboard,
            page::selected::<crate::cw::dashboards::Tables>(app),
            |d| (&d.name, &d.name, &d.arn),
            region,
        ),
        // The entered broker, else the selected row: by its ID, as Amazon MQ
        // takes it.
        Service::MqBrokers => vpc_row(
            ResourceKind::MqBroker,
            page::selected::<crate::mq::Tables>(app),
            |b| (&b.id, &b.name, &b.arn),
            region,
        ),
        // The entered snapshot, else the selected row: by its identifier.
        Service::RdsSnapshots => vpc_row(
            ResourceKind::RdsSnapshot,
            page::selected::<crate::rds::snapshots::Tables>(app),
            |s| (&s.id, &s.id, &s.arn),
            region,
        ),
        // The entered cluster, else the selected row: by its ID, as EMR
        // takes it.
        Service::EmrClusters => vpc_row(
            ResourceKind::EmrCluster,
            page::selected::<crate::emr::Tables>(app),
            |c| (&c.id, &c.name, &c.arn),
            region,
        ),
        // The entered cluster, else the selected row: by ARN, which ends
        // in the cluster ID, not the name.
        Service::HyperPodClusters => vpc_row(
            ResourceKind::HyperPodCluster,
            page::selected::<crate::hyperpod::Tables>(app),
            |c| (&c.arn, &c.name, &c.arn),
            region,
        ),
        // The entered identity, else the selected row.
        Service::SesIdentities => vpc_row(
            ResourceKind::SesIdentity,
            page::selected::<crate::ses::Tables>(app),
            |i| (&i.name, &i.name, &i.arn),
            region,
        ),
        // The entered cluster, else the selected row.
        Service::RedshiftClusters => vpc_row(
            ResourceKind::RedshiftCluster,
            page::selected::<crate::redshift::Tables>(app),
            |c| (&c.id, &c.id, &c.arn),
            region,
        ),
        // The entered job, else the selected row.
        Service::GlueJobs => vpc_row(
            ResourceKind::GlueJob,
            page::selected::<crate::glue::Tables>(app),
            |j| (&j.name, &j.name, &j.arn),
            region,
        ),
        // The entered workgroup, else the selected row.
        Service::AthenaWorkgroups => vpc_row(
            ResourceKind::Workgroup,
            page::selected::<crate::athena::Tables>(app),
            |w| (&w.name, &w.name, &w.arn),
            region,
        ),
        // The entered domain, else the selected row.
        Service::OpenSearchDomains => vpc_row(
            ResourceKind::OpenSearchDomain,
            page::selected::<crate::opensearch::Tables>(app),
            |d| (&d.name, &d.name, &d.arn),
            region,
        ),
        // The entered web ACL, else the selected row; a CloudFront one lives
        // in us-east-1.
        Service::WafWebAcls => {
            let acl = page::selected::<crate::waf::Tables>(app)?;
            let region = if acl.scope == rusticity_core::waf::CLOUDFRONT {
                "us-east-1"
            } else {
                region
            };
            vpc_row(
                ResourceKind::WebAcl,
                Some(acl),
                |a| (&a.id, &a.name, &a.arn),
                region,
            )
        }
        // The entered stream, else the selected row.
        Service::FirehoseStreams => vpc_row(
            ResourceKind::DeliveryStream,
            page::selected::<crate::firehose::Tables>(app),
            |s| (&s.name, &s.name, &s.arn),
            region,
        ),
        // The entered project, else the selected row.
        Service::CodeBuildProjects => vpc_row(
            ResourceKind::BuildProject,
            page::selected::<crate::codebuild::Tables>(app),
            |p| (&p.name, &p.name, &p.arn),
            region,
        ),
        // The entered job, else the entered queue, else the selected row.
        Service::BatchJobQueues => crate::batch::resource(app, region),
        // The entered connection, else the selected row: by ARN.
        Service::CodeConnectionsConnections => vpc_row(
            ResourceKind::CodeConnection,
            page::selected::<crate::codeconnections::Tables>(app),
            |c| (&c.arn, &c.name, &c.arn),
            region,
        ),
        // The entered repository, else the selected row: by `domain/name`.
        Service::CodeArtifactRepositories => vpc_row(
            ResourceKind::CodeArtifactRepository,
            page::selected::<crate::codeartifact::Tables>(app),
            |r| (&r.id, &r.id, &r.arn),
            region,
        ),
        // The entered application, else the selected row.
        // The entered node, else the selected row. An EC2 node has no
        // Systems Manager ARN: it goes by its instance ID alone.
        Service::SsmManagedNodes => vpc_row(
            ResourceKind::ManagedNode,
            page::selected::<crate::ssm::nodes::Tables>(app),
            |n| {
                let arn = if n.is_managed_instance() {
                    &n.arn[..]
                } else {
                    ""
                };
                (&n.id, &n.id, arn)
            },
            region,
        ),
        Service::CodeDeployApplications => vpc_row(
            ResourceKind::CodeDeployApplication,
            page::selected::<crate::codedeploy::Tables>(app),
            |a| (&a.name, &a.name, &a.arn),
            region,
        ),
        // The entered finding, else the selected row.
        Service::GuardDutyFindings => vpc_row(
            ResourceKind::GuardDutyFinding,
            page::selected::<crate::guardduty::Tables>(app),
            |f| (&f.arn, &f.id, &f.arn),
            region,
        ),
        // The entered finding, else the selected row: by its ID, an ARN.
        Service::SecurityHubFindings => vpc_row(
            ResourceKind::SecurityHubFinding,
            page::selected::<crate::securityhub::Tables>(app),
            |f| (&f.id, f.id.rsplit('/').next().unwrap_or_default(), &f.id),
            region,
        ),
        // The entered repository, else the selected row.
        Service::CodeCommitRepositories => vpc_row(
            ResourceKind::CodeCommitRepository,
            page::selected::<crate::codecommit::Tables>(app),
            |r| (&r.name, &r.name, &r.arn),
            region,
        ),
        // The entered policy, else the selected row.
        Service::IamPolicies => vpc_row(
            ResourceKind::IamPolicy,
            page::selected::<crate::iam::policies::Tables>(app),
            |p| (&p.arn, &p.name, &p.arn),
            "global",
        ),
        // The entered pipeline, else the selected row.
        Service::CodePipelinePipelines => vpc_row(
            ResourceKind::Pipeline,
            page::selected::<crate::codepipeline::Tables>(app),
            |p| (&p.name, &p.name, &p.arn),
            region,
        ),
        // The entered stream, else the selected row.
        Service::KinesisDataStreams => vpc_row(
            ResourceKind::DataStream,
            page::selected::<crate::kinesis::Tables>(app),
            |s| (&s.name, &s.name, &s.arn),
            region,
        ),
        // The entered pool, else the selected row; its ID opens it.
        Service::CognitoUserPools => vpc_row(
            ResourceKind::UserPool,
            page::selected::<crate::cognito::Tables>(app),
            |p| (&p.id, &p.name, &p.arn),
            region,
        ),
        // The entered cache, else the selected row.
        Service::ElastiCacheCaches => vpc_row(
            ResourceKind::Cache,
            page::selected::<crate::elasticache::Tables>(app),
            |c| (&c.name, &c.name, &c.arn),
            region,
        ),
        // The entered group, else the selected row.
        Service::Ec2AutoScalingGroups => vpc_row(
            ResourceKind::AutoScalingGroup,
            page::selected::<crate::autoscaling::Tables>(app),
            |g| (&g.name, &g.name, &g.arn),
            region,
        ),
        // The entered load balancer, else the selected row; its ID is the ARN.
        Service::Ec2LoadBalancers => vpc_row(
            ResourceKind::LoadBalancer,
            crate::elb::load_balancers::selected(app),
            |l| (&l.arn, &l.name, &l.arn),
            region,
        ),
        Service::AcmCertificates => vpc_row(
            ResourceKind::Certificate,
            page::selected::<crate::acm::Tables>(app),
            |c| (&c.id, &c.domain_name, &c.arn),
            region,
        ),
        Service::SsmParameters => vpc_row(
            ResourceKind::Parameter,
            page::selected::<crate::ssm::Tables>(app),
            |p| (&p.name, &p.name, &p.arn),
            region,
        ),
        Service::EcsClusters => vpc_row(
            ResourceKind::EcsCluster,
            page::selected::<crate::ecs::Tables>(app),
            |c| (&c.name, &c.name, &c.arn),
            region,
        ),
        // A global distribution: its ID opens it, its domain name beside it.
        Service::CloudFrontDistributions => {
            let d = page::selected::<crate::cloudfront::Tables>(app)?;
            (!d.id.is_empty()).then(|| Resource {
                kind: ResourceKind::Distribution,
                id: d.id.clone(),
                name: d.domain_name.clone(),
                arn: d.arn.clone(),
                region: "global".into(),
            })
        }
        // A global zone: its ID opens it, its name as the console shows it.
        Service::Route53HostedZones => {
            let zone = page::selected::<crate::route53::Tables>(app)?;
            (!zone.id.is_empty()).then(|| Resource {
                kind: ResourceKind::HostedZone,
                id: zone.id.clone(),
                name: crate::route53::zone_name(&zone.name),
                arn: zone.arn.clone(),
                region: "global".into(),
            })
        }
        // ── Services with explicit detail parent tracking ──
        Service::DynamoDbTables => {
            if let Some(name) = &app.dynamodb_state.current_table {
                return dynamodb_from_items(app, name, region);
            }
            let filtered = crate::ui::dynamodb::filtered_dynamodb_tables(app);
            let table = filtered.get(app.dynamodb_state.tables.selected)?;
            Some(Resource {
                kind: ResourceKind::Table,
                id: table.name.clone(),
                name: table.name.clone(),
                arn: table.table_arn.clone(),
                region: region.to_string(),
            })
        }

        Service::S3Buckets => {
            if let Some(name) = &app.s3_state.current_bucket {
                return Some(resource(ResourceKind::Bucket, name, name, region));
            }
            // Route through the canonical `ui::s3::filtered_buckets` helper so
            // the name filter (case-insensitive contains) matches the renderer
            // exactly. The GeneralPurpose-tab gate and the visual-row walk that
            // maps `selected_row` to its owning bucket stay here. Child rows
            // resolve to their owning bucket.
            let filtered = crate::ui::s3::filtered_buckets(
                &app.s3_state.buckets.items,
                &app.s3_state.buckets.filter,
            );
            if app.s3_state.bucket_type != crate::ui::s3::BucketType::GeneralPurpose {
                return None;
            }
            let mut row = 0;
            let bucket = filtered.into_iter().find(|bucket| {
                let start = row;
                row += 1;
                if app.s3_state.expanded_prefixes.contains(&bucket.name) {
                    row += app
                        .s3_state
                        .bucket_preview
                        .get(&bucket.name)
                        .map_or(1, |objects| {
                            crate::s3::actions::count_visual_rows_of_objects(
                                objects,
                                &app.s3_state.expanded_prefixes,
                                &app.s3_state.prefix_preview,
                            )
                        });
                }
                (start..row).contains(&app.s3_state.selected_row)
            })?;
            Some(resource(
                ResourceKind::Bucket,
                &bucket.name,
                &bucket.name,
                &bucket.region,
            ))
        }

        Service::Ec2Instances => {
            if let Some(id) = &app.ec2_state.current_instance {
                return ec2_from_items(app, id, region);
            }
            let filtered = crate::ui::ec2::filtered_ec2_instances(app);
            let instance = filtered.get(app.ec2_state.table.selected)?;
            Some(resource(
                ResourceKind::Instance,
                &instance.instance_id,
                &instance.name,
                region,
            ))
        }

        Service::SqsQueues => {
            if let Some(name) = &app.sqs_state.current_queue {
                return sqs_from_items(app, name, region);
            }
            let filtered = crate::ui::sqs::visible_queues(app);
            let queue = filtered.get(app.sqs_state.queues.selected)?;
            sqs_from_items(app, &queue.name, region)
        }

        Service::LambdaFunctions => {
            if let Some(name) = &app.lambda_state.current_function {
                return lambda_from_items(app, name, region);
            }
            let filtered = crate::ui::lambda::filtered_lambda_functions(app);
            let func = filtered.get(app.lambda_state.table.selected)?;
            lambda_from_items(app, &func.name, region)
        }

        Service::CloudFormationStacks => {
            if let Some(name) = &app.cfn_state.current_stack {
                return cfn_from_items(app, name, region);
            }
            let filtered = crate::ui::cfn::filtered_cloudformation_stacks(app);
            let stack = filtered.get(app.cfn_state.table.selected)?;
            cfn_from_items(app, &stack.name, region)
        }

        Service::ApiGatewayApis => {
            if let Some(api) = &app.apig_state.current_api {
                return Some(resource(ResourceKind::Api, &api.id, &api.name, region));
            }
            let filtered = crate::ui::apig::filtered_apis(app);
            let api = filtered.get(app.apig_state.list.rows.selected)?;
            Some(resource(ResourceKind::Api, &api.id, &api.name, region))
        }

        Service::EfsFileSystems => {
            if let Some(id) = &app.efs_state.current_file_system {
                return efs_from_items(app, id, region);
            }
            let filtered = crate::ui::efs::filtered_efs_file_systems(app);
            let fs = filtered.get(app.efs_state.file_systems.selected)?;
            efs_from_items(app, &fs.file_system_id, region)
        }

        Service::FsxFileSystems => {
            if let Some(id) = &app.fsx_state.current_file_system {
                return fsx_from_items(app, id, region);
            }
            let filtered = crate::ui::fsx::filtered_fsx_file_systems(app);
            let fs = filtered.get(app.fsx_state.file_systems.selected)?;
            fsx_from_items(app, &fs.file_system_id, region)
        }

        Service::EcrRepositories => {
            let kind = ecr_kind(&app.ecr_state.tab);
            if let Some(name) = &app.ecr_state.current_repository {
                return Some(resource(kind, name, name, region));
            }
            let filtered = crate::ui::ecr::filtered_ecr_repositories(app);
            let repo = filtered.get(app.ecr_state.repositories.selected)?;
            Some(resource(kind, &repo.name, &repo.name, region))
        }

        Service::KmsKeys => {
            let filtered = crate::ui::kms::filtered_kms_keys(app);
            let key = app
                .kms_state
                .detail
                .source
                .as_ref()
                .or_else(|| filtered.get(app.kms_state.keys.selected).copied())?;
            Some(Resource {
                kind: ResourceKind::Key,
                id: key.key_id.clone(),
                name: key.alias.clone(),
                arn: key.key_arn.clone(),
                region: region.to_string(),
            })
        }

        Service::IamUsers => {
            if let Some(name) = &app.iam_state.current_user {
                return iam_user_from_items(app, name);
            }
            let filtered = crate::ui::iam::filtered_iam_users(app);
            let user = filtered.get(app.iam_state.users.selected)?;
            Some(Resource {
                kind: ResourceKind::User,
                id: user.user_name.clone(),
                name: user.user_name.clone(),
                arn: user.arn.clone(),
                region: "global".to_string(),
            })
        }

        Service::IamRoles => {
            if let Some(name) = &app.iam_state.current_role {
                return iam_role_from_items(app, name);
            }
            let filtered = crate::ui::iam::filtered_iam_roles(app);
            let role = filtered.get(app.iam_state.roles.selected)?;
            Some(Resource {
                kind: ResourceKind::Role,
                id: role.role_name.clone(),
                name: role.role_name.clone(),
                arn: role.arn.clone(),
                region: "global".to_string(),
            })
        }

        Service::IamUserGroups => {
            if let Some(name) = &app.iam_state.current_group {
                return Some(resource(ResourceKind::Group, name, name, "global"));
            }
            // Route through the canonical `ui::iam::filtered_iam_groups` helper
            // so the name filter (case-insensitive contains on group_name)
            // matches the renderer exactly.
            let filtered = crate::ui::iam::filtered_iam_groups(app);
            let group = filtered.get(app.iam_state.groups.selected)?;
            Some(resource(
                ResourceKind::Group,
                &group.group_name,
                &group.group_name,
                "global",
            ))
        }

        // ── Services with list-only (no detail parent) ──
        Service::RdsInstances => {
            // An entered detail is the selection, independent of the highlight.
            let filtered = crate::ui::rds::filtered_instances(app);
            let db = match &app.rds_state.detail.source {
                Some(entered) => entered,
                None => filtered.get(app.rds_state.instances.selected)?,
            };
            Some(Resource {
                kind: ResourceKind::Database,
                id: db.identifier.clone(),
                name: db.identifier.clone(),
                arn: db.arn.clone(),
                region: region.to_string(),
            })
        }

        Service::VpcVpcs => {
            // An entered VPC is the selection, even one opened from the
            // finder before the list is in.
            if let Some(id) = &app.vpc_state.current_vpc {
                let vpc = app
                    .vpc_state
                    .detail
                    .iter()
                    .chain(&app.vpc_state.vpcs.items)
                    .find(|v| &v.vpc_id == id);
                return Some(Resource {
                    kind: ResourceKind::Vpc,
                    id: id.clone(),
                    name: vpc.map(|v| v.name.clone()).unwrap_or_default(),
                    arn: vpc.map(|v| v.arn.clone()).unwrap_or_default(),
                    region: region.to_string(),
                });
            }
            let filtered = crate::ui::vpc::filtered_vpcs(app);
            let vpc = filtered.get(app.vpc_state.vpcs.selected)?;
            Some(Resource {
                kind: ResourceKind::Vpc,
                id: vpc.vpc_id.clone(),
                name: vpc.name.clone(),
                arn: vpc.arn.clone(),
                region: region.to_string(),
            })
        }

        Service::SnsTopics => {
            if let Some(topic) = &app.sns_state.subscriptions.topic {
                return Some(Resource {
                    kind: ResourceKind::Topic,
                    id: topic.name.clone(),
                    name: topic.name.clone(),
                    arn: topic.arn.clone(),
                    region: region.to_string(),
                });
            }
            let filtered = crate::ui::sns::filtered_topics(app);
            let topic = filtered.get(app.sns_state.topics.selected)?;
            Some(Resource {
                kind: ResourceKind::Topic,
                id: topic.name.clone(),
                name: topic.name.clone(),
                arn: topic.arn.clone(),
                region: region.to_string(),
            })
        }

        // An entered execution, by its ARN.
        Service::StepFunctionsStateMachines
            if app.stepfunctions_state.executions.execution.is_some() =>
        {
            let execution = &app
                .stepfunctions_state
                .executions
                .execution
                .as_ref()?
                .source;
            let name = execution.arn.split_once(":execution:")?.1;
            Some(Resource {
                kind: ResourceKind::Execution,
                id: execution.arn.clone(),
                name: name.to_string(),
                arn: execution.arn.clone(),
                region: region.to_string(),
            })
        }
        Service::StepFunctionsStateMachines => {
            let filtered = crate::ui::stepfunctions::filtered_machines(app);
            let machine = app
                .stepfunctions_state
                .executions
                .machine
                .as_ref()
                .or_else(|| {
                    filtered
                        .get(app.stepfunctions_state.machines.selected)
                        .copied()
                })?;
            Some(Resource {
                kind: ResourceKind::StateMachine,
                id: machine.arn.clone(),
                name: machine.name.clone(),
                arn: machine.arn.clone(),
                region: region.to_string(),
            })
        }
        Service::SecretsManagerSecrets => {
            // The id is the full ARN (its suffix disambiguates same-named
            // secrets); the SDK name is the display name. An entered detail is
            // the selection, independent of the inventory highlight.
            let filtered = crate::ui::secretsmanager::filtered_secrets(app);
            let secret = match &app.secretsmanager_state.detail.source {
                Some(entered) => entered,
                None => filtered.get(app.secretsmanager_state.secrets.selected)?,
            };
            Some(Resource {
                kind: ResourceKind::Secret,
                id: secret.arn.clone(),
                name: secret.name.clone(),
                arn: secret.arn.clone(),
                region: region.to_string(),
            })
        }

        Service::CloudWatchLogGroups => {
            // When viewing streams/events (Detail/Events mode) the
            // `log_groups.selected` index was reset to the unfiltered items
            // position by the action handler, so we index into the raw items.
            // In List mode `selected` is an index into the filtered list.
            if app.view_mode == crate::app::ViewMode::Detail
                || app.view_mode == crate::app::ViewMode::Events
            {
                let group = app
                    .log_groups_state
                    .log_groups
                    .items
                    .get(app.log_groups_state.log_groups.selected)?;
                log_group_resource(group, region)
            } else {
                let filtered = crate::ui::cw::logs::filtered_log_groups(app);
                let group = filtered.get(app.log_groups_state.log_groups.selected)?;
                log_group_resource(group, region)
            }
        }

        Service::CloudWatchAlarms => {
            if let Some(name) = &app.alarms_state.current_alarm {
                let arn = alarm_arn_from_items(app, name);
                return Some(Resource {
                    kind: ResourceKind::Alarm,
                    id: name.clone(),
                    name: name.clone(),
                    arn,
                    region: region.to_string(),
                });
            }
            // Route through the canonical `ui::cw::alarms::shown_alarms`
            // helper so the tab predicate (AllAlarms vs InAlarm state ==
            // "ALARM"), the case-insensitive name `contains` filter and the
            // order match the renderer exactly.
            let filtered = crate::ui::cw::alarms::shown_alarms(app);
            let alarm = filtered.get(app.alarms_state.table.selected)?;
            Some(Resource {
                kind: ResourceKind::Alarm,
                id: alarm.name.clone(),
                name: alarm.name.clone(),
                arn: alarm.alarm_arn.clone(),
                region: region.to_string(),
            })
        }

        // ── Services that don't map to a finder ResourceKind ──
        Service::CloudTrailEvents => None,

        Service::CloudWatchInsights => None,

        Service::LambdaApplications => {
            // A Lambda Application is backed by a CloudFormation stack. The
            // `arn` field holds the stack_id (an ARN) from the CFN API
            // response. Only return a Resource when we have that explicit
            // stack ID; otherwise None.
            if let Some(name) = &app.lambda_application_state.current_application {
                let item = app
                    .lambda_application_state
                    .table
                    .items
                    .iter()
                    .find(|a| &a.name == name)?;
                return lambda_application_resource(item, region);
            }
            let filtered = crate::ui::lambda::filtered_lambda_applications(app);
            let item = filtered.get(app.lambda_application_state.table.selected)?;
            lambda_application_resource(item, region)
        }
    }
}

// ── Helpers that look up items by id to populate ARNs ───────────────────

/// A VPC resource from its row's ID, name and ARN; None without an ID.
fn vpc_row<T: ?Sized>(
    kind: ResourceKind,
    row: Option<&T>,
    identity: fn(&T) -> (&str, &str, &str),
    region: &str,
) -> Option<Resource> {
    let (id, name, arn) = identity(row?);
    (!id.is_empty()).then(|| Resource {
        kind,
        id: id.to_string(),
        name: name.to_string(),
        arn: arn.to_string(),
        region: region.to_string(),
    })
}

fn dynamodb_from_items(app: &App, name: &str, region: &str) -> Option<Resource> {
    let table = app
        .dynamodb_state
        .tables
        .items
        .iter()
        .find(|t| t.name == name)?;
    Some(Resource {
        kind: ResourceKind::Table,
        id: table.name.clone(),
        name: table.name.clone(),
        arn: table.table_arn.clone(),
        region: region.to_string(),
    })
}

fn ec2_from_items(app: &App, id: &str, region: &str) -> Option<Resource> {
    let instance = app
        .ec2_state
        .table
        .items
        .iter()
        .find(|i| i.instance_id == id)?;
    Some(resource(
        ResourceKind::Instance,
        &instance.instance_id,
        &instance.name,
        region,
    ))
}

fn sqs_from_items(app: &App, name: &str, region: &str) -> Option<Resource> {
    let queue = app.sqs_state.queues.items.iter().find(|q| q.name == name)?;
    Some(resource(
        ResourceKind::Queue,
        &queue.name,
        &queue.name,
        region,
    ))
}

fn lambda_from_items(app: &App, name: &str, region: &str) -> Option<Resource> {
    let func = app
        .lambda_state
        .table
        .items
        .iter()
        .find(|f| f.name == name)?;

    // Build the qualified id and ARN when an alias or version is active.
    // Alias takes priority over version (matching Lambda's own precedence).
    let (id, arn) = if let Some(alias) = &app.lambda_state.current_alias {
        (format!("{name}:{alias}"), format!("{}:{alias}", func.arn))
    } else if let Some(version) = &app.lambda_state.current_version {
        (
            format!("{name}:{version}"),
            format!("{}:{version}", func.arn),
        )
    } else {
        (func.name.clone(), func.arn.clone())
    };

    Some(Resource {
        kind: ResourceKind::Function,
        id,
        name: func.name.clone(),
        arn,
        region: region.to_string(),
    })
}

fn cfn_from_items(app: &App, name: &str, region: &str) -> Option<Resource> {
    let stack = app.cfn_state.table.items.iter().find(|s| s.name == name)?;
    Some(Resource {
        kind: ResourceKind::Stack,
        id: stack.name.clone(),
        name: stack.name.clone(),
        arn: stack.stack_id.clone(),
        region: region.to_string(),
    })
}

fn efs_from_items(app: &App, id: &str, region: &str) -> Option<Resource> {
    let fs = app
        .efs_state
        .file_systems
        .items
        .iter()
        .find(|f| f.file_system_id == id)?;
    Some(Resource {
        kind: ResourceKind::Efs,
        id: fs.file_system_id.clone(),
        name: fs.name.clone(),
        arn: fs.file_system_arn.clone(),
        region: region.to_string(),
    })
}

fn fsx_from_items(app: &App, id: &str, region: &str) -> Option<Resource> {
    let fs = app
        .fsx_state
        .file_systems
        .items
        .iter()
        .find(|f| f.file_system_id == id)?;
    Some(Resource {
        kind: ResourceKind::Fsx,
        id: fs.file_system_id.clone(),
        name: fs.name.clone(),
        arn: fs.file_system_arn.clone(),
        region: region.to_string(),
    })
}

fn iam_user_from_items(app: &App, name: &str) -> Option<Resource> {
    let user = app
        .iam_state
        .users
        .items
        .iter()
        .find(|u| u.user_name == name)?;
    Some(Resource {
        kind: ResourceKind::User,
        id: user.user_name.clone(),
        name: user.user_name.clone(),
        arn: user.arn.clone(),
        region: "global".to_string(),
    })
}

fn iam_role_from_items(app: &App, name: &str) -> Option<Resource> {
    let role = app
        .iam_state
        .roles
        .items
        .iter()
        .find(|r| r.role_name == name)?;
    Some(Resource {
        kind: ResourceKind::Role,
        id: role.role_name.clone(),
        name: role.role_name.clone(),
        arn: role.arn.clone(),
        region: "global".to_string(),
    })
}

fn alarm_arn_from_items(app: &App, name: &str) -> String {
    app.alarms_state
        .table
        .items
        .iter()
        .find(|a| a.name == name)
        .map(|a| a.alarm_arn.clone())
        .unwrap_or_default()
}

fn log_group_resource(group: &rusticity_core::LogGroup, region: &str) -> Option<Resource> {
    if group.name.is_empty() {
        return None;
    }
    Some(Resource {
        kind: ResourceKind::LogGroup,
        id: group.name.clone(),
        name: group.name.clone(),
        arn: group
            .log_group_arn
            .clone()
            .or_else(|| group.arn.clone())
            .unwrap_or_default(),
        region: region.to_string(),
    })
}

fn lambda_application_resource(
    item: &crate::lambda::Application,
    region: &str,
) -> Option<Resource> {
    // Only return a Resource when we have an explicit stack ID (stored in
    // the `arn` field, which is the CFN stack_id from the API response).
    if item.arn.is_empty() {
        return None;
    }
    Some(Resource {
        kind: ResourceKind::Stack,
        id: item.name.clone(),
        name: item.name.clone(),
        arn: item.arn.clone(),
        region: region.to_string(),
    })
}

fn ecr_kind(tab: &crate::ui::ecr::Tab) -> ResourceKind {
    if *tab == crate::ui::ecr::Tab::Public {
        ResourceKind::PublicRepository
    } else {
        ResourceKind::Repository
    }
}
