//! Cross-service discovery of supported resource metadata, never resource contents.
use crate::config::AwsConfig;
use anyhow::{bail, Result};
use futures::{stream, StreamExt};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, Mutex};

mod inventory;
mod regions;
pub use regions::{search_regions, RegionScope, SharedRegionCaches};

pub const RESULT_LIMIT: usize = 1000;
const CACHE_TTL: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ResourceKind {
    Api,
    Stack,
    Alarm,
    LogGroup,
    Instance,
    Vpc,
    Table,
    Repository,
    PublicRepository,
    Efs,
    Fsx,
    User,
    Role,
    Group,
    Key,
    Function,
    Database,
    Bucket,
    Queue,
    Topic,
    Secret,
    StateMachine,
    // Resources with a Rusticity list that are not inventory-search kinds:
    // related-resource and Resource Explorer targets (see `LINKED`).
    Subnet,
    SecurityGroup,
    RouteTable,
    InternetGateway,
    VpcEndpoint,
    ElasticIp,
    NatGateway,
    NetworkAcl,
    /// A transit gateway: its ID is `tgw-…`.
    TransitGateway,
    EksCluster,
    EcsCluster,
    HostedZone,
    Parameter,
    Certificate,
    /// An Application, Network or Gateway Load Balancer (ELBv2).
    LoadBalancer,
    /// A CloudFront distribution: global, its ARN names no Region.
    Distribution,
    /// An Elastic Load Balancing (ELBv2) target group.
    TargetGroup,
    /// An EC2 Auto Scaling group, by name.
    AutoScalingGroup,
    /// An ElastiCache cache, by name: a replication group or a cluster
    /// outside one.
    Cache,
    /// A Cognito user pool, by ID.
    UserPool,
    /// A Kinesis data stream, by name.
    DataStream,
    /// A CodePipeline pipeline, by name.
    Pipeline,
    /// An EBS volume, by ID.
    Volume,
    /// An AMI the account owns, by ID; its ARN has no account.
    Image,
    /// An EBS snapshot the account owns, by ID; its ARN has no account.
    Snapshot,
    /// A CodeBuild build project, by name.
    BuildProject,
    /// An Amazon Data Firehose stream, by name.
    DeliveryStream,
    /// An AWS WAF web ACL, by ID; regional or for CloudFront.
    WebAcl,
    /// An Amazon OpenSearch Service domain, by name.
    OpenSearchDomain,
    /// An Amazon Athena workgroup, by name.
    Workgroup,
    /// An AWS Glue ETL job, by name.
    GlueJob,
    /// An Amazon Redshift provisioned cluster, by identifier.
    RedshiftCluster,
    /// An Amazon SES identity, a domain or an email address, by name.
    SesIdentity,
    /// A SageMaker AI endpoint, by name.
    SageMakerEndpoint,
    /// A CodeArtifact repository, by `domain/name`: a name repeats across
    /// domains.
    CodeArtifactRepository,
    /// A CodeConnections connection, by ARN: its name is not unique and its
    /// ARN ends in a random ID.
    CodeConnection,
    /// A CodeCommit repository, by name.
    CodeCommitRepository,
    /// A Batch job queue, by name.
    BatchJobQueue,
    /// A Batch job, by ID: its page opens in its queue.
    BatchJob,
    /// An IAM managed policy, AWS or customer managed, by ARN: a name
    /// repeats across paths and AWS.
    IamPolicy,
    /// A CodeDeploy application, by name.
    CodeDeployApplication,
    /// An Amazon MSK cluster, by ARN: the ARN ends in a random ID after the
    /// name, and MSK calls take the ARN only.
    MskCluster,
    /// An ECS task definition family; a revision ARN opens its family.
    EcsTaskDefinition,
    /// An AppSync API, by its API ID.
    AppSyncApi,
    /// A Lambda layer, by its name; a version ARN opens the layer too.
    LambdaLayer,
    /// An App Runner service, by ARN: the ARN ends in a random ID after the
    /// name, and App Runner calls take the ARN only.
    AppRunnerService,
    /// A CloudWatch dashboard, by its name: its ARN names no Region.
    CloudWatchDashboard,
    /// An Amazon MQ broker, by its ID `b-…`: its ARN ends in the ID after
    /// the name.
    MqBroker,
    /// An RDS DB snapshot or DB cluster snapshot, by its identifier.
    RdsSnapshot,
    /// An EMR cluster, by its ID `j-…`.
    EmrCluster,
    /// A GuardDuty finding, by ARN: its detector and ID are in it.
    GuardDutyFinding,
    /// A Security Hub finding, by its ID: an ARN with `/finding/` in it.
    SecurityHubFinding,
    /// A Systems Manager managed node, by its `i-…` or `mi-…` ID.
    ManagedNode,
    /// A SageMaker HyperPod cluster, by ARN: the ARN ends in a random
    /// cluster ID, not the name.
    HyperPodCluster,
    /// A Step Functions execution, by ARN: it ends in the state machine's
    /// name and the execution's name.
    Execution,
    /// Generic linked target unsupported as an inventory-search kind.
    /// Related-resource discovery uses this for ARNs that don't map to a
    /// supported top-level inventory kind (e.g. subnets, volumes, layers).
    /// Excluded from `ALL` so inventory search stays at 22 kinds.
    Reference,
}

impl ResourceKind {
    pub const ALL: [Self; 22] = [
        Self::Api,
        Self::Stack,
        Self::Alarm,
        Self::LogGroup,
        Self::Instance,
        Self::Vpc,
        Self::Table,
        Self::Repository,
        Self::PublicRepository,
        Self::Efs,
        Self::Fsx,
        Self::User,
        Self::Role,
        Self::Group,
        Self::Key,
        Self::Function,
        Self::Database,
        Self::Bucket,
        Self::Queue,
        Self::Topic,
        Self::Secret,
        Self::StateMachine,
    ];
    /// Kinds an explicit ARN or ID resolves to besides `ALL`: they open in
    /// Rusticity but are not searched as inventories.
    pub const LINKED: [Self; 55] = [
        Self::Subnet,
        Self::SecurityGroup,
        Self::RouteTable,
        Self::InternetGateway,
        Self::VpcEndpoint,
        Self::ElasticIp,
        Self::NatGateway,
        Self::NetworkAcl,
        Self::TransitGateway,
        Self::EksCluster,
        Self::EcsCluster,
        Self::HostedZone,
        Self::Parameter,
        Self::Certificate,
        Self::LoadBalancer,
        Self::Distribution,
        Self::TargetGroup,
        Self::AutoScalingGroup,
        Self::Cache,
        Self::UserPool,
        Self::DataStream,
        Self::Pipeline,
        Self::Volume,
        Self::Image,
        Self::Snapshot,
        Self::BuildProject,
        Self::DeliveryStream,
        Self::WebAcl,
        Self::OpenSearchDomain,
        Self::Workgroup,
        Self::GlueJob,
        Self::RedshiftCluster,
        Self::SesIdentity,
        Self::SageMakerEndpoint,
        Self::HyperPodCluster,
        Self::CodeCommitRepository,
        Self::CodeDeployApplication,
        Self::MskCluster,
        Self::EcsTaskDefinition,
        Self::AppSyncApi,
        Self::LambdaLayer,
        Self::AppRunnerService,
        Self::CloudWatchDashboard,
        Self::MqBroker,
        Self::RdsSnapshot,
        Self::EmrCluster,
        Self::ManagedNode,
        Self::CodeArtifactRepository,
        Self::Execution,
        Self::CodeConnection,
        Self::BatchJobQueue,
        Self::BatchJob,
        Self::IamPolicy,
        Self::GuardDutyFinding,
        Self::SecurityHubFinding,
    ];
    /// Every kind an ARN can resolve to.
    fn resolvable() -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().chain(Self::LINKED)
    }
    pub fn service(self) -> &'static str {
        match self {
            Self::Api => "apigateway",
            Self::Stack => "cloudformation",
            Self::Alarm => "cloudwatch",
            Self::LogGroup => "logs",
            Self::Instance => "ec2",
            Self::Vpc
            | Self::Subnet
            | Self::SecurityGroup
            | Self::RouteTable
            | Self::InternetGateway
            | Self::VpcEndpoint
            | Self::ElasticIp
            | Self::NatGateway
            | Self::NetworkAcl
            | Self::TransitGateway => "vpc",
            Self::Table => "dynamodb",
            Self::Repository => "ecr",
            Self::PublicRepository => "ecr-public",
            Self::Efs => "efs",
            Self::Fsx => "fsx",
            Self::User | Self::Role | Self::Group => "iam",
            Self::Key => "kms",
            Self::Function => "lambda",
            Self::Database => "rds",
            Self::Bucket => "s3",
            Self::Queue => "sqs",
            Self::Topic => "sns",
            Self::Secret => "secretsmanager",
            Self::StateMachine | Self::Execution => "states",
            Self::EksCluster => "eks",
            Self::EcsCluster => "ecs",
            Self::HostedZone => "route53",
            Self::Parameter => "ssm",
            Self::Certificate => "acm",
            Self::LoadBalancer | Self::TargetGroup => "elb",
            Self::AutoScalingGroup => "autoscaling",
            Self::Cache => "elasticache",
            Self::UserPool => "cognito-idp",
            Self::DataStream => "kinesis",
            Self::Pipeline => "codepipeline",
            Self::CodeCommitRepository => "codecommit",
            Self::IamPolicy => "iam",
            Self::CodeConnection => "codeconnections",
            Self::BatchJobQueue | Self::BatchJob => "batch",
            Self::CodeArtifactRepository => "codeartifact",
            Self::CodeDeployApplication => "codedeploy",
            Self::MskCluster => "kafka",
            Self::EcsTaskDefinition => "ecs",
            Self::AppSyncApi => "appsync",
            Self::LambdaLayer => "lambda",
            Self::AppRunnerService => "apprunner",
            Self::CloudWatchDashboard => "cloudwatch",
            Self::MqBroker => "mq",
            Self::RdsSnapshot => "rds",
            Self::EmrCluster => "elasticmapreduce",
            Self::Volume | Self::Image | Self::Snapshot => "ec2",
            Self::GuardDutyFinding => "guardduty",
            Self::SecurityHubFinding => "securityhub",
            Self::ManagedNode => "ssm",
            Self::BuildProject => "codebuild",
            Self::DeliveryStream => "firehose",
            Self::WebAcl => "wafv2",
            Self::OpenSearchDomain => "opensearch",
            Self::Workgroup => "athena",
            Self::GlueJob => "glue",
            Self::RedshiftCluster => "redshift",
            Self::SesIdentity => "ses",
            Self::SageMakerEndpoint | Self::HyperPodCluster => "sagemaker",
            Self::Distribution => "cloudfront",
            Self::Reference => "",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Api => "API",
            Self::Stack => "Stack",
            Self::Alarm => "Alarm",
            Self::LogGroup => "Log group",
            Self::Instance => "Instance",
            Self::Vpc => "VPC",
            Self::Table => "Table",
            Self::Repository | Self::PublicRepository => "Repository",
            Self::Efs | Self::Fsx => "File system",
            Self::User => "User",
            Self::Role => "Role",
            Self::Group => "Group",
            Self::Key => "Key",
            Self::Function => "Function",
            Self::Database => "Database",
            Self::Bucket => "Bucket",
            Self::Queue => "Queue",
            Self::Topic => "Topic",
            Self::Secret => "Secret",
            Self::StateMachine => "State machine",
            Self::Subnet => "Subnet",
            Self::SecurityGroup => "Security group",
            Self::RouteTable => "Route table",
            Self::InternetGateway => "Internet gateway",
            Self::VpcEndpoint => "Endpoint",
            Self::ElasticIp => "Elastic IP",
            Self::NatGateway => "NAT gateway",
            Self::NetworkAcl => "Network ACL",
            Self::TransitGateway => "Transit gateway",
            Self::EksCluster | Self::EcsCluster => "Cluster",
            Self::HostedZone => "Hosted zone",
            Self::Parameter => "Parameter",
            Self::Certificate => "Certificate",
            Self::LoadBalancer => "Load balancer",
            Self::Distribution => "Distribution",
            Self::TargetGroup => "Target group",
            Self::AutoScalingGroup => "Auto Scaling group",
            Self::Cache => "Cache",
            Self::UserPool => "User pool",
            Self::DataStream => "Data stream",
            Self::Pipeline => "Pipeline",
            Self::CodeCommitRepository => "CodeCommit repository",
            Self::IamPolicy => "Policy",
            Self::GuardDutyFinding => "GuardDuty finding",
            Self::SecurityHubFinding => "Security Hub finding",
            Self::CodeConnection => "CodeConnections connection",
            Self::BatchJobQueue => "Batch job queue",
            Self::BatchJob => "Batch job",
            Self::CodeArtifactRepository => "CodeArtifact repository",
            Self::CodeDeployApplication => "CodeDeploy application",
            Self::MskCluster => "MSK cluster",
            Self::EcsTaskDefinition => "ECS task definition",
            Self::AppSyncApi => "AppSync API",
            Self::LambdaLayer => "Lambda layer",
            Self::AppRunnerService => "App Runner service",
            Self::CloudWatchDashboard => "CloudWatch dashboard",
            Self::MqBroker => "MQ broker",
            Self::RdsSnapshot => "RDS snapshot",
            Self::EmrCluster => "EMR cluster",
            Self::ManagedNode => "Managed node",
            Self::Volume => "Volume",
            Self::Image => "AMI",
            Self::Snapshot => "Snapshot",
            Self::BuildProject => "Build project",
            Self::DeliveryStream => "Firehose stream",
            Self::WebAcl => "Web ACL",
            Self::OpenSearchDomain => "OpenSearch domain",
            Self::Workgroup => "Workgroup",
            Self::GlueJob => "Glue job",
            Self::RedshiftCluster => "Redshift cluster",
            Self::SesIdentity => "SES identity",
            Self::SageMakerEndpoint => "SageMaker endpoint",
            Self::HyperPodCluster => "HyperPod cluster",
            Self::Execution => "Execution",
            Self::Reference => "Reference",
        }
    }
    fn resource_types(self) -> &'static str {
        match self {
            Self::Api => "apigateway:restapis,apigateway:apis",
            Self::Stack => "cloudformation:stack",
            Self::Alarm => "cloudwatch:alarm",
            Self::LogGroup => "logs:log-group",
            Self::Instance => "ec2:instance",
            Self::Vpc => "ec2:vpc",
            Self::Table => "dynamodb:table",
            Self::Repository => "ecr:repository",
            Self::PublicRepository => "ecr-public:repository",
            Self::Efs => "elasticfilesystem:file-system",
            Self::Fsx => "fsx:file-system",
            Self::User => "iam:user",
            Self::Role => "iam:role",
            Self::Group => "iam:group",
            Self::Key => "kms:key",
            Self::Function => "lambda:function",
            Self::Database => "rds:db",
            Self::Bucket => "s3:bucket",
            Self::Queue => "sqs:queue",
            Self::Topic => "sns:topic",
            Self::Secret => "secretsmanager:secret",
            Self::StateMachine => "states:stateMachine",
            Self::Subnet => "ec2:subnet",
            Self::SecurityGroup => "ec2:security-group",
            Self::RouteTable => "ec2:route-table",
            Self::InternetGateway => "ec2:internet-gateway",
            Self::VpcEndpoint => "ec2:vpc-endpoint",
            Self::ElasticIp => "ec2:elastic-ip",
            Self::NatGateway => "ec2:natgateway",
            Self::NetworkAcl => "ec2:network-acl",
            Self::TransitGateway => "ec2:transit-gateway",
            Self::EksCluster => "eks:cluster",
            Self::EcsCluster => "ecs:cluster",
            Self::HostedZone => "route53:hostedzone",
            Self::Parameter => "ssm:parameter",
            Self::Certificate => "acm:certificate",
            // Classic Load Balancers (`loadbalancer/<name>`) have no view.
            Self::LoadBalancer => {
                "elasticloadbalancing:loadbalancer/app,elasticloadbalancing:loadbalancer/net,elasticloadbalancing:loadbalancer/gwy"
            }
            Self::Distribution => "cloudfront:distribution",
            Self::TargetGroup => "elasticloadbalancing:targetgroup",
            Self::AutoScalingGroup => "autoscaling:autoScalingGroup",
            Self::Cache => "elasticache:replicationgroup,elasticache:cluster",
            Self::UserPool => "cognito-idp:userpool",
            Self::DataStream => "kinesis:stream",
            Self::Pipeline => "codepipeline:pipeline",
            Self::CodeCommitRepository => "codecommit:repository",
            Self::IamPolicy => "iam:policy",
            Self::CodeConnection => "codeconnections:connection,codestar-connections:connection",
            Self::BatchJobQueue => "batch:job-queue",
            Self::BatchJob => "batch:job",
            Self::CodeArtifactRepository => "codeartifact:repository",
            Self::CodeDeployApplication => "codedeploy:application",
            Self::MskCluster => "kafka:cluster",
            Self::EcsTaskDefinition => "ecs:task-definition",
            Self::AppSyncApi => "appsync:apis",
            Self::LambdaLayer => "lambda:layer",
            Self::AppRunnerService => "apprunner:service",
            Self::CloudWatchDashboard => "cloudwatch:dashboard",
            Self::MqBroker => "mq:broker",
            Self::RdsSnapshot => "rds:snapshot,rds:cluster-snapshot",
            Self::EmrCluster => "elasticmapreduce:cluster",
            Self::GuardDutyFinding => "guardduty:finding",
            Self::SecurityHubFinding => "securityhub:finding",
            Self::ManagedNode => "ssm:managed-instance",
            Self::Volume => "ec2:volume",
            Self::Image => "ec2:image",
            Self::Snapshot => "ec2:snapshot",
            Self::BuildProject => "codebuild:project",
            Self::DeliveryStream => "firehose:deliverystream",
            Self::WebAcl => "wafv2:regional/webacl,wafv2:global/webacl",
            Self::OpenSearchDomain => "es:domain",
            Self::Workgroup => "athena:workgroup",
            Self::GlueJob => "glue:job",
            Self::RedshiftCluster => "redshift:cluster",
            Self::SesIdentity => "ses:identity",
            Self::SageMakerEndpoint => "sagemaker:endpoint",
            Self::HyperPodCluster => "sagemaker:cluster",
            Self::Execution => "states:execution",
            Self::Reference => "",
        }
    }
    /// One account-wide inventory, the same from every Region: searched once.
    pub fn is_global(self) -> bool {
        matches!(
            self,
            Self::User | Self::Role | Self::Group | Self::Bucket | Self::PublicRepository
        )
    }
    fn accepts_qualifier(self, qualifier: &str) -> bool {
        if self == Self::Reference {
            return false;
        }
        self.service() == qualifier
            || match qualifier {
                "ddb" => self == Self::Table,
                "ec2" => self == Self::Instance || self.service() == "vpc",
                "cfn" => self == Self::Stack,
                "cw" | "cloudwatch" => matches!(self, Self::Alarm | Self::LogGroup),
                "apig" => self == Self::Api,
                "elasticfilesystem" => self == Self::Efs,
                "ecr" => matches!(self, Self::Repository | Self::PublicRepository),
                "secrets" | "sm" => self == Self::Secret,
                "stepfunctions" | "sfn" => self == Self::StateMachine,
                _ => false,
            }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resource {
    pub kind: ResourceKind,
    pub id: String,
    pub name: String,
    pub arn: String,
    pub region: String,
}

impl Resource {
    pub(super) fn new(
        kind: ResourceKind,
        id: impl Into<String>,
        name: impl Into<String>,
        region: &str,
    ) -> Self {
        Self {
            kind,
            id: id.into(),
            name: name.into(),
            arn: String::new(),
            region: region.into(),
        }
    }

    pub fn from_index(resource_type: &str, arn: &str, region: &str) -> Option<Self> {
        let kind = ResourceKind::resolvable()
            .find(|kind| kind.resource_types().split(',').any(|t| t == resource_type))?;
        let tail = arn.splitn(6, ':').nth(5)?;
        // A name with a `/` starts with one, which its ARN path drops:
        // `parameter/app/db` is `/app/db`, `parameter/db` is `db`.
        let parameter: String;
        let id = match kind {
            ResourceKind::Parameter => {
                let path = tail.strip_prefix("parameter/")?;
                parameter = if path.contains('/') {
                    format!("/{path}")
                } else {
                    path.to_string()
                };
                parameter.as_str()
            }
            // The name alone, with no type before it.
            ResourceKind::Bucket
            | ResourceKind::Queue
            | ResourceKind::Topic
            | ResourceKind::Pipeline
            | ResourceKind::CodeCommitRepository => tail,
            // `replicationgroup:<name>` or `cluster:<name>`.
            ResourceKind::Database
            | ResourceKind::Function
            | ResourceKind::Alarm
            | ResourceKind::Cache
            | ResourceKind::RedshiftCluster
            | ResourceKind::CodeDeployApplication => tail.split_once(':')?.1,
            // The random suffix makes same-named secrets distinct, so display the
            // full `Name-AbCdEf` (strip only the `secret:` prefix, never the suffix).
            ResourceKind::Secret => tail.strip_prefix("secret:")?,
            // A state machine's display name is the segment after `stateMachine:`;
            // a version/alias-qualified ARN (an extra `:`) is not a finder target.
            ResourceKind::StateMachine => tail
                .strip_prefix("stateMachine:")
                .filter(|name| !name.contains(':'))?,
            // `execution:<machine>:<name>`: both parts, nothing after them.
            ResourceKind::Execution => tail.strip_prefix("execution:").filter(|rest| {
                rest.split_once(':')
                    .is_some_and(|(m, n)| !m.is_empty() && !n.is_empty() && !n.contains(':'))
            })?,
            ResourceKind::LogGroup => tail.strip_prefix("log-group:")?.trim_end_matches(":*"),
            // `detector/<detector>/finding/<finding>`: the name is the finding.
            ResourceKind::GuardDutyFinding => tail.split_once("/finding/")?.1,
            // `.../finding/<id>`: the name is the last part.
            ResourceKind::SecurityHubFinding => tail.rsplit_once("/finding/")?.1,
            ResourceKind::Api => tail.trim_start_matches('/').split('/').nth(1)?,
            ResourceKind::Stack => tail.strip_prefix("stack/")?.split('/').next()?,
            ResourceKind::User
            | ResourceKind::Role
            | ResourceKind::Group
            | ResourceKind::IamPolicy => tail.rsplit('/').next()?,
            // `loadbalancer/app/<name>/<id>`: the name is the third segment.
            ResourceKind::LoadBalancer => tail.split('/').nth(2)?,
            // `targetgroup/<name>/<id>`: the name is the second.
            ResourceKind::TargetGroup => tail.split('/').nth(1)?,
            // `cluster/<name>/<uuid>`: the name is the second.
            ResourceKind::MskCluster => tail.split('/').nth(1)?,
            // `task-definition/<family>:<revision>`: the family.
            ResourceKind::EcsTaskDefinition => tail.split_once('/')?.1.split(':').next()?,
            // `layer:<name>` or `layer:<name>:<version>`: the name is the
            // second part.
            ResourceKind::LambdaLayer => tail.split(':').nth(1)?,
            // `service/<name>/<id>`: the name is the second.
            ResourceKind::AppRunnerService => tail.split('/').nth(1)?,
            // `broker:<name>:<id>`: the name is the second part.
            ResourceKind::MqBroker => tail.split(':').nth(1)?,
            // `snapshot:<id>` or `cluster-snapshot:<id>`; an automated
            // snapshot's ID holds a `:` too.
            ResourceKind::RdsSnapshot => tail.split_once(':')?.1,
            // `regional/webacl/<name>/<id>`: the name is the third.
            ResourceKind::WebAcl => tail.split('/').nth(2)?,
            // `autoScalingGroup:<uuid>:autoScalingGroupName/<name>`.
            ResourceKind::AutoScalingGroup => tail.split_once("autoScalingGroupName/")?.1,
            _ => tail.split_once('/')?.1,
        };
        if id.is_empty() {
            return None;
        }
        // Lambda versions/aliases and nested resources aren't separate finder targets.
        if kind == ResourceKind::Function && id.contains(':') {
            return None;
        }
        // ID contract: a secret's id is its FULL ARN (the suffix disambiguates
        // same-named secrets); the stripped tail is only the display name. A
        // state machine's id is likewise its full ARN so the row opens exactly
        // the machine the index returned.
        // A load balancer's and a target group's too: the ELB API and their
        // pages go by the ARN.
        // A web ACL's is its ID, the last segment: a name repeats across
        // scopes.
        // A HyperPod cluster's is its full ARN: the ARN ends in the cluster
        // ID, which names nothing the console shows, and SageMaker takes
        // the ARN wherever it takes the name. An execution's is its ARN, as
        // Step Functions takes it for every call. A managed policy's is its
        // ARN, as IAM takes it for every call.
        let row_id = match kind {
            ResourceKind::Secret
            | ResourceKind::StateMachine
            | ResourceKind::LoadBalancer
            | ResourceKind::TargetGroup
            | ResourceKind::HyperPodCluster
            | ResourceKind::MskCluster
            | ResourceKind::Execution
            | ResourceKind::AppRunnerService
            | ResourceKind::CodeConnection
            | ResourceKind::IamPolicy
            | ResourceKind::GuardDutyFinding
            | ResourceKind::SecurityHubFinding => arn,
            ResourceKind::WebAcl => tail.split('/').nth(3).filter(|id| !id.is_empty())?,
            // `broker:<name>:<id>`: Amazon MQ takes the ID.
            ResourceKind::MqBroker => tail.split(':').nth(2).filter(|id| !id.is_empty())?,
            _ => id,
        };
        Some(Self {
            kind,
            id: row_id.into(),
            name: id.into(),
            arn: arn.into(),
            region: region.into(),
        })
    }

    /// Convert an explicit ARN to a finder target. Qualified functions, table
    /// streams and log streams open their parent view; the original ARN is retained.
    /// Types without a view remain visible as generic references.
    pub fn from_arn(arn: &str) -> Option<Self> {
        let mut parts = arn.splitn(6, ':');
        if parts.next()? != "arn" {
            return None;
        }
        let partition = parts.next()?;
        let service = parts.next()?;
        let region = parts.next()?;
        let account = parts.next()?;
        let tail = parts.next()?;
        if !matches!(
            partition,
            "aws" | "aws-cn" | "aws-us-gov" | "aws-iso" | "aws-iso-b" | "aws-iso-e" | "aws-iso-f"
        ) || service.is_empty()
            || tail.is_empty()
            || [partition, service, region, account]
                .iter()
                .any(|part| part.chars().any(char::is_whitespace))
        {
            return None;
        }
        let kind = match service {
            "s3" if !tail.contains('/') && !tail.contains(':') => Some(ResourceKind::Bucket),
            "s3" => None,
            "sqs" => Some(ResourceKind::Queue),
            "sns" if !tail.contains('/') && !tail.contains(':') => Some(ResourceKind::Topic),
            "sns" => None,
            // `arn:aws:codepipeline:{region}:{account}:{name}`: no type.
            "codepipeline" if !tail.contains('/') && !tail.contains(':') => {
                Some(ResourceKind::Pipeline)
            }
            "codepipeline" => None,
            // `arn:aws:codecommit:{region}:{account}:{name}`: no type.
            "codecommit" if !tail.contains('/') && !tail.contains(':') => {
                Some(ResourceKind::CodeCommitRepository)
            }
            "codecommit" => None,
            // `application:<name>`; a deployment group or config is no target.
            "codedeploy" if tail.starts_with("application:") && !tail.contains('/') => {
                Some(ResourceKind::CodeDeployApplication)
            }
            "codedeploy" => None,
            // `detector/<detector>/finding/<finding>`; a detector or filter is no
            // target.
            "guardduty"
                if tail.starts_with("detector/")
                    && tail.matches('/').count() == 3
                    && tail.split('/').nth(2) == Some("finding") =>
            {
                Some(ResourceKind::GuardDutyFinding)
            }
            "guardduty" => None,
            // `<standard or product path>/finding/<id>`: the ID is the ARN.
            "securityhub"
                if tail.rsplit_once("/finding/").is_some_and(|(head, id)| {
                    !head.is_empty() && !id.is_empty() && !id.contains('/')
                }) =>
            {
                Some(ResourceKind::SecurityHubFinding)
            }
            "securityhub" => None,
            // `apis/<id>`; a type, resolver or data source of an API is no
            // target.
            "appsync"
                if tail
                    .strip_prefix("apis/")
                    .is_some_and(|id| !id.is_empty() && !id.contains('/')) =>
            {
                Some(ResourceKind::AppSyncApi)
            }
            "appsync" => None,
            // `connection/<id>`, under the old service name too.
            "codeconnections" | "codestar-connections"
                if tail.starts_with("connection/") && tail.matches('/').count() == 1 =>
            {
                Some(ResourceKind::CodeConnection)
            }
            "codeconnections" | "codestar-connections" => None,
            _ => ResourceKind::resolvable().find(|kind| {
                kind.resource_types().split(',').any(|resource_type| {
                    let Some((expected_service, resource_type)) = resource_type.split_once(':')
                    else {
                        return false;
                    };
                    let tail = tail.trim_start_matches('/');
                    expected_service == service
                        && tail.strip_prefix(resource_type).is_some_and(|suffix| {
                            suffix.starts_with('/') || suffix.starts_with(':')
                        })
                })
            }),
        };
        let mut row = if let Some(kind) = kind {
            // Use the existing parser on a normalized parent ARN, then restore the
            // original reference for display, copying and account-scope checks.
            let parent_tail = match kind {
                ResourceKind::Function => tail
                    .rsplit_once(':')
                    .filter(|_| tail.matches(':').count() > 1)
                    .map_or(tail, |(parent, _)| parent),
                ResourceKind::Table => tail
                    .split("/stream/")
                    .next()
                    .unwrap_or(tail)
                    .split("/index/")
                    .next()
                    .unwrap_or(tail),
                ResourceKind::LogGroup => tail.split(":log-stream:").next().unwrap_or(tail),
                // A consumer opens the stream it reads.
                ResourceKind::DataStream => tail.split("/consumer/").next().unwrap_or(tail),
                _ => tail,
            };
            let normalized = format!("arn:{partition}:{service}:{region}:{account}:{parent_tail}");
            Self::from_index(
                kind.resource_types().split(',').find(|resource_type| {
                    kind != ResourceKind::Api
                        || parent_tail.contains(resource_type.split_once(':').unwrap().1)
                })?,
                &normalized,
                region,
            )?
        } else {
            Self::new(ResourceKind::Reference, tail, tail, region)
        };
        row.arn = arn.into();
        Some(row)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    pub text: String,
    pub kinds: Vec<ResourceKind>,
    /// `region:` qualifier; the active Region when absent.
    pub regions: RegionScope,
    /// Whether the indexed search also asks for global resources. Only the
    /// first Region of a multi-Region search does, so they appear once.
    pub(crate) include_global: bool,
}

impl SearchQuery {
    pub fn parse(input: &str) -> Result<Self> {
        let mut qualifiers = Vec::new();
        let mut words = Vec::new();
        let mut regions = RegionScope::Current;
        for word in input.split_whitespace() {
            if let Some(list) = word
                .get(..7)
                .filter(|key| key.eq_ignore_ascii_case("region:"))
                .map(|_| &word[7..])
            {
                regions = RegionScope::parse(list)?;
            } else if let Some(service) = word.strip_prefix('@') {
                let service = service.to_ascii_lowercase();
                if !ResourceKind::ALL
                    .iter()
                    .any(|k| k.accepts_qualifier(&service))
                {
                    bail!(
                        "Unknown service @{service}; try @s3, @dynamodb, @ec2, @rds, @iam, @lambda"
                    );
                }
                qualifiers.push(service);
            } else {
                words.push(word);
            }
        }
        let text = words.join(" ").to_lowercase();
        let kinds = ResourceKind::ALL
            .into_iter()
            .filter(|kind| {
                qualifiers.is_empty() || qualifiers.iter().any(|q| kind.accepts_qualifier(q))
            })
            .collect();
        Ok(Self {
            text,
            kinds,
            regions,
            include_global: true,
        })
    }
    pub fn ready(&self) -> bool {
        self.text.chars().filter(|c| !c.is_whitespace()).count() >= 3
    }
    /// Fast name/ID/ARN matching for the fallback inventory cache.
    pub fn matches(&self, resource: &Resource) -> bool {
        if resource.kind == ResourceKind::Reference {
            let service = resource.arn.split(':').nth(2).unwrap_or_default();
            let service_matches = self.kinds.len() == ResourceKind::ALL.len()
                || self.kinds.iter().any(|kind| kind.service() == service);
            return service_matches
                && [&resource.id, &resource.name, &resource.arn]
                    .iter()
                    .any(|value| value.to_lowercase().contains(&self.text));
        }
        self.kinds.contains(&resource.kind)
            && [&resource.id, &resource.name, &resource.arn]
                .iter()
                .any(|value| value.to_lowercase().contains(&self.text))
    }
    fn index_query(&self, region: &str) -> String {
        // Resource Explorer requires bare terms for prefix matching: `fsx*`,
        // not `"fsx"*` (the latter changes the query's meaning). Only ordinary
        // resource-name tokens may be bare; quote syntax-bearing literals so
        // user input cannot inject filters, negation, or wildcards.
        let terms = self
            .text
            .split_whitespace()
            .map(|term| {
                if !term.starts_with('-')
                    && term
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
                {
                    format!("{term}*")
                } else {
                    let escaped = term.replace('\\', "\\\\").replace('"', "\\\"");
                    format!("\"{escaped}\"")
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let types = self
            .kinds
            .iter()
            .map(|k| k.resource_types())
            .collect::<Vec<_>>()
            .join(",");
        if self.include_global {
            format!("{terms} resourcetype:{types} region:{region},global")
        } else {
            format!("{terms} resourcetype:{types} region:{region}")
        }
    }
}

#[derive(Debug)]
pub enum SearchUpdate {
    Provider(&'static str),
    Results(Vec<Resource>),
    Warning(String),
    Finished { limited: bool },
}

#[derive(Default)]
pub struct SearchCache {
    inventory: HashMap<ResourceKind, (Instant, Vec<Resource>, bool)>,
    index_unavailable: Option<Instant>,
}
pub type SharedSearchCache = Arc<Mutex<SearchCache>>;

/// The caller owns cancellation by aborting this future. All fallback futures
/// are polled here (not detached tasks), so cancellation drops outstanding reads.
pub async fn search(
    config: AwsConfig,
    query: SearchQuery,
    cache: SharedSearchCache,
    tx: mpsc::Sender<SearchUpdate>,
) {
    if !query.ready() {
        return;
    }
    let try_index = cache
        .lock()
        .await
        .index_unavailable
        .is_none_or(|at| at.elapsed() >= CACHE_TTL);
    if try_index {
        let _ = tx
            .send(SearchUpdate::Provider("Indexed prefix search"))
            .await;
        match tokio::time::timeout(Duration::from_secs(12), search_index(&config, &query, &tx))
            .await
        {
            Ok(Ok(limited)) => {
                let _ = tx.send(SearchUpdate::Finished { limited }).await;
                return;
            }
            _ => {
                cache.lock().await.index_unavailable = Some(Instant::now());
                let _ = tx
                    .send(SearchUpdate::Warning(
                        "Indexed search unavailable; using supported-service inventories".into(),
                    ))
                    .await;
            }
        }
    }
    let _ = tx
        .send(SearchUpdate::Provider(
            "Parallel inventory search (60s cache)",
        ))
        .await;
    let mut work = stream::iter(query.kinds.clone())
        .map(|kind| {
            let config = config.clone();
            let cache = cache.clone();
            async move {
                if let Some((at, rows, limited)) = cache.lock().await.inventory.get(&kind) {
                    if at.elapsed() < CACHE_TTL {
                        return (kind, Ok((rows.clone(), *limited)));
                    }
                }
                let result = match tokio::time::timeout(
                    Duration::from_secs(20),
                    inventory::fetch(&config, kind),
                )
                .await
                {
                    Ok(result) => result,
                    Err(_) => Err(anyhow::anyhow!("request timed out")),
                };
                if let Ok((rows, limited)) = &result {
                    cache
                        .lock()
                        .await
                        .inventory
                        .insert(kind, (Instant::now(), rows.clone(), *limited));
                }
                (kind, result)
            }
        })
        .buffer_unordered(4);
    let mut limited = false;
    let mut total = 0;
    while let Some((kind, result)) = work.next().await {
        match result {
            Ok((rows, capped)) => {
                limited |= capped;
                let matches: Vec<_> = rows.into_iter().filter(|r| query.matches(r)).collect();
                let remaining = RESULT_LIMIT.saturating_sub(total);
                limited |= matches.len() > remaining;
                let matches: Vec<_> = matches.into_iter().take(remaining).collect();
                total += matches.len();
                if tx.send(SearchUpdate::Results(matches)).await.is_err() {
                    return;
                }
            }
            Err(error) => {
                if tx
                    .send(SearchUpdate::Warning(format!(
                        "{} {}: {error}",
                        kind.service(),
                        kind.label()
                    )))
                    .await
                    .is_err()
                {
                    return;
                }
            }
        }
    }
    let _ = tx.send(SearchUpdate::Finished { limited }).await;
}

async fn search_index(
    config: &AwsConfig,
    query: &SearchQuery,
    tx: &mpsc::Sender<SearchUpdate>,
) -> Result<bool> {
    let client = config.resource_explorer_client();
    let mut token = None;
    let mut count = 0;
    let mut limited = false;
    loop {
        let page = client
            .search()
            .query_string(query.index_query(&config.region))
            .max_results(100)
            .set_next_token(token.clone())
            .send()
            .await?;
        if page.count().is_some_and(|c| c.complete() != Some(true)) {
            limited = true;
        }
        let rows: Vec<_> = page
            .resources()
            .iter()
            .filter(|r| r.owning_account_id() == Some(config.account_id.as_str()))
            .filter_map(|r| Resource::from_index(r.resource_type()?, r.arn()?, r.region()?))
            .filter(|r| query.kinds.contains(&r.kind))
            .collect();
        count += rows.len();
        tx.send(SearchUpdate::Results(rows))
            .await
            .map_err(|_| anyhow::anyhow!("search cancelled"))?;
        let next = page.next_token().map(str::to_owned);
        if next.is_none() {
            break;
        }
        if next == token || count >= RESULT_LIMIT {
            limited = true;
            break;
        }
        token = next;
    }
    Ok(limited)
}

#[cfg(test)]
mod tests;
