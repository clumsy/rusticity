use super::{history_names, history_region, Lookup, ResourceHistory};
use crate::config::AwsConfig;
use crate::finder::{Resource, ResourceKind};
use crate::CloudTrailClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const ROLE: &str = "arn:aws:iam::123456789012:role/Admin";
const DENIED: &str = r#"{"__type":"AccessDeniedException","message":"User is not authorized to perform: cloudtrail:LookupEvents"}"#;

/// An event at `secs`, naming `names` as its resources.
fn event(id: &str, secs: i64, names: &[&str]) -> String {
    let resources: Vec<String> = names
        .iter()
        .map(|name| format!(r#"{{"ResourceType":"AWS::IAM::Role","ResourceName":"{name}"}}"#))
        .collect();
    format!(
        r#"{{"EventId":"{id}","EventName":"Event{id}","EventTime":{secs},"Username":"alice",
        "Resources":[{}],"CloudTrailEvent":"{{\"eventSource\":\"iam.amazonaws.com\",\"awsRegion\":\"us-east-1\"}}"}}"#,
        resources.join(",")
    )
}

fn page(events: &[String], next: Option<&str>) -> String {
    let next = next.map_or(String::new(), |t| format!(r#","NextToken":"{t}""#));
    format!(r#"{{"Events":[{}]{next}}}"#, events.join(","))
}

type Respond = fn(&str) -> (u16, String);

/// A client in us-east-1 that answers each LookupEvents call with
/// `respond(body)`; it records each method and request body.
fn client(respond: Respond) -> (CloudTrailClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock()
            .unwrap()
            .push(format!("{} {target} {body}", request.method()));
        let (status, answer) = respond(&body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer)
            .unwrap()
    });
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    let client = CloudTrailClient::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-1",
        "123456789012",
    ));
    (client, seen)
}

/// The role named `Admin` in two pages; by its ARN in one. Event 3 names
/// both, so both lookups return it.
fn history(body: &str) -> (u16, String) {
    let by_name = body.contains(r#""AttributeValue":"Admin""#);
    let by_arn = body.contains(ROLE);
    let answer = if by_name && body.contains(r#""NextToken":"name-2""#) {
        page(&[event("1", 100, &["Admin"])], None)
    } else if by_name {
        page(
            &[
                event("5", 500, &["Admin"]),
                event("3", 300, &["Admin", ROLE]),
            ],
            Some("name-2"),
        )
    } else if by_arn {
        page(
            &[
                event("4", 400, &[ROLE]),
                event("3", 300, &["Admin", ROLE]),
                event("2", 200, &[ROLE]),
            ],
            None,
        )
    } else {
        return (
            400,
            r#"{"__type":"InvalidLookupAttributesException"}"#.into(),
        );
    };
    (200, answer)
}

fn ids(rows: &[super::EventRow]) -> Vec<&str> {
    rows.iter().map(|row| row.8.as_str()).collect()
}

#[tokio::test]
async fn a_resource_history_merges_its_names_newest_first_each_event_once() {
    let (trail, seen) = client(history);
    let mut history = ResourceHistory::new(&["Admin".to_string(), ROLE.to_string()]);
    let (rows, more) = history.page(&trail, 3).await.unwrap();
    assert_eq!(ids(&rows), ["5", "4", "3"]);
    assert!(more, "the name has a second page");
    assert_eq!(rows[0].0, "Event5");
    assert_eq!(rows[0].1, "1970-01-01 00:08:20 (UTC)");
    assert_eq!(rows[0].5, "Admin", "the first resource");

    let (rows, more) = history.page(&trail, 3).await.unwrap();
    assert_eq!(ids(&rows), ["2", "1"], "event 3 is not returned again");
    assert!(!more);

    // Only reads: one lookup per page of each name, by that name only.
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 3, "{seen:?}");
    for request in &seen {
        assert!(request.starts_with("POST "), "{request}");
        assert!(
            request.contains("CloudTrail_20131101.LookupEvents"),
            "{request}"
        );
        assert!(
            request.contains(r#""AttributeKey":"ResourceName""#),
            "{request}"
        );
        assert!(request.contains(r#""MaxResults":50"#), "{request}");
    }
    assert!(seen[2].contains("name-2"), "{seen:?}");
}

#[tokio::test]
async fn a_lookup_is_read_again_only_when_its_events_are_returned() {
    let (trail, seen) = client(history);
    let mut history = ResourceHistory::new(&["Admin".to_string(), ROLE.to_string()]);
    history.page(&trail, 1).await.unwrap();
    history.page(&trail, 1).await.unwrap();
    // Events 5 and 4: the first page of each name, nothing more.
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_denied_lookup_fails_the_page() {
    let (trail, _) = client(|body| {
        if body.contains(ROLE) {
            (400, DENIED.into())
        } else {
            history(body)
        }
    });
    let mut history = ResourceHistory::new(&["Admin".to_string(), ROLE.to_string()]);
    let Err(error) = history.page(&trail, 10).await else {
        panic!("a denied lookup returned a page");
    };
    assert!(format!("{error:#}").contains("AccessDenied"), "{error:#}");
}

#[tokio::test]
async fn event_history_looks_up_by_one_attribute_or_none() {
    let (trail, seen) = client(|_| (200, page(&[event("9", 900, &["web"])], Some("t2"))));
    let (rows, next) = trail
        .lookup_events(None, None, Some(Lookup::EventName("RunInstances".into())))
        .await
        .unwrap();
    assert_eq!((ids(&rows), next.as_deref()), (vec!["9"], Some("t2")));
    trail
        .lookup_events(None, Some("t2".into()), None)
        .await
        .unwrap();
    trail
        .lookup_events(None, None, Some(Lookup::EventName(String::new())))
        .await
        .unwrap();
    let seen = seen.lock().unwrap().clone();
    assert!(seen[0].contains(r#""AttributeKey":"EventName","AttributeValue":"RunInstances""#));
    assert!(seen[1].contains("t2") && !seen[1].contains("LookupAttributes"));
    assert!(
        !seen[2].contains("LookupAttributes"),
        "an empty value looks up nothing"
    );
}

fn resource(kind: ResourceKind, id: &str, name: &str, arn: &str, region: &str) -> Resource {
    Resource {
        kind,
        id: id.into(),
        name: name.into(),
        arn: arn.into(),
        region: region.into(),
    }
}

#[test]
fn each_kind_looks_up_the_names_its_calls_take() {
    use ResourceKind::*;
    let account = "123456789012";
    for (resource, names) in [
        // A Name tag is never a name CloudTrail records.
        (
            resource(Instance, "i-0abc", "web", "", "us-east-2"),
            vec!["i-0abc"],
        ),
        (
            resource(
                Vpc,
                "vpc-1",
                "main",
                "arn:aws:ec2:us-east-2:123456789012:vpc/vpc-1",
                "us-east-2",
            ),
            vec!["vpc-1"],
        ),
        (
            resource(Bucket, "logs", "logs", "", "us-east-2"),
            vec!["logs"],
        ),
        (
            resource(Role, "Admin", "Admin", ROLE, "global"),
            vec!["Admin", ROLE],
        ),
        // A key alias is not a name it records; the ID and the ARN are.
        (
            resource(
                Key,
                "1a40",
                "alias/web",
                "arn:aws:kms:us-east-1:123456789012:key/1a40",
                "us-east-1",
            ),
            vec!["1a40", "arn:aws:kms:us-east-1:123456789012:key/1a40"],
        ),
        (
            resource(
                Secret,
                "arn:aws:secretsmanager:us-east-2:123456789012:secret:db-AbCdEf",
                "db",
                "arn:aws:secretsmanager:us-east-2:123456789012:secret:db-AbCdEf",
                "us-east-2",
            ),
            vec![
                "db",
                "arn:aws:secretsmanager:us-east-2:123456789012:secret:db-AbCdEf",
            ],
        ),
        (
            resource(
                Topic,
                "orders",
                "orders",
                "arn:aws:sns:us-east-2:123456789012:orders",
                "us-east-2",
            ),
            vec!["arn:aws:sns:us-east-2:123456789012:orders"],
        ),
        (
            resource(Queue, "orders", "orders", "", "us-east-2"),
            vec![
                "https://sqs.us-east-2.amazonaws.com/123456789012/orders",
                "arn:aws:sqs:us-east-2:123456789012:orders",
            ],
        ),
        (
            resource(Repository, "team/app", "team/app", "", "us-east-2"),
            vec![
                "team/app",
                "arn:aws:ecr:us-east-2:123456789012:repository/team/app",
            ],
        ),
        // An alias in view: the history of the function itself.
        (
            resource(
                Function,
                "web:prod",
                "web",
                "arn:aws:lambda:us-east-2:123456789012:function:web:prod",
                "us-east-2",
            ),
            vec!["web", "arn:aws:lambda:us-east-2:123456789012:function:web"],
        ),
        (
            resource(
                StateMachine,
                "arn:aws:states:us-east-2:123456789012:stateMachine:flow",
                "flow",
                "arn:aws:states:us-east-2:123456789012:stateMachine:flow",
                "us-east-2",
            ),
            vec!["arn:aws:states:us-east-2:123456789012:stateMachine:flow"],
        ),
        (
            resource(
                Stack,
                "app",
                "app",
                "arn:aws:cloudformation:us-east-2:123456789012:stack/app/1",
                "us-east-2",
            ),
            vec![
                "app",
                "arn:aws:cloudformation:us-east-2:123456789012:stack/app/1",
            ],
        ),
        // ECS calls take the cluster name or its ARN.
        (
            resource(
                EcsCluster,
                "web",
                "web",
                "arn:aws:ecs:us-east-2:123456789012:cluster/web",
                "us-east-2",
            ),
            vec!["web", "arn:aws:ecs:us-east-2:123456789012:cluster/web"],
        ),
        // Route 53 calls take the zone ID; the ARN has no Region or account.
        (
            resource(
                HostedZone,
                "Z0123456789",
                "example.com.",
                "arn:aws:route53:::hostedzone/Z0123456789",
                "global",
            ),
            vec!["Z0123456789", "arn:aws:route53:::hostedzone/Z0123456789"],
        ),
        // ACM calls take the certificate ARN only.
        (
            resource(
                Certificate,
                "1234-abcd",
                "example.com",
                "arn:aws:acm:us-east-2:123456789012:certificate/1234-abcd",
                "us-east-2",
            ),
            vec!["arn:aws:acm:us-east-2:123456789012:certificate/1234-abcd"],
        ),
        // EC2 calls take the volume ID.
        (
            resource(
                Volume,
                "vol-0data",
                "data",
                "arn:aws:ec2:us-east-2:123456789012:volume/vol-0data",
                "us-east-2",
            ),
            vec!["vol-0data"],
        ),
        // So do the AMI and snapshot calls; neither ARN has an account.
        (
            resource(
                Image,
                "ami-0web",
                "web",
                "arn:aws:ec2:us-east-2::image/ami-0web",
                "us-east-2",
            ),
            vec!["ami-0web"],
        ),
        (
            resource(
                Snapshot,
                "snap-0data",
                "data",
                "arn:aws:ec2:us-east-2::snapshot/snap-0data",
                "us-east-2",
            ),
            vec!["snap-0data"],
        ),
        // SageMaker calls take the endpoint name.
        (
            resource(
                SageMakerEndpoint,
                "churn",
                "churn",
                "arn:aws:sagemaker:us-east-2:123456789012:endpoint/churn",
                "us-east-2",
            ),
            vec![
                "churn",
                "arn:aws:sagemaker:us-east-2:123456789012:endpoint/churn",
            ],
        ),
        // CodeConnections calls take the connection ARN.
        (
            resource(
                CodeConnection,
                "arn:aws:codeconnections:us-east-2:123456789012:connection/aaaa-1111",
                "aaaa-1111",
                "arn:aws:codeconnections:us-east-2:123456789012:connection/aaaa-1111",
                "us-east-2",
            ),
            vec!["arn:aws:codeconnections:us-east-2:123456789012:connection/aaaa-1111"],
        ),
        // CodeArtifact calls take the repository name without its domain.
        (
            resource(
                CodeArtifactRepository,
                "acme/web",
                "acme/web",
                "arn:aws:codeartifact:us-east-2:123456789012:repository/acme/web",
                "us-east-2",
            ),
            vec![
                "web",
                "arn:aws:codeartifact:us-east-2:123456789012:repository/acme/web",
            ],
        ),
        // CodeDeploy calls take the application name.
        (
            resource(
                CodeDeployApplication,
                "web",
                "web",
                "arn:aws:codedeploy:us-east-2:123456789012:application:web",
                "us-east-2",
            ),
            vec!["web", "arn:aws:codedeploy:us-east-2:123456789012:application:web"],
        ),
        // IAM calls take a managed policy's ARN.
        (
            resource(
                IamPolicy,
                "arn:aws:iam::123456789012:policy/team/deploy",
                "deploy",
                "arn:aws:iam::123456789012:policy/team/deploy",
                "",
            ),
            vec!["arn:aws:iam::123456789012:policy/team/deploy"],
        ),
        // Systems Manager calls take the node ID.
        (
            resource(
                ManagedNode,
                "mi-0123",
                "mi-0123",
                "arn:aws:ssm:us-east-2:123456789012:managed-instance/mi-0123",
                "us-east-2",
            ),
            vec![
                "mi-0123",
                "arn:aws:ssm:us-east-2:123456789012:managed-instance/mi-0123",
            ],
        ),
        // CodeCommit calls take the repository name.
        (
            resource(
                CodeCommitRepository,
                "web",
                "web",
                "arn:aws:codecommit:us-east-2:123456789012:web",
                "us-east-2",
            ),
            vec!["web", "arn:aws:codecommit:us-east-2:123456789012:web"],
        ),
        // GuardDuty calls take the finding ID.
        (
            resource(
                GuardDutyFinding,
                "arn:aws:guardduty:us-east-2:123456789012:detector/d1/finding/f1",
                "f1",
                "arn:aws:guardduty:us-east-2:123456789012:detector/d1/finding/f1",
                "us-east-2",
            ),
            vec![
                "f1",
                "arn:aws:guardduty:us-east-2:123456789012:detector/d1/finding/f1",
            ],
        ),
        // SageMaker HyperPod calls take the cluster name or ARN.
        (
            resource(
                HyperPodCluster,
                "arn:aws:sagemaker:us-east-2:123456789012:cluster/abc123",
                "train",
                "arn:aws:sagemaker:us-east-2:123456789012:cluster/abc123",
                "us-east-2",
            ),
            vec![
                "train",
                "arn:aws:sagemaker:us-east-2:123456789012:cluster/abc123",
            ],
        ),
        // Step Functions calls take the execution ARN.
        (
            resource(
                Execution,
                "arn:aws:states:us-east-2:123456789012:execution:orders:run-1",
                "orders:run-1",
                "arn:aws:states:us-east-2:123456789012:execution:orders:run-1",
                "us-east-2",
            ),
            vec!["arn:aws:states:us-east-2:123456789012:execution:orders:run-1"],
        ),
        // SES calls take the identity.
        (
            resource(
                SesIdentity,
                "example.com",
                "example.com",
                "arn:aws:ses:us-east-2:123456789012:identity/example.com",
                "us-east-2",
            ),
            vec![
                "example.com",
                "arn:aws:ses:us-east-2:123456789012:identity/example.com",
            ],
        ),
        // Redshift calls take the cluster identifier.
        (
            resource(
                RedshiftCluster,
                "warehouse",
                "warehouse",
                "arn:aws:redshift:us-east-2:123456789012:cluster:warehouse",
                "us-east-2",
            ),
            vec![
                "warehouse",
                "arn:aws:redshift:us-east-2:123456789012:cluster:warehouse",
            ],
        ),
        // Glue calls take the job name.
        (
            resource(
                GlueJob,
                "nightly-etl",
                "nightly-etl",
                "arn:aws:glue:us-east-2:123456789012:job/nightly-etl",
                "us-east-2",
            ),
            vec![
                "nightly-etl",
                "arn:aws:glue:us-east-2:123456789012:job/nightly-etl",
            ],
        ),
        // Athena calls take the workgroup name.
        (
            resource(
                Workgroup,
                "primary",
                "primary",
                "arn:aws:athena:us-east-2:123456789012:workgroup/primary",
                "us-east-2",
            ),
            vec![
                "primary",
                "arn:aws:athena:us-east-2:123456789012:workgroup/primary",
            ],
        ),
        // OpenSearch calls take the domain name.
        (
            resource(
                OpenSearchDomain,
                "logs",
                "logs",
                "arn:aws:es:us-east-2:123456789012:domain/logs",
                "us-east-2",
            ),
            vec!["logs", "arn:aws:es:us-east-2:123456789012:domain/logs"],
        ),
        // WAF calls take the web ACL ID.
        (
            resource(
                WebAcl,
                "a1",
                "api-acl",
                "arn:aws:wafv2:us-east-2:123456789012:regional/webacl/api-acl/a1",
                "us-east-2",
            ),
            vec![
                "a1",
                "arn:aws:wafv2:us-east-2:123456789012:regional/webacl/api-acl/a1",
            ],
        ),
        // Firehose calls take the stream name.
        (
            resource(
                DeliveryStream,
                "orders-to-s3",
                "orders-to-s3",
                "arn:aws:firehose:us-east-2:123456789012:deliverystream/orders-to-s3",
                "us-east-2",
            ),
            vec![
                "orders-to-s3",
                "arn:aws:firehose:us-east-2:123456789012:deliverystream/orders-to-s3",
            ],
        ),
        // CodeBuild calls take the project name.
        (
            resource(
                BuildProject,
                "web-build",
                "web-build",
                "arn:aws:codebuild:us-east-2:123456789012:project/web-build",
                "us-east-2",
            ),
            vec![
                "web-build",
                "arn:aws:codebuild:us-east-2:123456789012:project/web-build",
            ],
        ),
        // CodePipeline calls take the pipeline name.
        (
            resource(
                Pipeline,
                "web",
                "web",
                "arn:aws:codepipeline:us-east-2:123456789012:web",
                "us-east-2",
            ),
            vec!["web", "arn:aws:codepipeline:us-east-2:123456789012:web"],
        ),
        // Kinesis calls take the stream name.
        (
            resource(
                DataStream,
                "orders",
                "orders",
                "arn:aws:kinesis:us-east-2:123456789012:stream/orders",
                "us-east-2",
            ),
            vec![
                "orders",
                "arn:aws:kinesis:us-east-2:123456789012:stream/orders",
            ],
        ),
        // Cognito calls take the user pool ID.
        (
            resource(
                UserPool,
                "us-east-2_Web123",
                "web",
                "arn:aws:cognito-idp:us-east-2:123456789012:userpool/us-east-2_Web123",
                "us-east-2",
            ),
            vec![
                "us-east-2_Web123",
                "arn:aws:cognito-idp:us-east-2:123456789012:userpool/us-east-2_Web123",
            ],
        ),
        // ElastiCache calls take the replication group or cluster ID.
        (
            resource(
                Cache,
                "web",
                "web",
                "arn:aws:elasticache:us-east-2:123456789012:replicationgroup:web",
                "us-east-2",
            ),
            vec![
                "web",
                "arn:aws:elasticache:us-east-2:123456789012:replicationgroup:web",
            ],
        ),
        // Auto Scaling calls take the group name.
        (
            resource(
                AutoScalingGroup,
                "web",
                "web",
                "arn:aws:autoscaling:us-east-2:123456789012:autoScalingGroup:1a2b:autoScalingGroupName/web",
                "us-east-2",
            ),
            vec![
                "web",
                "arn:aws:autoscaling:us-east-2:123456789012:autoScalingGroup:1a2b:autoScalingGroupName/web",
            ],
        ),
        // Elastic Load Balancing calls take the target group ARN only.
        (
            resource(
                TargetGroup,
                "arn:aws:elasticloadbalancing:us-east-2:123456789012:targetgroup/web-tg/1",
                "web-tg",
                "arn:aws:elasticloadbalancing:us-east-2:123456789012:targetgroup/web-tg/1",
                "us-east-2",
            ),
            vec!["arn:aws:elasticloadbalancing:us-east-2:123456789012:targetgroup/web-tg/1"],
        ),
        // Elastic Load Balancing calls take the load balancer ARN only.
        (
            resource(
                LoadBalancer,
                "arn:aws:elasticloadbalancing:us-east-2:123456789012:loadbalancer/app/web/1",
                "web",
                "arn:aws:elasticloadbalancing:us-east-2:123456789012:loadbalancer/app/web/1",
                "us-east-2",
            ),
            vec!["arn:aws:elasticloadbalancing:us-east-2:123456789012:loadbalancer/app/web/1"],
        ),
        // CloudFront calls take the distribution ID.
        (
            resource(
                Distribution,
                "E1WEB",
                "d1.cloudfront.net",
                "arn:aws:cloudfront::123456789012:distribution/E1WEB",
                "global",
            ),
            vec![
                "E1WEB",
                "arn:aws:cloudfront::123456789012:distribution/E1WEB",
            ],
        ),
        // Systems Manager calls take the parameter name.
        (
            resource(
                Parameter,
                "/app/db/url",
                "/app/db/url",
                "arn:aws:ssm:us-east-2:123456789012:parameter/app/db/url",
                "us-east-2",
            ),
            vec![
                "/app/db/url",
                "arn:aws:ssm:us-east-2:123456789012:parameter/app/db/url",
            ],
        ),
    ] {
        assert_eq!(
            history_names(&resource, account),
            names,
            "{:?}",
            resource.kind
        );
    }
    // No account read: no ARN made up for it.
    let queue = resource(Queue, "orders", "orders", "", "us-east-2");
    assert!(history_names(&queue, "").is_empty());
    let repository = resource(Repository, "app", "app", "", "us-east-2");
    assert_eq!(history_names(&repository, ""), ["app"]);
    // An unread ARN of a kind its calls name by ARN only: nothing to look up.
    let topic = resource(Topic, "orders", "orders", "", "us-east-2");
    assert!(history_names(&topic, account).is_empty());
}

#[test]
fn global_and_public_resources_read_the_history_of_us_east_1() {
    use ResourceKind::*;
    let role = resource(Role, "Admin", "Admin", ROLE, "global");
    assert_eq!(history_region(&role, "eu-west-1"), Some("us-east-1"));
    let public = resource(PublicRepository, "app", "app", "", "eu-west-1");
    assert_eq!(history_region(&public, "eu-west-1"), Some("us-east-1"));
    // A zone opened from its ARN has no Region, and is global still.
    for region in ["global", ""] {
        let zone = resource(HostedZone, "Z1", "example.com.", "", region);
        assert_eq!(history_region(&zone, "eu-west-1"), Some("us-east-1"));
        // CloudFront records its events there too.
        let distribution = resource(Distribution, "E1", "d1.cloudfront.net", "", region);
        assert_eq!(
            history_region(&distribution, "eu-west-1"),
            Some("us-east-1")
        );
    }
    let bucket = resource(Bucket, "logs", "logs", "", "us-east-2");
    assert_eq!(history_region(&bucket, "eu-west-1"), Some("us-east-2"));
    // A bucket in a Region not read may be anywhere: no history to open.
    let unread = resource(Bucket, "logs", "logs", "", "");
    assert_eq!(history_region(&unread, "eu-west-1"), None);
    let function = resource(Function, "web", "web", "", "");
    assert_eq!(history_region(&function, "eu-west-1"), Some("eu-west-1"));
}
