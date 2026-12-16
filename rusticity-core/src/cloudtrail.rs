//! CloudTrail Event history. Read-only: LookupEvents, one page at a time,
//! by one lookup attribute; or the history of one resource, merged from one
//! lookup per name CloudTrail may record for it.
use crate::config::AwsConfig;
use crate::finder::{Resource, ResourceKind};
use anyhow::Result;
use aws_sdk_cloudtrail::types::{Event, LookupAttribute, LookupAttributeKey};
use std::collections::{HashSet, VecDeque};

/// One Event history row: event name, time, user name, event source,
/// resource type and name (of its first resource), read-only, Region,
/// event ID, access key ID, source IP address, error code, request ID,
/// event type and the event JSON.
pub type EventRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
);

/// The lookup attribute Event history filters by, as its console names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    EventName(String),
    ResourceName(String),
}

/// The most events one LookupEvents call returns.
pub const PAGE: usize = 50;

pub struct CloudTrailClient {
    config: AwsConfig,
}

/// A field of the event JSON.
fn field(event: &Event, name: &str) -> String {
    event
        .cloud_trail_event()
        .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok())
        .and_then(|v| v[name].as_str().map(|s| s.to_string()))
        .unwrap_or_default()
}

fn event_row(event: &Event) -> EventRow {
    let event_time = event
        .event_time()
        .map(|t| {
            let dt = chrono::DateTime::parse_from_rfc3339(&t.to_string())
                .unwrap_or_else(|_| chrono::Utc::now().into());
            format!("{} (UTC)", dt.format("%Y-%m-%d %H:%M:%S"))
        })
        .unwrap_or_default();
    let first = event.resources().first();
    let cloud_trail_event_json = event
        .cloud_trail_event()
        .and_then(|json| {
            serde_json::from_str::<serde_json::Value>(json)
                .ok()
                .and_then(|v| serde_json::to_string_pretty(&v).ok())
        })
        .unwrap_or_else(|| "{}".to_string());
    (
        event.event_name().unwrap_or("").to_string(),
        event_time,
        event.username().unwrap_or("").to_string(),
        field(event, "eventSource"),
        first
            .and_then(|r| r.resource_type())
            .unwrap_or("")
            .to_string(),
        first
            .and_then(|r| r.resource_name())
            .unwrap_or("")
            .to_string(),
        event.read_only().map(|b| b.to_string()).unwrap_or_default(),
        field(event, "awsRegion"),
        event.event_id().unwrap_or("").to_string(),
        event.access_key_id().unwrap_or("").to_string(),
        field(event, "sourceIPAddress"),
        field(event, "errorCode"),
        field(event, "requestID"),
        field(event, "eventType"),
        cloud_trail_event_json,
    )
}

impl CloudTrailClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// One page of events, newest first, by `lookup` when one is given.
    async fn lookup(
        &self,
        max_results: Option<i32>,
        next_token: Option<String>,
        lookup: Option<Lookup>,
    ) -> Result<(Vec<Event>, Option<String>)> {
        let client = self.config.cloudtrail_client();
        let mut request = client.lookup_events();
        if let Some(max) = max_results {
            request = request.max_results(max);
        }
        if let Some(token) = next_token {
            request = request.next_token(token);
        }
        let attribute = match lookup {
            Some(Lookup::EventName(value)) => Some((LookupAttributeKey::EventName, value)),
            Some(Lookup::ResourceName(value)) => Some((LookupAttributeKey::ResourceName, value)),
            None => None,
        };
        if let Some((key, value)) = attribute.filter(|(_, value)| !value.is_empty()) {
            request = request.lookup_attributes(
                LookupAttribute::builder()
                    .attribute_key(key)
                    .attribute_value(value)
                    .build()
                    .expect("LookupAttribute build"),
            );
        }
        let resp = request.send().await?;
        Ok((
            resp.events().to_vec(),
            resp.next_token().map(str::to_string),
        ))
    }

    /// One page of Event history rows, by `lookup` when one is given.
    pub async fn lookup_events(
        &self,
        max_results: Option<i32>,
        next_token: Option<String>,
        lookup: Option<Lookup>,
    ) -> Result<(Vec<EventRow>, Option<String>)> {
        let (events, next) = self.lookup(max_results, next_token, lookup).await?;
        Ok((events.iter().map(event_row).collect(), next))
    }

    /// Fetch minimal data (1 event) just to get the next token
    pub async fn get_next_token(&self, current_token: String) -> Result<Option<String>> {
        let client = self.config.cloudtrail_client();
        let resp = client
            .lookup_events()
            .max_results(1)
            .next_token(current_token)
            .send()
            .await?;
        Ok(resp.next_token().map(|s| s.to_string()))
    }
}

/// The lookup of one name.
#[derive(Debug)]
struct Stream {
    name: String,
    /// Read, not yet returned; newest first.
    events: VecDeque<Event>,
    /// The token of the page after the events read.
    next: Option<String>,
    started: bool,
}

impl Stream {
    /// It may hold events newer than any still to return: read on.
    fn needs_read(&self) -> bool {
        self.events.is_empty() && (!self.started || self.next.is_some())
    }

    fn finished(&self) -> bool {
        self.started && self.next.is_none() && self.events.is_empty()
    }
}

fn newest(event: &Event) -> (i64, u32) {
    event
        .event_time()
        .map_or((i64::MIN, 0), |t| (t.secs(), t.subsec_nanos()))
}

/// The Event history of one resource. CloudTrail records the name each
/// caller passed (an ID, a name or an ARN), so it is the events naming any
/// of its names: one lookup each, merged newest first, each event once.
#[derive(Debug)]
pub struct ResourceHistory {
    streams: Vec<Stream>,
    /// The IDs of the events returned.
    seen: HashSet<String>,
}

impl ResourceHistory {
    pub fn new(names: &[String]) -> Self {
        Self {
            streams: names
                .iter()
                .map(|name| Stream {
                    name: name.clone(),
                    events: VecDeque::new(),
                    next: None,
                    started: false,
                })
                .collect(),
            seen: HashSet::new(),
        }
    }

    /// Up to `limit` more events, newest first, and whether more remain. A
    /// lookup is read only once every event newer than its next page is
    /// returned, so the merge never skips one.
    pub async fn page(
        &mut self,
        client: &CloudTrailClient,
        limit: usize,
    ) -> Result<(Vec<EventRow>, bool)> {
        let mut rows = Vec::new();
        while rows.len() < limit {
            for stream in self.streams.iter_mut().filter(|s| s.needs_read()) {
                let lookup = Lookup::ResourceName(stream.name.clone());
                let (events, next) = client
                    .lookup(Some(PAGE as i32), stream.next.take(), Some(lookup))
                    .await?;
                stream.events.extend(events);
                stream.next = next;
                stream.started = true;
            }
            let Some(stream) = self
                .streams
                .iter_mut()
                .filter(|s| !s.events.is_empty())
                .max_by_key(|s| s.events.front().map(newest))
            else {
                break;
            };
            let event = stream.events.pop_front().expect("a stream with events");
            if self
                .seen
                .insert(event.event_id().unwrap_or_default().to_string())
            {
                rows.push(event_row(&event));
            }
        }
        let more = self.streams.iter().any(|s| !s.finished());
        Ok((rows, more))
    }
}

/// The names CloudTrail may record for `resource` in its Event history: the
/// identifiers its service API takes (an ID, a name, an ARN or a queue URL),
/// never a Name tag or a key alias. `account` completes the ARNs a list
/// does not read.
pub fn history_names(resource: &Resource, account: &str) -> Vec<String> {
    use ResourceKind::*;
    let region = resource.region.as_str();
    let derived = |arn: String| (!account.is_empty()).then_some(arn);
    let arn = (!resource.arn.is_empty()).then(|| resource.arn.clone());
    let names: Vec<Option<String>> = match resource.kind {
        // The ID is what EC2, EFS, FSx and API Gateway calls take.
        Instance | Vpc | Subnet | SecurityGroup | RouteTable | InternetGateway | VpcEndpoint
        | ElasticIp | NatGateway | NetworkAcl | TransitGateway | Volume | Image | Snapshot
        | Efs | Fsx | Api => {
            vec![Some(resource.id.clone())]
        }
        Bucket | Group => vec![Some(resource.id.clone())],
        Repository => vec![
            Some(resource.id.clone()),
            arn.or_else(|| {
                derived(format!(
                    "arn:aws:ecr:{region}:{account}:repository/{}",
                    resource.id
                ))
            }),
        ],
        PublicRepository => vec![
            Some(resource.id.clone()),
            arn.or_else(|| {
                derived(format!(
                    "arn:aws:ecr-public::{account}:repository/{}",
                    resource.id
                ))
            }),
        ],
        Queue => vec![
            derived(format!(
                "https://sqs.{region}.amazonaws.com/{account}/{}",
                resource.id
            )),
            arn.or_else(|| derived(format!("arn:aws:sqs:{region}:{account}:{}", resource.id))),
        ],
        // A version or alias in view: the history of the function itself.
        Function => vec![
            Some(resource.name.clone()),
            arn.map(|arn| {
                let parts: Vec<&str> = arn.split(':').collect();
                parts[..parts.len().min(7)].join(":")
            }),
        ],
        // SNS, Step Functions, ACM, Elastic Load Balancing and MSK calls
        // take the ARN only.
        Topic | StateMachine | Execution | Certificate | LoadBalancer | TargetGroup
        | CodeConnection | MskCluster | SecurityHubFinding | AppRunnerService => vec![arn],
        // CloudFront calls take the distribution ID.
        Distribution => vec![Some(resource.id.clone()), arn],
        // CodeArtifact calls take the repository name, without its domain.
        CodeArtifactRepository => vec![resource.id.rsplit('/').next().map(str::to_string), arn],
        // Secrets Manager and SageMaker HyperPod calls take the name or the
        // ARN.
        Secret | HyperPodCluster | GuardDutyFinding => vec![Some(resource.name.clone()), arn],
        // Route 53 calls take the zone ID, Systems Manager calls the
        // parameter name.
        // Auto Scaling calls take the group name, ElastiCache calls the
        // replication group or cluster ID, Cognito calls the user pool ID,
        // Kinesis calls the stream name, CodePipeline calls the pipeline name,
        // CodeBuild calls the project name, Firehose calls the stream name,
        // WAF calls the web ACL ID, OpenSearch calls the domain name, Athena
        // calls the workgroup name, Glue calls the job name, Redshift calls
        // the cluster identifier, SES calls the identity, SageMaker calls the
        // endpoint name.
        Stack
        | Alarm
        | LogGroup
        | Table
        | User
        | Role
        | Key
        | Database
        | EksCluster
        | EcsCluster
        | HostedZone
        | Parameter
        | AutoScalingGroup
        | Cache
        | UserPool
        | DataStream
        | Pipeline
        | CodeCommitRepository
        | CodeDeployApplication
        | IamPolicy
        | ManagedNode
        | BuildProject
        | DeliveryStream
        | WebAcl
        | OpenSearchDomain
        | Workgroup
        | GlueJob
        | RedshiftCluster
        | SesIdentity
        | SageMakerEndpoint
        | BatchJobQueue
        | BatchJob
        | EcsTaskDefinition
        | AppSyncApi
        | LambdaLayer
        | CloudWatchDashboard
        | MqBroker
        | RdsSnapshot
        | EmrCluster => {
            vec![Some(resource.id.clone()), arn]
        }
        Reference => vec![arn],
    };
    let mut seen = HashSet::new();
    names
        .into_iter()
        .flatten()
        .filter(|name| !name.is_empty() && seen.insert(name.clone()))
        .collect()
}

/// The Region whose Event history records `resource`: its own, or US East
/// (N. Virginia) for IAM, Route 53 and CloudFront, which record global
/// service events there, and for ECR Public, which runs there only. None for a bucket
/// whose Region was not read: S3 records its events in that Region, which
/// may not be this one.
pub fn history_region<'a>(resource: &'a Resource, current: &'a str) -> Option<&'a str> {
    if matches!(
        resource.kind,
        ResourceKind::PublicRepository | ResourceKind::HostedZone | ResourceKind::Distribution
    ) {
        return Some("us-east-1");
    }
    match resource.region.as_str() {
        "global" => Some("us-east-1"),
        "" if resource.kind == ResourceKind::Bucket => None,
        "" => Some(current),
        region => Some(region),
    }
}

#[cfg(test)]
mod tests;
