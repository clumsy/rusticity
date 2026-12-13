use crate::autoscaling::{AutoScalingGroup, GroupInstance};
use crate::config::AwsConfig;
use crate::AutoScalingClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const NS: &str = r#"xmlns="http://autoscaling.amazonaws.com/doc/2011-01-01/""#;
const ARN: &str =
    "arn:aws:autoscaling:us-east-2:123456789012:autoScalingGroup:1a2b:autoScalingGroupName/web";
const TG: &str =
    "arn:aws:elasticloadbalancing:us-east-2:123456789012:targetgroup/web-tg/73e2d6bc24d8a067";

/// `web`: a launch template, two instances in two subnets, behind a target
/// group, with tags.
fn web() -> String {
    format!(
        "<member><AutoScalingGroupName>web</AutoScalingGroupName><AutoScalingGroupARN>{ARN}</AutoScalingGroupARN>\
<LaunchTemplate><LaunchTemplateId>lt-0abc</LaunchTemplateId><LaunchTemplateName>web-lt</LaunchTemplateName><Version>$Default</Version></LaunchTemplate>\
<MinSize>1</MinSize><MaxSize>4</MaxSize><DesiredCapacity>2</DesiredCapacity><DefaultCooldown>300</DefaultCooldown>\
<AvailabilityZones><member>us-east-2a</member><member>us-east-2b</member></AvailabilityZones>\
<TargetGroupARNs><member>{TG}</member></TargetGroupARNs>\
<HealthCheckType>ELB</HealthCheckType><HealthCheckGracePeriod>300</HealthCheckGracePeriod>\
<Instances><member><InstanceId>i-0a</InstanceId><InstanceType>t3.micro</InstanceType><AvailabilityZone>us-east-2a</AvailabilityZone>\
<LifecycleState>InService</LifecycleState><HealthStatus>Healthy</HealthStatus>\
<LaunchTemplate><LaunchTemplateId>lt-0abc</LaunchTemplateId><LaunchTemplateName>web-lt</LaunchTemplateName><Version>3</Version></LaunchTemplate>\
<ProtectedFromScaleIn>false</ProtectedFromScaleIn></member>\
<member><InstanceId>i-0b</InstanceId><InstanceType>t3.micro</InstanceType><AvailabilityZone>us-east-2b</AvailabilityZone>\
<LifecycleState>Pending</LifecycleState><HealthStatus>Healthy</HealthStatus><ProtectedFromScaleIn>true</ProtectedFromScaleIn></member></Instances>\
<CreatedTime>2023-11-14T22:13:20.000Z</CreatedTime>\
<VPCZoneIdentifier>subnet-0a,subnet-0b</VPCZoneIdentifier>\
<Tags><member><ResourceId>web</ResourceId><ResourceType>auto-scaling-group</ResourceType><Key>team</Key><Value>web</Value><PropagateAtLaunch>true</PropagateAtLaunch></member>\
<member><ResourceId>web</ResourceId><ResourceType>auto-scaling-group</ResourceType><Key>app</Key><Value>site</Value><PropagateAtLaunch>false</PropagateAtLaunch></member></Tags>\
<TerminationPolicies><member>Default</member></TerminationPolicies>\
<CapacityRebalance>false</CapacityRebalance>\
<ServiceLinkedRoleARN>arn:aws:iam::123456789012:role/aws-service-role/autoscaling.amazonaws.com/AWSServiceRoleForAutoScaling</ServiceLinkedRoleARN>\
</member>"
    )
}

/// `batch`: a launch configuration, being deleted, with no instances.
const BATCH: &str = "<member><AutoScalingGroupName>batch</AutoScalingGroupName>\
<LaunchConfigurationName>batch-lc</LaunchConfigurationName><MinSize>0</MinSize><MaxSize>0</MaxSize>\
<DesiredCapacity>0</DesiredCapacity><Status>Delete in progress</Status><HealthCheckType>EC2</HealthCheckType></member>";

/// `mixed`: a mixed instances policy.
const MIXED: &str = "<member><AutoScalingGroupName>mixed</AutoScalingGroupName>\
<MixedInstancesPolicy><LaunchTemplate><LaunchTemplateSpecification><LaunchTemplateName>spot-lt</LaunchTemplateName>\
<Version>$Latest</Version></LaunchTemplateSpecification></LaunchTemplate></MixedInstancesPolicy></member>";

fn groups(members: &str, next: Option<&str>) -> String {
    let next = next.map_or(String::new(), |t| format!("<NextToken>{t}</NextToken>"));
    format!(
        "<DescribeAutoScalingGroupsResponse {NS}><DescribeAutoScalingGroupsResult>\
<AutoScalingGroups>{members}</AutoScalingGroups>{next}</DescribeAutoScalingGroupsResult>\
<ResponseMetadata><RequestId>1</RequestId></ResponseMetadata></DescribeAutoScalingGroupsResponse>"
    )
}

fn denied() -> String {
    format!(
        "<ErrorResponse {NS}><Error><Type>Sender</Type><Code>AccessDenied</Code>\
<Message>User is not authorized to perform: autoscaling:DescribeAutoScalingGroups</Message></Error>\
<RequestId>1</RequestId></ErrorResponse>"
    )
}

type Respond = fn(&str) -> (u16, String);

/// A client in us-east-2 that answers each request with `respond(body)`;
/// it records each request body.
fn client(respond: Respond) -> (AutoScalingClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock().unwrap().push(body.clone());
        let (status, answer) = respond(&body);
        http::Response::builder()
            .status(status)
            .header("content-type", "text/xml")
            .body(answer)
            .unwrap()
    });
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-2"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    let config = AwsConfig::from_sdk_config(sdk_config, "us-east-2", "123456789012");
    (AutoScalingClient::new(config), seen)
}

fn pages(body: &str) -> (u16, String) {
    if body.contains("NextToken=t2") {
        (200, groups(&format!("{BATCH}{MIXED}"), None))
    } else {
        (200, groups(&web(), Some("t2")))
    }
}

fn expected_web() -> AutoScalingGroup {
    AutoScalingGroup {
        name: "web".into(),
        arn: ARN.into(),
        launch: "web-lt | Version $Default".into(),
        instances: vec![
            GroupInstance {
                id: "i-0a".into(),
                instance_type: "t3.micro".into(),
                zone: "us-east-2a".into(),
                lifecycle: "InService".into(),
                health: "Healthy".into(),
                launch: "web-lt | Version 3".into(),
                protected: Some(false),
            },
            GroupInstance {
                id: "i-0b".into(),
                instance_type: "t3.micro".into(),
                zone: "us-east-2b".into(),
                lifecycle: "Pending".into(),
                health: "Healthy".into(),
                launch: String::new(),
                protected: Some(true),
            },
        ],
        desired: Some(2),
        min: Some(1),
        max: Some(4),
        zones: vec!["us-east-2a".into(), "us-east-2b".into()],
        status: String::new(),
        health_check_type: "ELB".into(),
        health_check_grace: Some(300),
        default_cooldown: Some(300),
        created: "2023-11-14 22:13:20 (UTC)".into(),
        subnets: vec!["subnet-0a".into(), "subnet-0b".into()],
        target_groups: vec![TG.into()],
        load_balancers: vec![],
        termination_policies: vec!["Default".into()],
        capacity_rebalance: Some(false),
        max_instance_lifetime: None,
        service_linked_role: "arn:aws:iam::123456789012:role/aws-service-role/autoscaling.amazonaws.com/AWSServiceRoleForAutoScaling".into(),
        tags: vec![("app".into(), "site".into()), ("team".into(), "web".into())],
    }
}

#[tokio::test]
async fn every_page_of_groups_reads_by_name() {
    let (autoscaling, seen) = client(pages);
    let groups = autoscaling.list_groups().await.unwrap();
    let names: Vec<_> = groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["batch", "mixed", "web"], "by name");
    assert_eq!(groups[2], expected_web());
    let batch = &groups[0];
    assert_eq!(batch.launch, "batch-lc", "a launch configuration");
    assert_eq!(batch.status, "Delete in progress");
    assert_eq!(
        (batch.desired, batch.min, batch.max),
        (Some(0), Some(0), Some(0))
    );
    assert!(batch.instances.is_empty() && batch.subnets.is_empty());
    assert_eq!(
        groups[1].launch, "spot-lt | Version $Latest",
        "a mixed policy"
    );

    // Only DescribeAutoScalingGroups, 100 a call, the second from the token.
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
    for body in &seen {
        assert!(body.contains("Action=DescribeAutoScalingGroups"), "{body}");
        assert!(body.contains("MaxRecords=100"), "{body}");
    }
    assert!(seen[1].contains("NextToken=t2"), "{seen:?}");
}

#[tokio::test]
async fn a_group_page_reads_that_group_by_name() {
    let (autoscaling, seen) = client(|_| (200, groups(&web(), None)));
    let group = autoscaling.group("web").await.unwrap();
    assert_eq!(group, expected_web());
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].contains("AutoScalingGroupNames.member.1=web"),
        "{seen:?}"
    );
    let (autoscaling, _) = client(|_| (200, groups("", None)));
    let error = autoscaling.group("gone").await.unwrap_err().to_string();
    assert_eq!(
        error,
        "Auto Scaling group not found or not accessible: gone"
    );
}

#[tokio::test]
async fn a_denied_read_fails_and_names_the_call() {
    let (autoscaling, _) = client(|_| (403, denied()));
    let error = autoscaling.list_groups().await.unwrap_err().to_string();
    assert!(
        error.starts_with("Auto Scaling DescribeAutoScalingGroups:")
            && error.contains("not authorized"),
        "{error}"
    );
}
