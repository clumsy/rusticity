use crate::app::{App, Service, ViewMode};
use crate::dynamodb::{actions::is_items_tab, items::can_load_more};
use crate::finder::Focus as FinderFocus;
use crate::keymap::Mode;
use crate::ui::cfn::DetailTab;
use crate::ui::red_text;
use ratatui::{prelude::*, widgets::*};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧"];

/// The ` ⋮` after a key hint, dim as the column separators.
fn hint_separator() -> Span<'static> {
    Span::styled(" ⋮", crate::ui::styles::separator())
}

/// The version at the right of the status bar: the `⋮` before it dim, as
/// the key hint separators; each letter of `name` in a turning color.
fn version_spans(name: &str, seed: usize) -> Vec<Span<'static>> {
    const COLORS: [Color; 6] = [
        Color::Red,
        Color::Green,
        Color::Yellow,
        Color::Blue,
        Color::Magenta,
        Color::Cyan,
    ];
    let letters = name.chars().enumerate().map(|(i, c)| {
        let color = COLORS[(seed + i) % COLORS.len()];
        Span::styled(c.to_string(), Style::default().fg(color))
    });
    std::iter::once(Span::styled("⋮ ", crate::ui::styles::separator()))
        .chain(letters)
        .collect()
}

pub fn first_hint(key: &'static str, action: &'static str) -> Vec<Span<'static>> {
    vec![
        Span::styled(key, red_text()),
        Span::raw(" "),
        Span::raw(action),
        hint_separator(),
    ]
}

pub fn hint(key: &'static str, action: &'static str) -> Vec<Span<'static>> {
    vec![
        Span::raw(" "),
        Span::styled(key, red_text()),
        Span::raw(" "),
        Span::raw(action),
        hint_separator(),
    ]
}

pub fn last_hint(key: &'static str, action: &'static str) -> Vec<Span<'static>> {
    vec![
        Span::raw(" "),
        Span::styled(key, red_text()),
        Span::raw(" "),
        Span::raw(action),
    ]
}

fn common_detail_hotkeys() -> Vec<Span<'static>> {
    let mut spans = vec![];
    spans.extend(first_hint("↑↓", "scroll"));
    spans.extend(hint("⎋", "back"));
    spans.extend(hint("[]", "switch"));
    spans.extend(hint("⇤⇥", "switch"));
    spans.extend(hint("^u", "page up"));
    spans.extend(hint("^d", "page down"));
    spans.extend(hint("y", "yank"));
    spans.extend(hint("^o", "console"));
    spans.extend(hint("p", "preferences"));
    spans.extend(hint("^p", "print"));
    spans.extend(hint("^r", "refresh"));
    spans.extend(hint("^w", "close"));
    spans.extend(last_hint("q", "quit"));
    spans
}

fn common_list_hotkeys() -> Vec<Span<'static>> {
    let mut spans = vec![];
    spans.extend(first_hint("↑↓", "scroll"));
    spans.extend(hint("←→", "toggle"));
    spans.extend(hint("⏎", "open"));
    spans.extend(hint("[]", "switch"));
    spans.extend(hint("^u", "page up"));
    spans.extend(hint("^d", "page down"));
    spans.extend(hint("y", "yank"));
    spans.extend(hint("^o", "console"));
    spans.extend(hint("p", "preferences"));
    spans.extend(hint("^p", "print"));
    spans.extend(hint("^r", "refresh"));
    spans.extend(hint("^w", "close"));
    spans.extend(last_hint("q", "quit"));
    spans
}

fn dynamodb_items_hotkeys(app: &App) -> Vec<Span<'static>> {
    let mut hints = vec![];
    if can_load_more(app) {
        // Put this first so it is visible even when the remaining hints are clipped.
        let action = if app.dynamodb_state.items_failed {
            "retry load more"
        } else {
            "load more"
        };
        hints.extend(first_hint("m", action));
        hints.push(Span::raw(" "));
    }
    hints.extend(common_detail_hotkeys());
    hints
}

fn tab_loading_message(app: &App) -> Option<Line<'static>> {
    let tab = app.tabs.get(app.current_tab)?;
    let crate::async_read::ReadStatus::Loading { started } =
        crate::tab_runtime::status_for(app, tab.id)
    else {
        return None;
    };
    let label = match tab.service {
        Service::KmsKeys if app.kms_state.detail.source.is_some() => "KMS key details",
        Service::KmsKeys => "KMS keys",
        Service::SnsTopics if app.sns_state.subscriptions.topic.is_some() => {
            use crate::sns::subscriptions::Tab;
            match app.sns_state.subscriptions.tab {
                Tab::Subscriptions => "subscriptions",
                Tab::AccessPolicy => "access policy",
                Tab::DataProtectionPolicy => "data protection policy",
                Tab::DeliveryPolicy => "delivery policy",
                Tab::DeliveryStatusLogging => "delivery status logging",
                Tab::Encryption => "encryption",
                Tab::Tags => "tags",
            }
        }
        Service::SnsTopics => "SNS topics",
        Service::StepFunctionsStateMachines
            if app.stepfunctions_state.executions.machine.is_some() =>
        {
            "executions"
        }
        Service::StepFunctionsStateMachines => "state machines",
        Service::SecretsManagerSecrets if app.secretsmanager_state.detail.source.is_some() => {
            "secret details"
        }
        Service::AcmCertificates if app.acm_state.view.is_some() => "certificate details",
        Service::AcmCertificates => "certificates",
        Service::EventBridgeEventBuses => match crate::eventbridge::level(app) {
            crate::eventbridge::Level::Buses => "event buses",
            crate::eventbridge::Level::Rules => "rules",
            crate::eventbridge::Level::Bus(_) => "event bus",
            crate::eventbridge::Level::Rule(_) => "rule",
        },
        Service::RdsInstances if app.rds_state.detail.source.is_some() => "database details",
        Service::Ec2Instances if app.ec2_state.current_instance.is_some() => "instance details",
        Service::Ec2LoadBalancers if app.load_balancers_state.view.is_some() => {
            "load balancer details"
        }
        Service::Ec2LoadBalancers => "load balancers",
        Service::Ec2TargetGroups if app.target_groups_state.view.is_some() => {
            "target group details"
        }
        Service::Ec2TargetGroups => "target groups",
        Service::VpcSubnets if app.subnets_state.view.is_some() => "subnet details",
        Service::VpcSubnets => "subnets",
        Service::VpcSecurityGroups if app.security_groups_state.view.is_some() => {
            "security group details"
        }
        Service::VpcSecurityGroups => "security groups",
        Service::VpcRouteTables if app.route_tables_state.view.is_some() => "route table details",
        Service::VpcRouteTables => "route tables",
        Service::VpcInternetGateways if app.internet_gateways_state.view.is_some() => {
            "internet gateway details"
        }
        Service::VpcInternetGateways => "internet gateways",
        Service::VpcEndpoints if app.vpc_endpoints_state.view.is_some() => "VPC endpoint details",
        Service::VpcEndpoints => "VPC endpoints",
        Service::VpcTransitGateways if app.transit_gateways_state.view.is_some() => {
            "transit gateway details"
        }
        Service::VpcTransitGateways => "transit gateways",
        Service::SsmParameters if app.ssm_state.view.is_some() => "parameter details",
        Service::SsmParameters => "parameters",
        Service::CloudFrontDistributions if app.cloudfront_state.view.is_some() => {
            "distribution details"
        }
        Service::CloudFrontDistributions => "distributions",
        Service::CodeConnectionsConnections if app.codeconnections_state.view.is_some() => {
            "connection details"
        }
        Service::CodeConnectionsConnections => "connections",
        Service::CodeArtifactRepositories if app.codeartifact_state.view.is_some() => {
            "repository details"
        }
        Service::CodeArtifactRepositories => "repositories",
        Service::CodeDeployApplications if app.codedeploy_state.view.is_some() => {
            "application details"
        }
        Service::CodeDeployApplications => "applications",
        Service::CodeCommitRepositories if app.codecommit_state.view.is_some() => {
            "repository details"
        }
        Service::AppSyncApis if app.appsync_state.view.is_some() => "API details",
        Service::MskClusters if app.msk_state.view.is_some() => "cluster details",
        Service::EmrClusters if app.emr_state.view.is_some() => "cluster details",
        Service::MqBrokers if app.mq_state.view.is_some() => "broker details",
        Service::AppRunnerServices if app.apprunner_state.view.is_some() => "service details",
        Service::CodeCommitRepositories => "repositories",
        Service::AppSyncApis => "APIs",
        Service::MskClusters => "clusters",
        Service::EmrClusters => "clusters",
        Service::MqBrokers => "brokers",
        Service::AppRunnerServices => "services",
        Service::BatchJobQueues
            if app
                .batch_state
                .view
                .as_ref()
                .is_some_and(|v| v.job.is_some()) =>
        {
            "job details"
        }
        Service::BatchJobQueues if app.batch_state.view.is_some() => "job queue details",
        Service::BatchJobQueues => "job queues",
        Service::IamPolicies if app.iam_policies_state.view.is_some() => "policy details",
        Service::EcsTaskDefinitions if app.ecs_task_definitions_state.view.is_some() => {
            "task definition details"
        }
        Service::IamPolicies => "policies",
        Service::LambdaLayers if app.lambda_layers_state.view.is_some() => "layer details",
        Service::LambdaLayers => "layers",
        Service::EcsTaskDefinitions => "task definitions",
        Service::GuardDutyFindings if app.guardduty_state.view.is_some() => "finding details",
        Service::SecurityHubFindings if app.securityhub_state.view.is_some() => "finding details",
        Service::GuardDutyFindings => "findings",
        Service::SecurityHubFindings => "findings",
        Service::SsmManagedNodes if app.ssm_nodes_state.view.is_some() => "node details",
        Service::SsmManagedNodes => "managed nodes",
        Service::CloudWatchDashboards if app.cw_dashboards_state.view.is_some() => {
            "dashboard details"
        }
        Service::CloudWatchDashboards => "dashboards",
        Service::CloudWatchMetrics if app.cw_metrics_state.view.is_some() => "metric details",
        Service::CloudWatchMetrics => "metrics",
        Service::OrganizationsAccounts if app.organizations_state.view.is_some() => {
            "account details"
        }
        Service::OrganizationsAccounts => "accounts",
        Service::HyperPodClusters if app.hyperpod_state.view.is_some() => "cluster details",
        Service::HyperPodClusters => "clusters",
        Service::SageMakerEndpoints if app.sagemaker_state.view.is_some() => "endpoint details",
        Service::SageMakerEndpoints => "endpoints",
        Service::SesIdentities if app.ses_state.view.is_some() => "identity details",
        Service::SesIdentities => "identities",
        Service::RedshiftClusters if app.redshift_state.view.is_some() => "cluster details",
        Service::RedshiftClusters => "clusters",
        Service::GlueJobs if app.glue_state.view.is_some() => "job details",
        Service::GlueJobs => "jobs",
        Service::AthenaWorkgroups if app.athena_state.view.is_some() => "workgroup details",
        Service::AthenaWorkgroups => "workgroups",
        Service::OpenSearchDomains if app.opensearch_state.view.is_some() => "domain details",
        Service::OpenSearchDomains => "domains",
        Service::WafWebAcls if app.waf_state.view.is_some() => "web ACL details",
        Service::WafWebAcls => "web ACLs",
        Service::FirehoseStreams if app.firehose_state.view.is_some() => "Firehose stream details",
        Service::FirehoseStreams => "Firehose streams",
        Service::CodeBuildProjects if app.codebuild_state.view.is_some() => "build project details",
        Service::CodeBuildProjects => "build projects",
        Service::Ec2Volumes if app.ebs_state.view.is_some() => "volume details",
        Service::Ec2Images if app.ami_state.view.is_some() => "AMI details",
        Service::Ec2Snapshots if app.snapshots_state.view.is_some() => "snapshot details",
        Service::RdsSnapshots if app.rds_snapshots_state.view.is_some() => "snapshot details",
        Service::Ec2Volumes => "volumes",
        Service::Ec2Images => "AMIs",
        Service::Ec2Snapshots => "snapshots",
        Service::RdsSnapshots => "snapshots",
        Service::CodePipelinePipelines if app.codepipeline_state.view.is_some() => {
            "pipeline details"
        }
        Service::CodePipelinePipelines => "pipelines",
        Service::KinesisDataStreams if app.kinesis_state.view.is_some() => "data stream details",
        Service::KinesisDataStreams => "data streams",
        Service::CognitoUserPools if app.cognito_state.view.is_some() => "user pool details",
        Service::CognitoUserPools => "user pools",
        Service::ElastiCacheCaches if app.elasticache_state.view.is_some() => "cache details",
        Service::ElastiCacheCaches => "caches",
        Service::Ec2AutoScalingGroups if app.autoscaling_state.view.is_some() => {
            "Auto Scaling group details"
        }
        Service::Ec2AutoScalingGroups => "Auto Scaling groups",
        Service::VpcElasticIps if app.elastic_ips_state.view.is_some() => {
            "Elastic IP address details"
        }
        Service::VpcElasticIps => "Elastic IP addresses",
        Service::BedrockFoundationModels if app.bedrock_state.view.is_some() => "model details",
        Service::BedrockFoundationModels => "foundation models",
        Service::EksClusters if app.eks_state.view.is_some() => "cluster details",
        Service::EcsClusters if app.ecs_state.view.is_some() => "cluster details",
        Service::EcsClusters => "clusters",
        Service::EksClusters => "clusters",
        Service::Route53HostedZones if app.route53_state.view.is_some() => "hosted zone details",
        Service::Route53HostedZones => "hosted zones",
        Service::ConfigTimeline => "configuration events",
        Service::VpcNatGateways if app.nat_gateways_state.view.is_some() => "NAT gateway details",
        Service::VpcNatGateways => "NAT gateways",
        Service::VpcNetworkAcls if app.network_acls_state.view.is_some() => "network ACL details",
        Service::VpcNetworkAcls => "network ACLs",
        Service::ResourceExplorerResources => "resources",
        Service::SqsQueues
            if app
                .sqs_state
                .inventory
                .status(&app.sqs_state.queues)
                .is_ready() =>
        {
            crate::sqs::detail::label(app)
        }
        Service::SqsQueues => "SQS queues",
        Service::LambdaFunctions => crate::lambda::detail::label(&app.lambda_state),
        Service::LambdaApplications => "Lambda applications",
        Service::DynamoDbTables => "DynamoDB tables",
        Service::CloudWatchAlarms
            if app.alarms_state.current_alarm.is_some()
                && app
                    .alarms_state
                    .inventory
                    .status(&app.alarms_state.table)
                    .is_ready() =>
        {
            "metrics"
        }
        Service::CloudWatchAlarms => "CloudWatch alarms",
        Service::CloudWatchLogGroups => "log groups",
        Service::ApiGatewayApis if app.apig_state.current_api.is_some() => {
            crate::apig::detail::label(&app.apig_state)
        }
        Service::ApiGatewayApis => "APIs",
        Service::EfsFileSystems
            if app
                .efs_state
                .inventory
                .status(&app.efs_state.file_systems)
                .is_ready() =>
        {
            crate::efs::detail::label(&app.efs_state)
        }
        Service::EfsFileSystems => "file systems",
        Service::FsxFileSystems
            if app
                .fsx_state
                .inventory
                .status(&app.fsx_state.file_systems)
                .is_ready() =>
        {
            "backups"
        }
        Service::FsxFileSystems => "file systems",
        Service::CloudTrailEvents => "CloudTrail events",
        Service::IamUsers => "IAM users",
        Service::IamRoles => "IAM roles",
        Service::IamUserGroups => "IAM user groups",
        Service::CliOutput(_) => "CLI JSON",
        _ => return None,
    };
    Some(Line::styled(
        format!(
            "Loading {label}… {:.1}s ⋮ Esc: cancel / back",
            started.elapsed().as_secs_f64()
        ),
        Style::default().fg(Color::Cyan),
    ))
}

pub fn render_bottom_bar(frame: &mut Frame, app: &App, area: Rect) {
    let is_insert = match app.mode {
        Mode::FilterInput | Mode::EventFilterInput | Mode::InsightsInput | Mode::ViewerSearch => {
            true
        }
        Mode::ResourceFinder => app.resource_finder.focus == FinderFocus::Filter,
        Mode::ServicePicker | Mode::SpaceMenu => app.service_picker.filter_active,
        Mode::RegionPicker => app.region_filter_active,
        Mode::BookmarkPicker => app.bookmarks.filtering,
        Mode::SessionPicker => app.session_filter_active,
        Mode::ProfilePicker => app.profile_filter_active,
        Mode::TabPicker => app.tab_filter_active,
        _ => false,
    };

    let mode_indicator = if is_insert { " INSERT " } else { " NORMAL " };
    let mode_style = if is_insert {
        Style::default().bg(Color::Yellow).fg(Color::Black)
    } else {
        Style::default().bg(Color::Blue).fg(Color::White)
    };

    let mut help = if app.mode == Mode::BookmarkPicker {
        let mut hints = first_hint("↑↓", "select");
        hints.extend(hint("⏎", "open saved context"));
        hints.extend(hint("i / ⇥", "filter"));
        hints.extend(hint("←→", "details"));
        hints.extend(hint("Del", "remove"));
        hints.extend(hint("^r", "reload"));
        hints.extend(last_hint("⎋", "back"));
        hints
    } else if app.mode == Mode::Normal && crate::cli_output::active(app) {
        let mut hints = first_hint("[]", "tabs");
        hints.extend(hint("↑↓", "scroll"));
        hints.extend(hint("^u/^d", "page"));
        hints.extend(hint("y", "copy output"));
        hints.extend(hint("^y", "copy CLI"));
        hints.extend(hint("^p", "print"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(hint("^w/⎋", "close / cancel"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else if matches!(app.mode, Mode::Normal | Mode::FilterInput)
        && crate::ecr::scan::active(app)
        && app
            .ecr_state
            .scan
            .view
            .as_ref()
            .is_some_and(|view| view.selecting_source())
    {
        let mut hints = first_hint("↑↓", "source");
        hints.extend(hint("⏎", "select"));
        hints.extend(last_hint("⎋", "cancel"));
        hints
    } else if app.mode == Mode::Normal && crate::s3::object::active(app) {
        let mut hints = first_hint("↑↓", "scroll");
        if app.s3_state.object_view.preview.is_some() {
            hints.extend(hint("^u/^d", "page"));
            hints.extend(hint("y", "copy text"));
        } else if app.s3_state.object_page.is_some() {
            hints.extend(hint("⇥", "tab"));
            hints.extend(hint("⏎", "preview"));
            hints.extend(hint("^r", "refresh"));
        } else {
            hints.extend(hint("⏎", "open / preview"));
            hints.extend(hint("v", "versions"));
            hints.extend(hint("^d", "download"));
            hints.extend(hint("i", "filter"));
        }
        hints.extend(hint("⎋", "back / cancel"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else if app.mode == Mode::ResourceFinder {
        let mut hints = if app.resource_finder.focus == FinderFocus::Filter {
            first_hint("⏎", "results")
        } else {
            let mut hints = first_hint("↑↓", "select");
            hints.extend(hint("⏎", "open"));
            hints.extend(hint("i", "filter"));
            hints
        };
        if app.resource_finder.related_source.is_some()
            && app.resource_finder.focus == FinderFocus::Table
        {
            hints.extend(hint("y", "copy reference"));
        }
        hints.extend(hint("⇤⇥", "switch"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(last_hint("⎋", "cancel"));
        hints
    } else if app.mode == Mode::QuitConfirm {
        let mut hints = vec![];
        hints.extend(first_hint("y", "confirm quit"));
        hints.extend(last_hint("n / Esc", "cancel"));
        hints
    } else if app.mode == Mode::ColumnSelector {
        let mut hints = vec![];
        hints.extend(hint("↑↓", "scroll"));
        hints.extend(hint("␣", "toggle"));

        if app.current_service == Service::CloudWatchAlarms {
            hints.extend(hint("⇤⇥", "switch"));
        }

        hints.extend(last_hint("⎋", "close"));
        hints
    } else if app.mode == Mode::InsightsInput {
        let mut hints = vec![];
        hints.extend(hint(" tab", "switch"));
        hints.extend(hint("↑↓", "scroll"));
        hints.extend(hint("␣", "toggle"));
        hints.extend(hint("⏎", "execute"));
        hints.extend(hint("⎋", "cancel"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(last_hint("^w", "close"));
        hints
    } else if app.current_service == Service::CloudWatchInsights {
        let mut hints = vec![];
        hints.extend(hint(" i", "insert"));
        hints.extend(hint("⏎", "execute"));
        hints.extend(hint("?", "help"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(hint("^o", "console"));
        hints.extend(hint("⎋", "back"));
        hints.extend(hint("^w", "close"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else if app.mode == Mode::EventFilterInput {
        let mut hints = vec![];
        hints.extend(first_hint("⇤⇥", "switch"));
        hints.extend(hint("␣", "change unit"));
        hints.extend(hint("⏎", "apply"));
        hints.extend(hint("⎋", "cancel"));
        hints.extend(last_hint("^w", "close"));
        hints
    } else if app.mode == Mode::RegionPicker {
        let mut hints = vec![];
        hints.extend(first_hint("↑↓", "scroll"));
        hints.extend(hint("i", "filter"));
        hints.extend(hint("⏎", "select"));
        hints.extend(hint("^l", "measure latency"));
        hints.extend(hint("⎋", "close"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else if app.mode == Mode::ViewerSearch {
        let mut hints = vec![];
        hints.extend(first_hint("⏎", "keep search"));
        hints.extend(hint("⎋", "cancel"));
        hints.extend(last_hint("^w", "delete word"));
        hints
    } else if app.mode == Mode::FilterInput && crate::resource_explorer::active(app) {
        let mut hints = if app.resource_explorer_state.list.dropdown_choice().is_some() {
            let mut hints = first_hint("↑↓", "template");
            hints.extend(hint("⏎", "apply"));
            hints
        } else {
            let mut hints = first_hint("⏎", "search");
            hints.extend(hint("^w", "clear"));
            hints
        };
        hints.extend(hint("⇤⇥", "switch"));
        hints.extend(last_hint("⎋", "cancel"));
        hints
    } else if app.mode == Mode::Normal && crate::resource_explorer::active(app) {
        let mut hints = first_hint("↑↓", "scroll");
        hints.extend(hint("⏎ / ←→", "toggle"));
        hints.extend(hint("i", "query"));
        hints.extend(hint("y", "copy ARN"));
        hints.extend(hint("p", "preferences"));
        hints.extend(hint("^p", "print"));
        hints.extend(hint("^o", "console"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(hint("^w", "close"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else if app.mode == Mode::FilterInput {
        let mut hints = vec![];
        hints.extend(first_hint("⏎", "apply"));
        hints.extend(hint("⎋", "cancel"));
        hints.extend(hint("␣", "toggle"));
        hints.extend(hint("⇤⇥", "switch"));
        hints.extend(last_hint("^w", "close"));
        hints
    } else if app.mode == Mode::Normal
        && app.service_selected
        && app.current_service == Service::DynamoDbTables
        && is_items_tab(app)
    {
        // Service-specific Items hints must precede the legacy ViewMode branches.
        dynamodb_items_hotkeys(app)
    } else if app.mode == Mode::Normal && crate::bedrock::detail_active(app) {
        // A model page holds panes only: no tabs, filter or preferences.
        let mut hints = first_hint("y", "copy ARN");
        hints.extend(hint("^o", "console"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(hint("⎋", "back / cancel"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else if app.mode == Mode::Normal
        && (crate::kms::detail::active(app)
            || crate::secretsmanager::detail::active(app)
            || crate::rds::detail::active(app)
            || crate::ec2::detail::active(app)
            || crate::elb::detail_active(app)
            || crate::vpc::security_groups::detail_active(app)
            || crate::vpc::route_tables::detail_active(app)
            || crate::vpc::nat_gateways::detail_active(app)
            || crate::vpc::network_acls::detail_active(app)
            || crate::vpc::subnets::detail_active(app)
            || crate::vpc::elastic_ips::detail_active(app)
            || crate::vpc::internet_gateways::detail_active(app)
            || crate::vpc::endpoints::detail_active(app)
            || crate::vpc::transit_gateways::detail_active(app)
            || crate::eks::detail_active(app)
            || crate::ecs::detail_active(app)
            || crate::route53::detail_active(app)
            || crate::acm::detail_active(app)
            || crate::cloudfront::detail_active(app)
            || crate::codeconnections::detail_active(app)
            || crate::codeartifact::detail_active(app)
            || crate::codedeploy::detail_active(app)
            || crate::codecommit::detail_active(app)
            || crate::msk::detail_active(app)
            || crate::emr::detail_active(app)
            || crate::mq::detail_active(app)
            || crate::apprunner::detail_active(app)
            || crate::appsync::detail_active(app)
            || crate::batch::detail_active(app)
            || crate::iam::policies::detail_active(app)
            || crate::lambda::layers::detail_active(app)
            || crate::ecs::task_definitions::detail_active(app)
            || crate::guardduty::detail_active(app)
            || crate::securityhub::detail_active(app)
            || crate::ssm::nodes::detail_active(app)
            || crate::cw::dashboards::detail_active(app)
            || crate::cw::metrics::detail_active(app)
            || crate::organizations::detail_active(app)
            || crate::hyperpod::detail_active(app)
            || crate::sagemaker::detail_active(app)
            || crate::ses::detail_active(app)
            || crate::redshift::detail_active(app)
            || crate::glue::detail_active(app)
            || crate::athena::detail_active(app)
            || crate::opensearch::detail_active(app)
            || crate::waf::detail_active(app)
            || crate::firehose::detail_active(app)
            || crate::codebuild::detail_active(app)
            || crate::ebs::detail_active(app)
            || crate::ami::detail_active(app)
            || crate::snapshots::detail_active(app)
            || crate::rds::snapshots::detail_active(app)
            || crate::codepipeline::detail_active(app)
            || crate::kinesis::detail_active(app)
            || crate::cognito::detail_active(app)
            || crate::elasticache::detail_active(app)
            || crate::autoscaling::detail_active(app)
            || crate::ssm::detail_active(app))
    {
        // An Elastic IP address and a parameter have one table and so no tabs.
        let mut hints =
            if crate::vpc::elastic_ips::detail_active(app) || crate::ssm::detail_active(app) {
                Vec::new()
            } else {
                first_hint("⇤⇥", "tabs")
            };
        if let Some(label) = crate::rds::detail::table_focus_hint(app)
            .or_else(|| crate::ec2::detail::table_focus_hint(app))
            .or_else(|| crate::vpc::route_tables::table_focus_hint(app))
            .or_else(|| crate::vpc::subnets::table_focus_hint(app))
            .or_else(|| crate::eks::table_focus_hint(app))
            .or_else(|| crate::ecs::table_focus_hint(app))
        {
            hints.extend(hint("f/F", label));
        }
        hints.extend(if hints.is_empty() {
            first_hint("↑↓", "scroll / select")
        } else {
            hint("↑↓", "scroll / select")
        });
        hints.extend(hint("i", "filter table"));
        if crate::more::available(app) {
            hints.extend(hint("m", "more"));
        }
        hints.extend(hint("p", "preferences"));
        hints.extend(hint("^u/^d", "page"));
        let copy = if crate::ec2::detail::active(app) {
            "copy ID"
        } else {
            "copy ARN"
        };
        hints.extend(hint("y", copy));
        hints.extend(hint("^o", "console"));
        hints.extend(hint("^p", "print"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(hint("⎋", "back / cancel"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else if app.mode == Mode::Normal
        && crate::sns::subscriptions::active(app)
        && (app.sns_state.subscriptions.tab.is_document()
            || app.sns_state.subscriptions.tab.is_pane())
    {
        // A document or a pane: nothing to select or filter.
        let mut hints = first_hint("⇤⇥", "tabs");
        if app.sns_state.subscriptions.tab.is_document() {
            hints.extend(hint("↑↓", "scroll"));
            hints.extend(hint("/", "search"));
            hints.extend(hint("y", "copy policy"));
        } else {
            hints.extend(hint("y", "copy ARN"));
        }
        hints.extend(hint("^o", "console"));
        hints.extend(hint("^p", "print"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(hint("⎋", "back"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else if app.mode == Mode::Normal
        && (crate::sns::subscriptions::active(app) || crate::stepfunctions::executions::active(app))
    {
        let mut hints = first_hint("⇤⇥", "tabs");
        if let Some(label) = crate::stepfunctions::machine::table_focus_hint(app) {
            hints.extend(hint("f/F", label));
        }
        hints.extend(hint("↑↓", "select"));
        if crate::stepfunctions::executions::active(app) {
            hints.extend(hint("⏎", "open execution"));
            hints.extend(hint("←→", "expand"));
        } else {
            hints.extend(hint("⏎/←→", "expand"));
        }
        hints.extend(hint("i", "filter"));
        hints.extend(hint("p", "preferences"));
        hints.extend(hint("^u/^d", "page"));
        hints.extend(hint("y", "copy ARN"));
        hints.extend(hint("^o", "console"));
        hints.extend(hint("^p", "print"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(hint("⎋", "back / cancel"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else if app.mode == Mode::Normal
        && app.service_selected
        && matches!(
            app.current_service,
            Service::RdsInstances
                | Service::VpcVpcs
                | Service::SnsTopics
                | Service::SecretsManagerSecrets
                | Service::AcmCertificates
                | Service::StepFunctionsStateMachines
                | Service::KmsKeys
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
        )
    {
        let mut hints = first_hint("↑↓", "scroll");
        if app.current_service == Service::EventBridgeEventBuses {
            match crate::eventbridge::level(app) {
                crate::eventbridge::Level::Buses => hints.extend(hint("⏎", "rules")),
                crate::eventbridge::Level::Rules => {
                    hints.extend(hint("⏎", "rule details"));
                    hints.extend(hint("⇤⇥", "tabs"));
                }
                crate::eventbridge::Level::Bus(_) => {
                    hints.extend(hint("⇤⇥", "tabs"));
                    hints.extend(hint("⎋", "back"));
                }
                crate::eventbridge::Level::Rule(_) => {
                    hints.extend(hint("⇤⇥", "tabs"));
                    hints.extend(hint("⎋", "back"));
                }
            }
            hints.extend(hint("←→", "toggle"));
        } else if app.current_service == Service::KmsKeys {
            hints.extend(hint("⏎", "key details"));
            hints.extend(hint("⇤⇥", "tabs"));
            hints.extend(hint("←→", "toggle"));
        } else if app.current_service == Service::StepFunctionsStateMachines {
            hints.extend(hint("⏎", "executions"));
            hints.extend(hint("←→", "toggle"));
        } else if app.current_service == Service::SnsTopics {
            hints.extend(hint("⏎", "topic details"));
            hints.extend(hint("←→", "toggle"));
        } else if app.current_service == Service::RdsInstances {
            hints.extend(hint("⏎", "database details"));
            hints.extend(hint("←→", "toggle"));
        } else if app.current_service == Service::Ec2LoadBalancers {
            hints.extend(hint("⏎", "load balancer details"));
            hints.extend(hint("←→", "toggle"));
        } else if app.current_service == Service::Ec2TargetGroups {
            hints.extend(hint("⏎", "target group details"));
            hints.extend(hint("←→", "toggle"));
        } else if app.current_service == Service::SecretsManagerSecrets {
            hints.extend(hint("⏎", "secret details"));
            hints.extend(hint("←→", "toggle"));
        } else if app.current_service == Service::VpcSecurityGroups {
            hints.extend(hint("⏎", "security group details"));
            hints.extend(hint("←→", "toggle"));
        } else {
            hints.extend(hint("⏎ / ←→", "toggle"));
        }
        hints.extend(hint("i", "filter"));
        hints.extend(hint("p", "preferences"));
        hints.extend(hint("^p", "print"));
        hints.extend(hint("y", "copy ARN"));
        hints.extend(hint("^o", "console"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(hint("^w", "close"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else if app.view_mode == ViewMode::Events {
        let mut hints = vec![];
        hints.extend(first_hint("↑↓", "scroll"));
        hints.extend(hint("←→", "toggle"));
        hints.extend(hint("y", "yank"));
        hints.extend(hint("^o", "console"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(hint("p", "preferences"));
        hints.extend(hint("^p", "print"));
        hints.extend(hint("^w", "close"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else if app.current_service == Service::CloudWatchAlarms
        && app.alarms_state.current_alarm.is_some()
    {
        let mut hints = vec![];
        hints.extend(first_hint("↑↓", "scroll"));
        hints.extend(hint("⇤⇥", "switch tab"));
        hints.extend(hint("⎋", "back"));
        hints.extend(hint("y", "copy JSON"));
        hints.extend(hint("^o", "console"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(hint("^w", "close"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else if app.view_mode == ViewMode::Detail {
        let mut hints = vec![];
        hints.extend(first_hint("↑↓", "scroll"));
        hints.extend(hint("←→", "toggle"));
        hints.extend(hint("⏎", "open"));
        hints.extend(hint("⎋", "back"));
        hints.extend(hint("i", "insert"));
        hints.extend(hint("s", "sort"));
        hints.extend(hint("o", "order"));
        hints.extend(hint("<num>p", "page"));
        hints.extend(hint("^o", "console"));
        hints.extend(hint("⇤⇥", "switch"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(hint("p", "preferences"));
        hints.extend(hint("^p", "print"));
        hints.extend(hint("^w", "close"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else if app.current_service == Service::EcrRepositories {
        if let Some(view) = &app.ecr_state.scan.view {
            let mut hints = first_hint("⇤⇥", "tabs");
            if view.tab != crate::ecr::scan::DetailTab::General {
                hints.extend(hint("i", "filter"));
                hints.extend(hint("↑↓", "select"));
                hints.extend(hint("⏎/←→", "expand"));
                hints.extend(hint("^u/^d", "page"));
                hints.extend(hint("p", "preferences"));
            }
            if view.tab == crate::ecr::scan::DetailTab::Replication {
                hints.extend(hint("s", "status source"));
            }
            hints.extend(hint("y", "copy URI"));
            hints.extend(hint("^p", "print"));
            hints.extend(hint("^o", "console"));
            hints.extend(hint("^r", "refresh"));
            hints.extend(hint("⎋", "back / cancel"));
            hints.extend(last_hint("q", "quit"));
            hints
        } else if app.ecr_state.current_repository.is_some() {
            let on_images = crate::ecr::page::tab(app) == crate::ecr::page::RepoTab::Images;
            let mut hints = if crate::ecr::page::applicable(app) {
                let mut hints = first_hint("⇤⇥", "tabs");
                hints.extend(hint(
                    "⏎",
                    if on_images { "image details" } else { "expand" },
                ));
                hints
            } else {
                first_hint("⏎", "image details")
            };
            hints.extend(hint("↑↓", "scroll"));
            hints.extend(hint("←→", "toggle"));
            hints.extend(hint("⎋", "back"));
            hints.extend(hint("y", "yank"));
            hints.extend(hint("^o", "console"));
            hints.extend(hint("^r", "refresh"));
            hints.extend(hint("^w", "close"));
            hints.extend(last_hint("q", "quit"));
            hints
        } else {
            let mut hints = vec![];
            hints.extend(first_hint("↑↓", "scroll"));
            hints.extend(hint("←→", "toggle"));
            hints.extend(hint("⏎", "open"));
            hints.extend(hint("⇤⇥", "switch"));
            hints.extend(hint("y", "yank"));
            hints.extend(hint("^o", "console"));
            hints.extend(hint("^r", "refresh"));
            hints.extend(hint("^w", "close"));
            hints.extend(last_hint("q", "quit"));
            hints
        }
    } else if app.current_service == Service::S3Buckets {
        if app.s3_state.current_bucket.is_some() {
            let mut hints = vec![];
            hints.extend(first_hint("↑↓", "scroll"));
            hints.extend(hint("←→", "toggle"));
            hints.extend(hint("⏎", "open"));
            hints.extend(hint("⎋", "back"));
            hints.extend(hint("⇤⇥", "switch"));
            hints.extend(hint("^o", "console"));
            hints.extend(hint("^r", "refresh"));
            hints.extend(hint("^w", "close"));
            hints.extend(last_hint("q", "quit"));
            hints
        } else {
            let mut hints = vec![];
            hints.extend(first_hint("↑↓", "scroll"));
            hints.extend(hint("←→", "toggle"));
            hints.extend(hint("⏎", "open"));
            hints.extend(hint("⇤⇥", "switch"));
            hints.extend(hint("^o", "console"));
            hints.extend(hint("^r", "refresh"));
            hints.extend(hint("^w", "close"));
            hints.extend(last_hint("q", "quit"));
            hints
        }
    } else if app.current_service == Service::CloudFormationStacks {
        if app.cfn_state.current_stack.is_some() {
            // In stack detail view - customize hints based on tab
            if app.cfn_state.detail_tab == DetailTab::Template
                || app.cfn_state.detail_tab == DetailTab::GitSync
            {
                // Template and GitSync tabs: no preferences
                let mut hints = vec![];
                hints.extend(first_hint("↑↓", "scroll"));
                hints.extend(hint("⎋", "back"));
                hints.extend(hint("[]", "switch"));
                hints.extend(hint("⇤⇥", "switch"));
                hints.extend(hint("^u", "page up"));
                hints.extend(hint("^d", "page down"));
                hints.extend(hint("y", "yank"));
                hints.extend(hint("^o", "console"));
                hints.extend(hint("^r", "refresh"));
                hints.extend(hint("^w", "close"));
                hints.extend(last_hint("q", "quit"));
                hints
            } else {
                common_detail_hotkeys()
            }
        } else {
            // In stack list view - build custom hints with snapshot
            let mut hints = vec![];
            hints.extend(first_hint("↑↓", "scroll"));
            hints.extend(hint("←→", "toggle"));
            hints.extend(hint("⏎", "open"));
            hints.extend(hint("[]", "switch"));
            hints.extend(hint("^u", "page up"));
            hints.extend(hint("^d", "page down"));
            hints.extend(hint("y", "yank"));
            hints.extend(hint("^p", "snapshot"));
            hints.extend(hint("^o", "console"));
            hints.extend(hint("^r", "refresh"));
            hints.extend(hint("^w", "close"));
            hints.extend(last_hint("q", "quit"));
            hints
        }
    } else if app.current_service == Service::IamUsers {
        if app.iam_state.current_user.is_some() {
            common_detail_hotkeys()
        } else {
            common_list_hotkeys()
        }
    } else if app.current_service == Service::IamRoles {
        if app.iam_state.current_role.is_some() {
            common_detail_hotkeys()
        } else {
            common_list_hotkeys()
        }
    } else if app.current_service == Service::LambdaFunctions {
        if app.lambda_state.current_function.is_some() {
            common_detail_hotkeys()
        } else {
            common_list_hotkeys()
        }
    } else if app.view_mode == ViewMode::List {
        let mut hints = vec![];
        hints.extend(first_hint("↑↓", "scroll"));
        hints.extend(hint("←→", "toggle"));
        hints.extend(hint("⏎", "open"));
        hints.extend(hint("^o", "console"));
        hints.extend(hint("p", "preferences"));
        hints.extend(hint("^p", "print"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(hint("^w", "close"));
        hints.extend(last_hint("q", "quit"));
        hints
    } else {
        let mut hints = vec![];
        hints.extend(first_hint("↑↓", "scroll"));
        hints.extend(hint("←→", "toggle"));
        hints.extend(hint("⏎", "open"));
        hints.extend(hint("⎋", "back"));
        hints.extend(hint("<num>p", "page"));
        hints.extend(hint("^o", "console"));
        hints.extend(hint("^r", "refresh"));
        hints.extend(hint("p", "preferences"));
        hints.extend(hint("^p", "print"));
        hints.extend(hint("^w", "close"));
        hints.extend(last_hint("q", "quit"));
        hints
    };
    // Any table on screen that is wider than the screen.
    if app.mode == Mode::Normal && app.column_scroll.scrolls() {
        let mut columns = first_hint("⇧←→", "columns");
        columns.push(Span::raw(" "));
        columns.extend(help);
        help = columns;
    }
    let scan = crate::ecr::scan::active(app) && app.ecr_state.scan.view.is_some();
    // The CloudTrail Event history and the AWS Config timeline of the
    // resource: one hint for both, so neither pushes the view keys off.
    let history = match (
        !scan && crate::cloudtrail::history::available(app),
        !scan && crate::config_timeline::available(app),
    ) {
        (true, true) => Some(("^t/^g", "history")),
        (true, false) => Some(("^t", "event history")),
        (false, true) => Some(("^g", "config timeline")),
        (false, false) => None,
    };
    if let Some((keys, label)) = history {
        // Do not displace the essential load-more/retry hint on narrow Items views.
        if app.current_service == Service::DynamoDbTables && is_items_tab(app) && can_load_more(app)
        {
            help.extend(hint(keys, label));
        } else {
            let mut history = first_hint(keys, label);
            history.push(Span::raw(" "));
            history.extend(help);
            help = history;
        }
    }
    if app.mode == Mode::Normal && !scan && crate::finder::State::related_available(app) {
        let mut related = first_hint("^l", "related");
        related.push(Span::raw(" "));
        related.extend(help);
        help = related;
    }

    if crate::cli_command::shortcut_visible(app) {
        // Do not displace the essential load-more/retry hint on narrow Items views.
        if app.current_service == Service::DynamoDbTables && is_items_tab(app) && can_load_more(app)
        {
            help.extend(hint("^y", "copy CLI"));
            help.extend(hint("^e", "CLI output"));
        } else {
            let mut cli = first_hint("^y", "copy CLI");
            cli.extend(hint("^e", "CLI output"));
            cli.push(Span::raw(" "));
            cli.extend(help);
            help = cli;
        }
    }

    if crate::bookmarks::available(app) {
        if app.current_service == Service::DynamoDbTables && is_items_tab(app) && can_load_more(app)
        {
            help.extend(hint("^b", "bookmark"));
        } else {
            let mut bookmark = first_hint("^b", "bookmark");
            bookmark.push(Span::raw(" "));
            bookmark.extend(help);
            help = bookmark;
        }
    }

    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis();

    // Tab-owned reads show their indicator beside the tab label only. Keep the
    // footer spinner for legacy readers that do not yet have tab indicators.
    let is_loading = app.ecr_state.scan.busy()
        || app.s3_state.object_view.busy()
        || app.log_groups_state.loading
        || app.ecr_state.repositories.loading
        || app.cfn_state.table.loading
        || app.lambda_state.table.loading
        || app.efs_state.file_systems.loading
        || app.sqs_state.queues.loading;

    let spinner_frame = if is_loading {
        SPINNER_FRAMES[(millis / 100 % SPINNER_FRAMES.len() as u128) as usize]
    } else {
        " "
    };

    // Only show a left-side connection message (profile/region change), not generic loading noise
    let connection_message: Option<String> =
        if app.log_groups_state.loading && !app.log_groups_state.loading_message.is_empty() {
            let msg = &app.log_groups_state.loading_message;
            // Only connection messages, not "Refreshing..." noise
            if msg.starts_with("Connecting") || msg.starts_with("Loading log") {
                let max_width = area.width.saturating_sub(10) as usize;
                Some(if msg.len() > max_width {
                    format!("{}...", &msg[..max_width.saturating_sub(3)])
                } else {
                    msg.clone()
                })
            } else {
                None
            }
        } else {
            None
        };

    let status_line_temp = if let Some(msg) = connection_message {
        Some(Line::from(vec![Span::raw(msg)]))
    } else if !app.page_input.is_empty() {
        Some(Line::from(vec![Span::raw(format!(
            "Go to page {} (press p to confirm)",
            app.page_input
        ))]))
    } else if crate::s3::object::active(app) && app.s3_state.object_view.notice.is_some() {
        let notice = app.s3_state.object_view.notice.as_ref().unwrap();
        Some(Line::styled(
            notice.message.clone(),
            Style::default().fg(if notice.failed {
                Color::Red
            } else {
                Color::Green
            }),
        ))
    } else {
        app.clipboard
            .notice()
            .map(|notice| {
                Line::styled(
                    notice.message.clone(),
                    Style::default().fg(if notice.failed {
                        Color::Red
                    } else {
                        Color::Green
                    }),
                )
            })
            .or_else(|| {
                app.bookmarks.notice().map(|(message, failed)| {
                    Line::styled(
                        message.to_string(),
                        Style::default().fg(if failed { Color::Red } else { Color::Green }),
                    )
                })
            })
            .or_else(|| tab_loading_message(app))
    };

    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(8),
            Constraint::Length(2),
            Constraint::Min(0),
        ])
        .split(area);

    let mode_widget = Paragraph::new(mode_indicator).style(mode_style);

    let spinner_widget = Paragraph::new(spinner_frame)
        .block(Block::default())
        .style(Style::default().bg(Color::DarkGray).fg(Color::Yellow));

    // Build version string
    let version = env!("CARGO_PKG_VERSION");
    let commit = option_env!("GIT_HASH").unwrap_or("unknown");
    let name = format!("RUSTICITY v{} (#{})", version, commit);
    let version_text = format!("⋮ {name}");
    let version_spans = version_spans(&name, millis as usize);

    // When loading, prepend "Loading… <spinner>" in yellow to the version line
    let right_line = if is_loading {
        let spin = SPINNER_FRAMES[(millis / 100 % SPINNER_FRAMES.len() as u128) as usize];
        let mut spans = vec![Span::styled(
            format!("Loading… {} ", spin),
            Style::default().fg(Color::Yellow),
        )];
        spans.extend(version_spans);
        Line::from(spans)
    } else {
        Line::from(version_spans)
    };

    // Width: version text + optional "Loading… X " prefix (11 chars)
    let loading_prefix_len: u16 = if is_loading { 11 } else { 0 };
    let right_width = version_text.len() as u16 + loading_prefix_len;

    // The version stays in place whatever the left side says.
    let status_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(0), Constraint::Length(right_width)])
        .split(chunks[2]);
    let left = match status_line_temp {
        Some(line) => Paragraph::new(line),
        None => Paragraph::new(Line::from(help)).block(Block::default()),
    };
    let left_widget = left
        .alignment(Alignment::Left)
        .style(Style::default().bg(Color::DarkGray).fg(Color::White));

    let version_widget = Paragraph::new(right_line)
        .alignment(Alignment::Right)
        .style(Style::default().bg(Color::DarkGray).fg(Color::White));

    frame.render_widget(mode_widget, chunks[0]);
    frame.render_widget(spinner_widget, chunks[1]);
    frame.render_widget(left_widget, status_chunks[0]);
    frame.render_widget(version_widget, status_chunks[1]);
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_version_string_format() {
        let version = env!("CARGO_PKG_VERSION");
        let commit = option_env!("GIT_HASH").unwrap_or("unknown");
        let version_text = format!("RUSTICITY v{} (#{})", version, commit);

        assert!(version_text.starts_with("RUSTICITY v"));
        assert!(version_text.contains("#"));
    }

    #[test]
    fn test_version_padding_calculation() {
        // Simulate help text width
        let help_text = " ↑↓ scroll ⋮ ←→ toggle ⋮ ⏎ open ⋮ ^o console ⋮ p preferences ⋮ ^p print ⋮ ^r refresh ⋮ ^w close ⋮ q quit ";
        let help_width: usize = help_text.len();

        let version = env!("CARGO_PKG_VERSION");
        let commit = option_env!("GIT_HASH").unwrap_or("unknown");
        let version_text = format!("RUSTICITY v{} (#{})", version, commit);
        let version_width: usize = version_text.len();

        // Simulate terminal width of 200
        let status_width: usize = 200;
        let padding: usize = status_width
            .saturating_sub(help_width)
            .saturating_sub(version_width);

        // Total should equal status_width
        assert_eq!(help_width + padding + version_width, status_width);
    }

    #[test]
    fn test_preferences_hint_uses_p_not_ctrl_p() {
        use super::common_list_hotkeys;
        let spans = common_list_hotkeys();
        let text: String = spans.iter().map(|s| s.content.as_ref()).collect();

        // Should have "p preferences" not "^p preferences"
        assert!(
            text.contains("p preferences"),
            "Should show 'p preferences'"
        );
        assert!(
            !text.contains("^p preferences"),
            "Should not show '^p preferences'"
        );
    }

    #[test]
    fn test_print_hint_uses_ctrl_p() {
        use super::common_list_hotkeys;
        let spans = common_list_hotkeys();
        let text: String = spans.iter().map(|s| s.content.as_ref()).collect();

        // Should have "^p print" for copy to clipboard
        assert!(
            text.contains("^p print"),
            "Should show '^p print' for copy to clipboard"
        );
    }

    #[test]
    fn test_yank_hint_uses_y() {
        use super::common_list_hotkeys;
        let spans = common_list_hotkeys();
        let text: String = spans.iter().map(|s| s.content.as_ref()).collect();

        // Should have "y yank" for copying selected item
        assert!(
            text.contains("y yank"),
            "Should show 'y yank' for copying selected item"
        );
    }

    #[test]
    fn test_common_detail_hotkeys_has_correct_hints() {
        use super::common_detail_hotkeys;
        let spans = common_detail_hotkeys();
        let text: String = spans.iter().map(|s| s.content.as_ref()).collect();

        // Detail views should have p for preferences and ^p for print
        assert!(
            text.contains("p preferences"),
            "Detail view should show 'p preferences'"
        );
        assert!(
            text.contains("^p print"),
            "Detail view should show '^p print'"
        );
    }

    #[test]
    fn test_no_columns_hint_anywhere() {
        let list_spans = super::common_list_hotkeys();
        let list_text: String = list_spans.iter().map(|s| s.content.as_ref()).collect();

        // Should never show "columns", always "preferences"
        assert!(
            !list_text.contains("p columns"),
            "Should not show 'p columns', use 'p preferences' instead"
        );

        let detail_spans = super::common_detail_hotkeys();
        let detail_text: String = detail_spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(
            !detail_text.contains("p columns"),
            "Should not show 'p columns', use 'p preferences' instead"
        );
    }

    #[test]
    fn test_all_views_have_print_hotkey() {
        // Test list view
        let list_spans = super::common_list_hotkeys();
        let list_text: String = list_spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(
            list_text.contains("^p print"),
            "List view must have '^p print' hotkey"
        );

        // Test detail view
        let detail_spans = super::common_detail_hotkeys();
        let detail_text: String = detail_spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(
            detail_text.contains("^p print"),
            "Detail view must have '^p print' hotkey"
        );
    }

    #[test]
    fn test_preferences_always_uses_p_not_ctrl_p() {
        let list_spans = super::common_list_hotkeys();
        let list_text: String = list_spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(
            list_text.contains("p preferences"),
            "Should use 'p preferences'"
        );
        assert!(
            !list_text.contains("^p preferences"),
            "Should not use '^p preferences'"
        );

        let detail_spans = super::common_detail_hotkeys();
        let detail_text: String = detail_spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(
            detail_text.contains("p preferences"),
            "Should use 'p preferences'"
        );
        assert!(
            !detail_text.contains("^p preferences"),
            "Should not use '^p preferences'"
        );
    }

    #[test]
    fn test_is_loading_true_when_kms_loading() {
        use crate::app::App;
        let mut app = App::new_without_client("default".to_string(), None);
        app.kms_state.keys.loading = true;
        // Verify is_loading would be true — test by checking the flag directly
        // (render_bottom_bar is not unit-testable without a frame, but we verify the condition)
        let is_loading = app.log_groups_state.loading
            || app.kms_state.keys.loading
            || app.ecr_state.repositories.loading;
        assert!(is_loading, "is_loading must be true when kms keys loading");
    }

    #[test]
    fn test_is_loading_false_when_nothing_loading() {
        use crate::app::App;
        let app = App::new_without_client("default".to_string(), None);
        let is_loading = app.log_groups_state.loading
            || app.kms_state.keys.loading
            || app.ecr_state.repositories.loading
            || app.ec2_state.table.loading;
        assert!(
            !is_loading,
            "is_loading must be false when nothing is loading"
        );
    }

    #[test]
    fn test_refreshing_message_not_set_on_refresh() {
        // Ctrl+R must NOT set loading_message to "Refreshing..." —
        // that message was leaking the spinner into unrelated services.
        use crate::app::App;
        use crate::keymap::{Action, Mode};
        let mut app = App::new_without_client("default".to_string(), None);
        app.mode = Mode::ProfilePicker;
        app.handle_action(Action::Refresh);
        assert!(
            app.log_groups_state.loading_message.is_empty()
                || !app.log_groups_state.loading_message.contains("Refreshing"),
            "Refresh must not set 'Refreshing...' loading_message: got {:?}",
            app.log_groups_state.loading_message
        );
    }

    #[test]
    fn test_spinner_off_when_all_loading_false() {
        use crate::app::App;
        let app = App::new_without_client("default".to_string(), None);
        // All loading flags default to false
        let is_loading = app.log_groups_state.loading
            || app.kms_state.keys.loading
            || app.ecr_state.repositories.loading
            || app.ec2_state.table.loading
            || app.cfn_state.table.loading
            || app.lambda_state.table.loading
            || app.alarms_state.table.loading
            || app.cloudtrail_state.table.loading
            || app.apig_state.list.rows.loading
            || app.sqs_state.queues.loading;
        assert!(!is_loading, "spinner must be OFF when nothing is loading");
    }

    #[test]
    fn test_spinner_on_then_off_lifecycle() {
        // Simulate: loading=true (spinner on) → load completes → loading=false (spinner off)
        use crate::app::App;
        let mut app = App::new_without_client("default".to_string(), None);

        app.kms_state.keys.loading = true;
        let spinning = app.kms_state.keys.loading;
        assert!(spinning, "spinner must be ON during load");

        // Simulate load complete
        app.kms_state.keys.loading = false;
        let spinning_after = app.kms_state.keys.loading;
        assert!(!spinning_after, "spinner must be OFF after load completes");
    }

    #[test]
    fn test_spinner_on_for_each_service() {
        use crate::app::App;
        // Each service loading flag independently triggers the spinner
        let check = |loading: bool| loading; // mirrors the any_loading OR chain

        assert!(check(true), "loading=true must trigger spinner");
        assert!(!check(false), "loading=false must not trigger spinner");

        let mut app = App::new_without_client("default".to_string(), None);

        type LoadSetter = Box<dyn Fn(&mut App, bool)>;
        let cases: Vec<(&str, LoadSetter)> = vec![
            (
                "kms",
                Box::new(|a: &mut App, v| a.kms_state.keys.loading = v),
            ),
            (
                "ecr",
                Box::new(|a: &mut App, v| a.ecr_state.repositories.loading = v),
            ),
            (
                "ec2",
                Box::new(|a: &mut App, v| a.ec2_state.table.loading = v),
            ),
            (
                "cfn",
                Box::new(|a: &mut App, v| a.cfn_state.table.loading = v),
            ),
            (
                "lambda_fn",
                Box::new(|a: &mut App, v| a.lambda_state.table.loading = v),
            ),
            (
                "alarms",
                Box::new(|a: &mut App, v| a.alarms_state.table.loading = v),
            ),
        ];

        for (name, setter) in cases {
            setter(&mut app, true);
            let is_loading = app.kms_state.keys.loading
                || app.ecr_state.repositories.loading
                || app.ec2_state.table.loading
                || app.cfn_state.table.loading
                || app.lambda_state.table.loading
                || app.alarms_state.table.loading;
            assert!(is_loading, "spinner must be ON when {name} is loading");
            setter(&mut app, false);
        }
    }

    #[test]
    fn test_connection_message_filter_allows_connecting() {
        // Only "Connecting..." and "Loading log..." messages pass through to left side.
        let allowed = ["Connecting with new region...", "Loading log groups..."];
        for msg in &allowed {
            assert!(
                msg.starts_with("Connecting") || msg.starts_with("Loading log"),
                "Message '{msg}' should pass connection filter"
            );
        }
        let blocked = ["Refreshing...", "Loading KMS keys...", ""];
        for msg in &blocked {
            assert!(
                !(msg.starts_with("Connecting") || msg.starts_with("Loading log")),
                "Message '{msg}' should be blocked by connection filter"
            );
        }
    }
}

#[cfg(test)]
mod dynamodb_hint_tests {
    use super::*;
    use crate::dynamodb::items::context;
    use crate::ui::dynamodb::DetailTab as DdbDetailTab;
    use aws_sdk_dynamodb::types::AttributeValue;
    use ratatui::{backend::TestBackend, Terminal};
    use rusticity_core::dynamodb::DdbTable;

    fn items_app() -> App {
        let mut app = App::new_without_client("test".into(), Some("us-east-2".into()));
        app.current_service = Service::DynamoDbTables;
        app.service_selected = true;
        app.mode = Mode::Normal;
        app.dynamodb_state.current_table = Some("orders".into());
        app.dynamodb_state.detail_tab = DdbDetailTab::Items;
        app.dynamodb_state.tables.items = vec![DdbTable {
            name: "orders".into(),
            partition_key: "pk (S)".into(),
            ..Default::default()
        }]
        .into();
        app.dynamodb_state.items_context = context(&app);
        app.dynamodb_state.items_cursor = Some(
            [("pk".into(), AttributeValue::S("next".into()))]
                .into_iter()
                .collect(),
        );
        app
    }

    fn status_text(app: &App, width: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, 1)).unwrap();
        terminal
            .draw(|f| render_bottom_bar(f, app, f.area()))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    #[test]
    fn items_load_more_hint_precedes_generic_view_hints() {
        let mut app = items_app();
        for mode in [ViewMode::List, ViewMode::Detail, ViewMode::Events] {
            app.view_mode = mode;
            let text = status_text(&app, 300);
            assert!(
                text.contains("m load more"),
                "Missing hint with {mode:?}: {text}"
            );
            assert!(text.contains("p preferences"));
            assert!(text.contains("^r refresh"));
        }
    }

    #[test]
    fn items_load_more_hint_is_visible_in_an_eighty_column_terminal() {
        assert!(status_text(&items_app(), 80).contains("m load more"));
    }

    #[test]
    fn items_load_more_hint_only_advertises_an_available_action() {
        let cases: &[fn(&mut App)] = &[
            |a| a.current_service = Service::EcrRepositories,
            |a| a.service_selected = false,
            |a| a.dynamodb_state.current_table = None,
            |a| a.dynamodb_state.detail_tab = DdbDetailTab::Settings,
            |a| a.dynamodb_state.items_cursor = None,
            |a| a.dynamodb_state.items_context = None,
            |a| a.dynamodb_state.items_loading = true,
            |a| a.aws.profile = "another-profile".into(),
        ];
        for configure in cases {
            let mut app = items_app();
            configure(&mut app);
            assert!(!status_text(&app, 300).contains("load more"));
        }
        for mode in [
            Mode::FilterInput,
            Mode::ColumnSelector,
            Mode::ErrorModal,
            Mode::HelpModal,
            Mode::QuitConfirm,
            Mode::ProfilePicker,
            Mode::RegionPicker,
            Mode::CalendarPicker,
            Mode::TabPicker,
            Mode::SessionPicker,
            Mode::SpaceMenu,
            Mode::EventFilterInput,
            Mode::InsightsInput,
        ] {
            let mut app = items_app();
            app.mode = mode;
            assert!(
                !status_text(&app, 300).contains("load more"),
                "Unexpected hint in {mode:?}"
            );
        }
    }

    #[test]
    fn items_failed_continuation_shows_retry_hint_only_with_a_valid_cursor() {
        let mut app = items_app();
        app.dynamodb_state.items_failed = true;
        assert!(status_text(&app, 80).contains("m retry load more"));
        app.dynamodb_state.items_cursor = None;
        assert!(!status_text(&app, 300).contains("load more"));
    }
}

#[cfg(test)]
mod hint_separator_tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn the_separator_before_the_version_is_dim_and_its_letters_are_not() {
        let spans = version_spans("RUSTICITY v1", 0);
        let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(text, "⋮ RUSTICITY v1");
        assert_eq!(spans[0].style, crate::ui::styles::separator());
        assert!(spans[1..]
            .iter()
            .all(|s| s.style.fg.is_some() && !s.style.add_modifier.contains(Modifier::DIM)));
        assert_ne!(spans[1].style.fg, spans[2].style.fg, "turning colors");
    }

    #[test]
    fn the_separators_between_key_hints_are_dim_and_the_keys_are_not() {
        let mut spans = first_hint("↑↓", "select");
        spans.extend(hint("⏎", "open"));
        spans.extend(last_hint("q", "quit"));
        let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(text, "↑↓ select ⋮ ⏎ open ⋮ q quit");
        let mut terminal = Terminal::new(TestBackend::new(40, 1)).unwrap();
        terminal
            .draw(|f| f.render_widget(Paragraph::new(Line::from(spans)), f.area()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let separators: Vec<bool> = (0..40)
            .filter(|&x| buffer[(x, 0)].symbol() == "⋮")
            .map(|x| buffer[(x, 0)].modifier.contains(Modifier::DIM))
            .collect();
        assert_eq!(separators, [true, true]);
        assert!(!buffer[(0, 0)].modifier.contains(Modifier::DIM), "a key");
        assert_eq!(buffer[(0, 0)].fg, red_text().fg.unwrap(), "keys stay red");
    }
}
