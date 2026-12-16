//! AWS Config resource timelines: the configuration events the console
//! Resource timeline shows for one resource. Read-only:
//! ListDiscoveredResources finds the resource as AWS Config records it in
//! the Region, then GetResourceConfigHistory reads its configuration items,
//! newest first. Config answers about a week of history a page, back to the
//! start of its retention period, so a read stops at the first item of the
//! resource (it was discovered, or created while its type was not recorded);
//! a later read goes on from there, as a resource with the same ID may have
//! been there before.
use crate::config::AwsConfig;
use crate::finder::{Resource, ResourceKind};
use anyhow::{anyhow, Result};
use aws_sdk_config::types::{ConfigurationItem, ResourceType};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

/// Bound on each call.
/// The most configuration items one GetResourceConfigHistory call returns.
const ITEMS_PER_CALL: i32 = 100;
/// The most resource IDs one ListDiscoveredResources call takes.
const IDS_PER_CALL: usize = 20;

/// The status of the item that recorded a resource first.
pub const DISCOVERED: &str = "ResourceDiscovered";

/// The AWS Config resource types a kind of resource may be recorded as, in
/// the order they are looked up; none for a kind Config does not record.
pub fn config_types(kind: ResourceKind) -> &'static [&'static str] {
    use ResourceKind::*;
    match kind {
        Instance => &["AWS::EC2::Instance"],
        Vpc => &["AWS::EC2::VPC"],
        Subnet => &["AWS::EC2::Subnet"],
        SecurityGroup => &["AWS::EC2::SecurityGroup"],
        RouteTable => &["AWS::EC2::RouteTable"],
        InternetGateway => &["AWS::EC2::InternetGateway"],
        VpcEndpoint => &["AWS::EC2::VPCEndpoint"],
        ElasticIp => &["AWS::EC2::EIP"],
        NatGateway => &["AWS::EC2::NatGateway"],
        NetworkAcl => &["AWS::EC2::NetworkAcl"],
        TransitGateway => &["AWS::EC2::TransitGateway"],
        Efs => &["AWS::EFS::FileSystem"],
        // A REST API, else an HTTP or WebSocket API.
        Api => &["AWS::ApiGateway::RestApi", "AWS::ApiGatewayV2::Api"],
        Bucket => &["AWS::S3::Bucket"],
        User => &["AWS::IAM::User"],
        Role => &["AWS::IAM::Role"],
        Group => &["AWS::IAM::Group"],
        IamPolicy => &["AWS::IAM::Policy"],
        Repository => &["AWS::ECR::Repository"],
        PublicRepository => &["AWS::ECR::PublicRepository"],
        Queue => &["AWS::SQS::Queue"],
        Function => &["AWS::Lambda::Function"],
        Topic => &["AWS::SNS::Topic"],
        StateMachine => &["AWS::StepFunctions::StateMachine"],
        Secret => &["AWS::SecretsManager::Secret"],
        Stack => &["AWS::CloudFormation::Stack"],
        Alarm => &["AWS::CloudWatch::Alarm"],
        Table => &["AWS::DynamoDB::Table"],
        Key => &["AWS::KMS::Key"],
        Database => &["AWS::RDS::DBInstance"],
        EksCluster => &["AWS::EKS::Cluster"],
        EcsCluster => &["AWS::ECS::Cluster"],
        HostedZone => &["AWS::Route53::HostedZone"],
        Certificate => &["AWS::ACM::Certificate"],
        LoadBalancer => &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        Distribution => &["AWS::CloudFront::Distribution"],
        TargetGroup => &["AWS::ElasticLoadBalancingV2::TargetGroup"],
        AutoScalingGroup => &["AWS::AutoScaling::AutoScalingGroup"],
        UserPool => &["AWS::Cognito::UserPool"],
        DataStream => &["AWS::Kinesis::Stream"],
        Pipeline => &["AWS::CodePipeline::Pipeline"],
        Volume => &["AWS::EC2::Volume"],
        BuildProject => &["AWS::CodeBuild::Project"],
        DeliveryStream => &["AWS::KinesisFirehose::DeliveryStream"],
        WebAcl => &["AWS::WAFv2::WebACL"],
        // Domains created before OpenSearch keep the Elasticsearch type.
        OpenSearchDomain => &["AWS::OpenSearch::Domain", "AWS::Elasticsearch::Domain"],
        Workgroup => &["AWS::Athena::WorkGroup"],
        GlueJob => &["AWS::Glue::Job"],
        RedshiftCluster => &["AWS::Redshift::Cluster"],
        MskCluster => &["AWS::MSK::Cluster"],
        EcsTaskDefinition => &["AWS::ECS::TaskDefinition"],
        AppSyncApi => &["AWS::AppSync::GraphQLApi"],
        LambdaLayer => &[],
        AppRunnerService => &["AWS::AppRunner::Service"],
        CloudWatchDashboard => &["AWS::CloudWatch::Dashboard"],
        MqBroker => &["AWS::AmazonMQ::Broker"],
        RdsSnapshot => &["AWS::RDS::DBSnapshot", "AWS::RDS::DBClusterSnapshot"],
        EmrCluster => &["AWS::EMR::Cluster"],
        // A replication group, else a cluster outside one.
        Cache => &[
            "AWS::ElastiCache::ReplicationGroup",
            "AWS::ElastiCache::CacheCluster",
        ],
        // Not among the resource types AWS Config records.
        LogGroup
        | CodeCommitRepository
        | GuardDutyFinding
        | SecurityHubFinding
        | CodeConnection
        | BatchJobQueue
        | BatchJob
        | CodeArtifactRepository
        | CodeDeployApplication
        | ManagedNode
        | Fsx
        | Parameter
        | SesIdentity
        | SageMakerEndpoint
        | HyperPodCluster
        | Execution
        | Image
        | Snapshot
        | Reference => &[],
    }
}

/// How to find a resource in AWS Config.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigTarget {
    /// The types it may be recorded as, in the order they are looked up.
    pub types: Vec<&'static str>,
    /// The identifiers it may be recorded under: the ID, name, ARN or queue
    /// URL its service API takes (see `crate::cloudtrail::history_names`).
    pub ids: Vec<String>,
    /// Its name, for a kind whose Config ID is none of `ids` and whose names
    /// are unique in the account and Region: IAM users, roles and groups go
    /// by their unique IDs, DB instances by their resource IDs.
    pub name: Option<String>,
}

/// How to find `resource` in AWS Config; None for a kind Config does not
/// record, or one whose identifiers were not read. `account` completes the
/// ARNs and queue URLs a list does not read.
pub fn config_target(resource: &Resource, account: &str) -> Option<ConfigTarget> {
    use ResourceKind::*;
    let types = config_types(resource.kind);
    if types.is_empty() {
        return None;
    }
    let ids = crate::cloudtrail::history_names(resource, account);
    let name = matches!(resource.kind, User | Role | Group | Database)
        .then(|| resource.name.clone())
        .filter(|name| !name.is_empty());
    if ids.is_empty() && name.is_none() {
        return None;
    }
    Some(ConfigTarget {
        types: types.to_vec(),
        ids,
        name,
    })
}

/// The Region whose AWS Config records `resource`: its own, the home Region
/// of a global type Config records there only, or for an IAM resource the
/// Region in use, as Config records IAM in the Regions its owner chooses.
/// None for a bucket whose Region was not read.
pub fn config_region<'a>(resource: &'a Resource, current: &'a str) -> Option<&'a str> {
    use ResourceKind::*;
    match resource.kind {
        PublicRepository | HostedZone | Distribution => Some("us-east-1"),
        User | Role | Group => Some(current),
        _ => match resource.region.as_str() {
            "" if resource.kind == Bucket => None,
            "" | "global" => Some(current),
            region => Some(region),
        },
    }
}

/// A resource as AWS Config records it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigResource {
    /// Such as `AWS::EC2::SecurityGroup`.
    pub resource_type: String,
    /// The ID Config records it by, such as `sg-0abc`, a stack ARN, a queue
    /// URL or the unique ID of a role.
    pub resource_id: String,
}

/// A relationship of a recorded resource to another resource.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Relationship {
    /// Such as `Is contained in Vpc`.
    pub name: String,
    pub resource_type: String,
    pub resource_id: String,
    pub resource_name: String,
}

/// One configuration item. Empty strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConfigItem {
    pub capture_time: Option<DateTime<Utc>>,
    /// `OK`, `ResourceDiscovered`, `ResourceNotRecorded`, `ResourceDeleted`
    /// or `ResourceDeletedNotRecorded`.
    pub status: String,
    pub state_id: String,
    pub arn: String,
    pub resource_name: String,
    /// The configuration as recorded, JSON; empty when none was.
    pub configuration: String,
    /// Each supplementary configuration by its name, JSON.
    pub supplementary: BTreeMap<String, String>,
    pub tags: BTreeMap<String, String>,
    pub relationships: Vec<Relationship>,
}

impl ConfigItem {
    fn from_sdk(item: &ConfigurationItem) -> Self {
        let time = |t: Option<&aws_sdk_config::primitives::DateTime>| {
            t.and_then(|t| DateTime::from_timestamp(t.secs(), t.subsec_nanos()))
        };
        let map = |m: Option<&std::collections::HashMap<String, String>>| {
            m.map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                .unwrap_or_default()
        };
        Self {
            capture_time: time(item.configuration_item_capture_time()),
            status: item
                .configuration_item_status()
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            state_id: item.configuration_state_id().unwrap_or_default().into(),
            arn: item.arn().unwrap_or_default().into(),
            resource_name: item.resource_name().unwrap_or_default().into(),
            configuration: item
                .configuration()
                .filter(|c| *c != "null")
                .unwrap_or_default()
                .into(),
            supplementary: map(item.supplementary_configuration()),
            tags: map(item.tags()),
            relationships: item
                .relationships()
                .iter()
                .map(|r| Relationship {
                    name: r.relationship_name().unwrap_or_default().into(),
                    resource_type: r
                        .resource_type()
                        .map(|t| t.as_str().to_string())
                        .unwrap_or_default(),
                    resource_id: r.resource_id().unwrap_or_default().into(),
                    resource_name: r.resource_name().unwrap_or_default().into(),
                })
                .collect(),
        }
    }

    /// The item that recorded the resource first.
    pub fn discovered(&self) -> bool {
        self.status == DISCOVERED
    }

    /// The first item of a resource: it was discovered, or created while
    /// Config did not record its type, which records only its creation and
    /// deletion.
    pub fn first(&self) -> bool {
        matches!(self.status.as_str(), DISCOVERED | "ResourceNotRecorded")
    }

    /// A change of a recorded configuration: the one item that compares
    /// with the item before it.
    fn changed(&self) -> bool {
        self.status == "OK"
    }

    /// Its configuration was recorded, so it compares with another item.
    fn recorded(&self) -> bool {
        matches!(self.status.as_str(), "OK" | DISCOVERED)
    }
}

/// One change of a configuration item since the item before it. A path
/// names a field of the item as its JSON does, such as
/// `configuration.ipPermissions[0].fromPort` or `tags.team`; a value is
/// JSON, a string without its quotes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Added {
        path: String,
        value: String,
    },
    Removed {
        path: String,
        value: String,
    },
    Changed {
        path: String,
        previous: String,
        updated: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelationshipChange {
    Added(Relationship),
    Removed(Relationship),
}

/// What changed since the item before.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// Of its configuration, supplementary configuration and tags, by path.
    pub configuration: Vec<Change>,
    pub relationships: Vec<RelationshipChange>,
}

/// One configuration event of a timeline.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Event {
    pub item: ConfigItem,
    /// None when there is nothing recorded to compare it with: it recorded
    /// the resource first, it is the oldest item Config keeps, or it or the
    /// item before it has no configuration recorded.
    pub changes: Option<Changes>,
}

/// What changed from `previous` to `current`, or None when either has no
/// configuration recorded.
pub fn changes(previous: &ConfigItem, current: &ConfigItem) -> Option<Changes> {
    if !previous.recorded() || !current.recorded() {
        return None;
    }
    let mut configuration = Vec::new();
    diff(
        "configuration",
        parse(&previous.configuration).as_ref(),
        parse(&current.configuration).as_ref(),
        &mut configuration,
    );
    let names: BTreeSet<&String> = previous
        .supplementary
        .keys()
        .chain(current.supplementary.keys())
        .collect();
    for name in names {
        diff(
            &format!("supplementaryConfiguration.{name}"),
            previous
                .supplementary
                .get(name)
                .and_then(|j| parse(j))
                .as_ref(),
            current
                .supplementary
                .get(name)
                .and_then(|j| parse(j))
                .as_ref(),
            &mut configuration,
        );
    }
    let keys: BTreeSet<&String> = previous.tags.keys().chain(current.tags.keys()).collect();
    for key in keys {
        let tag = |item: &ConfigItem| item.tags.get(key).map(|v| Value::String(v.clone()));
        diff(
            &format!("tags.{key}"),
            tag(previous).as_ref(),
            tag(current).as_ref(),
            &mut configuration,
        );
    }
    let before: BTreeSet<&Relationship> = previous.relationships.iter().collect();
    let after: BTreeSet<&Relationship> = current.relationships.iter().collect();
    let relationships = after
        .difference(&before)
        .map(|r| RelationshipChange::Added((*r).clone()))
        .chain(
            before
                .difference(&after)
                .map(|r| RelationshipChange::Removed((*r).clone())),
        )
        .collect();
    Some(Changes {
        configuration,
        relationships,
    })
}

/// JSON as recorded; text that is not JSON as one string.
fn parse(json: &str) -> Option<Value> {
    if json.is_empty() {
        return None;
    }
    Some(serde_json::from_str(json).unwrap_or_else(|_| Value::String(json.to_string())))
}

/// The changes at `path` and under it. Objects compare by field, in name
/// order; arrays of one length by element, others as a whole.
fn diff(path: &str, previous: Option<&Value>, current: Option<&Value>, out: &mut Vec<Change>) {
    match (previous, current) {
        (None, None) => {}
        (None, Some(value)) => out.push(Change::Added {
            path: path.into(),
            value: shown(value),
        }),
        (Some(value), None) => out.push(Change::Removed {
            path: path.into(),
            value: shown(value),
        }),
        (Some(Value::Object(a)), Some(Value::Object(b))) => {
            let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            for key in keys {
                diff(&format!("{path}.{key}"), a.get(key), b.get(key), out);
            }
        }
        (Some(Value::Array(a)), Some(Value::Array(b))) if a.len() == b.len() => {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                diff(&format!("{path}[{i}]"), Some(x), Some(y), out);
            }
        }
        (Some(a), Some(b)) if a != b => out.push(Change::Changed {
            path: path.into(),
            previous: shown(a),
            updated: shown(b),
        }),
        _ => {}
    }
}

/// A value as JSON, a string without its quotes.
fn shown(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The configuration timeline of one resource, read a page at a time,
/// newest first.
#[derive(Debug)]
pub struct Timeline {
    pub resource: ConfigResource,
    /// The next GetResourceConfigHistory page.
    next: Option<String>,
    started: bool,
    /// Items read and not yet returned: each waits for the item before it,
    /// which its changes are read against.
    pending: VecDeque<ConfigItem>,
}

impl Timeline {
    pub fn new(resource: ConfigResource) -> Self {
        Self {
            resource,
            next: None,
            started: false,
            pending: VecDeque::new(),
        }
    }

    /// Config has no page after the ones read.
    fn ended(&self) -> bool {
        self.started && self.next.is_none()
    }

    /// Events may remain after the ones returned.
    pub fn more(&self) -> bool {
        !self.pending.is_empty() || !self.ended()
    }

    /// Up to `limit` more events, newest first, and whether more may remain.
    /// A read stops after the first event of the resource (see
    /// [`ConfigItem::first`]), and once `budget` is spent after a call; each
    /// read makes one call at least.
    pub async fn page(
        &mut self,
        client: &ConfigServiceClient,
        limit: usize,
        budget: Duration,
    ) -> Result<(Vec<Event>, bool)> {
        let start = Instant::now();
        let mut called = false;
        let mut events = Vec::new();
        loop {
            while events.len() < limit {
                let Some(event) = self.take() else {
                    break;
                };
                let first = event.item.first();
                events.push(event);
                if first {
                    return Ok((events, self.more()));
                }
            }
            if events.len() >= limit || self.ended() || (called && start.elapsed() >= budget) {
                return Ok((events, self.more()));
            }
            let (items, next) = client
                .history_page(&self.resource, self.next.take())
                .await?;
            called = true;
            self.started = true;
            self.next = next;
            self.pending.extend(items);
        }
    }

    /// The newest item read. A configuration change waits until the item
    /// before it is read too, or there is none to read; any other item has
    /// nothing to compare and goes at once.
    fn take(&mut self) -> Option<Event> {
        let item = self.pending.front()?;
        if item.changed() && self.pending.len() < 2 && !self.ended() {
            return None;
        }
        let item = self.pending.pop_front()?;
        let changes = if item.changed() {
            self.pending
                .front()
                .and_then(|previous| changes(previous, &item))
        } else {
            None
        };
        Some(Event { item, changes })
    }
}

pub struct ConfigServiceClient {
    config: AwsConfig,
}

impl ConfigServiceClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// The resource as AWS Config records it in this Region, if it does:
    /// the first of the types whose ID is one of the identifiers, else the
    /// one resource of that name.
    pub async fn find(&self, target: &ConfigTarget) -> Result<Option<ConfigResource>> {
        let client = self.config.configservice_client();
        let ids: Vec<String> = target.ids.iter().take(IDS_PER_CALL).cloned().collect();
        for resource_type in &target.types {
            if !ids.is_empty() {
                let found = crate::call::bounded(
                    "AWS Config ListDiscoveredResources",
                    client
                        .list_discovered_resources()
                        .resource_type(ResourceType::from(*resource_type))
                        .set_resource_ids(Some(ids.clone()))
                        .send(),
                )
                .await?;
                if let Some(id) = found
                    .resource_identifiers()
                    .iter()
                    .find_map(|r| r.resource_id())
                {
                    return Ok(Some(ConfigResource {
                        resource_type: resource_type.to_string(),
                        resource_id: id.to_string(),
                    }));
                }
            }
            let Some(name) = &target.name else {
                continue;
            };
            let found = crate::call::bounded(
                "AWS Config ListDiscoveredResources",
                client
                    .list_discovered_resources()
                    .resource_type(ResourceType::from(*resource_type))
                    .resource_name(name)
                    .send(),
            )
            .await?;
            let named: BTreeSet<&str> = found
                .resource_identifiers()
                .iter()
                .filter(|r| r.resource_name() == Some(name.as_str()))
                .filter_map(|r| r.resource_id())
                .collect();
            match named.into_iter().collect::<Vec<_>>().as_slice() {
                [] => {}
                [id] => {
                    return Ok(Some(ConfigResource {
                        resource_type: resource_type.to_string(),
                        resource_id: id.to_string(),
                    }))
                }
                _ => {
                    return Err(anyhow!(
                        "AWS Config records more than one {resource_type} named {name}"
                    ))
                }
            }
        }
        Ok(None)
    }

    /// One GetResourceConfigHistory page from `token`, newest first, and the
    /// token of the page after it.
    async fn history_page(
        &self,
        resource: &ConfigResource,
        token: Option<String>,
    ) -> Result<(Vec<ConfigItem>, Option<String>)> {
        let output = crate::call::bounded(
            "AWS Config GetResourceConfigHistory",
            self.config
                .configservice_client()
                .get_resource_config_history()
                .resource_type(ResourceType::from(resource.resource_type.as_str()))
                .resource_id(&resource.resource_id)
                .limit(ITEMS_PER_CALL)
                .set_next_token(token)
                .send(),
        )
        .await?;
        let items = output
            .configuration_items()
            .iter()
            .map(ConfigItem::from_sdk)
            .collect();
        let next = output
            .next_token()
            .filter(|token| !token.is_empty())
            .map(str::to_string);
        Ok((items, next))
    }
}

#[cfg(test)]
mod tests;
