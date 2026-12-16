//! View-scoped CLI resolver: given the CURRENT table view, produce the read-only
//! AWS CLI command that lists THAT collection — never a command derived from the
//! highlighted row. A table's Ctrl+Y/Ctrl+E copies the collection command for the
//! table in front of the user (e.g. the Step Functions state-machine table copies
//! `list-state-machines`, and an entered executions table copies `list-executions`
//! scoped to its parent machine), matching the resource-specific row actions that
//! live elsewhere.
//!
//! Contract:
//!   * `Ok(Some(Target::View { .. }))` — this is one of our owned table views and
//!     has a representable, fixed-operation collection command.
//!   * `Ok(None)` — this view is a true summary/detail pane (no collection), or it
//!     belongs to a service another worker owns. The caller falls through to its
//!     existing row/detail handling (e.g. S3 head-object on an open object preview).
//!   * `Err(_)` — this view IS a table but its contents have no representable
//!     standalone query (an aggregate assembled from a parent describe, or an
//!     explicitly unsupported variant). Never silently fall through to the
//!     selected row in that case.
//!
//! Every operation literal is a compile-time `&'static str`; nothing here is
//! derived from runtime user input. All identifiers travel inside RAW JSON so the
//! AWS CLI's parameter-file / shorthand expansion cannot reinterpret them. Region
//! is `None` for "use the caller's current region" (the default), except IAM
//! (global, not owned here) and ecr-public (always us-east-1).
use super::render::Target;
use crate::app::{App, Service};
use rusticity_core::finder::{Resource, ResourceKind};
use serde_json::{json, Value};

/// Build a `Target::View` with a static operation, raw JSON input, an optional
/// region override (None = caller's current region) and an optional parent-scope
/// resource used by the renderer to validate region/account.
fn view(
    operation: &'static str,
    input: Value,
    region: Option<String>,
    scope: Option<Resource>,
) -> Target {
    Target::View {
        operation,
        input,
        region,
        scope,
    }
}

/// A parent-identity `Resource` for scope validation. The ARN (when known) lets
/// the renderer reject a foreign account/region exactly as a row command would;
/// an empty ARN simply skips that cross-check.
fn scope_resource(kind: ResourceKind, id: &str, arn: &str, region: &str) -> Resource {
    Resource {
        kind,
        id: id.to_string(),
        name: id.to_string(),
        arn: arn.to_string(),
        region: region.to_string(),
    }
}

/// Resolve the collection command for the current table view. See the module
/// docs for the `Ok(None)` vs `Err` distinction.
pub(super) fn target(app: &App) -> Result<Option<Target>, String> {
    match app.current_service {
        Service::StepFunctionsStateMachines => step_functions(app),
        Service::SqsQueues => sqs(app),
        Service::SnsTopics => sns(app),
        Service::SecretsManagerSecrets => secrets(app),
        // A flat inventory: always the Region's certificate list, never a row.
        Service::AcmCertificates => Ok(Some(acm_certificates(app))),
        Service::EventBridgeEventBuses => Ok(Some(eventbridge(app))),
        Service::RdsInstances => rds(app),
        Service::RdsSnapshots => Ok(Some(rds_snapshots(app))),
        Service::VpcVpcs => vpc(app),
        Service::Ec2Instances => ec2(app),
        Service::Ec2LoadBalancers => Ok(load_balancers(app)),
        Service::Ec2TargetGroups => Ok(target_groups(app)),
        // Flat Region lists, never a row.
        Service::VpcSubnets => Ok(Some(subnets(app))),
        // The query on screen, in the tab's Region.
        Service::ResourceExplorerResources => {
            let (operation, input) = crate::resource_explorer::cli_target(app);
            Ok(Some(view(operation, input, None, None)))
        }
        Service::VpcSecurityGroups => Ok(Some(security_groups(app))),
        Service::VpcRouteTables => Ok(Some(route_tables(app))),
        Service::VpcInternetGateways => Ok(Some(internet_gateways(app))),
        Service::VpcEndpoints => Ok(Some(vpc_endpoints(app))),
        Service::VpcTransitGateways => Ok(Some(transit_gateways(app))),
        Service::SsmParameters => Ok(Some(ssm_parameters(app))),
        Service::SsmManagedNodes => Ok(Some(ssm_managed_nodes(app))),
        Service::CloudWatchDashboards => Ok(Some(cw_dashboards(app))),
        Service::CloudWatchMetrics => Ok(Some(cw_metrics(app))),
        Service::CloudFrontDistributions => Ok(Some(cloudfront_distributions(app))),
        Service::CodeBuildProjects => Ok(Some(codebuild_projects(app))),
        Service::FirehoseStreams => Ok(Some(firehose_streams(app))),
        Service::OpenSearchDomains => Ok(Some(opensearch_domains(app))),
        Service::AthenaWorkgroups => Ok(Some(athena_workgroups(app))),
        Service::GlueJobs => Ok(Some(glue_jobs(app))),
        Service::RedshiftClusters => Ok(Some(redshift_clusters(app))),
        Service::SesIdentities => Ok(Some(ses_identities(app))),
        Service::SageMakerEndpoints => Ok(Some(sagemaker_endpoints(app))),
        Service::HyperPodClusters => Ok(Some(hyperpod_clusters(app))),
        Service::CodeArtifactRepositories => Ok(Some(codeartifact_repositories(app))),
        Service::CodeCommitRepositories => Ok(Some(codecommit_repositories(app))),
        Service::AppSyncApis => Ok(Some(appsync_apis(app))),
        Service::MskClusters => Ok(Some(msk_clusters(app))),
        Service::EmrClusters => Ok(Some(emr_clusters(app))),
        Service::MqBrokers => Ok(Some(mq_brokers(app))),
        Service::AppRunnerServices => Ok(Some(apprunner_services(app))),
        Service::BatchJobQueues => Ok(Some(batch_job_queues(app))),
        Service::IamPolicies => Ok(Some(iam_policies(app))),
        Service::LambdaLayers => Ok(Some(lambda_layers(app))),
        Service::EcsTaskDefinitions => Ok(Some(ecs_task_definitions(app))),
        Service::GuardDutyFindings => Ok(Some(guardduty_findings(app))),
        Service::SecurityHubFindings => Ok(Some(securityhub_findings(app))),
        Service::CodeConnectionsConnections => Ok(Some(codeconnections_connections(app))),
        Service::CodeDeployApplications => Ok(Some(codedeploy_applications(app))),
        Service::OrganizationsAccounts => Ok(Some(organizations_accounts(app))),
        Service::WafWebAcls => Ok(Some(waf_web_acls(app))),
        Service::CodePipelinePipelines => Ok(Some(codepipeline_pipelines(app))),
        Service::CognitoUserPools => Ok(Some(cognito_user_pools(app))),
        Service::KinesisDataStreams => Ok(Some(kinesis_data_streams(app))),
        Service::Ec2AutoScalingGroups => Ok(Some(autoscaling_groups(app))),
        Service::Ec2Volumes => Ok(Some(ebs_volumes(app))),
        Service::Ec2Images => Ok(Some(ec2_images(app))),
        Service::Ec2Snapshots => Ok(Some(ec2_snapshots(app))),
        Service::ElastiCacheCaches => Ok(Some(elasticache_caches(app))),
        Service::VpcElasticIps => Ok(Some(elastic_ips(app))),
        Service::BedrockFoundationModels => Ok(Some(foundation_models(app))),
        Service::EcsClusters => Ok(Some(ecs_clusters(app))),
        Service::EksClusters => Ok(Some(eks_clusters(app))),
        Service::Route53HostedZones => Ok(Some(hosted_zones(app))),
        Service::ConfigTimeline => config_timeline(app).map(Some),
        Service::VpcNetworkAcls => Ok(Some(network_acls(app))),
        Service::VpcNatGateways => Ok(Some(nat_gateways(app))),
        Service::KmsKeys => kms(app),
        Service::EfsFileSystems => efs(app),
        Service::FsxFileSystems => fsx(app),
        Service::S3Buckets => s3(app),
        Service::EcrRepositories => ecr(app),
        // Any other service is owned by another worker; defer to the caller.
        _ => Ok(None),
    }
}

// ── Step Functions ─────────────────────────────────────────────────────────
// Top inventory → list-state-machines (EXPRESS machines included; no selection
// needed). Entered machine → its Definition, Aliases and Versions tabs read the
// machine; the Executions
// tab lists executions scoped to the parent ARN, but only for STANDARD machines
// — EXPRESS execution history is not listable, so that is an explicit error
// rather than a silent fall-through.
fn step_functions(app: &App) -> Result<Option<Target>, String> {
    use crate::stepfunctions::machine::Tab;
    let executions = &app.stepfunctions_state.executions;
    if let Some(machine) = &executions.machine {
        let region = machine
            .arn
            .split(':')
            .nth(3)
            .unwrap_or_default()
            .to_string();
        let scope = Some(scope_resource(
            ResourceKind::StateMachine,
            &machine.name,
            &machine.arn,
            &region,
        ));
        // An entered execution: itself, or its events. Never a start or stop.
        if let Some(page) = &executions.execution {
            use crate::stepfunctions::execution::Tab as Page;
            let operation = match page.tab {
                Page::Events => "stepfunctions get-execution-history",
                Page::Input | Page::Output => "stepfunctions describe-execution",
            };
            return Ok(Some(view(
                operation,
                json!({ "executionArn": page.source.arn }),
                None,
                scope,
            )));
        }
        // The other tabs are the machine itself, its aliases or its versions,
        // Express or not.
        let tab = match executions.tables.tab {
            Tab::Executions => None,
            Tab::Definition => Some("stepfunctions describe-state-machine"),
            Tab::Aliases => Some("stepfunctions list-state-machine-aliases"),
            Tab::Versions => Some("stepfunctions list-state-machine-versions"),
            Tab::Tags => Some("stepfunctions list-tags-for-resource"),
        };
        if let Some(operation) = tab {
            let input = if executions.tables.tab == Tab::Tags {
                json!({ "resourceArn": machine.arn })
            } else {
                json!({ "stateMachineArn": machine.arn })
            };
            return Ok(Some(view(operation, input, None, scope)));
        }
        if machine.machine_type != "STANDARD" {
            return Err(
                "Execution listing is supported only for Standard workflows; EXPRESS execution \
                 history is not available via ListExecutions"
                    .into(),
            );
        }
        return Ok(Some(view(
            "stepfunctions list-executions",
            json!({ "stateMachineArn": machine.arn }),
            None,
            scope,
        )));
    }
    Ok(Some(view(
        "stepfunctions list-state-machines",
        json!({}),
        None,
        None,
    )))
}

// ── SNS ──────────────────────────────────────────────────────────────────────
// Top inventory → list-topics. Entered topic → list-subscriptions-by-topic for
// the parent topic ARN.
fn sns(app: &App) -> Result<Option<Target>, String> {
    use crate::sns::subscriptions::Tab;
    let page = &app.sns_state.subscriptions;
    if let Some(topic) = &page.topic {
        let region = topic.arn.split(':').nth(3).unwrap_or_default().to_string();
        // The read behind the tab on screen.
        let (operation, input) = match page.tab {
            Tab::Subscriptions => (
                "sns list-subscriptions-by-topic",
                json!({ "TopicArn": topic.arn }),
            ),
            Tab::AccessPolicy
            | Tab::DeliveryPolicy
            | Tab::DeliveryStatusLogging
            | Tab::Encryption => ("sns get-topic-attributes", json!({ "TopicArn": topic.arn })),
            Tab::DataProtectionPolicy => (
                "sns get-data-protection-policy",
                json!({ "ResourceArn": topic.arn }),
            ),
            Tab::Tags => (
                "sns list-tags-for-resource",
                json!({ "ResourceArn": topic.arn }),
            ),
        };
        return Ok(Some(view(
            operation,
            input,
            None,
            Some(scope_resource(
                ResourceKind::Topic,
                &topic.name,
                &topic.arn,
                &region,
            )),
        )));
    }
    Ok(Some(view("sns list-topics", json!({}), None, None)))
}

// ── Secrets Manager ───────────────────────────────────────────────────────────
// Top inventory → list-secrets, unscoped. Entered secret: Versions →
// list-secret-version-ids; Replication and Tags are tables taken from the
// parent DescribeSecret, so they map to describe-secret. Both are scoped by the
// full secret ARN. The summary panes → None (the row command is describe-secret
// for the entered secret). Never a secret-value command.
fn secrets(app: &App) -> Result<Option<Target>, String> {
    use crate::secretsmanager::detail::Tab;
    let detail = &app.secretsmanager_state.detail;
    if let Some(secret) = &detail.source {
        let region = secret.arn.split(':').nth(3).unwrap_or_default().to_string();
        let scope = Some(scope_resource(
            ResourceKind::Secret,
            &secret.name,
            &secret.arn,
            &region,
        ));
        let input = json!({ "SecretId": secret.arn });
        return match detail.view().map(|v| v.tab).unwrap_or_default() {
            Tab::Versions => Ok(Some(view(
                "secretsmanager list-secret-version-ids",
                input,
                None,
                scope,
            ))),
            Tab::Replication | Tab::Tags => Ok(Some(view(
                "secretsmanager describe-secret",
                input,
                None,
                scope,
            ))),
            Tab::Overview | Tab::Rotation => Ok(None),
        };
    }
    Ok(Some(view(
        "secretsmanager list-secrets",
        json!({}),
        None,
        None,
    )))
}

// ── RDS ────────────────────────────────────────────────────────────────────────
// Databases table → describe-db-instances with no DBInstanceIdentifier (the whole
// collection). Entered database: the Tags tab → list-tags-for-resource scoped by
// the full ARN; the summary tabs → None (the row command describes the instance).
// Snapshots table → describe-db-snapshots of the Region (the list also reads
// the cluster snapshots, which one command cannot). Entered snapshot: that
// snapshot by its kind; its Tags come with it.
fn rds_snapshots(app: &App) -> Target {
    match app.rds_snapshots_state.view.as_ref().map(|v| &v.source) {
        Some(s) if s.cluster => view(
            "rds describe-db-cluster-snapshots",
            json!({ "DBClusterSnapshotIdentifier": s.id }),
            None,
            None,
        ),
        Some(s) => view(
            "rds describe-db-snapshots",
            json!({ "DBSnapshotIdentifier": s.id }),
            None,
            None,
        ),
        None => view("rds describe-db-snapshots", json!({}), None, None),
    }
}

fn rds(app: &App) -> Result<Option<Target>, String> {
    use crate::rds::detail::Tab;
    let detail = &app.rds_state.detail;
    if let Some(instance) = &detail.source {
        if detail.view().map(|v| v.tab) != Some(Tab::Tags) {
            return Ok(None);
        }
        let region = instance
            .arn
            .split(':')
            .nth(3)
            .unwrap_or_default()
            .to_string();
        return Ok(Some(view(
            "rds list-tags-for-resource",
            json!({ "ResourceName": instance.arn }),
            None,
            Some(scope_resource(
                ResourceKind::Database,
                &instance.identifier,
                &instance.arn,
                &region,
            )),
        )));
    }
    Ok(Some(view(
        "rds describe-db-instances",
        json!({}),
        None,
        None,
    )))
}

// ── EventBridge ───────────────────────────────────────────────────────────────
// Event buses table → list-event-buses. Entered bus: its rules table →
// list-rules for that bus; Permissions → describe-event-bus, Archives →
// list-archives, Replays → list-replays. Entered rule: Targets → list-targets-by-rule, Tags →
// list-tags-for-resource by rule ARN, other tabs → describe-rule.
fn eventbridge(app: &App) -> Target {
    use crate::eventbridge::{BusTab, BusView, Tab};
    match &app.eventbridge_state.bus {
        None => view("events list-event-buses", json!({}), None, None),
        Some(BusView {
            bus,
            rule: None,
            tab,
            ..
        }) => match tab {
            BusTab::Rules => view(
                "events list-rules",
                json!({ "EventBusName": bus.name }),
                None,
                None,
            ),
            BusTab::Permissions => view(
                "events describe-event-bus",
                json!({ "Name": bus.name }),
                None,
                None,
            ),
            BusTab::Archives => view(
                "events list-archives",
                json!({ "EventSourceArn": bus.arn }),
                None,
                None,
            ),
            BusTab::Replays => view("events list-replays", json!({}), None, None),
        },
        Some(BusView {
            bus,
            rule: Some(rule),
            ..
        }) => match rule.tab {
            Tab::Targets => view(
                "events list-targets-by-rule",
                json!({ "Rule": rule.source.name, "EventBusName": bus.name }),
                None,
                None,
            ),
            Tab::Tags => view(
                "events list-tags-for-resource",
                json!({ "ResourceARN": rule.source.arn }),
                None,
                None,
            ),
            _ => view(
                "events describe-rule",
                json!({ "Name": rule.source.name, "EventBusName": bus.name }),
                None,
                None,
            ),
        },
    }
}

// ── VPC ────────────────────────────────────────────────────────────────────────
// VPCs table → describe-vpcs with no VpcIds. Entered VPC: Flow logs → its
// flow logs; no other tab is a table.
fn vpc(app: &App) -> Result<Option<Target>, String> {
    let state = &app.vpc_state;
    match &state.current_vpc {
        Some(id) if state.detail_tab == crate::ui::vpc::DetailTab::FlowLogs => {
            Ok(Some(flow_logs(id)))
        }
        _ => Ok(Some(view("ec2 describe-vpcs", json!({}), None, None))),
    }
}

// ── EC2 ────────────────────────────────────────────────────────────────────────
// Instances table → describe-instances with no InstanceIds. The view's state
// filter is a CLIENT-side filter over already-loaded rows, NOT a server-side AWS
// Filter, so it is deliberately not translated into a `--filters` argument (that
// would silently change the command's meaning). Entered instance: each tab → the
// read behind it, scoped to the instance (Security to its groups once read);
// Monitoring is charts → None.
fn ec2(app: &App) -> Result<Option<Target>, String> {
    use crate::ui::ec2::DetailTab;
    let Some(instance) = &app.ec2_state.current_instance else {
        return Ok(Some(view("ec2 describe-instances", json!({}), None, None)));
    };
    let attached = || json!({"Filters":[{"Name":"attachment.instance-id","Values":[instance]}]});
    let (operation, input) = match app.ec2_state.detail_tab {
        DetailTab::Details => (
            "ec2 describe-instances",
            json!({ "InstanceIds": [instance] }),
        ),
        DetailTab::StatusAndAlarms => (
            "ec2 describe-instance-status",
            json!({ "InstanceIds": [instance], "IncludeAllInstances": true }),
        ),
        DetailTab::Monitoring => return Ok(None),
        DetailTab::Security => {
            let Some(detail) = app.ec2_state.detail.detail() else {
                return Ok(None);
            };
            let groups: Vec<&str> = detail
                .security_groups
                .iter()
                .map(|(id, _)| id.as_str())
                .collect();
            if groups.is_empty() {
                return Ok(None);
            }
            (
                "ec2 describe-security-group-rules",
                json!({"Filters":[{"Name":"group-id","Values":groups}]}),
            )
        }
        DetailTab::Networking => ("ec2 describe-network-interfaces", attached()),
        DetailTab::Storage => ("ec2 describe-volumes", attached()),
        DetailTab::Tags => (
            "ec2 describe-tags",
            json!({"Filters":[{"Name":"resource-id","Values":[instance]}]}),
        ),
    };
    Ok(Some(view(operation, input, None, None)))
}

// ── ELB ────────────────────────────────────────────────────────────────────────
// Load balancers table → describe-load-balancers. Entered load balancer: each
// tab → the read behind it, scoped to the load balancer ARN; Monitoring is
// charts → None.
fn load_balancers(app: &App) -> Option<Target> {
    use crate::elb::load_balancers::Tab;
    let Some(lb) = app.load_balancers_state.view.as_ref() else {
        return Some(view("elbv2 describe-load-balancers", json!({}), None, None));
    };
    let arn = &lb.source.arn;
    let (operation, input) = match lb.tab {
        Tab::Listeners => (
            "elbv2 describe-listeners",
            json!({ "LoadBalancerArn": arn }),
        ),
        Tab::Rules => {
            let rows = lb.rules.filtered();
            let selected = lb
                .rules
                .rows
                .get_selected(&rows)
                .map(|r| r.listener_arn.clone());
            match selected.or_else(|| rows.first().map(|r| r.listener_arn.clone())) {
                Some(listener) => ("elbv2 describe-rules", json!({ "ListenerArn": listener })),
                None => (
                    "elbv2 describe-listeners",
                    json!({ "LoadBalancerArn": arn }),
                ),
            }
        }
        Tab::NetworkMapping => (
            "elbv2 describe-load-balancers",
            json!({ "LoadBalancerArns": [arn] }),
        ),
        Tab::ResourceMap => (
            "elbv2 describe-target-groups",
            json!({ "LoadBalancerArn": arn }),
        ),
        Tab::Security if lb.source.security_groups.is_empty() => return None,
        Tab::Security => (
            "ec2 describe-security-groups",
            json!({ "GroupIds": lb.source.security_groups }),
        ),
        Tab::Monitoring => return None,
        Tab::Attributes => (
            "elbv2 describe-load-balancer-attributes",
            json!({ "LoadBalancerArn": arn }),
        ),
        Tab::Tags => ("elbv2 describe-tags", json!({ "ResourceArns": [arn] })),
    };
    Some(view(operation, input, None, None))
}

// Subnets table → describe-subnets. Entered subnet: Flow logs → its flow
// logs, Route table → the route tables of its VPC, Network ACL → its network
// ACL, CIDR reservations → its reservations, Tags → the subnet itself.
fn subnets(app: &App) -> Target {
    use crate::vpc::subnets::Tab;
    let Some(subnet) = app.subnets_state.view.as_ref() else {
        return view("ec2 describe-subnets", json!({}), None, None);
    };
    let id = &subnet.source.subnet_id;
    match subnet.tab {
        Tab::FlowLogs => flow_logs(id),
        Tab::CidrReservations => view(
            "ec2 get-subnet-cidr-reservations",
            json!({ "SubnetId": id }),
            None,
            None,
        ),
        Tab::RouteTable => view(
            "ec2 describe-route-tables",
            json!({ "Filters": [{ "Name": "vpc-id", "Values": [subnet.source.vpc_id] }] }),
            None,
            None,
        ),
        Tab::NetworkAcl => view(
            "ec2 describe-network-acls",
            json!({ "Filters": [{ "Name": "association.subnet-id", "Values": [id] }] }),
            None,
            None,
        ),
        Tab::Tags => view(
            "ec2 describe-subnets",
            json!({ "SubnetIds": [id] }),
            None,
            None,
        ),
    }
}

/// The flow logs of the VPC or subnet `id`.
fn flow_logs(id: &str) -> Target {
    view(
        "ec2 describe-flow-logs",
        json!({ "Filter": [{ "Name": "resource-id", "Values": [id] }] }),
        None,
        None,
    )
}

// Foundation models table → list-foundation-models. Entered model → that
// model; its Access pane comes from get-foundation-model-availability.
fn foundation_models(app: &App) -> Target {
    match app.bedrock_state.view.as_ref() {
        Some(model) => view(
            "bedrock get-foundation-model",
            json!({ "modelIdentifier": model.source.model_id }),
            None,
            None,
        ),
        None => view("bedrock list-foundation-models", json!({}), None, None),
    }
}

// Internet gateways table → describe-internet-gateways. Entered gateway:
// its Details and Tags → the gateway itself.
fn internet_gateways(app: &App) -> Target {
    let input = match app.internet_gateways_state.view.as_ref() {
        Some(gateway) => json!({ "InternetGatewayIds": [gateway.source.internet_gateway_id] }),
        None => json!({}),
    };
    view("ec2 describe-internet-gateways", input, None, None)
}

// Endpoints table → describe-vpc-endpoints. Entered endpoint: Subnets → its
// network interfaces once read, Notifications → its connection
// notifications; every other tab → the endpoint itself.
fn vpc_endpoints(app: &App) -> Target {
    use crate::vpc::endpoints::Tab;
    let Some(endpoint) = app.vpc_endpoints_state.view.as_ref() else {
        return view("ec2 describe-vpc-endpoints", json!({}), None, None);
    };
    let interfaces = endpoint
        .read
        .detail()
        .map(|d| d.endpoint.network_interface_ids.clone())
        .unwrap_or_default();
    match endpoint.tab {
        Tab::Notifications => view(
            "ec2 describe-vpc-endpoint-connection-notifications",
            json!({ "Filters": [{ "Name": "vpc-endpoint-id", "Values": [endpoint.source.vpc_endpoint_id] }] }),
            None,
            None,
        ),
        Tab::Subnets if !interfaces.is_empty() => view(
            "ec2 describe-network-interfaces",
            json!({ "NetworkInterfaceIds": interfaces }),
            None,
            None,
        ),
        _ => view(
            "ec2 describe-vpc-endpoints",
            json!({ "VpcEndpointIds": [endpoint.source.vpc_endpoint_id] }),
            None,
            None,
        ),
    }
}

// Transit gateways table → describe-transit-gateways. Entered gateway:
// Attachments → its attachments, Route tables → its route tables; Tags →
// the gateway itself.
fn transit_gateways(app: &App) -> Target {
    use crate::vpc::transit_gateways::Tab;
    let Some(gateway) = app.transit_gateways_state.view.as_ref() else {
        return view("ec2 describe-transit-gateways", json!({}), None, None);
    };
    let id = &gateway.source.transit_gateway_id;
    let of_gateway = json!({ "Filters": [{ "Name": "transit-gateway-id", "Values": [id] }] });
    match gateway.tab {
        Tab::Attachments => view(
            "ec2 describe-transit-gateway-attachments",
            of_gateway,
            None,
            None,
        ),
        Tab::RouteTables => view(
            "ec2 describe-transit-gateway-route-tables",
            of_gateway,
            None,
            None,
        ),
        Tab::Tags => view(
            "ec2 describe-transit-gateways",
            json!({ "TransitGatewayIds": [id] }),
            None,
            None,
        ),
    }
}

// Elastic IP addresses table → describe-addresses. Entered address: its
// Summary and Tags → the address itself.
fn elastic_ips(app: &App) -> Target {
    let input = match app.elastic_ips_state.view.as_ref() {
        Some(address) => json!({ "AllocationIds": [address.source.allocation_id] }),
        None => json!({}),
    };
    view("ec2 describe-addresses", input, None, None)
}

// NAT gateways table → describe-nat-gateways. Entered gateway: every tab →
// the gateway itself.
fn nat_gateways(app: &App) -> Target {
    let input = match app.nat_gateways_state.view.as_ref() {
        Some(gateway) => json!({ "NatGatewayIds": [gateway.source.nat_gateway_id] }),
        None => json!({}),
    };
    view("ec2 describe-nat-gateways", input, None, None)
}

// Clusters table → list-clusters. Entered cluster: each tab table → the
// list of its own collection; Tags → the cluster itself.
/// The clusters, else the list behind the table on screen of the entered
/// cluster.
fn ecs_clusters(app: &App) -> Target {
    use crate::ecs::{Infrastructure, Tab};
    let Some(cluster) = app.ecs_state.view.as_ref() else {
        return view("ecs list-clusters", json!({}), None, None);
    };
    let name = &cluster.source.name;
    let (operation, input) = match (cluster.tab, cluster.infrastructure) {
        (Tab::Services, _) => ("ecs list-services", json!({ "cluster": name })),
        (Tab::Tasks, _) => ("ecs list-tasks", json!({ "cluster": name })),
        (Tab::StoppedTasks, _) => (
            "ecs list-tasks",
            json!({ "cluster": name, "desiredStatus": "STOPPED" }),
        ),
        // The providers of the cluster and its default strategy.
        (Tab::Infrastructure, Infrastructure::CapacityProviders) => {
            ("ecs describe-clusters", json!({ "clusters": [name] }))
        }
        (Tab::Infrastructure, Infrastructure::ContainerInstances) => {
            ("ecs list-container-instances", json!({ "cluster": name }))
        }
        (Tab::Tags, _) => (
            "ecs list-tags-for-resource",
            json!({ "resourceArn": cluster.source.arn }),
        ),
    };
    view(operation, input, None, None)
}

/// The configuration items of the resource, as AWS Config records it once
/// the timeline found it, in the tab's Region: back to the oldest one read,
/// as the CLI otherwise pages through every week Config keeps.
fn config_timeline(app: &App) -> Result<Target, String> {
    use crate::config_timeline::Found;
    let state = &app.config_timeline_state;
    match &state.found {
        Found::Recorded(resource) => {
            let mut input = json!({
                "resourceType": resource.resource_type,
                "resourceId": resource.resource_id,
            });
            let oldest = state
                .table
                .rows
                .items
                .iter()
                .filter_map(|event| event.item.capture_time)
                .min();
            if let Some(oldest) = oldest {
                // A second before it, whole seconds: the oldest one is in.
                let earlier =
                    chrono::DateTime::from_timestamp(oldest.timestamp() - 1, 0).unwrap_or(oldest);
                input["earlierTime"] =
                    json!(earlier.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
            }
            Ok(view(
                "configservice get-resource-config-history",
                input,
                None,
                None,
            ))
        }
        Found::NotRecorded => {
            Err("AWS Config has no record of this resource in this Region".into())
        }
        Found::Unread => Err("The resource is not found in AWS Config yet".into()),
    }
}

// Certificates table → list-certificates. Entered certificate: Tags → its
// tags, every other tab → the certificate itself; never its body or key.
fn acm_certificates(app: &App) -> Target {
    use crate::acm::Tab;
    let Some(certificate) = app.acm_state.view.as_ref() else {
        return view("acm list-certificates", json!({}), None, None);
    };
    let arn = &certificate.source.arn;
    let operation = match certificate.tab {
        Tab::Tags => "acm list-tags-for-certificate",
        Tab::Domains | Tab::Resources => "acm describe-certificate",
    };
    view(operation, json!({ "CertificateArn": arn }), None, None)
}

// Caches table → every cluster, with its nodes. Entered cache: Tags → its
// tags; else the replication group or the cluster itself.
fn elasticache_caches(app: &App) -> Target {
    use crate::elasticache::Tab;
    let Some(cache) = app.elasticache_state.view.as_ref() else {
        let input = json!({ "ShowCacheNodeInfo": true });
        return view("elasticache describe-cache-clusters", input, None, None);
    };
    let source = &cache.source;
    let (operation, input) = match (cache.tab, source.group) {
        (Tab::Tags, _) => (
            "elasticache list-tags-for-resource",
            json!({ "ResourceName": source.arn }),
        ),
        (Tab::Backups, group) => (
            "elasticache describe-snapshots",
            if group {
                json!({ "ReplicationGroupId": source.name })
            } else {
                json!({ "CacheClusterId": source.name })
            },
        ),
        (Tab::ServiceUpdates, group) => (
            "elasticache describe-update-actions",
            if group {
                json!({ "ReplicationGroupIds": [source.name] })
            } else {
                json!({ "CacheClusterIds": [source.name] })
            },
        ),
        (Tab::NetworkAndSecurity, _) if !source.subnet_group.is_empty() => (
            "elasticache describe-cache-subnet-groups",
            json!({ "CacheSubnetGroupName": source.subnet_group }),
        ),
        (
            Tab::Nodes
            | Tab::Shards
            | Tab::NetworkAndSecurity
            | Tab::Logs
            | Tab::MaintenanceAndBackups,
            true,
        ) => (
            "elasticache describe-replication-groups",
            json!({ "ReplicationGroupId": source.name }),
        ),
        (
            Tab::Nodes
            | Tab::Shards
            | Tab::NetworkAndSecurity
            | Tab::Logs
            | Tab::MaintenanceAndBackups,
            false,
        ) => (
            "elasticache describe-cache-clusters",
            json!({ "CacheClusterId": source.name, "ShowCacheNodeInfo": true }),
        ),
    };
    view(operation, input, None, None)
}

// Groups table → every group. Entered group: Lifecycle hooks, Warm pool, Activity and Instance
// refresh → their own read;
// else that group, by name.
fn autoscaling_groups(app: &App) -> Target {
    use crate::autoscaling::Tab;
    let Some(group) = app.autoscaling_state.view.as_ref() else {
        return view(
            "autoscaling describe-auto-scaling-groups",
            json!({}),
            None,
            None,
        );
    };
    let name = &group.source.name;
    let (operation, input) = match group.tab {
        Tab::Hooks => (
            "autoscaling describe-lifecycle-hooks",
            json!({ "AutoScalingGroupName": name }),
        ),
        Tab::WarmPool => (
            "autoscaling describe-warm-pool",
            json!({ "AutoScalingGroupName": name }),
        ),
        Tab::Activity => (
            "autoscaling describe-scaling-activities",
            json!({ "AutoScalingGroupName": name }),
        ),
        Tab::Refreshes => (
            "autoscaling describe-instance-refreshes",
            json!({ "AutoScalingGroupName": name }),
        ),
        Tab::Instances | Tab::Tags => (
            "autoscaling describe-auto-scaling-groups",
            json!({ "AutoScalingGroupNames": [name] }),
        ),
    };
    view(operation, input, None, None)
}

// Distributions table → list-distributions. Entered distribution: Tags → its
// tags, Invalidations → its invalidations, every other tab → the distribution
// itself.
fn cloudfront_distributions(app: &App) -> Target {
    use crate::cloudfront::Tab;
    let Some(distribution) = app.cloudfront_state.view.as_ref() else {
        return view("cloudfront list-distributions", json!({}), None, None);
    };
    let source = &distribution.source;
    match distribution.tab {
        Tab::Tags => view(
            "cloudfront list-tags-for-resource",
            json!({ "Resource": source.arn }),
            None,
            None,
        ),
        Tab::Invalidations => view(
            "cloudfront list-invalidations",
            json!({ "DistributionId": source.id }),
            None,
            None,
        ),
        Tab::Origins | Tab::OriginGroups | Tab::Behaviors | Tab::ErrorPages => view(
            "cloudfront get-distribution",
            json!({ "Id": source.id }),
            None,
            None,
        ),
    }
}

// Volumes table → describe-volumes. Entered volume: Status checks, Events
// and Actions → its status; else the volume itself.
fn ebs_volumes(app: &App) -> Target {
    use crate::ebs::Tab;
    let Some(volume) = app.ebs_state.view.as_ref() else {
        return view("ec2 describe-volumes", json!({}), None, None);
    };
    let ids = json!({ "VolumeIds": [volume.source.id] });
    let operation = match volume.tab {
        Tab::Checks | Tab::Events | Tab::Actions => "ec2 describe-volume-status",
        Tab::Attachments | Tab::Tags => "ec2 describe-volumes",
    };
    view(operation, ids, None, None)
}

// AMIs table → describe-images of the AMIs the account owns. Entered AMI:
// Permissions → who may launch it; else the AMI itself.
fn ec2_images(app: &App) -> Target {
    use crate::ami::Tab;
    let Some(image) = app.ami_state.view.as_ref() else {
        return view(
            "ec2 describe-images",
            json!({ "Owners": ["self"] }),
            None,
            None,
        );
    };
    match image.tab {
        Tab::Permissions => view(
            "ec2 describe-image-attribute",
            json!({ "ImageId": image.source.id, "Attribute": "launchPermission" }),
            None,
            None,
        ),
        Tab::Storage | Tab::Tags => view(
            "ec2 describe-images",
            json!({ "ImageIds": [image.source.id] }),
            None,
            None,
        ),
    }
}

// Snapshots table → describe-snapshots of the snapshots the account owns.
// Entered snapshot: Permissions → who may create a volume from it; else the
// snapshot itself.
fn ec2_snapshots(app: &App) -> Target {
    use crate::snapshots::Tab;
    let Some(snapshot) = app.snapshots_state.view.as_ref() else {
        return view(
            "ec2 describe-snapshots",
            json!({ "OwnerIds": ["self"] }),
            None,
            None,
        );
    };
    match snapshot.tab {
        Tab::Permissions => view(
            "ec2 describe-snapshot-attribute",
            json!({ "SnapshotId": snapshot.source.id, "Attribute": "createVolumePermission" }),
            None,
            None,
        ),
        Tab::Tags => view(
            "ec2 describe-snapshots",
            json!({ "SnapshotIds": [snapshot.source.id] }),
            None,
            None,
        ),
    }
}

// Web ACLs table → list-web-acls of the Region. Entered web ACL: Rules →
// the web ACL itself, Associated resources → its load balancers, Tags →
// its tags; a CloudFront one in us-east-1. Never a change.
fn waf_web_acls(app: &App) -> Target {
    use crate::waf::Tab;
    let Some(acl) = app.waf_state.view.as_ref() else {
        let input = json!({ "Scope": rusticity_core::waf::REGIONAL });
        return view("wafv2 list-web-acls", input, None, None);
    };
    let source = &acl.source;
    let global = source.scope == rusticity_core::waf::CLOUDFRONT;
    let region = global.then(|| "us-east-1".to_string());
    let (operation, input) = match acl.tab {
        Tab::Rules | Tab::FirewallManager | Tab::Bodies => (
            "wafv2 get-web-acl",
            json!({ "Name": source.name, "Scope": source.scope, "Id": source.id }),
        ),
        Tab::Resources if global => (
            "cloudfront list-distributions-by-web-acl-id",
            json!({ "WebACLId": source.arn }),
        ),
        Tab::Resources => (
            "wafv2 list-resources-for-web-acl",
            json!({ "WebACLArn": source.arn, "ResourceType": "APPLICATION_LOAD_BALANCER" }),
        ),
        Tab::Logging => (
            "wafv2 get-logging-configuration",
            json!({ "ResourceArn": source.arn }),
        ),
        Tab::Tags => (
            "wafv2 list-tags-for-resource",
            json!({ "ResourceARN": source.arn }),
        ),
    };
    view(operation, input, region, None)
}

// AWS accounts table → list-accounts, in the Region that answers for the
// organization. Entered account: Policies → its service control policies;
// Tags → its tags. Never a move, close, invite or attach.
fn organizations_accounts(app: &App) -> Target {
    use crate::organizations::Tab;
    let home = rusticity_core::organizations::home_region(&app.aws.config.region);
    let region = Some(home.to_string());
    let Some(account) = app.organizations_state.view.as_ref() else {
        return view("organizations list-accounts", json!({}), region, None);
    };
    let id = &account.source.id;
    let (operation, input) = match account.tab {
        Tab::Policies => (
            "organizations list-policies-for-target",
            json!({ "TargetId": id, "Filter": "SERVICE_CONTROL_POLICY" }),
        ),
        Tab::Tags => (
            "organizations list-tags-for-resource",
            json!({ "ResourceId": id }),
        ),
    };
    view(operation, input, region, None)
}

// HyperPod clusters table → list-clusters. Entered cluster: Nodes → its
// nodes; Tags → its tags; else the cluster itself. Never a node action.
fn hyperpod_clusters(app: &App) -> Target {
    use crate::hyperpod::Tab;
    let Some(cluster) = app.hyperpod_state.view.as_ref() else {
        return view("sagemaker list-clusters", json!({}), None, None);
    };
    let source = &cluster.source;
    let (operation, input) = match cluster.tab {
        Tab::Groups | Tab::Restricted => (
            "sagemaker describe-cluster",
            json!({ "ClusterName": source.name }),
        ),
        Tab::Nodes => (
            "sagemaker list-cluster-nodes",
            json!({ "ClusterName": source.name }),
        ),
        Tab::Tags => ("sagemaker list-tags", json!({ "ResourceArn": source.arn })),
    };
    view(operation, input, None, None)
}

// Endpoints table → list-endpoints. Entered endpoint: Variants → the
// endpoint itself, shadow variants included; Tags → its tags. Never an invoke.
fn sagemaker_endpoints(app: &App) -> Target {
    use crate::sagemaker::Tab;
    let Some(endpoint) = app.sagemaker_state.view.as_ref() else {
        return view("sagemaker list-endpoints", json!({}), None, None);
    };
    let source = &endpoint.source;
    let (operation, input) = match endpoint.tab {
        Tab::Variants | Tab::Shadow => (
            "sagemaker describe-endpoint",
            json!({ "EndpointName": source.name }),
        ),
        Tab::Tags => ("sagemaker list-tags", json!({ "ResourceArn": source.arn })),
    };
    view(operation, input, None, None)
}

// Identities table → list-email-identities. Entered identity: Tags → its
// tags; else the identity itself. Never a message or a policy.
fn ses_identities(app: &App) -> Target {
    use crate::ses::Tab;
    let Some(identity) = app.ses_state.view.as_ref() else {
        return view("sesv2 list-email-identities", json!({}), None, None);
    };
    let source = &identity.source;
    let (operation, input) = match identity.tab {
        Tab::Records => (
            "sesv2 get-email-identity",
            json!({ "EmailIdentity": source.name }),
        ),
        Tab::Tags => (
            "sesv2 list-tags-for-resource",
            json!({ "ResourceArn": source.arn }),
        ),
    };
    view(operation, input, None, None)
}

// Clusters table → describe-clusters. Entered cluster: Audit logging → its
// logging status; else the cluster itself. Never a password or a query.
fn redshift_clusters(app: &App) -> Target {
    use crate::redshift::Tab;
    let Some(cluster) = app.redshift_state.view.as_ref() else {
        return view("redshift describe-clusters", json!({}), None, None);
    };
    let id = json!({ "ClusterIdentifier": cluster.source.id });
    let (operation, input) = match cluster.tab {
        Tab::Logging => ("redshift describe-logging-status", id),
        Tab::Snapshots => ("redshift describe-cluster-snapshots", id),
        Tab::Datashares => (
            "redshift describe-data-shares-for-producer",
            json!({ "ProducerArn": cluster.source.namespace_arn }),
        ),
        Tab::Nodes | Tab::Roles | Tab::Tags => ("redshift describe-clusters", id),
    };
    view(operation, input, None, None)
}

// ETL jobs table → get-jobs. Entered job: Runs → its latest runs; Schedules
// → the triggers that start it; Tags → its tags. Never an argument, a script or a run.
fn glue_jobs(app: &App) -> Target {
    use crate::glue::Tab;
    let Some(job) = app.glue_state.view.as_ref() else {
        return view("glue get-jobs", json!({}), None, None);
    };
    let source = &job.source;
    let (operation, input) = match job.tab {
        Tab::Runs => ("glue get-job-runs", json!({ "JobName": source.name })),
        Tab::Schedules => (
            "glue get-triggers",
            json!({ "DependentJobName": source.name }),
        ),
        Tab::Tags => ("glue get-tags", json!({ "ResourceArn": source.arn })),
    };
    view(operation, input, None, None)
}

// Workgroups table → list-work-groups. Entered workgroup: Recent queries →
// its query IDs; Saved queries → their IDs; Tags → its tags. Never a query's text, a result or a run.
fn athena_workgroups(app: &App) -> Target {
    use crate::athena::Tab;
    let Some(workgroup) = app.athena_state.view.as_ref() else {
        return view("athena list-work-groups", json!({}), None, None);
    };
    let source = &workgroup.source;
    let (operation, input) = match workgroup.tab {
        Tab::Queries => (
            "athena list-query-executions",
            json!({ "WorkGroup": source.name }),
        ),
        Tab::Saved => (
            "athena list-named-queries",
            json!({ "WorkGroup": source.name }),
        ),
        Tab::Tags => (
            "athena list-tags-for-resource",
            json!({ "ResourceARN": source.arn }),
        ),
    };
    view(operation, input, None, None)
}

// Domains table → list-domain-names. Entered domain: Tags → its tags;
// else the domain itself. Never an index, a document or a change.
fn opensearch_domains(app: &App) -> Target {
    use crate::opensearch::Tab;
    let Some(domain) = app.opensearch_state.view.as_ref() else {
        return view("opensearch list-domain-names", json!({}), None, None);
    };
    let (operation, input) = match domain.tab {
        Tab::Tags => ("opensearch list-tags", json!({ "ARN": domain.source.arn })),
        Tab::Packages => (
            "opensearch list-packages-for-domain",
            json!({ "DomainName": domain.source.name }),
        ),
        Tab::Endpoints => (
            "opensearch list-vpc-endpoints-for-domain",
            json!({ "DomainName": domain.source.name }),
        ),
        Tab::Cluster | Tab::Logs => (
            "opensearch describe-domain",
            json!({ "DomainName": domain.source.name }),
        ),
    };
    view(operation, input, None, None)
}

// Firehose streams table → list-delivery-streams. Entered stream: Tags →
// its tags; else the stream itself. Never a record.
fn firehose_streams(app: &App) -> Target {
    use crate::firehose::Tab;
    let Some(stream) = app.firehose_state.view.as_ref() else {
        return view("firehose list-delivery-streams", json!({}), None, None);
    };
    let name = json!({ "DeliveryStreamName": stream.source.name });
    let operation = match stream.tab {
        Tab::Tags => "firehose list-tags-for-delivery-stream",
        Tab::Destinations => "firehose describe-delivery-stream",
    };
    view(operation, name, None, None)
}

// Build projects table → list-projects. Entered project: Build history →
// its latest builds; Batch history → its latest batch builds; Project details, Build triggers and Tags → the
// project itself. Entered build: Reports → its reports; else the build
// itself. Never a test case or a log. Never a start, a log or an
// environment variable.
fn codebuild_projects(app: &App) -> Target {
    use crate::codebuild::Tab;
    let Some(project) = app.codebuild_state.view.as_ref() else {
        return view("codebuild list-projects", json!({}), None, None);
    };
    let name = &project.source.name;
    if let Some(build) = &project.build {
        use crate::codebuild::BuildTab;
        let reports = build.read.detail().map(|page| {
            let arns = page.reports.as_deref().unwrap_or_default();
            arns.iter().map(|r| r.arn.clone()).collect::<Vec<_>>()
        });
        return match (build.tab, reports) {
            (BuildTab::Reports, Some(arns)) if !arns.is_empty() => view(
                "codebuild batch-get-reports",
                json!({ "reportArns": arns }),
                None,
                None,
            ),
            _ => view(
                "codebuild batch-get-builds",
                json!({ "ids": [build.id] }),
                None,
                None,
            ),
        };
    }
    let (operation, input) = match project.tab {
        Tab::Builds => (
            "codebuild list-builds-for-project",
            json!({ "projectName": name, "sortOrder": "DESCENDING" }),
        ),
        Tab::Batches => (
            "codebuild list-build-batches-for-project",
            json!({ "projectName": name, "sortOrder": "DESCENDING" }),
        ),
        Tab::Settings | Tab::Triggers | Tab::Tags => {
            ("codebuild batch-get-projects", json!({ "names": [name] }))
        }
    };
    view(operation, input, None, None)
}

// Connections table → list-connections. Entered connection: Tags → its
// tags. Never a create, authorize or delete.
fn codeconnections_connections(app: &App) -> Target {
    let Some(connection) = app.codeconnections_state.view.as_ref() else {
        return view("codeconnections list-connections", json!({}), None, None);
    };
    view(
        "codeconnections list-tags-for-resource",
        json!({ "ResourceArn": connection.source.arn }),
        None,
        None,
    )
}

// Repositories table → list-repositories. Entered repository: Packages → its
// packages; Tags → its tags. Never a version, asset or token read.
fn codeartifact_repositories(app: &App) -> Target {
    use crate::codeartifact::Tab;
    let Some(repository) = app.codeartifact_state.view.as_ref() else {
        return view("codeartifact list-repositories", json!({}), None, None);
    };
    let source = &repository.source;
    let (operation, input) = match repository.tab {
        Tab::Packages => (
            "codeartifact list-packages",
            json!({
                "domain": source.domain,
                "domainOwner": source.domain_owner,
                "repository": source.name,
            }),
        ),
        Tab::Tags => (
            "codeartifact list-tags-for-resource",
            json!({ "resourceArn": source.arn }),
        ),
    };
    view(operation, input, None, None)
}

// Clusters table → list-clusters. Entered cluster: Instances → its fleets
// when it has them; Steps → its steps; Instances (groups), Bootstrap actions
// and Tags → describe-cluster, which the AWS CLI writes by hand to read the
// cluster with its instance groups and bootstrap actions (it has no
// list-instance-groups or list-bootstrap-actions). Never a step argument, an
// add or a terminate.
fn emr_clusters(app: &App) -> Target {
    use crate::emr::Tab;
    let Some(cluster) = app.emr_state.view.as_ref() else {
        return view("emr list-clusters", json!({}), None, None);
    };
    let input = json!({ "ClusterId": cluster.source.id });
    let fleets = cluster
        .read
        .detail()
        .is_some_and(|d| d.collection == "INSTANCE_FLEET");
    let operation = match cluster.tab {
        Tab::Instances if fleets => "emr list-instance-fleets",
        Tab::Steps => "emr list-steps",
        Tab::Instances | Tab::Bootstrap | Tab::Tags => "emr describe-cluster",
    };
    view(operation, input, None, None)
}

// Brokers table → list-brokers. Entered broker: Users → its users,
// Configurations → the revisions of its current configuration, Tags → its
// tags. Never a password, queue or message read.
fn mq_brokers(app: &App) -> Target {
    use crate::mq::Tab;
    let Some(broker) = app.mq_state.view.as_ref() else {
        return view("mq list-brokers", json!({}), None, None);
    };
    let id = &broker.source.id;
    let (operation, input) = match broker.tab {
        Tab::Users => ("mq list-users", json!({ "BrokerId": id })),
        // The configuration ID comes from the broker read: until it is
        // in, or when the broker has none, the broker itself names it.
        Tab::Configurations => {
            match broker
                .read
                .detail()
                .map(|d| d.configuration_id.as_str())
                .filter(|id| !id.is_empty())
            {
                Some(id) => (
                    "mq list-configuration-revisions",
                    json!({ "ConfigurationId": id }),
                ),
                None => ("mq describe-broker", json!({ "BrokerId": id })),
            }
        }
        Tab::Tags => ("mq list-tags", json!({ "ResourceArn": broker.source.arn })),
    };
    view(operation, input, None, None)
}

// APIs table → list-graphql-apis. Entered API: Data sources → its data
// sources, Functions → its functions, Tags → its tags. Never an API key,
// a schema or a resolver read.
fn appsync_apis(app: &App) -> Target {
    use crate::appsync::Tab;
    let Some(api) = app.appsync_state.view.as_ref() else {
        return view("appsync list-graphql-apis", json!({}), None, None);
    };
    let (operation, input) = match api.tab {
        Tab::DataSources => (
            "appsync list-data-sources",
            json!({ "apiId": api.source.id }),
        ),
        Tab::Functions => ("appsync list-functions", json!({ "apiId": api.source.id })),
        Tab::Tags => (
            "appsync list-tags-for-resource",
            json!({ "resourceArn": api.source.arn }),
        ),
    };
    view(operation, input, None, None)
}

// Clusters table → list-clusters-v2. Entered cluster: Brokers → its
// nodes, Bootstrap servers → its bootstrap brokers, Operations → its
// operations, Tags → its tags. Never a topic, message or secret read.
fn msk_clusters(app: &App) -> Target {
    use crate::msk::Tab;
    let Some(cluster) = app.msk_state.view.as_ref() else {
        return view("kafka list-clusters-v2", json!({}), None, None);
    };
    let arn = &cluster.source.arn;
    let (operation, input) = match cluster.tab {
        Tab::Brokers => ("kafka list-nodes", json!({ "ClusterArn": arn })),
        Tab::Bootstrap => ("kafka get-bootstrap-brokers", json!({ "ClusterArn": arn })),
        Tab::Operations => (
            "kafka list-cluster-operations-v2",
            json!({ "ClusterArn": arn }),
        ),
        Tab::Tags => (
            "kafka list-tags-for-resource",
            json!({ "ResourceArn": arn }),
        ),
    };
    view(operation, input, None, None)
}

// Job queues table → describe-job-queues. Entered queue: Compute
// environments → its compute environments; Jobs → its running jobs (the
// tab reads each status); Tags → the queue itself. Entered job: the job
// itself. Never a submit, cancel or terminate.
fn batch_job_queues(app: &App) -> Target {
    use crate::batch::Tab;
    let Some(queue) = app.batch_state.view.as_ref() else {
        return view("batch describe-job-queues", json!({}), None, None);
    };
    let name = &queue.source.name;
    if let Some(job) = &queue.job {
        return view(
            "batch describe-jobs",
            json!({ "jobs": [job.id] }),
            None,
            None,
        );
    }
    let (operation, input) = match queue.tab {
        Tab::ComputeEnvironments => (
            "batch describe-compute-environments",
            json!({ "computeEnvironments": queue.source.compute_environments }),
        ),
        Tab::Jobs => (
            "batch list-jobs",
            json!({ "jobQueue": name, "jobStatus": "RUNNING" }),
        ),
        Tab::Tags => ("batch describe-job-queues", json!({ "jobQueues": [name] })),
    };
    view(operation, input, None, None)
}

// Services table → list-services. Entered service: Operations → its
// operations, Custom domains → its custom domains, Tags → its tags. Never a
// deployment, a pause or a change.
fn apprunner_services(app: &App) -> Target {
    use crate::apprunner::Tab;
    let Some(service) = app.apprunner_state.view.as_ref() else {
        return view("apprunner list-services", json!({}), None, None);
    };
    let arn = &service.source.arn;
    let (operation, input) = match service.tab {
        Tab::Operations => ("apprunner list-operations", json!({ "ServiceArn": arn })),
        Tab::CustomDomains => (
            "apprunner describe-custom-domains",
            json!({ "ServiceArn": arn }),
        ),
        Tab::Tags => (
            "apprunner list-tags-for-resource",
            json!({ "ResourceArn": arn }),
        ),
    };
    view(operation, input, None, None)
}

// Repositories table → list-repositories. Entered repository: Branches →
// its branches; Pull requests → its open pull requests; Tags → its tags.
// Never a file, commit or diff read.
fn codecommit_repositories(app: &App) -> Target {
    use crate::codecommit::Tab;
    let Some(repository) = app.codecommit_state.view.as_ref() else {
        return view("codecommit list-repositories", json!({}), None, None);
    };
    let source = &repository.source;
    let (operation, input) = match repository.tab {
        Tab::Branches => (
            "codecommit list-branches",
            json!({ "repositoryName": source.name }),
        ),
        Tab::PullRequests => (
            "codecommit list-pull-requests",
            json!({ "repositoryName": source.name, "pullRequestStatus": "OPEN" }),
        ),
        Tab::Triggers => (
            "codecommit get-repository-triggers",
            json!({ "repositoryName": source.name }),
        ),
        Tab::ApprovalRuleTemplates => (
            "codecommit list-associated-approval-rule-templates-for-repository",
            json!({ "repositoryName": source.name }),
        ),
        Tab::Tags => (
            "codecommit list-tags-for-resource",
            json!({ "resourceArn": source.arn }),
        ),
    };
    view(operation, input, None, None)
}

// Findings table → list-findings of the Region's detector (list-detectors
// until a row names it). Entered finding: Resource and Action → the finding
// itself. Never an archive or a change.
fn guardduty_findings(app: &App) -> Target {
    let state = &app.guardduty_state;
    if let Some(finding) = state.view.as_ref() {
        let source = &finding.source;
        return view(
            "guardduty get-findings",
            json!({ "DetectorId": source.detector_id, "FindingIds": [source.id] }),
            None,
            None,
        );
    }
    match state.list.rows.items.first() {
        Some(row) => view(
            "guardduty list-findings",
            json!({
                "DetectorId": row.detector_id,
                "FindingCriteria": { "Criterion": { "service.archived": { "Equals": ["false"] } } },
                "SortCriteria": { "AttributeName": "updatedAt", "OrderBy": "DESC" }
            }),
            None,
            None,
        ),
        None => view("guardduty list-detectors", json!({}), None, None),
    }
}

// Findings table → get-findings with the console's default filters. Entered
// finding: Resources, Remediation and Network → the finding itself by its ID.
// Never an update of a finding or its workflow.
fn securityhub_findings(app: &App) -> Target {
    let equals = |value: &str| json!({ "Value": value, "Comparison": "EQUALS" });
    if let Some(finding) = app.securityhub_state.view.as_ref() {
        return view(
            "securityhub get-findings",
            json!({ "Filters": { "Id": [equals(&finding.source.id)] }, "MaxResults": 1 }),
            None,
            None,
        );
    }
    view(
        "securityhub get-findings",
        json!({
            "Filters": {
                "RecordState": [equals("ACTIVE")],
                "WorkflowStatus": [equals("NEW"), equals("NOTIFIED")]
            },
            "SortCriteria": [{ "Field": "UpdatedAt", "SortOrder": "desc" }],
            "MaxResults": 100
        }),
        None,
        None,
    )
}

// Applications table → list-applications. Entered application: Deployment
// groups → its deployment groups; Deployments → its deployments; Tags → its
// tags. Never a deployment, stop or rollback.
fn codedeploy_applications(app: &App) -> Target {
    use crate::codedeploy::Tab;
    let Some(application) = app.codedeploy_state.view.as_ref() else {
        return view("deploy list-applications", json!({}), None, None);
    };
    let source = &application.source;
    let (operation, input) = match application.tab {
        Tab::DeploymentGroups => (
            "deploy list-deployment-groups",
            json!({ "applicationName": source.name }),
        ),
        Tab::Deployments => (
            "deploy list-deployments",
            json!({ "applicationName": source.name }),
        ),
        Tab::Revisions => (
            "deploy list-application-revisions",
            json!({ "applicationName": source.name, "sortBy": "lastUsedTime", "sortOrder": "descending" }),
        ),
        Tab::Tags => (
            "deploy list-tags-for-resource",
            json!({ "ResourceArn": source.arn }),
        ),
    };
    view(operation, input, None, None)
}

// Task definitions table → list-task-definitions of the active ones.
// Entered family: every tab reads describe-task-definition of its latest
// revision with its tags. Never a register, deregister or run.
fn ecs_task_definitions(app: &App) -> Target {
    let Some(family) = app.ecs_task_definitions_state.view.as_ref() else {
        return view(
            "ecs list-task-definitions",
            json!({ "status": "ACTIVE" }),
            None,
            None,
        );
    };
    view(
        "ecs describe-task-definition",
        json!({ "taskDefinition": family.source.latest_arn, "include": ["TAGS"] }),
        None,
        None,
    )
}

// Policies table → list-policies of every scope. Entered policy:
// Permissions → its default version; Entities attached → its entities;
// Tags → its tags; Policy versions → its versions. Never an attach,
// detach or edit.
fn iam_policies(app: &App) -> Target {
    use crate::iam::policies::Tab;
    let Some(policy) = app.iam_policies_state.view.as_ref() else {
        return view("iam list-policies", json!({ "Scope": "All" }), None, None);
    };
    let source = &policy.source;
    let (operation, input) = match policy.tab {
        Tab::Permissions => (
            "iam get-policy-version",
            json!({ "PolicyArn": source.arn, "VersionId": source.default_version }),
        ),
        Tab::Entities => (
            "iam list-entities-for-policy",
            json!({ "PolicyArn": source.arn }),
        ),
        Tab::Tags => ("iam list-policy-tags", json!({ "PolicyArn": source.arn })),
        Tab::Versions => (
            "iam list-policy-versions",
            json!({ "PolicyArn": source.arn }),
        ),
    };
    view(operation, input, None, None)
}

// Layers table → list-layers. Entered layer: Permissions → the policy of
// its newest version, every other tab → its versions (the Details read
// them too). Never a publish, delete or permission change.
fn lambda_layers(app: &App) -> Target {
    use crate::lambda::layers::Tab;
    let Some(layer) = app.lambda_layers_state.view.as_ref() else {
        return view("lambda list-layers", json!({}), None, None);
    };
    let source = &layer.source;
    let (operation, input) = match (layer.tab, source.latest_version) {
        (Tab::Permissions, Some(version)) => (
            "lambda get-layer-version-policy",
            json!({ "LayerName": source.arn, "VersionNumber": version }),
        ),
        _ => (
            "lambda list-layer-versions",
            json!({ "LayerName": source.arn }),
        ),
    };
    view(operation, input, None, None)
}

// Pipelines table → list-pipelines. Entered pipeline: Stages → its stage
// state, Executions → its latest executions, Triggers, Variables and
// Settings → the pipeline itself, Tags → its tags. Entered execution:
// Timeline → its action runs, Source revisions → the execution itself.
// Never a start, stop, retry or approval.
fn codepipeline_pipelines(app: &App) -> Target {
    use crate::codepipeline::Tab;
    let Some(pipeline) = app.codepipeline_state.view.as_ref() else {
        return view("codepipeline list-pipelines", json!({}), None, None);
    };
    let source = &pipeline.source;
    if let Some(execution) = &pipeline.execution {
        use crate::codepipeline::ExecutionTab;
        let (operation, input) = match execution.tab {
            ExecutionTab::Timeline => (
                "codepipeline list-action-executions",
                json!({
                    "pipelineName": source.name,
                    "filter": { "pipelineExecutionId": execution.id },
                }),
            ),
            ExecutionTab::Revisions => (
                "codepipeline get-pipeline-execution",
                json!({ "pipelineName": source.name, "pipelineExecutionId": execution.id }),
            ),
        };
        return view(operation, input, None, None);
    }
    let (operation, input) = match pipeline.tab {
        Tab::Stages => (
            "codepipeline get-pipeline-state",
            json!({ "name": source.name }),
        ),
        Tab::Executions => (
            "codepipeline list-pipeline-executions",
            json!({
                "pipelineName": source.name,
                "maxResults": rusticity_core::codepipeline::EXECUTIONS,
            }),
        ),
        Tab::Triggers | Tab::Variables | Tab::Settings => {
            ("codepipeline get-pipeline", json!({ "name": source.name }))
        }
        Tab::Tags => (
            "codepipeline list-tags-for-resource",
            json!({ "resourceArn": source.arn }),
        ),
    };
    view(operation, input, None, None)
}

// Data streams table → list-streams. Entered stream: Shards → its shards,
// Enhanced fan-out → its consumers, Data stream sharing → its policy, Tags → its tags; never a record.
fn kinesis_data_streams(app: &App) -> Target {
    use crate::kinesis::Tab;
    let Some(stream) = app.kinesis_state.view.as_ref() else {
        return view("kinesis list-streams", json!({}), None, None);
    };
    let arn = &stream.source.arn;
    let operation = match stream.tab {
        Tab::Shards => "kinesis list-shards",
        Tab::Consumers => "kinesis list-stream-consumers",
        Tab::Sharing => "kinesis get-resource-policy",
        Tab::Tags => "kinesis list-tags-for-resource",
    };
    let input = match stream.tab {
        Tab::Tags | Tab::Sharing => json!({ "ResourceARN": arn }),
        _ => json!({ "StreamARN": arn }),
    };
    view(operation, input, None, None)
}

// User pools table → list-user-pools. Entered pool: App clients → its
// clients (never a secret), Groups → its groups, Identity providers,
// Resource servers and MFA → their own reads, Tags → the pool itself.
fn cognito_user_pools(app: &App) -> Target {
    use crate::cognito::Tab;
    let Some(pool) = app.cognito_state.view.as_ref() else {
        let input = json!({ "MaxResults": 60 });
        return view("cognito-idp list-user-pools", input, None, None);
    };
    let id = &pool.source.id;
    let (operation, input) = match pool.tab {
        Tab::AppClients => (
            "cognito-idp list-user-pool-clients",
            json!({ "UserPoolId": id }),
        ),
        Tab::Groups => ("cognito-idp list-groups", json!({ "UserPoolId": id })),
        Tab::IdentityProviders => (
            "cognito-idp list-identity-providers",
            json!({ "UserPoolId": id }),
        ),
        Tab::ResourceServers => (
            "cognito-idp list-resource-servers",
            json!({ "UserPoolId": id, "MaxResults": 60 }),
        ),
        Tab::Mfa => (
            "cognito-idp get-user-pool-mfa-config",
            json!({ "UserPoolId": id }),
        ),
        Tab::Tags => (
            "cognito-idp describe-user-pool",
            json!({ "UserPoolId": id }),
        ),
    };
    view(operation, input, None, None)
}

// Parameters table → describe-parameters. Entered parameter: the
// parameter itself, by its exact name; never a command that reads a value.
fn ssm_parameters(app: &App) -> Target {
    let input = match app.ssm_state.view.as_ref() {
        Some(parameter) => json!({ "ParameterFilters": [
            { "Key": "Name", "Option": "Equals", "Values": [parameter.source.name] }
        ] }),
        None => json!({}),
    };
    view("ssm describe-parameters", input, None, None)
}

// Metrics table → list-metrics. Entered metric → list-metrics of that one
// metric: its namespace, name and dimensions. Never a put.
fn cw_metrics(app: &App) -> Target {
    let Some(entered) = app.cw_metrics_state.view.as_ref() else {
        return view("cloudwatch list-metrics", json!({}), None, None);
    };
    let m = &entered.source;
    let dimensions: Vec<_> = m
        .dimensions
        .iter()
        .map(|(name, value)| json!({ "Name": name, "Value": value }))
        .collect();
    let input = json!({ "Namespace": m.namespace, "MetricName": m.name, "Dimensions": dimensions });
    view("cloudwatch list-metrics", input, None, None)
}

// Dashboards table → list-dashboards. Entered dashboard: Widgets and Source →
// its body. Never a put or a delete.
fn cw_dashboards(app: &App) -> Target {
    let Some(dashboard) = app.cw_dashboards_state.view.as_ref() else {
        return view("cloudwatch list-dashboards", json!({}), None, None);
    };
    let input = json!({ "DashboardName": dashboard.source.name });
    view("cloudwatch get-dashboard", input, None, None)
}

// Managed nodes table → describe-instance-information. Entered node: each
// tab → the read behind it; never a command that sends, starts or changes.
fn ssm_managed_nodes(app: &App) -> Target {
    use crate::ssm::nodes::Tab;
    let Some(node) = app.ssm_nodes_state.view.as_ref() else {
        return view("ssm describe-instance-information", json!({}), None, None);
    };
    let id = &node.source.id;
    let (operation, input) = match node.tab {
        Tab::Associations => (
            "ssm describe-instance-associations-status",
            json!({ "InstanceId": id }),
        ),
        Tab::Patch => (
            "ssm describe-instance-patch-states",
            json!({ "InstanceIds": [id] }),
        ),
        Tab::RunCommand => (
            "ssm list-command-invocations",
            json!({ "InstanceId": id, "MaxResults": rusticity_core::ssm::nodes::COMMANDS }),
        ),
        Tab::Tags if node.source.is_managed_instance() => (
            "ssm list-tags-for-resource",
            json!({ "ResourceType": "ManagedInstance", "ResourceId": id }),
        ),
        Tab::Tags => (
            "ec2 describe-tags",
            json!({"Filters":[{"Name":"resource-id","Values":[id]}]}),
        ),
    };
    view(operation, input, None, None)
}

/// The zones, else the read behind the tab on screen of the entered zone.
fn hosted_zones(app: &App) -> Target {
    use crate::route53::Tab;
    let Some(zone) = app.route53_state.view.as_ref() else {
        return view("route53 list-hosted-zones", json!({}), None, None);
    };
    let id = &zone.source.id;
    let (operation, input) = match zone.tab {
        Tab::Records => (
            "route53 list-resource-record-sets",
            json!({ "HostedZoneId": id }),
        ),
        Tab::Tags => (
            "route53 list-tags-for-resource",
            json!({ "ResourceType": "hostedzone", "ResourceId": id }),
        ),
    };
    view(operation, input, None, None)
}

fn eks_clusters(app: &App) -> Target {
    use crate::eks::{Compute, Tab};
    let Some(cluster) = app.eks_state.view.as_ref() else {
        return view("eks list-clusters", json!({}), None, None);
    };
    let name = &cluster.source.name;
    let (operation, input) = match (cluster.tab, cluster.compute) {
        (Tab::Compute, Compute::FargateProfiles) => {
            ("eks list-fargate-profiles", json!({ "clusterName": name }))
        }
        (Tab::Compute, _) => ("eks list-nodegroups", json!({ "clusterName": name })),
        (Tab::AddOns, _) => ("eks list-addons", json!({ "clusterName": name })),
        (Tab::Access, Compute::PodIdentityAssociations) => (
            "eks list-pod-identity-associations",
            json!({ "clusterName": name }),
        ),
        (Tab::Access, _) => ("eks list-access-entries", json!({ "clusterName": name })),
        (Tab::UpgradeInsights, _) => ("eks list-insights", json!({ "clusterName": name })),
        (Tab::UpdateHistory, _) => ("eks list-updates", json!({ "name": name })),
        (Tab::Tags, _) => ("eks describe-cluster", json!({ "name": name })),
    };
    view(operation, input, None, None)
}

// Network ACLs table → describe-network-acls. Entered ACL: Subnet
// associations → describe-subnets of its VPC; every other tab → the ACL
// itself.
fn network_acls(app: &App) -> Target {
    use crate::vpc::network_acls::Tab;
    let Some(acl) = app.network_acls_state.view.as_ref() else {
        return view("ec2 describe-network-acls", json!({}), None, None);
    };
    match acl.tab {
        Tab::SubnetAssociations => view(
            "ec2 describe-subnets",
            json!({ "Filters": [{ "Name": "vpc-id", "Values": [acl.source.vpc_id] }] }),
            None,
            None,
        ),
        Tab::InboundRules | Tab::OutboundRules | Tab::Tags => view(
            "ec2 describe-network-acls",
            json!({ "NetworkAclIds": [acl.source.network_acl_id] }),
            None,
            None,
        ),
    }
}

// Route tables table → describe-route-tables. Entered table: the subnet
// associations tables → describe-subnets of its VPC, Route propagation →
// the virtual private gateways of its VPC; every other tab → the table
// itself.
fn route_tables(app: &App) -> Target {
    use crate::vpc::route_tables::Tab;
    let Some(table) = app.route_tables_state.view.as_ref() else {
        return view("ec2 describe-route-tables", json!({}), None, None);
    };
    match table.tab {
        Tab::SubnetAssociations => view(
            "ec2 describe-subnets",
            json!({ "Filters": [{ "Name": "vpc-id", "Values": [table.source.vpc_id] }] }),
            None,
            None,
        ),
        Tab::RoutePropagation => view(
            "ec2 describe-vpn-gateways",
            json!({ "Filters": [{ "Name": "attachment.vpc-id", "Values": [table.source.vpc_id] }] }),
            None,
            None,
        ),
        Tab::Routes | Tab::EdgeAssociations | Tab::Tags => view(
            "ec2 describe-route-tables",
            json!({ "RouteTableIds": [table.source.route_table_id] }),
            None,
            None,
        ),
    }
}

// Security groups table → describe-security-groups. Entered group: each
// tab → the read behind it, scoped to the group.
fn security_groups(app: &App) -> Target {
    use crate::vpc::security_groups::Tab;
    let Some(group) = app.security_groups_state.view.as_ref() else {
        return view("ec2 describe-security-groups", json!({}), None, None);
    };
    let id = &group.source.group_id;
    let (operation, name) = match group.tab {
        Tab::InboundRules | Tab::OutboundRules => ("ec2 describe-security-group-rules", "group-id"),
        Tab::VpcAssociations => ("ec2 describe-security-group-vpc-associations", "group-id"),
        Tab::Tags => ("ec2 describe-tags", "resource-id"),
    };
    view(
        operation,
        json!({ "Filters": [{ "Name": name, "Values": [id] }] }),
        None,
        None,
    )
}

// Target groups table → describe-target-groups. Entered target group: each tab
// → the read behind it, scoped to the target group ARN; Monitoring → None.
fn target_groups(app: &App) -> Option<Target> {
    use crate::elb::target_groups::Tab;
    let Some(tg) = app.target_groups_state.view.as_ref() else {
        return Some(view("elbv2 describe-target-groups", json!({}), None, None));
    };
    let arn = &tg.source.arn;
    let (operation, input) = match tg.tab {
        Tab::Targets => (
            "elbv2 describe-target-health",
            json!({ "TargetGroupArn": arn }),
        ),
        Tab::Monitoring => return None,
        Tab::HealthChecks => (
            "elbv2 describe-target-groups",
            json!({ "TargetGroupArns": [arn] }),
        ),
        Tab::Attributes => (
            "elbv2 describe-target-group-attributes",
            json!({ "TargetGroupArn": arn }),
        ),
        Tab::Tags => ("elbv2 describe-tags", json!({ "ResourceArns": [arn] })),
    };
    Some(view(operation, input, None, None))
}

// ── KMS ────────────────────────────────────────────────────────────────────────
// Top inventory → list-keys. Entered key detail: the Aliases and Tags tabs are
// tables with representable per-key queries (ListAliases / ListResourceTags,
// both scoped by the full key ARN). The General, Rotation and Policy tabs are
// summary/JSON panes → None.
fn kms(app: &App) -> Result<Option<Target>, String> {
    use crate::kms::detail::Tab;
    let detail = &app.kms_state.detail;
    if let Some(source) = &detail.source {
        let key_arn = source.key_arn.clone();
        let region = key_arn.split(':').nth(3).unwrap_or_default().to_string();
        let scope = Some(scope_resource(
            ResourceKind::Key,
            &source.key_id,
            &key_arn,
            &region,
        ));
        let tab = detail.view().map(|v| v.tab).unwrap_or(Tab::General);
        return match tab {
            Tab::Aliases => Ok(Some(view(
                "kms list-aliases",
                json!({ "KeyId": key_arn }),
                None,
                scope,
            ))),
            Tab::Rotations => Ok(Some(view(
                "kms list-key-rotations",
                json!({ "KeyId": key_arn }),
                None,
                scope,
            ))),
            Tab::PublicKey => Ok(Some(view(
                "kms get-public-key",
                json!({ "KeyId": key_arn }),
                None,
                scope,
            ))),
            Tab::Tags => Ok(Some(view(
                "kms list-resource-tags",
                json!({ "KeyId": key_arn }),
                None,
                scope,
            ))),
            // General configuration, Key rotation, Key policy and Regionality
            // come from DescribeKey and the other reads of the page.
            Tab::General | Tab::Rotation | Tab::Policy | Tab::Regionality => Ok(None),
        };
    }
    Ok(Some(view("kms list-keys", json!({}), None, None)))
}

// ── EFS ────────────────────────────────────────────────────────────────────────
// Top inventory → describe-file-systems (no FileSystemId). Entered file system:
//   * Access points → describe-access-points (FileSystemId)
//   * Network (mount targets) → describe-mount-targets (FileSystemId)
//   * Tags → list-tags-for-resource (ResourceId = file system id)
//   * Lifecycle management → describe-lifecycle-configuration (its backup
//     status is a second read, describe-backup-policy)
// The Metered size, Monitoring, File system policy and Replication tabs are
// summary/JSON panes → None.
fn efs(app: &App) -> Result<Option<Target>, String> {
    use crate::ui::efs::DetailTab;
    if let Some(fs_id) = &app.efs_state.current_file_system {
        let fs = app
            .efs_state
            .file_systems
            .items
            .iter()
            .find(|f| &f.file_system_id == fs_id);
        let arn = fs.map(|f| f.file_system_arn.as_str()).unwrap_or_default();
        let scope = Some(scope_resource(ResourceKind::Efs, fs_id, arn, ""));
        return match app.efs_state.detail_tab {
            DetailTab::AccessPoints => Ok(Some(view(
                "efs describe-access-points",
                json!({ "FileSystemId": fs_id }),
                None,
                scope,
            ))),
            DetailTab::Network => Ok(Some(view(
                "efs describe-mount-targets",
                json!({ "FileSystemId": fs_id }),
                None,
                scope,
            ))),
            DetailTab::LifecycleManagement => Ok(Some(view(
                "efs describe-lifecycle-configuration",
                json!({ "FileSystemId": fs_id }),
                None,
                scope,
            ))),
            DetailTab::Tags => Ok(Some(view(
                "efs list-tags-for-resource",
                json!({ "ResourceId": fs_id }),
                None,
                scope,
            ))),
            DetailTab::MeteredSize
            | DetailTab::Monitoring
            | DetailTab::FileSystemPolicy
            | DetailTab::Replication => Ok(None),
        };
    }
    Ok(Some(view(
        "efs describe-file-systems",
        json!({}),
        None,
        None,
    )))
}

// ── FSx ────────────────────────────────────────────────────────────────────────
// Top inventory → describe-file-systems (no FileSystemIds). Entered file system:
//   * Backups → describe-backups with a server-side file-system-id filter (the
//     only entered FSx table with a representable standalone query).
//   * Tags and Updates (administrative actions) are tables assembled FROM the
//     parent DescribeFileSystems response; there is no standalone list API for
//     them, so they are unrepresentable aggregate tables → Err (never a
//     selected-row fall-through).
// The remaining detail tabs are summary panes → None.
fn fsx(app: &App) -> Result<Option<Target>, String> {
    use crate::ui::fsx::DetailTab;
    if let Some(fs_id) = &app.fsx_state.current_file_system {
        let fs = app
            .fsx_state
            .file_systems
            .items
            .iter()
            .find(|f| &f.file_system_id == fs_id);
        let arn = fs.map(|f| f.file_system_arn.as_str()).unwrap_or_default();
        let scope = Some(scope_resource(ResourceKind::Fsx, fs_id, arn, ""));
        return match app.fsx_state.detail_tab {
            DetailTab::DataRepository => Ok(Some(view(
                "fsx describe-data-repository-associations",
                json!({ "Filters": [{ "Name": "file-system-id", "Values": [fs_id] }] }),
                None,
                scope,
            ))),
            DetailTab::StorageVirtualMachines => Ok(Some(view(
                "fsx describe-storage-virtual-machines",
                json!({ "Filters": [{ "Name": "file-system-id", "Values": [fs_id] }] }),
                None,
                scope,
            ))),
            DetailTab::Volumes => Ok(Some(view(
                "fsx describe-volumes",
                json!({ "Filters": [{ "Name": "file-system-id", "Values": [fs_id] }] }),
                None,
                scope,
            ))),
            DetailTab::Backups => Ok(Some(view(
                "fsx describe-backups",
                json!({ "Filters": [{ "Name": "file-system-id", "Values": [fs_id] }] }),
                None,
                scope,
            ))),
            DetailTab::Tags => {
                if arn.is_empty() {
                    return Err(
                        "Refresh the file system to load its ARN before listing tags".into(),
                    );
                }
                Ok(Some(view(
                    "fsx list-tags-for-resource",
                    json!({"ResourceARN":arn}),
                    None,
                    scope,
                )))
            }
            DetailTab::Updates => Ok(Some(view(
                "fsx describe-file-systems",
                json!({"FileSystemIds":[fs_id]}),
                None,
                scope,
            ))),
            DetailTab::NetworkSecurity | DetailTab::Administration => Ok(None),
        };
    }
    Ok(Some(view(
        "fsx describe-file-systems",
        json!({}),
        None,
        None,
    )))
}

// ── S3 ─────────────────────────────────────────────────────────────────────────
// Top inventory → list-buckets (region None; a global list) with the page size
// the list reads, which makes it return each bucket Region. Entered bucket on the
// Objects tab → list-objects-v2 with the bucket's own region override and the same
// Bucket/Prefix/Delimiter the UI backend uses, UNLESS a single object's preview is
// open, or its page — that is a detail view, so we defer to the caller's
// head-object command.
// Other object tabs are detail/summary panes → None.
fn s3(app: &App) -> Result<Option<Target>, String> {
    use crate::ui::s3::ObjectTab;
    let Some(bucket) = &app.s3_state.current_bucket else {
        return Ok(Some(view(
            "s3api list-buckets",
            json!({ "MaxBuckets": rusticity_core::s3::MAX_BUCKETS }),
            None,
            None,
        )));
    };
    if app.s3_state.object_tab != ObjectTab::Objects {
        // Properties / Metadata / Permissions / … are detail panes.
        return Ok(None);
    }
    // An open object preview is a single-object detail; preserve head-object.
    if app.s3_state.object_view.preview.is_some() || app.s3_state.object_page.is_some() {
        return Ok(None);
    }
    let region = app
        .s3_state
        .buckets
        .items
        .iter()
        .find(|item| &item.name == bucket)
        .map(|item| item.region.clone())
        .unwrap_or_default();
    let region = if region.is_empty() || region == "global" {
        None
    } else {
        Some(region)
    };
    // The current prefix (if the user has descended into a folder). The UI object
    // FILTER is a client-side text filter and is deliberately NOT passed as an
    // S3 key prefix — only the navigated prefix stack scopes the request.
    let mut input = json!({ "Bucket": bucket, "Delimiter": "/" });
    if let Some(prefix) = app.s3_state.prefix_stack.last() {
        if !prefix.is_empty() {
            input["Prefix"] = json!(prefix);
        }
    }
    let operation = if app.s3_state.versions.on {
        "s3api list-object-versions"
    } else {
        "s3api list-objects-v2"
    };
    Ok(Some(view(
        operation,
        input,
        region,
        Some(scope_resource(ResourceKind::Bucket, bucket, "", "")),
    )))
}

// ── ECR ────────────────────────────────────────────────────────────────────────
// Top repository list:
//   * Private tab → describe-repositories (no repositoryNames), current region.
//   * Public tab → ecr-public describe-repositories, always us-east-1.
// Entered repository (Private):
//   * The images table → describe-images for the repository WITHOUT imageIds (the
//     whole collection).
//   * An open image's scan detail: the Scanning / Referrers / Replication /
//     Signing tabs are tables scoped to the parent image digest (Replication
//     preserves the source-tag selector when one was chosen); the General
//     information tab is an image summary → None.
// Entered repository on the Public tab has no supported image command → Err.
fn ecr(app: &App) -> Result<Option<Target>, String> {
    use crate::ecr::scan::DetailTab;
    use crate::ui::ecr::Tab;

    if app.ecr_state.current_repository.is_none() {
        return match app.ecr_state.tab {
            Tab::Private => Ok(Some(view(
                "ecr describe-repositories",
                json!({}),
                None,
                None,
            ))),
            Tab::Public => Ok(Some(view(
                "ecr-public describe-repositories",
                json!({}),
                Some("us-east-1".into()),
                None,
            ))),
        };
    }

    let repository = app.ecr_state.current_repository.clone().unwrap();
    if app.ecr_state.tab != Tab::Private {
        if app.ecr_state.scan.view.is_some() {
            return Err("Public ECR image-detail commands are not supported".into());
        }
        return Ok(Some(view(
            "ecr-public describe-images",
            json!({"repositoryName":repository}),
            Some("us-east-1".into()),
            None,
        )));
    }

    // An open image scan view: the detail-table tabs map to digest-scoped APIs.
    if let Some(scan) = &app.ecr_state.scan.view {
        let digest = scan.digest.clone();
        if digest.is_empty() {
            return Err("Image digest unavailable; return to the image list and refresh".into());
        }
        let image_id = json!({ "imageDigest": digest });
        return match scan.tab {
            DetailTab::Scanning => Ok(Some(view(
                "ecr describe-image-scan-findings",
                json!({ "repositoryName": repository, "imageId": image_id }),
                None,
                None,
            ))),
            DetailTab::Referrers => Ok(Some(view(
                "ecr list-image-referrers",
                json!({ "repositoryName": repository, "subjectId": image_id }),
                None,
                None,
            ))),
            DetailTab::Replication => {
                let image_id = match scan.source_tag() {
                    Some(tag) => json!({"imageTag":tag}),
                    None => image_id,
                };
                Ok(Some(view(
                    "ecr describe-image-replication-status",
                    json!({ "repositoryName": repository, "imageId": image_id }),
                    None,
                    None,
                )))
            }
            DetailTab::Signing => Ok(Some(view(
                "ecr describe-image-signing-status",
                json!({ "repositoryName": repository, "imageId": image_id }),
                None,
                None,
            ))),
            // General information is an image summary pane.
            DetailTab::General => Ok(None),
        };
    }

    // The repository page's own sections.
    let name = json!({ "repositoryName": repository });
    let section = match crate::ecr::page::tab(app) {
        crate::ecr::page::RepoTab::Images => None,
        crate::ecr::page::RepoTab::Details => Some((
            "ecr describe-repositories",
            json!({ "repositoryNames": [repository] }),
        )),
        crate::ecr::page::RepoTab::Permissions => Some(("ecr get-repository-policy", name)),
        crate::ecr::page::RepoTab::Lifecycle => Some(("ecr get-lifecycle-policy", name)),
        crate::ecr::page::RepoTab::Tags => {
            let arn = app
                .ecr_state
                .repositories
                .items
                .iter()
                .find(|r| r.name == repository)
                .map(|r| r.arn.clone())
                .filter(|arn| !arn.is_empty())
                .ok_or("Refresh the repository list to load its ARN")?;
            Some(("ecr list-tags-for-resource", json!({ "resourceArn": arn })))
        }
    };
    if let Some((operation, input)) = section {
        return Ok(Some(view(operation, input, None, None)));
    }

    // The images table for the entered repository (no image opened).
    Ok(Some(view(
        "ecr describe-images",
        json!({ "repositoryName": repository }),
        None,
        None,
    )))
}

fn sqs(app: &App) -> Result<Option<Target>, String> {
    use crate::ui::sqs::QueueDetailTab;
    let Some(queue) = &app.sqs_state.current_queue else {
        // The page the list reads: a page-size ListQueues with its prefix.
        let mut input = json!({ "MaxResults": app.sqs_state.queues.page_size.value() });
        if !app.sqs_state.queue_prefix.is_empty() {
            input["QueueNamePrefix"] = json!(app.sqs_state.queue_prefix);
        }
        return Ok(Some(view("sqs list-queues", input, None, None)));
    };
    let row = app
        .sqs_state
        .queues
        .items
        .iter()
        .find(|row| &row.url == queue || &row.name == queue)
        .ok_or("Refresh the entered queue to load its URL")?;
    let queue = &row.url;
    let (host, path) = queue
        .strip_prefix("https://")
        .and_then(|s| s.split_once('/'))
        .ok_or("The queue URL is malformed")?;
    let suffix = if app.aws.config.region.starts_with("cn-") {
        "amazonaws.com.cn"
    } else {
        "amazonaws.com"
    };
    if host != format!("sqs.{}.{suffix}", app.aws.config.region) {
        return Err("The queue URL does not match the active Region's AWS endpoint".into());
    }
    let (account, name) = path.split_once('/').ok_or("The queue URL is malformed")?;
    if account.len() != 12
        || !account.bytes().all(|c| c.is_ascii_digit())
        || name.is_empty()
        || name.contains('/')
    {
        return Err("The queue URL identity is malformed".into());
    }
    let arn = format!(
        "arn:{}:sqs:{}:{account}:{name}",
        crate::console::partition(&app.aws.config.region),
        app.aws.config.region
    );
    let parent = scope_resource(ResourceKind::Queue, name, &arn, &app.aws.config.region);
    match app.sqs_state.detail_tab {
        QueueDetailTab::Tagging => Ok(Some(view("sqs list-queue-tags", json!({"QueueUrl":queue}), None, Some(parent)))),
        QueueDetailTab::LambdaTriggers => {
            if parent.arn.is_empty() { return Err("The entered queue ARN is unavailable".into()); }
            Ok(Some(view("lambda list-event-source-mappings", json!({"EventSourceArn":parent.arn}), None, Some(parent))))
        }
        QueueDetailTab::SnsSubscriptions | QueueDetailTab::EventBridgePipes => Err("This queue table combines discovery with client-side source matching; no single scoped CLI command is available".into()),
        QueueDetailTab::DeadLetterQueueRedriveTasks => {
            if parent.arn.is_empty() { return Err("The entered queue ARN is unavailable".into()); }
            Ok(Some(view("sqs list-message-move-tasks", json!({"SourceArn":parent.arn}), None, Some(parent))))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests;
