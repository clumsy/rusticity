//! Read-only discovery of explicitly-linked AWS resources from a single source.
//!
//! Given one resource (e.g. a Lambda function), `discover` queries scoped SDK
//! describe/get responses to extract ARNs and IDs of directly-related resources
//! — IAM roles, log groups, VPC subnets, SQS dead-letter queues, etc. — and streams
//! them as [`SearchUpdate`] messages.
//!
//! Design constraints:
//! - No account-wide crawls, no recursion, no IAM-policy or tag-based guesses.
//! - Only explicit ARNs and IDs returned by scoped SDK calls are extracted.
//! - Independent sources run in parallel (bounded 2–4); each source has a 20 s
//!   timeout and capped pagination.
//! - `Finished` is always sent, even if every source errored.
//! - Account/region mismatch guards prevent cross-account or cross-region reads
//!   when the source ARN doesn't match the configured session.
//!
//! Unsupported source kinds produce a `Warning`, not a silent empty result.
use crate::config::AwsConfig;
use crate::finder::{Resource, ResourceKind, SearchUpdate, RESULT_LIMIT};
use crate::pagination::{Pagination, StopReason};
use anyhow::{anyhow, Context, Result};
use aws_sdk_sqs::types::QueueAttributeName;
use futures::{stream, StreamExt};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::mpsc;

const TIMEOUT: Duration = Duration::from_secs(20);
const CONCURRENCY: usize = 4;

mod vpc;
use vpc::{vpc_inner, vpc_resource_inner, VPC_PARTS};

/// Entry point — discover related resources for the given source.
///
/// Streams `SearchUpdate::Results` (each resource wrapped as a `Reference` or
/// its native `ResourceKind`), `SearchUpdate::Warning` for per-source failures,
/// and a final `SearchUpdate::Finished`.
pub async fn discover(config: AwsConfig, source: Resource, tx: mpsc::Sender<SearchUpdate>) {
    let _ = tx.send(SearchUpdate::Provider("Related resources")).await;

    if !has_resolver(source.kind) {
        let _ = tx
            .send(SearchUpdate::Warning(format!(
                "Related discovery not supported for {} {}",
                source.kind.label(),
                source.id
            )))
            .await;
        let _ = tx.send(SearchUpdate::Finished { limited: false }).await;
        return;
    }

    // Reject empty source.id before any requests.
    if source.id.is_empty() {
        let _ = tx
            .send(SearchUpdate::Warning(
                "Source has empty id, skipping related discovery".into(),
            ))
            .await;
        let _ = tx.send(SearchUpdate::Finished { limited: false }).await;
        return;
    }

    // Centralized guard: only check actual nonempty ARN for account/region.
    // For global services (iam), region check is skipped.
    // For empty ARN (e.g. EC2/SQS from term adapter), skip account/region guard
    // but still proceed with source.id + region.
    if !guard_source(&config, &source, &tx).await {
        let _ = tx.send(SearchUpdate::Finished { limited: false }).await;
        return;
    }
    let mut config = config;
    if config.account_id.is_empty() {
        config.account_id = source.arn.split(':').nth(4).unwrap_or_default().into();
    }
    let parts = match source.kind {
        ResourceKind::Function => 2,
        ResourceKind::Vpc => VPC_PARTS,
        _ => 1,
    };
    let mut work = stream::iter(0..parts)
        .map(|part| {
            let config = config.clone();
            let source = source.clone();
            let tx = tx.clone();
            async move {
                let request = async {
                    match source.kind {
                        ResourceKind::Function if part == 0 => {
                            lambda_config_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Function => {
                            lambda_event_sources_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Queue => {
                            sqs_attributes_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Instance => {
                            ec2_instance_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Table => ddb_table_inner(config, source, tx.clone()).await,
                        ResourceKind::Stack => {
                            cfn_stack_resources_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Efs => efs_filesystem_inner(config, source, tx.clone()).await,
                        ResourceKind::Parameter => {
                            ssm_parameter_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Secret => secret_inner(config, source, tx.clone()).await,
                        ResourceKind::LoadBalancer => {
                            load_balancer_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Distribution => {
                            distribution_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::AutoScalingGroup => {
                            auto_scaling_group_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Cache => cache_inner(config, source, tx.clone()).await,
                        ResourceKind::UserPool => user_pool_inner(config, source, tx.clone()).await,
                        ResourceKind::DataStream => {
                            data_stream_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Pipeline => pipeline_inner(config, source, tx.clone()).await,
                        ResourceKind::GuardDutyFinding => {
                            guardduty_finding_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::SecurityHubFinding => {
                            securityhub_finding_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::CodeCommitRepository => {
                            codecommit_repository_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::BatchJobQueue => {
                            batch_job_queue_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::BatchJob => batch_job_inner(config, source, tx.clone()).await,
                        ResourceKind::IamPolicy => {
                            iam_policy_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::CodeConnection => {
                            code_connection_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::CodeArtifactRepository => {
                            codeartifact_repository_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::CodeDeployApplication => {
                            codedeploy_application_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::MskCluster => {
                            msk_cluster_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::EcsTaskDefinition => {
                            ecs_task_definition_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::AppSyncApi => {
                            appsync_api_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::LambdaLayer => {
                            lambda_layer_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::AppRunnerService => {
                            apprunner_service_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::CloudWatchDashboard => {
                            cloudwatch_dashboard_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::MqBroker => mq_broker_inner(config, source, tx.clone()).await,
                        ResourceKind::RdsSnapshot => {
                            rds_snapshot_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::EmrCluster => {
                            emr_cluster_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::ManagedNode => {
                            managed_node_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Volume => volume_inner(config, source, tx.clone()).await,
                        ResourceKind::Image => image_inner(config, source, tx.clone()).await,
                        ResourceKind::Snapshot => snapshot_inner(config, source, tx.clone()).await,
                        ResourceKind::BuildProject => {
                            build_project_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::DeliveryStream => {
                            delivery_stream_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::WebAcl => web_acl_inner(config, source, tx.clone()).await,
                        ResourceKind::OpenSearchDomain => {
                            opensearch_domain_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Workgroup => {
                            workgroup_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::GlueJob => glue_job_inner(config, source, tx.clone()).await,
                        ResourceKind::RedshiftCluster => {
                            redshift_cluster_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::SesIdentity => {
                            ses_identity_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::SageMakerEndpoint => {
                            sagemaker_endpoint_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::HyperPodCluster => {
                            hyperpod_cluster_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::StateMachine => {
                            state_machine_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Execution => {
                            execution_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Fsx => fsx_filesystem_inner(config, source, tx.clone()).await,
                        ResourceKind::Database => {
                            rds_instance_inner(config, source, tx.clone()).await
                        }
                        ResourceKind::Vpc => vpc_inner(config, source, tx.clone(), part).await,
                        ResourceKind::Subnet
                        | ResourceKind::SecurityGroup
                        | ResourceKind::RouteTable
                        | ResourceKind::InternetGateway
                        | ResourceKind::VpcEndpoint
                        | ResourceKind::ElasticIp
                        | ResourceKind::NatGateway
                        | ResourceKind::NetworkAcl
                        | ResourceKind::TransitGateway => {
                            vpc_resource_inner(config, source, tx.clone()).await
                        }
                        _ => Ok(false),
                    }
                };
                match tokio::time::timeout(TIMEOUT, request).await {
                    Ok(Ok(limited)) => limited,
                    result => {
                        let error = match result {
                            Ok(Err(error)) => format!("{error:#}"),
                            _ => "request timed out".into(),
                        };
                        let _ = tx
                            .send(SearchUpdate::Warning(format!(
                                "Related resource lookup: {error}"
                            )))
                            .await;
                        true
                    }
                }
            }
        })
        .buffer_unordered(CONCURRENCY);
    let mut limited = false;
    while let Some(partial) = work.next().await {
        limited |= partial;
    }
    let _ = tx.send(SearchUpdate::Finished { limited }).await;
}

/// Returns false (and sends warnings) if the source ARN doesn't match
/// the configured account/region.
async fn guard_source(
    config: &AwsConfig,
    source: &Resource,
    tx: &mpsc::Sender<SearchUpdate>,
) -> bool {
    let service = source.arn.split(':').nth(2).unwrap_or("");
    if !source.arn.is_empty() && Resource::from_arn(&source.arn).is_none() {
        let _ = tx
            .send(SearchUpdate::Warning("Invalid source ARN".into()))
            .await;
        return false;
    }
    if !source.arn.is_empty() && !account_matches(config, &source.arn) {
        let _ = tx
            .send(SearchUpdate::Warning(format!(
                "Skipping cross-account resource: {}",
                source.arn
            )))
            .await;
        return false;
    }
    // A CloudFront web ACL is read in us-east-1 from any Region.
    let anywhere =
        service == "wafv2" && crate::waf::scope_of(&source.arn) == crate::waf::CLOUDFRONT;
    if !anywhere
        && ((!source.arn.is_empty() && !region_matches(config, &source.arn, service))
            || (!source.region.is_empty()
                && source.region != "global"
                && source.region != config.region))
    {
        let _ = tx
            .send(SearchUpdate::Warning(format!(
                "Skipping cross-region resource: {}",
                source.arn
            )))
            .await;
        return false;
    }
    true
}

/// Related resources can be read for `kind`.
pub fn supported(kind: ResourceKind) -> bool {
    has_resolver(kind)
}

fn has_resolver(kind: ResourceKind) -> bool {
    matches!(
        kind,
        ResourceKind::Function
            | ResourceKind::Queue
            | ResourceKind::Instance
            | ResourceKind::Table
            | ResourceKind::Stack
            | ResourceKind::Efs
            | ResourceKind::Fsx
            | ResourceKind::Database
            | ResourceKind::Parameter
            | ResourceKind::Secret
            | ResourceKind::LoadBalancer
            | ResourceKind::Distribution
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
            | ResourceKind::StateMachine
            | ResourceKind::Execution
            | ResourceKind::Vpc
            | ResourceKind::Subnet
            | ResourceKind::SecurityGroup
            | ResourceKind::RouteTable
            | ResourceKind::InternetGateway
            | ResourceKind::VpcEndpoint
            | ResourceKind::ElasticIp
            | ResourceKind::NatGateway
            | ResourceKind::NetworkAcl
            | ResourceKind::TransitGateway
    )
}

// ── Async push helpers (never drop results) ──────────────────────────────────

/// Push a resource via awaited `send`. Never drops results due to channel pressure.
async fn push(tx: &mpsc::Sender<SearchUpdate>, mut resource: Resource) {
    if resource.arn.is_empty() && resource.id.is_empty() {
        return;
    }
    if resource.arn.split(':').nth(4) == Some("")
        && !matches!(
            resource.kind,
            ResourceKind::Bucket | ResourceKind::Api | ResourceKind::Image | ResourceKind::Snapshot
        )
    {
        resource.arn.clear();
    }
    let _ = tx.send(SearchUpdate::Results(vec![resource])).await;
}

/// Push the resource each ARN names, in order and once each; an empty or
/// repeated ARN is skipped.
async fn push_arns(tx: &mpsc::Sender<SearchUpdate>, arns: Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    let found: Vec<Resource> = arns
        .into_iter()
        .filter(|arn| !arn.is_empty() && seen.insert(arn.clone()))
        .filter_map(|arn| reference(&arn))
        .collect();
    for r in found {
        push(tx, r).await;
    }
}

/// Build a Reference from an ARN string.
fn reference(arn: &str) -> Option<Resource> {
    if arn.is_empty() {
        return None;
    }
    Resource::from_arn(arn)
}

// ── Account/region guards ──────────────────────────────────────────────────────

fn account_matches(config: &AwsConfig, arn: &str) -> bool {
    if config.account_id.is_empty() {
        return true;
    }
    // An AWS managed policy names the account `aws`: it is in every one.
    if arn.contains(":iam::aws:policy/") {
        return true;
    }
    arn.split(':')
        .nth(4)
        .is_some_and(|account| account.is_empty() || account == config.account_id)
}

fn region_matches(config: &AwsConfig, arn: &str, service: &str) -> bool {
    if service == "iam" {
        return true;
    }
    let arn_region = arn.split(':').nth(3).unwrap_or("");
    arn_region.is_empty() || arn_region == config.region
}

// ── Partition-aware ARN construction ──────────────────────────────────────────

fn arn_str(config: &AwsConfig, service: &str, region: &str, resource: &str) -> String {
    crate::arn::format(config, service, region, resource)
}

fn log_group_arn(config: &AwsConfig, name: &str) -> String {
    arn_str(
        config,
        "logs",
        &config.region,
        &format!("log-group:{}", name),
    )
}

/// The network a resource sits in, as its related resources: its VPC, then
/// its subnets, then its security groups, by ID. An empty ID names nothing.
fn network<'a>(
    config: &AwsConfig,
    vpc: Option<&str>,
    subnets: impl IntoIterator<Item = &'a str>,
    groups: impl IntoIterator<Item = &'a str>,
) -> Vec<Resource> {
    let vpc = vpc
        .filter(|id| !id.is_empty())
        .and_then(|id| vpc_arn(config, id));
    let subnets = subnets
        .into_iter()
        .filter(|id| !id.is_empty())
        .filter_map(|id| subnet_arn(config, id));
    let groups = groups
        .into_iter()
        .filter(|id| !id.is_empty())
        .filter_map(|id| security_group_arn(config, id));
    vpc.into_iter().chain(subnets).chain(groups).collect()
}

fn vpc_arn(config: &AwsConfig, id: &str) -> Option<Resource> {
    Resource::from_arn(&arn_str(
        config,
        "ec2",
        &config.region,
        &format!("vpc/{}", id),
    ))
}

fn subnet_arn(config: &AwsConfig, id: &str) -> Option<Resource> {
    Resource::from_arn(&arn_str(
        config,
        "ec2",
        &config.region,
        &format!("subnet/{}", id),
    ))
}

fn security_group_arn(config: &AwsConfig, id: &str) -> Option<Resource> {
    Resource::from_arn(&arn_str(
        config,
        "ec2",
        &config.region,
        &format!("security-group/{}", id),
    ))
}

fn volume_arn(config: &AwsConfig, id: &str) -> Option<Resource> {
    Resource::from_arn(&arn_str(
        config,
        "ec2",
        &config.region,
        &format!("volume/{}", id),
    ))
}

fn network_interface_arn(config: &AwsConfig, id: &str) -> Option<Resource> {
    Resource::from_arn(&arn_str(
        config,
        "ec2",
        &config.region,
        &format!("network-interface/{}", id),
    ))
}

// ── Pagination helpers ─────────────────────────────────────────────────────────

/// Report stream truncation without changing the already-emitted rows. All
/// paginated related resolvers share this adapter and the core continuation guard.
async fn next_related_page(
    pagination: &mut Pagination,
    next: Option<String>,
    count: usize,
    tx: &mpsc::Sender<SearchUpdate>,
) -> Result<Option<String>, ()> {
    match pagination.advance_streamed(next, count) {
        Ok(next) => Ok(next),
        Err(reason) => {
            let warning = match reason {
                StopReason::RepeatedToken => {
                    "Repeated pagination token; related results are incomplete".into()
                }
                StopReason::ResultLimit => {
                    format!("Pagination capped at {RESULT_LIMIT} results (may be incomplete)")
                }
                StopReason::PageLimit => {
                    "Pagination page limit reached; related results are incomplete".into()
                }
            };
            let _ = tx.send(SearchUpdate::Warning(warning)).await;
            Err(())
        }
    }
}

// ── JSON extraction using serde_json ──────────────────────────────────────────

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    if json.is_empty() {
        return None;
    }
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| v.get(key)?.as_str().map(|s| s.to_string()))
}

fn check_malformed_json(json: &str, label: &str) -> Option<String> {
    if json.is_empty() {
        return None;
    }
    if serde_json::from_str::<Value>(json).is_err() {
        Some(format!("{label}: malformed JSON in attribute"))
    } else {
        None
    }
}

// ── CFN physical resource ID mapping ──────────────────────────────────────────

fn cfn_resource(resource_type: &str, physical_id: &str, config: &AwsConfig) -> Option<Resource> {
    if physical_id.is_empty() {
        return None;
    }
    if physical_id.starts_with("arn:") {
        return reference(physical_id);
    }
    match resource_type {
        "AWS::S3::Bucket" => Some(Resource::new(
            ResourceKind::Bucket,
            physical_id,
            physical_id,
            &config.region,
        )),
        "AWS::Lambda::Function" => Some(Resource::new(
            ResourceKind::Function,
            physical_id,
            physical_id,
            &config.region,
        )),
        "AWS::DynamoDB::Table" => Some(Resource::new(
            ResourceKind::Table,
            physical_id,
            physical_id,
            &config.region,
        )),
        "AWS::EC2::Instance" => Some(Resource::new(
            ResourceKind::Instance,
            physical_id,
            physical_id,
            &config.region,
        )),
        "AWS::EC2::VPC" => Some(Resource::new(
            ResourceKind::Vpc,
            physical_id,
            physical_id,
            &config.region,
        )),
        // Their physical IDs are the EC2 IDs. Not an EIP: its ID is the address.
        "AWS::EC2::Subnet"
        | "AWS::EC2::SecurityGroup"
        | "AWS::EC2::RouteTable"
        | "AWS::EC2::InternetGateway"
        | "AWS::EC2::VPCEndpoint"
        | "AWS::EC2::NatGateway"
        | "AWS::EC2::NetworkAcl"
        | "AWS::EC2::TransitGateway"
            if vpc::ec2_id(config, physical_id).is_some() =>
        {
            vpc::ec2_id(config, physical_id)
        }
        "AWS::IAM::Role" => Some(Resource::new(
            ResourceKind::Role,
            physical_id,
            physical_id,
            "global",
        )),
        "AWS::IAM::User" => Some(Resource::new(
            ResourceKind::User,
            physical_id,
            physical_id,
            "global",
        )),
        "AWS::IAM::Group" => Some(Resource::new(
            ResourceKind::Group,
            physical_id,
            physical_id,
            "global",
        )),
        "AWS::KMS::Key" => Some(Resource::new(
            ResourceKind::Key,
            physical_id,
            physical_id,
            &config.region,
        )),
        "AWS::SQS::Queue" => {
            let name = physical_id.rsplit('/').next().unwrap_or(physical_id);
            Some(Resource::new(
                ResourceKind::Queue,
                name,
                name,
                &config.region,
            ))
        }
        "AWS::EFS::FileSystem" => Some(Resource::new(
            ResourceKind::Efs,
            physical_id,
            physical_id,
            &config.region,
        )),
        "AWS::FSx::FileSystem" => Some(Resource::new(
            ResourceKind::Fsx,
            physical_id,
            physical_id,
            &config.region,
        )),
        "AWS::RDS::DBInstance" => Some(Resource::new(
            ResourceKind::Database,
            physical_id,
            physical_id,
            &config.region,
        )),
        "AWS::Logs::LogGroup" => Some(Resource::new(
            ResourceKind::LogGroup,
            physical_id,
            physical_id,
            &config.region,
        )),
        _ => Some(Resource {
            kind: ResourceKind::Reference,
            id: physical_id.to_string(),
            name: resource_type.to_string(),
            arn: String::new(),
            region: config.region.clone(),
        }),
    }
}

// ── Lambda ──────────────────────────────────────────────────────────────────

async fn lambda_config_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = config.lambda_client();
    let resp = client
        .get_function_configuration()
        .function_name(&source.id)
        .send()
        .await?;

    if let Some(role_arn) = resp.role() {
        if let Some(r) = reference(role_arn) {
            push(&tx, r).await;
        }
    }
    if let Some(lc) = resp.logging_config() {
        if let Some(lg) = lc.log_group() {
            if let Some(r) = reference(&log_group_arn(&config, lg)) {
                push(&tx, r).await;
            }
        }
    }
    if let Some(vpc) = resp.vpc_config() {
        let subnets = vpc.subnet_ids().iter().map(String::as_str);
        let groups = vpc.security_group_ids().iter().map(String::as_str);
        for r in network(&config, vpc.vpc_id(), subnets, groups) {
            push(&tx, r).await;
        }
    }
    for layer in resp.layers() {
        if let Some(arn) = layer.arn() {
            if let Some(r) = reference(arn) {
                push(&tx, r).await;
            }
        }
    }
    for fsc in resp.file_system_configs() {
        if let Some(r) = reference(fsc.arn()) {
            push(&tx, r).await;
        }
    }
    if let Some(dlc) = resp.dead_letter_config() {
        if let Some(target) = dlc.target_arn() {
            if let Some(r) = reference(target) {
                push(&tx, r).await;
            }
        }
    }
    if let Some(kms_arn) = resp.kms_key_arn() {
        if let Some(r) = reference(kms_arn) {
            push(&tx, r).await;
        }
    }

    Ok(false)
}

async fn lambda_event_sources_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = config.lambda_client();
    let mut marker: Option<String> = None;
    let mut pagination = Pagination::streaming(RESULT_LIMIT);
    let mut count = 0;
    let mut limited = false;
    loop {
        let mut req = client
            .list_event_source_mappings()
            .function_name(&source.id)
            .max_items(100);
        if let Some(m) = &marker {
            req = req.marker(m);
        }
        let resp = req.send().await?;
        for mapping in resp.event_source_mappings() {
            if let Some(arn) = mapping.event_source_arn() {
                if let Some(r) = reference(arn) {
                    push(&tx, r).await;
                }
            }
            count += 1;
        }
        let next = resp.next_marker().map(str::to_owned);
        match next_related_page(&mut pagination, next, count, &tx).await {
            Ok(Some(next)) => marker = Some(next),
            Ok(None) => break,
            Err(()) => {
                limited = true;
                break;
            }
        }
    }
    Ok(limited)
}

// ── SQS ──────────────────────────────────────────────────────────────────────

async fn sqs_attributes_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = config.sqs_client();
    let queue_url = client
        .get_queue_url()
        .queue_name(&source.id)
        .send()
        .await?
        .queue_url()
        .filter(|url| !url.is_empty())
        .ok_or_else(|| anyhow!("GetQueueUrl returned no queue URL"))?
        .to_string();

    let attr_resp = client
        .get_queue_attributes()
        .queue_url(&queue_url)
        .attribute_names(QueueAttributeName::QueueArn)
        .attribute_names(QueueAttributeName::RedrivePolicy)
        .attribute_names(QueueAttributeName::KmsMasterKeyId)
        .send()
        .await;

    let mut partial = false;
    let attrs = match attr_resp {
        Ok(response) => response.attributes().cloned().unwrap_or_default(),
        Err(error) => {
            partial = true;
            let _ = tx
                .send(SearchUpdate::Warning(format!("SQS attributes: {error}")))
                .await;
            Default::default()
        }
    };
    if let Some(rp) = attrs.get(&QueueAttributeName::RedrivePolicy) {
        if let Some(warning) = check_malformed_json(rp, "sqs_attributes: RedrivePolicy") {
            partial = true;
            let _ = tx.send(SearchUpdate::Warning(warning)).await;
        }
        if let Some(dlq_arn) = extract_json_string(rp, "deadLetterTargetArn") {
            if let Some(r) = reference(&dlq_arn) {
                push(&tx, r).await;
            }
        }
    }
    // The key may be named by alias, such as `alias/aws/sqs`; a key that
    // cannot be read leaves the other resources.
    if let Some(kms) = attrs.get(&QueueAttributeName::KmsMasterKeyId) {
        match kms_key(&config, kms).await {
            Ok(Some(key)) => push(&tx, key).await,
            Ok(None) => {}
            Err(error) => {
                partial = true;
                let _ = tx.send(SearchUpdate::Warning(format!("{error:#}"))).await;
            }
        }
    }

    let queue_arn = attrs
        .get(&QueueAttributeName::QueueArn)
        .cloned()
        .filter(|arn| !arn.is_empty())
        .or_else(|| (!source.arn.is_empty()).then(|| source.arn.clone()));
    let Some(queue_arn) = queue_arn else {
        let _ = tx
            .send(SearchUpdate::Warning(
                "SQS attributes did not provide QueueArn; consumer lookup unavailable".into(),
            ))
            .await;
        return Ok(true);
    };
    if Resource::from_arn(&queue_arn).is_none() {
        return Err(anyhow!("Invalid QueueArn returned by SQS"));
    }
    let client = config.lambda_client();
    let mut marker: Option<String> = None;
    let mut pagination = Pagination::streaming(RESULT_LIMIT);
    let mut count = 0;
    let mut limited = partial;
    loop {
        let mut req = client
            .list_event_source_mappings()
            .event_source_arn(&queue_arn)
            .max_items(100);
        if let Some(m) = &marker {
            req = req.marker(m);
        }
        let resp = req.send().await?;
        for mapping in resp.event_source_mappings() {
            if let Some(fa) = mapping.function_arn() {
                if let Some(r) = reference(fa) {
                    push(&tx, r).await;
                }
            }
            count += 1;
        }
        let next = resp.next_marker().map(str::to_owned);
        match next_related_page(&mut pagination, next, count, &tx).await {
            Ok(Some(next)) => marker = Some(next),
            Ok(None) => break,
            Err(()) => {
                limited = true;
                break;
            }
        }
    }
    Ok(limited)
}

// ── EC2 ──────────────────────────────────────────────────────────────────────

async fn ec2_instance_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = config.ec2_client();
    let resp = client
        .describe_instances()
        .instance_ids(source.id.clone())
        .send()
        .await?;

    for reservation in resp.reservations() {
        for instance in reservation.instances() {
            let groups = instance
                .security_groups()
                .iter()
                .filter_map(|g| g.group_id());
            for r in network(&config, instance.vpc_id(), instance.subnet_id(), groups) {
                push(&tx, r).await;
            }
            if let Some(iip) = instance.iam_instance_profile() {
                if let Some(arn) = iip.arn() {
                    if let Some(r) = reference(arn) {
                        push(&tx, r).await;
                    }
                }
            }
            for nic in instance.network_interfaces() {
                if let Some(nic_id) = nic.network_interface_id() {
                    if let Some(r) = network_interface_arn(&config, nic_id) {
                        push(&tx, r).await;
                    }
                }
            }
            for bdm in instance.block_device_mappings() {
                if let Some(ebs) = bdm.ebs() {
                    if let Some(vol_id) = ebs.volume_id() {
                        if let Some(r) = volume_arn(&config, vol_id) {
                            push(&tx, r).await;
                        }
                    }
                }
            }
        }
    }
    Ok(false)
}

/// What a volume uses and where it is attached: its KMS key and each
/// instance it is attached to. The source ID is the volume ID.
async fn volume_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let volume = crate::ebs::EbsClient::new(config.clone())
        .volume(&source.id)
        .await?;
    if !volume.kms_key.is_empty() {
        if let Some(r) = kms_key(&config, &volume.kms_key).await? {
            push(&tx, r).await;
        }
    }
    for attachment in &volume.attachments {
        let instance = format!("instance/{}", attachment.instance);
        let arn = arn_str(&config, "ec2", &config.region, &instance);
        if let Some(r) = (!attachment.instance.is_empty())
            .then(|| Resource::from_arn(&arn))
            .flatten()
        {
            push(&tx, r).await;
        }
    }
    Ok(false)
}

/// The ARN of an AMI or a snapshot, which has no account in it.
fn accountless_arn(config: &AwsConfig, resource: &str) -> Option<Resource> {
    Resource::from_arn(&crate::ami::accountless(config, resource))
}

/// What an AMI uses: the snapshots behind its block devices and their KMS
/// keys. The source ID is the AMI ID.
async fn image_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let image = crate::ami::AmiClient::new(config.clone())
        .image(&source.id)
        .await?;
    let mut keys = Vec::new();
    for device in &image.devices {
        if device.snapshot.is_empty() {
            continue;
        }
        if let Some(r) = accountless_arn(&config, &format!("snapshot/{}", device.snapshot)) {
            push(&tx, r).await;
        }
        if !device.kms_key.is_empty() && !keys.contains(&device.kms_key) {
            keys.push(device.kms_key.clone());
        }
    }
    for key in keys {
        if let Some(r) = kms_key(&config, &key).await? {
            push(&tx, r).await;
        }
    }
    Ok(false)
}

/// What a snapshot uses and what uses it: its volume, its KMS key and the
/// AMIs of the account built from it (from one read of the AMIs list). The
/// source ID is the snapshot ID.
async fn snapshot_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let snapshot = crate::snapshots::SnapshotClient::new(config.clone())
        .snapshot(&source.id)
        .await?;
    if let Some(r) = (!snapshot.volume.is_empty())
        .then(|| volume_arn(&config, &snapshot.volume))
        .flatten()
    {
        push(&tx, r).await;
    }
    if !snapshot.kms_key.is_empty() {
        if let Some(r) = kms_key(&config, &snapshot.kms_key).await? {
            push(&tx, r).await;
        }
    }
    let images = crate::ami::AmiClient::new(config.clone())
        .list_images()
        .await?;
    for image in images
        .iter()
        .filter(|i| i.devices.iter().any(|d| d.snapshot == snapshot.id))
    {
        if let Some(r) = accountless_arn(&config, &format!("image/{}", image.id)) {
            push(&tx, r).await;
        }
    }
    Ok(false)
}

// ── Elastic Load Balancing ─────────────────────────────────────────────────────

/// What a load balancer uses: its VPC, subnets and security groups, the
/// certificates of its listeners (each listener's full list, not only its
/// default) and its target groups. The source ID is the ARN.
async fn load_balancer_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = config.elbv2_client();
    let arn = if source.arn.is_empty() {
        source.id.clone()
    } else {
        source.arn.clone()
    };
    let found = client
        .describe_load_balancers()
        .load_balancer_arns(&arn)
        .send()
        .await
        .context("ELB DescribeLoadBalancers")?;
    let Some(lb) = found
        .load_balancers()
        .iter()
        .find(|lb| lb.load_balancer_arn() == Some(arn.as_str()))
    else {
        anyhow::bail!("ELB DescribeLoadBalancers did not return {arn}");
    };
    let subnets = lb.availability_zones().iter().filter_map(|z| z.subnet_id());
    let groups = lb.security_groups().iter().map(String::as_str);
    for r in network(&config, lb.vpc_id(), subnets, groups) {
        push(&tx, r).await;
    }
    let listeners = client
        .describe_listeners()
        .load_balancer_arn(&arn)
        .into_paginator()
        .send()
        .collect::<Result<Vec<_>, _>>()
        .await
        .context("ELB DescribeListeners")?;
    let mut certificates = std::collections::BTreeSet::<String>::new();
    for listener in listeners.iter().flat_map(|page| page.listeners()) {
        // Only a listener with a default certificate holds any.
        if listener.certificates().is_empty() {
            continue;
        }
        let pages = client
            .describe_listener_certificates()
            .listener_arn(listener.listener_arn().unwrap_or_default())
            .into_paginator()
            .send()
            .collect::<Result<Vec<_>, _>>()
            .await
            .context("ELB DescribeListenerCertificates")?;
        certificates.extend(
            pages
                .iter()
                .flat_map(|page| page.certificates())
                .filter_map(|c| c.certificate_arn())
                .map(str::to_string),
        );
    }
    for certificate in &certificates {
        if let Some(r) = reference(certificate) {
            push(&tx, r).await;
        }
    }
    let groups = client
        .describe_target_groups()
        .load_balancer_arn(&arn)
        .into_paginator()
        .send()
        .collect::<Result<Vec<_>, _>>()
        .await
        .context("ELB DescribeTargetGroups")?;
    for group in groups.iter().flat_map(|page| page.target_groups()) {
        if let Some(r) = group.target_group_arn().and_then(reference) {
            push(&tx, r).await;
        }
    }
    Ok(false)
}

// ── EC2 Auto Scaling ───────────────────────────────────────────────────────────

/// What a group uses: its subnets, target groups, instances and
/// service-linked role. The source ID is the group name.
async fn auto_scaling_group_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let group = crate::autoscaling::AutoScalingClient::new(config.clone())
        .describe(&source.id)
        .await?;
    for id in &group.subnets {
        if let Some(r) = subnet_arn(&config, id) {
            push(&tx, r).await;
        }
    }
    for arn in &group.target_groups {
        if let Some(r) = reference(arn) {
            push(&tx, r).await;
        }
    }
    for instance in &group.instances {
        let arn = arn_str(
            &config,
            "ec2",
            &config.region,
            &format!("instance/{}", instance.id),
        );
        if let Some(r) = (!instance.id.is_empty())
            .then(|| Resource::from_arn(&arn))
            .flatten()
        {
            push(&tx, r).await;
        }
    }
    if let Some(r) = reference(&group.service_linked_role) {
        push(&tx, r).await;
    }
    Ok(false)
}

// ── CodeBuild ──────────────────────────────────────────────────────────────────

/// The ECR repository of an image `{account}.dkr.ecr.{region}.amazonaws.com/
/// {repository}[:tag | @digest]`, by ARN; None for any other image.
pub(crate) fn ecr_image_repository(config: &AwsConfig, image: &str) -> Option<String> {
    let (host, path) = image.split_once('/')?;
    let mut parts = host.split('.');
    let account = parts.next()?;
    let (dkr, ecr, region) = (parts.next()?, parts.next()?, parts.next()?);
    if dkr != "dkr" || ecr != "ecr" || account.len() != 12 {
        return None;
    }
    let repository = path.split(['@', ':']).next().filter(|r| !r.is_empty())?;
    Some(format!(
        "arn:{}:ecr:{region}:{account}:repository/{repository}",
        crate::arn::partition(config)
    ))
}

/// What a build project uses: its service role, KMS key, VPC, subnets and
/// security groups, its CloudWatch log group, its ECR image repository and
/// its CodeCommit or S3 source. Never an environment variable or a
/// buildspec.
async fn build_project_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let call = config
        .codebuild_client()
        .batch_get_projects()
        .names(&source.id)
        .send();
    let out = crate::call::bounded("CodeBuild BatchGetProjects", call).await?;
    let Some(project) = out
        .projects()
        .iter()
        .find(|p| p.name() == Some(source.id.as_str()))
    else {
        anyhow::bail!(
            "CodeBuild project not found or not accessible: {}",
            source.id
        );
    };
    if let Some(key) = project.encryption_key() {
        if let Some(r) = kms_key(&config, key).await? {
            push(&tx, r).await;
        }
    }
    let mut found: Vec<Option<Resource>> = vec![project.service_role().and_then(reference)];
    if let Some(vpc) = project.vpc_config() {
        let subnets = vpc.subnets().iter().map(String::as_str);
        let groups = vpc.security_group_ids().iter().map(String::as_str);
        found.extend(
            network(&config, vpc.vpc_id(), subnets, groups)
                .into_iter()
                .map(Some),
        );
    }
    let logs = project.logs_config().and_then(|l| l.cloud_watch_logs());
    if logs.is_some_and(|l| l.status().as_str() == "ENABLED") {
        let default = format!("/aws/codebuild/{}", source.id);
        let group = logs.and_then(|l| l.group_name()).unwrap_or(&default);
        found.push(reference(&log_group_arn(&config, group)));
    }
    let image = project.environment().map(|e| e.image()).unwrap_or_default();
    found.push(ecr_image_repository(&config, image).and_then(|arn| reference(&arn)));
    if let Some(code) = project.source() {
        let location = code.location().unwrap_or_default();
        match code.r#type().as_str() {
            "CODECOMMIT" => {
                let name = location
                    .rsplit("/repos/")
                    .next()
                    .filter(|_| location.contains("/repos/"));
                let arn = name.map(|n| arn_str(&config, "codecommit", &config.region, n));
                found.push(arn.and_then(|a| reference(&a)));
            }
            "S3" => {
                found.push(reference(&crate::arn::bucket(&config, location)));
            }
            _ => {}
        }
    }
    for r in found.into_iter().flatten() {
        push(&tx, r).await;
    }
    Ok(false)
}

// ── CodePipeline ───────────────────────────────────────────────────────────────

/// What a pipeline uses: its service role, artifact bucket and key, and
/// what its actions name: each action's role, CodeBuild project, source
/// connection, S3 bucket, ECR repository, Lambda function, CloudFormation
/// stack and ECS cluster. Only the configuration keys that name one are
/// read; no other configuration value leaves the read.
async fn pipeline_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let call = config
        .codepipeline_client()
        .get_pipeline()
        .name(&source.id)
        .send();
    let out = crate::call::bounded("CodePipeline GetPipeline", call).await?;
    let Some(pipeline) = out.pipeline().filter(|p| !p.name().is_empty()) else {
        anyhow::bail!(
            "CodePipeline pipeline not found or not accessible: {}",
            source.id
        );
    };
    let region = config.region.clone();
    let bucket = |name: &str| crate::arn::bucket(&config, name);
    let regional = |service: &str, resource: &str| arn_str(&config, service, &region, resource);
    let mut found: Vec<Resource> = Vec::new();
    let mut add = |resource: Option<Resource>| {
        if let Some(r) = resource {
            if !found
                .iter()
                .any(|seen| seen.kind == r.kind && seen.id == r.id)
            {
                found.push(r);
            }
        }
    };
    add(reference(pipeline.role_arn()));
    let store = pipeline.artifact_store();
    if let Some(store) = store {
        add(reference(&bucket(store.location())));
    }
    let key = store
        .and_then(|s| s.encryption_key())
        .map(|k| k.id().to_string());
    for action in pipeline.stages().iter().flat_map(|s| s.actions()) {
        add(action.role_arn().and_then(reference));
        let provider = action
            .action_type_id()
            .map(|t| t.provider())
            .unwrap_or_default();
        let setting = |key: &str| {
            action
                .configuration()
                .and_then(|c| c.get(key))
                .map(String::as_str)
                .filter(|v| !v.is_empty())
        };
        match provider {
            "CodeBuild" => {
                let project = setting("ProjectName").map(|p| format!("project/{p}"));
                add(project.and_then(|p| reference(&regional("codebuild", &p))));
            }
            "CodeStarSourceConnection" => add(setting("ConnectionArn").and_then(reference)),
            "S3" => add(setting("BucketName").and_then(|b| reference(&bucket(b)))),
            "ECR" => {
                let repository = setting("RepositoryName").map(|r| format!("repository/{r}"));
                add(repository.and_then(|r| reference(&regional("ecr", &r))));
            }
            "Lambda" => add(setting("FunctionName").and_then(|f| {
                if f.starts_with("arn:") {
                    reference(f)
                } else {
                    reference(&regional("lambda", &format!("function:{f}")))
                }
            })),
            "CloudFormation" => {
                add(setting("StackName").map(|s| Resource::new(ResourceKind::Stack, s, s, &region)))
            }
            "ECS" => {
                let cluster = setting("ClusterName").map(|c| format!("cluster/{c}"));
                add(cluster.and_then(|c| reference(&regional("ecs", &c))));
            }
            _ => {}
        }
    }
    if let Some(key) = key {
        if let Some(r) = kms_key(&config, &key).await? {
            push(&tx, r).await;
        }
    }
    for resource in found {
        push(&tx, resource).await;
    }
    Ok(false)
}

// ── Firehose ───────────────────────────────────────────────────────────────────

/// What a Firehose stream reads and writes: its KMS key, the Kinesis stream
/// or MSK cluster it reads, and each destination's role and bucket or
/// domain. Never a record, token or endpoint key.
async fn delivery_stream_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let stream = crate::firehose::FirehoseClient::new(config.clone())
        .stream(&source.id)
        .await?;
    if let Some(r) = kms_key(&config, &stream.kms_key).await? {
        push(&tx, r).await;
    }
    let mut arns: Vec<String> = vec![stream.source.clone()];
    for destination in &stream.destinations {
        arns.push(destination.role_arn.clone());
        if destination.target.starts_with("arn:") {
            arns.push(destination.target.clone());
        }
    }
    push_arns(&tx, arns).await;
    Ok(false)
}

// ── SageMaker ──────────────────────────────────────────────────────────────────

/// The ECR repository an image URI names, by ARN:
/// `123456789012.dkr.ecr.us-east-2.amazonaws.com/repo@sha256:…` or `…:tag`.
fn ecr_repository(config: &AwsConfig, image: &str) -> Option<String> {
    let (host, path) = image.split_once('/')?;
    let mut parts = host.split('.');
    let account = parts.next()?;
    if parts.next()? != "dkr" || parts.next()? != "ecr" {
        return None;
    }
    let region = parts.next()?;
    let repository = path.split(['@', ':']).next().filter(|r| !r.is_empty())?;
    let partition = crate::arn::partition(config);
    Some(format!(
        "arn:{partition}:ecr:{region}:{account}:repository/{repository}"
    ))
}

/// What an endpoint uses: its endpoint configuration and the models it
/// serves, the role they run with, the KMS key, subnets and security
/// groups, the ECR repositories of its images and the buckets it captures
/// data and asynchronous results to. A configuration that cannot be read
/// warns and leaves the rest. Never an invoke.
async fn sagemaker_endpoint_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let detail = crate::sagemaker::SageMakerClient::new(config.clone())
        .endpoint_details(&source.id)
        .await?;
    let mut partial = false;
    let mut found: Vec<Resource> = Vec::new();
    let mut arns: Vec<String> = Vec::new();
    match &detail.config {
        Ok(c) => {
            if let Some(r) = kms_key(&config, &c.kms_key).await? {
                found.push(r);
            }
            arns.push(c.arn.clone());
            arns.push(c.execution_role.clone());
            let subnets = c.subnets.iter().map(String::as_str);
            let groups = c.security_groups.iter().map(String::as_str);
            found.extend(network(&config, None, subnets, groups));
            arns.push(crate::arn::bucket(&config, &c.async_output));
            arns.push(crate::arn::bucket(&config, &c.async_failure));
        }
        Err(warning) => {
            partial = true;
            let _ = tx.send(SearchUpdate::Warning(warning.clone())).await;
        }
    }
    for variant in &detail.variants {
        if !variant.model.is_empty() {
            let resource = format!("model/{}", variant.model.to_ascii_lowercase());
            arns.push(arn_str(&config, "sagemaker", &config.region, &resource));
        }
        arns.extend(ecr_repository(&config, &variant.image));
    }
    arns.push(crate::arn::bucket(&config, &detail.capture_destination));
    for r in found {
        push(&tx, r).await;
    }
    push_arns(&tx, arns).await;
    Ok(partial)
}

/// Who an IAM managed policy grants or bounds: the users, groups and roles
/// it is attached to, by name, as IAM names them in no ARN. The policy is
/// never attached, detached or edited.
async fn iam_policy_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    use crate::iam::policies::EntityKind;
    let entities = crate::IamClient::new(config)
        .entities(&source.arn)
        .await
        .map_err(anyhow::Error::msg)?;
    let mut seen = std::collections::HashSet::new();
    for entity in entities {
        let kind = match entity.kind {
            EntityKind::User => ResourceKind::User,
            EntityKind::Group => ResourceKind::Group,
            EntityKind::Role => ResourceKind::Role,
        };
        if seen.insert((kind, entity.name.clone())) {
            push(
                &tx,
                Resource::new(kind, &entity.name, &entity.name, "global"),
            )
            .await;
        }
    }
    Ok(false)
}

/// The resource a GuardDuty finding names, by its ARN. Nothing about the
/// finding changes.
async fn guardduty_finding_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let (detector, finding) = crate::guardduty::parse_arn(&source.id)
        .ok_or_else(|| anyhow::anyhow!("Not a GuardDuty finding ARN: {}", source.id))?;
    let arns = crate::GuardDutyClient::new(config)
        .references(detector, finding)
        .await?;
    push_arns(&tx, arns).await;
    Ok(false)
}

/// The resources a Security Hub finding names, by their ARNs. Nothing about
/// the finding changes.
async fn securityhub_finding_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let arns = crate::SecurityHubClient::new(config)
        .references(&source.id)
        .await?;
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What a CodeCommit repository encrypts with and notifies: its KMS key
/// and the SNS topics and Lambda functions its triggers call. No file or
/// commit is read.
async fn codecommit_repository_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let arns = crate::CodeCommitClient::new(config)
        .references(&source.id)
        .await?;
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What the compute environments of a Batch job queue run with and in: their
/// service and instance roles, subnets and security groups, ECS or EKS
/// cluster and launch template. Nothing is submitted or changed.
async fn batch_job_queue_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let environments = crate::BatchClient::new(config.clone())
        .queue_environments(&source.id)
        .await?;
    let mut arns = Vec::new();
    let mut found = Vec::new();
    for e in &environments {
        arns.push(e.service_role.clone());
        arns.push(e.instance_role.clone());
        arns.push(e.ecs_cluster_arn.clone());
        arns.push(e.eks_cluster_arn.clone());
        let template = match e.launch_template_id.as_str() {
            "" => e.launch_template_name.clone(),
            id => id.to_string(),
        };
        if !template.is_empty() {
            let id = format!("launch-template/{template}");
            arns.push(crate::arn::regional(&config, "ec2", &id));
        }
        let subnets = e.subnets.iter().map(String::as_str);
        let groups = e.security_groups.iter().map(String::as_str);
        found.extend(network(&config, None, subnets, groups));
    }
    for r in found {
        push(&tx, r).await;
    }
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What a Batch job logs to and runs as: its log group, its job role and
/// its execution role. No log is read.
async fn batch_job_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let job = crate::BatchClient::new(config.clone())
        .job_details(&source.id)
        .await?;
    let group = match job.log_group.as_str() {
        "" => String::new(),
        name => log_group_arn(&config, name),
    };
    push_arns(&tx, vec![group, job.job_role, job.execution_role]).await;
    Ok(false)
}

/// What a CodeConnections connection goes through: its host, when it has
/// one. No token or provider credential is read.
async fn code_connection_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let connection = crate::CodeConnectionsClient::new(config)
        .connection(&source.id)
        .await?;
    push_arns(&tx, vec![connection.host_arn]).await;
    Ok(false)
}

/// What a CodeArtifact repository encrypts with and searches: the KMS key
/// of its domain and its upstream repositories. No package is read.
/// shortcut: an upstream repository is taken to be in the domain owner's
/// account, as nearly all are; upgrade by reading each one.
async fn codeartifact_repository_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let (domain, name) = source.id.split_once('/').ok_or_else(|| {
        anyhow::anyhow!("CodeArtifact repository is not domain/name: {}", source.id)
    })?;
    // The ARN carries the account that owns the repository.
    let owner = source
        .arn
        .split(':')
        .nth(4)
        .filter(|a| !a.is_empty())
        .unwrap_or(&config.account_id)
        .to_string();
    let arns = crate::CodeArtifactClient::new(config)
        .references(domain, &owner, name)
        .await?;
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What a CodeDeploy application deploys with and to: for each deployment
/// group its service role, Auto Scaling groups, target groups, ECS clusters
/// and services and the topics of its triggers. No deployment is read.
async fn codedeploy_application_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let groups = crate::CodeDeployClient::new(config.clone())
        .groups(&source.id)
        .await
        .map_err(anyhow::Error::msg)?;
    let region = config.region.clone();
    let mut arns: Vec<String> = Vec::new();
    let mut found: Vec<Resource> = Vec::new();
    let mut target_groups: Vec<String> = Vec::new();
    for group in &groups {
        arns.push(group.service_role.clone());
        arns.extend(group.trigger_targets.iter().cloned());
        for name in &group.auto_scaling_groups {
            let asg = Resource::new(ResourceKind::AutoScalingGroup, name, name, &region);
            if !found.iter().any(|r| r.id == asg.id) {
                found.push(asg);
            }
        }
        for service in &group.ecs_services {
            if let Some((cluster, _)) = service.split_once('/') {
                arns.push(arn_str(
                    &config,
                    "ecs",
                    &region,
                    &format!("cluster/{cluster}"),
                ));
                arns.push(arn_str(
                    &config,
                    "ecs",
                    &region,
                    &format!("service/{service}"),
                ));
            }
        }
        target_groups.extend(group.target_groups.iter().cloned());
    }
    target_groups.sort();
    target_groups.dedup();
    let mut partial = false;
    for names in target_groups.chunks(20) {
        let call = config
            .elbv2_client()
            .describe_target_groups()
            .set_names(Some(names.to_vec()))
            .send();
        match crate::call::section("ELB DescribeTargetGroups", call).await {
            Ok(out) => arns.extend(
                out.target_groups()
                    .iter()
                    .filter_map(|t| t.target_group_arn().map(str::to_string)),
            ),
            Err(warning) => {
                partial = true;
                let _ = tx.send(SearchUpdate::Warning(warning)).await;
            }
        }
    }
    for r in found {
        push(&tx, r).await;
    }
    push_arns(&tx, arns).await;
    Ok(partial)
}

/// What a managed node is and runs as: an EC2 node's instance and
/// instance profile, and the IAM role the node reports. Nothing is sent to
/// the node.
async fn managed_node_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let arns = crate::SsmClient::new(config).references(&source.id).await?;
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What a HyperPod cluster runs on and with: the EKS cluster that
/// orchestrates it, its subnets and security groups, the role it runs
/// with, then the role and the lifecycle scripts bucket of each instance
/// group. Its nodes are not listed: none is reached.
async fn hyperpod_cluster_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    // SageMaker takes the ARN wherever it takes the name.
    let detail = crate::sagemaker::SageMakerClient::new(config.clone())
        .cluster_details(&source.id)
        .await?;
    let subnets = detail.subnets.iter().map(String::as_str);
    let groups = detail.security_groups.iter().map(String::as_str);
    let found = network(&config, None, subnets, groups);
    let mut arns = vec![detail.cluster_role.clone()];
    for group in &detail.groups {
        arns.push(group.execution_role.clone());
        arns.push(crate::arn::bucket(&config, &group.lifecycle_scripts));
    }
    push_arns(&tx, vec![detail.eks_cluster.clone()]).await;
    for r in found {
        push(&tx, r).await;
    }
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What an EMR cluster runs in and with: its subnet and security groups,
/// its service role, instance profile and log bucket, by ARN only. Nothing
/// on the cluster is read beyond its description.
async fn emr_cluster_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let (detail, arns) = crate::EmrClient::new(config.clone())
        .references(&source.id)
        .await?;
    let groups = [
        &detail.primary_security_group,
        &detail.core_security_group,
        &detail.service_access_security_group,
    ]
    .into_iter()
    .chain(&detail.additional_primary_security_groups)
    .chain(&detail.additional_core_security_groups)
    .map(String::as_str);
    for r in network(&config, None, [detail.subnet.as_str()], groups) {
        push(&tx, r).await;
    }
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What an RDS snapshot was taken from and is kept with: its DB instance or
/// cluster, its KMS key and its VPC. The snapshot is only described.
async fn rds_snapshot_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let cluster = source.arn.contains(":cluster-snapshot:");
    let d = crate::rds::snapshots::RdsSnapshotClient::new(config.clone())
        .snapshot(&source.id, cluster)
        .await?;
    for r in network(&config, Some(d.vpc.as_str()), [], []) {
        push(&tx, r).await;
    }
    let from = match (cluster, d.source.as_str()) {
        (_, "") => String::new(),
        (true, name) => {
            crate::arn::format(&config, "rds", &config.region, &format!("cluster:{name}"))
        }
        (false, name) => crate::arn::format(&config, "rds", &config.region, &format!("db:{name}")),
    };
    let key = if d.kms_key.starts_with("arn:") {
        d.kms_key.clone()
    } else {
        String::new()
    };
    let arns: Vec<String> = [from, key].into_iter().filter(|a| !a.is_empty()).collect();
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What an Amazon MQ broker runs in and with: its subnets and security
/// groups, its KMS key and the log groups it writes to, by ARN only. No
/// user, password, message or queue is read.
async fn mq_broker_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let (detail, arns) = crate::MqClient::new(config.clone())
        .references(&source.id)
        .await?;
    let subnets = detail.subnets.iter().map(String::as_str);
    let groups = detail.security_groups.iter().map(String::as_str);
    for r in network(&config, None, subnets, groups) {
        push(&tx, r).await;
    }
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What the widgets of a CloudWatch dashboard show: its alarms and the log
/// groups of its queries, by ARN. Only the dashboard body is read.
async fn cloudwatch_dashboard_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let arns = crate::cw::dashboards::DashboardsClient::new(config)
        .references(&source.id)
        .await?;
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What an App Runner service runs with: its ECR repository, connection,
/// roles, VPC connector and KMS key, by ARN only. No environment value is
/// read.
async fn apprunner_service_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    // The id is the ARN, as App Runner takes it.
    let arns = crate::AppRunnerClient::new(config)
        .references(&source.id)
        .await?;
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What a Lambda layer is signed with: the signing profile version and job
/// of its newest version, by ARN. Its content is never downloaded.
async fn lambda_layer_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let detail = crate::LambdaClient::new(config)
        .layer_details(&source.id)
        .await?;
    let arns: Vec<String> = detail
        .content
        .iter()
        .flat_map(|c| {
            [
                c.signing_profile_version_arn.clone(),
                c.signing_job_arn.clone(),
            ]
        })
        .filter(|arn| arn.starts_with("arn:"))
        .collect();
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What an AppSync API runs with and calls: its data sources' resources and
/// roles, its web ACL, log and merged API roles, user pools and Lambda
/// authorizers, by ARN only. No API key or schema is read.
async fn appsync_api_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let (_, arns) = crate::AppSyncClient::new(config)
        .references(&source.id)
        .await?;
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What an ECS task definition runs with: its roles, the ECR repositories
/// of its images, its log groups and the secrets and parameters it reads,
/// by ARN only. No secret or variable value is read.
async fn ecs_task_definition_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    // The ARN names the revision; the family alone reads the latest.
    let id = if source.arn.is_empty() {
        source.id.clone()
    } else {
        source.arn.clone()
    };
    let arns = crate::EcsClient::new(config)
        .task_definition_references(&id)
        .await?;
    push_arns(&tx, arns).await;
    Ok(false)
}

/// What an MSK cluster runs in and with: its subnets and security groups,
/// its KMS key, the log group, bucket and Firehose stream its brokers log
/// to, its configuration and its SASL/SCRAM secrets, by ARN only. No topic,
/// message or secret value is read.
async fn msk_cluster_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    // The id is the ARN, as MSK takes it.
    let (detail, arns) = crate::MskClient::new(config.clone())
        .references(&source.id)
        .await?;
    let subnets = detail.subnets.iter().map(String::as_str);
    let groups = detail.security_groups.iter().map(String::as_str);
    for r in network(&config, None, subnets, groups) {
        push(&tx, r).await;
    }
    push_arns(&tx, arns).await;
    Ok(false)
}

// ── Step Functions ─────────────────────────────────────────────────────────────

/// What a state machine runs with and calls: its role, its log groups, its
/// KMS key, then every Lambda function, SNS topic, SQS queue, DynamoDB
/// table, ECS cluster, Glue job, nested state machine, EventBridge bus and
/// S3 bucket its definition names. The definition is text; nothing is run.
async fn state_machine_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let arn = if source.arn.is_empty() {
        &source.id
    } else {
        &source.arn
    };
    let detail = crate::stepfunctions::StepFunctionsClient::new(config.clone())
        .describe_state_machine(arn)
        .await?;
    let mut arns = vec![detail.role_arn.clone()];
    arns.extend(detail.log_groups.iter().cloned());
    arns.push(kms_key_arn(&config, &detail.kms_key));
    arns.extend(crate::stepfunctions::definition_targets(
        &config,
        &detail.definition,
    ));
    push_arns(&tx, arns).await;
    Ok(false)
}

/// The key a state machine encrypts with, by its ARN, ID or alias.
fn kms_key_arn(config: &AwsConfig, key: &str) -> String {
    match key {
        "" => String::new(),
        arn if arn.starts_with("arn:") => arn.to_string(),
        alias if alias.starts_with("alias/") => crate::arn::regional(config, "kms", alias),
        id => crate::arn::regional(config, "kms", &format!("key/{id}")),
    }
}

/// What an execution ran: its state machine, then the Lambda functions its
/// events called. A history that cannot be read is a partial result.
async fn execution_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let arn = if source.arn.is_empty() {
        &source.id
    } else {
        &source.arn
    };
    let detail = crate::stepfunctions::StepFunctionsClient::new(config)
        .execution_detail(arn)
        .await?;
    let mut arns = vec![detail.state_machine_arn.clone()];
    arns.extend(detail.functions.iter().cloned());
    push_arns(&tx, arns).await;
    Ok(detail.events.is_err())
}

// ── SES ────────────────────────────────────────────────────────────────────────

/// The public hosted zone that holds `domain`, or the nearest domain above
/// it, where its DKIM and MAIL FROM records go.
async fn hosted_zone_of(config: &AwsConfig, domain: &str) -> Result<Option<String>> {
    let labels: Vec<&str> = domain.trim_end_matches('.').split('.').collect();
    // Never a top-level domain alone.
    for start in 0..labels.len().saturating_sub(1) {
        let name = format!("{}.", labels[start..].join("."));
        let call = config
            .route53_client()
            .list_hosted_zones_by_name()
            .dns_name(&name)
            .max_items(1)
            .send();
        let out = crate::call::bounded("Route 53 ListHostedZonesByName", call).await?;
        let zone = out.hosted_zones().iter().find(|z| {
            z.name().eq_ignore_ascii_case(&name) && !z.config().is_some_and(|c| c.private_zone())
        });
        if let Some(zone) = zone {
            let id = zone.id().trim_start_matches("/hostedzone/");
            let partition = crate::arn::partition(config);
            return Ok(Some(format!("arn:{partition}:route53:::hostedzone/{id}")));
        }
    }
    Ok(None)
}

/// What an identity uses: its configuration set and where that set sends
/// events (SNS topics, Firehose streams and their roles, event buses), and
/// the Route 53 hosted zone that holds its DNS records. A part that cannot
/// be read warns and leaves the rest. Never a message or a policy.
async fn ses_identity_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = crate::ses::SesClient::new(config.clone());
    let detail = client.identity_details(&source.id).await?;
    let mut partial = false;
    let mut arns: Vec<String> = Vec::new();
    let set = detail.configuration_set.clone();
    if !set.is_empty() {
        let resource = format!("configuration-set/{set}");
        arns.push(arn_str(&config, "ses", &config.region, &resource));
        match client.event_destinations(&set).await {
            Ok(found) => arns.extend(found),
            Err(warning) => {
                partial = true;
                let _ = tx.send(SearchUpdate::Warning(warning)).await;
            }
        }
    }
    let domain = source.id.rsplit('@').next().unwrap_or_default().to_string();
    match hosted_zone_of(&config, &domain).await {
        Ok(zone) => arns.extend(zone),
        Err(error) => {
            partial = true;
            let _ = tx.send(SearchUpdate::Warning(format!("{error:#}"))).await;
        }
    }
    push_arns(&tx, arns).await;
    Ok(partial)
}

// ── Redshift ───────────────────────────────────────────────────────────────────

/// What a cluster uses: its KMS key, VPC and security groups, the IAM roles
/// it can assume, the secret that holds its admin password and where it
/// writes its audit logs. A logging status that cannot be read warns and
/// leaves the rest. Never a password, query or data.
async fn redshift_cluster_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = crate::redshift::RedshiftClient::new(config.clone());
    let (cluster, logging) = tokio::join!(client.cluster(&source.id), client.logging(&source.id));
    let cluster = cluster?;
    if let Some(r) = kms_key(&config, &cluster.kms_key).await? {
        push(&tx, r).await;
    }
    let groups = cluster.security_groups.iter().map(String::as_str);
    let found = network(&config, Some(cluster.vpc_id.as_str()), [], groups);
    let mut arns: Vec<String> = cluster.roles.iter().map(|r| r.arn.clone()).collect();
    arns.push(cluster.password_secret.clone());
    let mut partial = false;
    match logging {
        Ok(logging) if logging.enabled && logging.destination == "cloudwatch" => {
            for kind in &logging.exports {
                let name = format!("/aws/redshift/cluster/{}/{kind}", cluster.id);
                arns.push(log_group_arn(&config, &name));
            }
        }
        Ok(logging) if logging.enabled => arns.push(crate::arn::bucket(&config, &logging.bucket)),
        Ok(_) => {}
        Err(warning) => {
            partial = true;
            let _ = tx.send(SearchUpdate::Warning(warning)).await;
        }
    }
    for r in found {
        push(&tx, r).await;
    }
    push_arns(&tx, arns).await;
    Ok(partial)
}

// ── Glue ───────────────────────────────────────────────────────────────────────

/// What a Glue job uses: the role it runs with, the bucket of its script,
/// the connections it opens and its security configuration. Never an
/// argument, since arguments can hold secrets.
async fn glue_job_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let job = crate::glue::GlueClient::new(config.clone())
        .job(&source.id)
        .await?;
    let mut arns: Vec<String> = vec![
        job.role.clone(),
        crate::arn::bucket(&config, &job.script_location),
    ];
    for name in &job.connections {
        arns.push(arn_str(
            &config,
            "glue",
            &config.region,
            &format!("connection/{name}"),
        ));
    }
    if !job.security_configuration.is_empty() {
        let resource = format!("securityConfiguration/{}", job.security_configuration);
        arns.push(arn_str(&config, "glue", &config.region, &resource));
    }
    push_arns(&tx, arns).await;
    Ok(false)
}

// ── Athena ─────────────────────────────────────────────────────────────────────

/// What a workgroup uses: the bucket its results go to, the KMS key that
/// encrypts them and the role its calculations run with. Never a query's
/// text or a result.
async fn workgroup_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let (_, settings) = crate::athena::AthenaClient::new(config.clone())
        .workgroup(&source.id)
        .await?;
    if let Some(r) = kms_key(&config, &settings.kms_key).await? {
        push(&tx, r).await;
    }
    let bucket = crate::arn::bucket(&config, &settings.output_location);
    push_arns(&tx, vec![bucket, settings.execution_role]).await;
    Ok(false)
}

// ── OpenSearch ─────────────────────────────────────────────────────────────────

/// What a domain uses: its KMS key, VPC, subnets and security groups, the
/// log groups it publishes to, its custom endpoint's certificate and the
/// Cognito user pool Dashboards signs in with. Never an index, a document
/// or its access policy.
async fn opensearch_domain_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let domain = crate::opensearch::OpenSearchClient::new(config.clone())
        .domain(&source.id)
        .await?;
    if let Some(r) = kms_key(&config, &domain.kms_key).await? {
        push(&tx, r).await;
    }
    // A public domain has no VPC.
    let mut found: Vec<Resource> = Vec::new();
    if !domain.vpc_id.is_empty() {
        let subnets = domain.subnets.iter().map(String::as_str);
        let groups = domain.security_groups.iter().map(String::as_str);
        found = network(&config, Some(domain.vpc_id.as_str()), subnets, groups);
    }
    let mut arns: Vec<String> = Vec::new();
    for log in domain.logs.iter().filter(|l| l.enabled == Some(true)) {
        arns.push(log.log_group_arn.clone());
    }
    if !domain.user_pool_id.is_empty() {
        let resource = format!("userpool/{}", domain.user_pool_id);
        arns.push(arn_str(&config, "cognito-idp", &config.region, &resource));
    }
    arns.push(domain.certificate_arn.clone());
    for r in found {
        push(&tx, r).await;
    }
    push_arns(&tx, arns).await;
    Ok(false)
}

// ── WAF ────────────────────────────────────────────────────────────────────────

/// What a web ACL protects and uses: each resource it protects, the IP
/// sets, rule groups and regex pattern sets its rules reference, and where
/// it logs. A list that cannot be read warns and leaves the rest. Never a
/// rule's match values or a sampled request.
async fn web_acl_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let acl = crate::waf::WebAcl {
        name: source.name.clone(),
        id: source.id.clone(),
        arn: source.arn.clone(),
        description: String::new(),
        scope: crate::waf::scope_of(&source.arn).into(),
    };
    let client = crate::waf::WafClient::new(config);
    let (detail, resources, logging) = tokio::join!(
        client.web_acl_details(&acl),
        client.resources(&acl),
        client.logging_config(&acl)
    );
    let detail = detail?;
    let logging = logging.map(|l| l.destinations);
    let mut partial = false;
    let mut arns: Vec<String> = Vec::new();
    for read in [resources, logging] {
        match read {
            Ok(found) => arns.extend(found),
            Err(warning) => {
                partial = true;
                let _ = tx.send(SearchUpdate::Warning(warning)).await;
            }
        }
    }
    arns.extend(detail.rules.into_iter().map(|r| r.reference));
    push_arns(&tx, arns).await;
    Ok(partial)
}

// ── Kinesis ────────────────────────────────────────────────────────────────────

/// What a data stream uses and what reads it: its KMS key and the Lambda
/// functions an event source mapping feeds from it. The source ID is the
/// stream name; a consumer ARN names its stream. No record is ever read.
async fn data_stream_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let resource = format!("stream/{}", source.id);
    let arn = arn_str(&config, "kinesis", &config.region, &resource);
    let call = config
        .kinesis_client()
        .describe_stream_summary()
        .stream_arn(&arn)
        .send();
    let mappings = config
        .lambda_client()
        .list_event_source_mappings()
        .event_source_arn(&arn)
        .into_paginator()
        .send()
        .collect::<std::result::Result<Vec<_>, _>>();
    let (summary, mappings) = tokio::join!(
        crate::call::bounded("Kinesis DescribeStreamSummary", call),
        crate::call::bounded("Lambda ListEventSourceMappings", mappings)
    );
    let summary = summary?;
    let key = summary
        .stream_description_summary()
        .and_then(|s| s.key_id())
        .filter(|key| !key.is_empty());
    if let Some(key) = key {
        if let Some(r) = kms_key(&config, key).await? {
            push(&tx, r).await;
        }
    }
    let mut functions: Vec<&str> = Vec::new();
    let mappings = mappings?;
    for mapping in mappings
        .iter()
        .flat_map(|page| page.event_source_mappings())
    {
        if let Some(function) = mapping.function_arn() {
            if !functions.contains(&function) {
                functions.push(function);
            }
        }
    }
    for function in functions {
        if let Some(r) = reference(function) {
            push(&tx, r).await;
        }
    }
    Ok(false)
}

// ── Cognito ────────────────────────────────────────────────────────────────────

/// What a user pool uses: its Lambda triggers, the KMS key of its custom
/// senders, the IAM role it sends SMS with, the SES identity it sends email
/// from and the IAM roles of its groups. Never a user, client or secret.
async fn user_pool_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = config.cognito_client();
    let call = client.describe_user_pool().user_pool_id(&source.id).send();
    let groups = client
        .list_groups()
        .user_pool_id(&source.id)
        .into_paginator()
        .send()
        .collect::<std::result::Result<Vec<_>, _>>();
    let (pool, groups) = tokio::join!(
        crate::call::bounded("Cognito DescribeUserPool", call),
        crate::call::bounded("Cognito ListGroups", groups)
    );
    let pool = pool?;
    let Some(pool) = pool.user_pool() else {
        anyhow::bail!(
            "Cognito user pool not found or not accessible: {}",
            source.id
        );
    };
    let mut arns: Vec<String> = Vec::new();
    let mut add = |arn: Option<&str>| {
        if let Some(arn) = arn.filter(|a| !a.is_empty()) {
            if !arns.iter().any(|seen| seen == arn) {
                arns.push(arn.to_string());
            }
        }
    };
    if let Some(l) = pool.lambda_config() {
        for arn in [
            l.pre_sign_up(),
            l.custom_message(),
            l.post_confirmation(),
            l.pre_authentication(),
            l.post_authentication(),
            l.define_auth_challenge(),
            l.create_auth_challenge(),
            l.verify_auth_challenge_response(),
            l.pre_token_generation(),
            l.pre_token_generation_config().map(|c| c.lambda_arn()),
            l.user_migration(),
            l.custom_sms_sender().map(|c| c.lambda_arn()),
            l.custom_email_sender().map(|c| c.lambda_arn()),
            l.inbound_federation().map(|c| c.lambda_arn()),
        ] {
            add(arn);
        }
    }
    add(pool.sms_configuration().map(|s| s.sns_caller_arn()));
    add(pool.email_configuration().and_then(|e| e.source_arn()));
    for group in groups?.iter().flat_map(|page| page.groups()) {
        add(group.role_arn());
    }
    let key = pool.lambda_config().and_then(|l| l.kms_key_id());
    if let Some(key) = key {
        if let Some(r) = kms_key(&config, key).await? {
            push(&tx, r).await;
        }
    }
    for arn in &arns {
        if let Some(r) = reference(arn) {
            push(&tx, r).await;
        }
    }
    Ok(false)
}

// ── ElastiCache ────────────────────────────────────────────────────────────────

/// What a cache uses: its KMS key, VPC, subnets and security groups, its
/// notification topic and the log groups or Firehose streams it delivers
/// logs to. A replication group (the source ID is its name) is read with
/// its first member cluster; a cluster ARN names a cluster outside one.
async fn cache_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    use aws_sdk_elasticache::types::{CacheCluster, LogDeliveryConfiguration};
    let client = config.elasticache_client();
    let cluster_id = |id: &str| {
        let call = client.describe_cache_clusters().cache_cluster_id(id).send();
        async move {
            let out = crate::call::bounded("ElastiCache DescribeCacheClusters", call).await?;
            Ok::<_, anyhow::Error>(out.cache_clusters().first().cloned())
        }
    };
    let (key, logs, cluster): (Option<String>, Vec<LogDeliveryConfiguration>, _) =
        if source.arn.contains(":cluster:") {
            let cluster = cluster_id(&source.id).await?;
            let Some(cluster) = cluster else {
                anyhow::bail!(
                    "ElastiCache cache not found or not accessible: {}",
                    source.id
                );
            };
            (
                None,
                cluster.log_delivery_configurations().to_vec(),
                cluster,
            )
        } else {
            let call = client
                .describe_replication_groups()
                .replication_group_id(&source.id)
                .send();
            let out = crate::call::bounded("ElastiCache DescribeReplicationGroups", call).await?;
            let Some(group) = out
                .replication_groups()
                .iter()
                .find(|g| g.replication_group_id() == Some(source.id.as_str()))
            else {
                anyhow::bail!(
                    "ElastiCache cache not found or not accessible: {}",
                    source.id
                );
            };
            let member = match group.member_clusters().first() {
                Some(id) => cluster_id(id).await?,
                None => None,
            };
            let key = group.kms_key_id().map(str::to_string);
            let logs = group.log_delivery_configurations().to_vec();
            let member = member.unwrap_or_else(|| CacheCluster::builder().build());
            (key, logs, member)
        };
    if let Some(key) = key.as_deref() {
        if let Some(r) = kms_key(&config, key).await? {
            push(&tx, r).await;
        }
    }
    if let Some(name) = cluster.cache_subnet_group_name() {
        let call = client
            .describe_cache_subnet_groups()
            .cache_subnet_group_name(name)
            .send();
        let out = crate::call::bounded("ElastiCache DescribeCacheSubnetGroups", call).await?;
        for group in out.cache_subnet_groups() {
            let subnets = group.subnets().iter().filter_map(|s| s.subnet_identifier());
            for r in network(&config, group.vpc_id(), subnets, []) {
                push(&tx, r).await;
            }
        }
    }
    let groups = cluster
        .security_groups()
        .iter()
        .filter_map(|g| g.security_group_id());
    for r in network(&config, None, [], groups) {
        push(&tx, r).await;
    }
    if let Some(r) = cluster
        .notification_configuration()
        .and_then(|n| n.topic_arn())
        .and_then(reference)
    {
        push(&tx, r).await;
    }
    for log in &logs {
        let Some(details) = log.destination_details() else {
            continue;
        };
        let group = details
            .cloud_watch_logs_details()
            .and_then(|d| d.log_group())
            .map(|name| log_group_arn(&config, name));
        let stream = details
            .kinesis_firehose_details()
            .and_then(|d| d.delivery_stream())
            .map(|name| {
                let resource = format!("deliverystream/{name}");
                arn_str(&config, "firehose", &config.region, &resource)
            });
        for arn in group.into_iter().chain(stream) {
            if let Some(r) = reference(&arn) {
                push(&tx, r).await;
            }
        }
    }
    Ok(false)
}

// ── CloudFront ─────────────────────────────────────────────────────────────────

/// The bucket an S3 domain names: `{bucket}.s3.amazonaws.com`,
/// `{bucket}.s3.{region}.amazonaws.com`, `{bucket}.s3-{region}...` or a
/// website endpoint `{bucket}.s3-website[-.]{region}...`. None for any
/// other domain.
pub(crate) fn s3_bucket(domain: &str) -> Option<&str> {
    let host = domain
        .strip_suffix(".amazonaws.com")
        .or_else(|| domain.strip_suffix(".amazonaws.com.cn"))?;
    let labels: Vec<&str> = host.split('.').collect();
    let at = labels
        .iter()
        .rposition(|l| *l == "s3" || l.starts_with("s3-"))?;
    (at > 0).then(|| &host[..labels[..at].join(".").len()])
}

/// The Region of an Elastic Load Balancing domain:
/// `{name}.{region}.elb.amazonaws.com` (Application and Classic) or
/// `{name}.elb.{region}.amazonaws.com` (Network). None for any other.
pub(crate) fn elb_region(domain: &str) -> Option<&str> {
    let host = domain.strip_suffix(".amazonaws.com")?;
    let labels: Vec<&str> = host.split('.').collect();
    match labels.as_slice() {
        [.., region, "elb"] if labels.len() > 2 => Some(region),
        [.., "elb", region] if labels.len() > 2 => Some(region),
        _ => None,
    }
}

/// What a distribution uses: its certificate and web ACL, the buckets and
/// load balancers of its origins, its logging bucket, and the Lambda@Edge
/// and CloudFront functions of its behaviors, each once. A load balancer
/// origin is found by its domain, in this Region only.
async fn distribution_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let got = config
        .cloudfront_client()
        .get_distribution()
        .id(&source.id)
        .send()
        .await
        .context("CloudFront GetDistribution")?;
    let Some(d) = got.distribution().and_then(|d| d.distribution_config()) else {
        anyhow::bail!("CloudFront GetDistribution {}: no configuration", source.id);
    };
    let mut arns: Vec<String> = Vec::new();
    let viewer = d.viewer_certificate();
    arns.extend(
        viewer
            .and_then(|v| v.acm_certificate_arn())
            .map(str::to_string),
    );
    // A WAF Classic web ACL is named by an ID, not an ARN.
    arns.extend(
        d.web_acl_id()
            .filter(|id| id.starts_with("arn:"))
            .map(str::to_string),
    );
    let bucket = |name: &str| crate::arn::bucket(&config, name);
    let mut balancers = Vec::new();
    for origin in d.origins().map(|o| o.items()).unwrap_or_default() {
        let domain = origin.domain_name();
        if let Some(name) = s3_bucket(domain) {
            arns.push(bucket(name));
        } else if let Some(region) = elb_region(domain) {
            balancers.push((domain.to_ascii_lowercase(), region.to_string()));
        }
    }
    let logging = d.logging().filter(|l| l.enabled());
    arns.extend(logging.and_then(|l| s3_bucket(l.bucket())).map(bucket));
    let default = d.default_cache_behavior();
    let behaviors = d.cache_behaviors().map(|b| b.items()).unwrap_or_default();
    let lambdas = default
        .and_then(|b| b.lambda_function_associations())
        .into_iter()
        .chain(
            behaviors
                .iter()
                .filter_map(|b| b.lambda_function_associations()),
        )
        .flat_map(|a| a.items())
        .map(|a| a.lambda_function_arn().to_string());
    let functions = default
        .and_then(|b| b.function_associations())
        .into_iter()
        .chain(behaviors.iter().filter_map(|b| b.function_associations()))
        .flat_map(|a| a.items())
        .map(|a| a.function_arn().to_string());
    let lambdas: Vec<String> = lambdas.chain(functions).collect();
    if !balancers.is_empty() {
        let here: Vec<&(String, String)> = balancers
            .iter()
            .filter(|(_, r)| *r == config.region)
            .collect();
        if !here.is_empty() {
            let pages = config
                .elbv2_client()
                .describe_load_balancers()
                .into_paginator()
                .send()
                .collect::<Result<Vec<_>, _>>()
                .await
                .context("ELB DescribeLoadBalancers")?;
            let all: Vec<_> = pages.iter().flat_map(|p| p.load_balancers()).collect();
            for (domain, _) in &here {
                let name = domain.trim_start_matches("dualstack.");
                match all.iter().find(|lb| {
                    lb.dns_name()
                        .is_some_and(|dns| dns.eq_ignore_ascii_case(name))
                }) {
                    Some(lb) => arns.extend(lb.load_balancer_arn().map(str::to_string)),
                    None => {
                        let _ = tx
                            .send(SearchUpdate::Warning(format!(
                                "No load balancer of this Region has the origin domain {domain}"
                            )))
                            .await;
                    }
                }
            }
        }
        for (domain, region) in balancers.iter().filter(|(_, r)| *r != config.region) {
            let _ = tx
                .send(SearchUpdate::Warning(format!(
                    "The load balancer of origin {domain} is in {region}: look it up there"
                )))
                .await;
        }
    }
    arns.extend(lambdas);
    push_arns(&tx, arns).await;
    Ok(false)
}

// ── DynamoDB ───────────────────────────────────────────────────────────────────

async fn ddb_table_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = config.dynamodb_client();
    let resp = client
        .describe_table()
        .table_name(&source.id)
        .send()
        .await?;

    if let Some(table) = resp.table() {
        // KMS key for SSE
        if let Some(sse) = table.sse_description() {
            if let Some(kms_arn) = sse.kms_master_key_arn() {
                if let Some(r) = reference(kms_arn) {
                    push(&tx, r).await;
                }
            }
        }
        // Don't emit self (table ARN == source ARN)
        // Stream references: if table has stream specification enabled, the stream
        // ARN is tableArn/stream/timestamp — but from_arn normalizes table/name/stream/ts
        // to the parent table. We don't emit self, so skip table_arn if it equals source.
    }

    Ok(false)
}

// ── CloudFormation ───────────────────────────────────────────────────────────

async fn cfn_stack_resources_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = config.cloudformation_client();
    let mut token: Option<String> = None;
    let mut pagination = Pagination::streaming(RESULT_LIMIT);
    let mut count = 0;
    let mut limited = false;
    loop {
        let mut req = client.list_stack_resources().stack_name(&source.id);
        if let Some(t) = &token {
            req = req.next_token(t);
        }
        let resp = req.send().await?;
        for res in resp.stack_resource_summaries() {
            if let Some(pid) = res.physical_resource_id() {
                if let Some(rtype) = res.resource_type() {
                    if let Some(r) = cfn_resource(rtype, pid, &config) {
                        push(&tx, r).await;
                    }
                } else if let Some(r) = reference(pid) {
                    push(&tx, r).await;
                }
            }
            count += 1;
        }
        let next = resp.next_token().map(str::to_owned);
        match next_related_page(&mut pagination, next, count, &tx).await {
            Ok(Some(next)) => token = Some(next),
            Ok(None) => break,
            Err(()) => {
                limited = true;
                break;
            }
        }
    }
    Ok(limited)
}

// ── KMS ──────────────────────────────────────────────────────────────────────

/// The KMS key a resource names by alias, key ID or key ARN, as a Key
/// resource; none for an empty name. Anything but a key ARN is resolved
/// with KMS DescribeKey, and an alias, such as `alias/aws/sqs`, names the
/// key it opens.
async fn kms_key(config: &AwsConfig, key: &str) -> Result<Option<Resource>> {
    if key.is_empty() {
        return Ok(None);
    }
    let is_key_arn = key.starts_with("arn:") && key.contains(":key/");
    let arn = if is_key_arn {
        key.to_string()
    } else {
        let described = config
            .kms_client()
            .describe_key()
            .key_id(key)
            .send()
            .await
            .map_err(|error| {
                anyhow!(
                    "KMS DescribeKey {key}: {}",
                    aws_sdk_kms::error::DisplayErrorContext(error)
                )
            })?;
        described
            .key_metadata()
            .and_then(|meta| meta.arn())
            .ok_or_else(|| anyhow!("KMS DescribeKey {key}: no key ARN returned"))?
            .to_string()
    };
    Ok(reference(&arn).map(|mut resource| {
        // `alias/aws/ssm`, also from an alias ARN.
        if let Some(at) = key.find("alias/") {
            resource.name = key[at..].to_string();
        }
        resource
    }))
}

// ── Systems Manager ──────────────────────────────────────────────────────────

/// The KMS key that encrypts a SecureString parameter (see [`kms_key`]).
/// The value is never read.
async fn ssm_parameter_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let parameter = crate::SsmClient::new(config.clone())
        .parameter(&source.id)
        .await?;
    if let Some(key) = kms_key(&config, &parameter.key_id).await? {
        push(&tx, key).await;
    }
    Ok(false)
}

// ── Secrets Manager ──────────────────────────────────────────────────────────

/// The key a secret with no key of its own is encrypted with.
const SECRETS_MANAGER_KEY: &str = "alias/aws/secretsmanager";

/// What a secret uses: the KMS key that encrypts it (see [`kms_key`]) and
/// its rotation function. DescribeSecret only: the value is never read.
async fn secret_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let id = if source.arn.is_empty() {
        &source.id
    } else {
        &source.arn
    };
    let call = config
        .secretsmanager_client()
        .describe_secret()
        .secret_id(id)
        .send();
    let secret = crate::call::bounded("Secrets Manager DescribeSecret", call).await?;
    let key = secret.kms_key_id().unwrap_or(SECRETS_MANAGER_KEY);
    if let Some(key) = kms_key(&config, key).await? {
        push(&tx, key).await;
    }
    if let Some(function) = secret.rotation_lambda_arn().and_then(reference) {
        push(&tx, function).await;
    }
    Ok(false)
}

// ── EFS ──────────────────────────────────────────────────────────────────────

async fn efs_filesystem_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = config.efs_client();
    let resp = client
        .describe_file_systems()
        .file_system_id(&source.id)
        .send()
        .await?;
    for fs in resp.file_systems() {
        if let Some(kms_id) = fs.kms_key_id() {
            if let Some(r) = reference(kms_id) {
                push(&tx, r).await;
            }
        }
    }
    Ok(false)
}

// ── FSx ──────────────────────────────────────────────────────────────────────

async fn fsx_filesystem_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = config.fsx_client();
    let resp = client
        .describe_file_systems()
        .file_system_ids(source.id.clone())
        .send()
        .await?;
    for fs in resp.file_systems() {
        if let Some(kms_id) = fs.kms_key_id() {
            if let Some(r) = reference(kms_id) {
                push(&tx, r).await;
            }
        }
        let subnets = fs.subnet_ids().iter().map(String::as_str);
        for r in network(&config, fs.vpc_id(), subnets, []) {
            push(&tx, r).await;
        }
        for nic_id in fs.network_interface_ids() {
            if let Some(r) = network_interface_arn(&config, nic_id) {
                push(&tx, r).await;
            }
        }
    }
    Ok(false)
}

// ── RDS ───────────────────────────────────────────────────────────────────────

async fn rds_instance_inner(
    config: AwsConfig,
    source: Resource,
    tx: mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = config.rds_client();
    let resp = client
        .describe_db_instances()
        .db_instance_identifier(&source.id)
        .send()
        .await?;
    for db in resp.db_instances() {
        if let Some(kms_id) = db.kms_key_id() {
            if let Some(r) = reference(kms_id) {
                push(&tx, r).await;
            }
        }
        // Enhanced monitoring role ARN (this is the IAM role)
        if let Some(role_arn) = db.monitoring_role_arn() {
            if let Some(r) = reference(role_arn) {
                push(&tx, r).await;
            }
        }
        // Enhanced monitoring resource ARN (this is a CloudWatch log stream ARN)
        if let Some(em_arn) = db.enhanced_monitoring_resource_arn() {
            if let Some(r) = reference(em_arn) {
                push(&tx, r).await;
            }
        }
        // DB subnet group → VPC + subnets, then the VPC security groups.
        let group = db.db_subnet_group();
        let subnets = group
            .map(|g| g.subnets())
            .unwrap_or_default()
            .iter()
            .filter_map(|s| s.subnet_identifier());
        let groups = db
            .vpc_security_groups()
            .iter()
            .filter_map(|g| g.vpc_security_group_id());
        let found = network(&config, group.and_then(|g| g.vpc_id()), subnets, groups);
        for r in found {
            push(&tx, r).await;
        }
    }
    Ok(false)
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests;
