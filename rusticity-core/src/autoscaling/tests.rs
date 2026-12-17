use crate::autoscaling::{
    Activity, AutoScalingGroup, GroupInstance, GroupTag, InstanceRefresh, LifecycleHook,
};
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
<AvailabilityZoneId>use2-az2</AvailabilityZoneId><WeightedCapacity>2</WeightedCapacity>\
<LifecycleState>Pending</LifecycleState><HealthStatus>Healthy</HealthStatus><ProtectedFromScaleIn>true</ProtectedFromScaleIn></member></Instances>\
<CreatedTime>2023-11-14T22:13:20.000Z</CreatedTime>\
<VPCZoneIdentifier>subnet-0a,subnet-0b</VPCZoneIdentifier>\
<Tags><member><ResourceId>web</ResourceId><ResourceType>auto-scaling-group</ResourceType><Key>team</Key><Value>web</Value><PropagateAtLaunch>true</PropagateAtLaunch></member>\
<member><ResourceId>web</ResourceId><ResourceType>auto-scaling-group</ResourceType><Key>app</Key><Value>site</Value><PropagateAtLaunch>false</PropagateAtLaunch></member></Tags>\
<TerminationPolicies><member>Default</member></TerminationPolicies>\
<CapacityRebalance>false</CapacityRebalance>\
<DesiredCapacityType>units</DesiredCapacityType><PredictedCapacity>3</PredictedCapacity>\
<AvailabilityZoneIds><member>use2-az1</member><member>use2-az2</member></AvailabilityZoneIds>\
<AvailabilityZoneDistribution><CapacityDistributionStrategy>balanced-best-effort</CapacityDistributionStrategy></AvailabilityZoneDistribution>\
<AvailabilityZoneImpairmentPolicy><ZonalShiftEnabled>true</ZonalShiftEnabled><ImpairedZoneHealthCheckBehavior>ReplaceUnhealthy</ImpairedZoneHealthCheckBehavior></AvailabilityZoneImpairmentPolicy>\
<TrafficSources><member><Identifier>{TG}</Identifier><Type>elbv2/targetgroup</Type></member></TrafficSources>\
<DefaultInstanceWarmup>120</DefaultInstanceWarmup>\
<InstanceMaintenancePolicy><MinHealthyPercentage>90</MinHealthyPercentage><MaxHealthyPercentage>110</MaxHealthyPercentage></InstanceMaintenancePolicy>\
<InstanceLifecyclePolicy><RetentionTriggers><TerminateHookAbandon>retain</TerminateHookAbandon></RetentionTriggers></InstanceLifecyclePolicy>\
<CapacityReservationSpecification><CapacityReservationPreference>capacity-reservations-first</CapacityReservationPreference></CapacityReservationSpecification>\
<NewInstancesProtectedFromScaleIn>true</NewInstancesProtectedFromScaleIn>\
<SuspendedProcesses><member><ProcessName>AZRebalance</ProcessName><SuspensionReason>by user</SuspensionReason></member></SuspendedProcesses>\
<EnabledMetrics><member><Metric>GroupDesiredCapacity</Metric><Granularity>1Minute</Granularity></member></EnabledMetrics>\
<PlacementGroup>pg-1</PlacementGroup><DeletionProtection>prevent-force-deletion</DeletionProtection>\
<WarmPoolConfiguration><MinSize>1</MinSize></WarmPoolConfiguration><WarmPoolSize>2</WarmPoolSize><Operator><Principal>ops.amazonaws.com</Principal></Operator>\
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
<Version>$Latest</Version></LaunchTemplateSpecification>\
<Overrides><member><InstanceType>c5.large</InstanceType></member><member><InstanceType>m5.large</InstanceType></member></Overrides></LaunchTemplate>\
<InstancesDistribution><OnDemandAllocationStrategy>prioritized</OnDemandAllocationStrategy><OnDemandBaseCapacity>1</OnDemandBaseCapacity>\
<OnDemandPercentageAboveBaseCapacity>25</OnDemandPercentageAboveBaseCapacity><SpotAllocationStrategy>price-capacity-optimized</SpotAllocationStrategy></InstancesDistribution>\
</MixedInstancesPolicy></member>";

fn groups(members: &str, next: Option<&str>) -> String {
    let next = next.map_or(String::new(), |t| format!("<NextToken>{t}</NextToken>"));
    format!(
        "<DescribeAutoScalingGroupsResponse {NS}><DescribeAutoScalingGroupsResult>\
<AutoScalingGroups>{members}</AutoScalingGroups>{next}</DescribeAutoScalingGroupsResult>\
<ResponseMetadata><RequestId>1</RequestId></ResponseMetadata></DescribeAutoScalingGroupsResponse>"
    )
}

fn hooks() -> String {
    format!(
        "<DescribeLifecycleHooksResponse {NS}><DescribeLifecycleHooksResult><LifecycleHooks>\
<member><LifecycleHookName>drain</LifecycleHookName><AutoScalingGroupName>web</AutoScalingGroupName>\
<LifecycleTransition>autoscaling:EC2_INSTANCE_TERMINATING</LifecycleTransition>\
<HeartbeatTimeout>600</HeartbeatTimeout><DefaultResult>CONTINUE</DefaultResult></member>\
</LifecycleHooks></DescribeLifecycleHooksResult>\
<ResponseMetadata><RequestId>1</RequestId></ResponseMetadata></DescribeLifecycleHooksResponse>"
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
                zone_id: String::new(),
                weighted_capacity: String::new(),
            },
            GroupInstance {
                id: "i-0b".into(),
                instance_type: "t3.micro".into(),
                zone: "us-east-2b".into(),
                lifecycle: "Pending".into(),
                health: "Healthy".into(),
                launch: String::new(),
                protected: Some(true),
                zone_id: "use2-az2".into(),
                weighted_capacity: "2".into(),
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
        tags: vec![
            GroupTag {
                key: "app".into(),
                value: "site".into(),
                propagate: Some(false),
            },
            GroupTag {
                key: "team".into(),
                value: "web".into(),
                propagate: Some(true),
            },
        ],
        desired_capacity_type: "units".into(),
        predicted: Some(3),
        zone_ids: vec!["use2-az1".into(), "use2-az2".into()],
        zone_distribution: "balanced-best-effort".into(),
        zonal_shift: Some(true),
        impaired_zone_health_check: "ReplaceUnhealthy".into(),
        traffic_sources: vec![TG.into()],
        default_warmup: Some(120),
        min_healthy: Some(90),
        max_healthy: Some(110),
        lifecycle_policy: "retain".into(),
        capacity_reservation: "capacity-reservations-first".into(),
        scale_in_protected: Some(true),
        suspended: vec!["AZRebalance".into()],
        metrics: vec!["GroupDesiredCapacity".into()],
        placement_group: "pg-1".into(),
        deletion_protection: "prevent-force-deletion".into(),
        warm_pool_size: Some(2),
        has_warm_pool: true,
        operator: "ops.amazonaws.com".into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn every_page_of_groups_reads_by_name() {
    let (autoscaling, seen) = client(pages);
    let groups = autoscaling.list_groups().await.unwrap();
    let names: Vec<_> = groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["batch", "mixed", "web"], "by name");
    assert_eq!(groups[2], expected_web(), "a list row reads no hooks");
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
    let mixed = &groups[1];
    assert_eq!(mixed.override_types, ["c5.large", "m5.large"]);
    assert_eq!(
        (mixed.on_demand_base, mixed.on_demand_percentage),
        (Some(1), Some(25))
    );
    assert_eq!(mixed.on_demand_strategy, "prioritized");
    assert_eq!(mixed.spot_strategy, "price-capacity-optimized");

    // Only DescribeAutoScalingGroups, 100 a call, the second from the token.
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
    for body in &seen {
        assert!(body.contains("Action=DescribeAutoScalingGroups"), "{body}");
        assert!(body.contains("MaxRecords=100"), "{body}");
    }
    assert!(seen[1].contains("NextToken=t2"), "{seen:?}");
}

fn page_answer(body: &str) -> (u16, String) {
    let ns = NS;
    let rid = "<ResponseMetadata><RequestId>1</RequestId></ResponseMetadata>";
    if body.contains("Action=DescribeLifecycleHooks") {
        (200, hooks())
    } else if body.contains("Action=DescribeScalingActivities") {
        (200, format!("<DescribeScalingActivitiesResponse {ns}><DescribeScalingActivitiesResult><Activities>\
<member><ActivityId>a1</ActivityId><Description>Launching a new EC2 instance: i-0c</Description><Cause>At 2026-01-01 an instance was started</Cause>\
<StartTime>2026-01-01T00:00:00Z</StartTime><EndTime>2026-01-01T00:01:00Z</EndTime><StatusCode>Successful</StatusCode></member>\
</Activities></DescribeScalingActivitiesResult>{rid}</DescribeScalingActivitiesResponse>"))
    } else if body.contains("Action=DescribeInstanceRefreshes") {
        (200, format!("<DescribeInstanceRefreshesResponse {ns}><DescribeInstanceRefreshesResult><InstanceRefreshes>\
<member><InstanceRefreshId>ir-1</InstanceRefreshId><Status>InProgress</Status><StartTime>2026-01-01T00:00:00Z</StartTime>\
<PercentageComplete>50</PercentageComplete><InstancesToUpdate>2</InstancesToUpdate></member>\
</InstanceRefreshes></DescribeInstanceRefreshesResult>{rid}</DescribeInstanceRefreshesResponse>"))
    } else if body.contains("Action=DescribeWarmPool") {
        (200, format!("<DescribeWarmPoolResponse {ns}><DescribeWarmPoolResult><Instances>\
<member><InstanceId>i-0w</InstanceId><InstanceType>t3.micro</InstanceType><LifecycleState>Warmed:Stopped</LifecycleState><HealthStatus>Healthy</HealthStatus></member>\
</Instances></DescribeWarmPoolResult>{rid}</DescribeWarmPoolResponse>"))
    } else {
        (200, groups(&web(), None))
    }
}

/// The page of the group `name`, then the own read of each of its tabs.
async fn with_tabs(autoscaling: &AutoScalingClient, name: &str) -> AutoScalingGroup {
    let mut group = autoscaling.group(name).await.unwrap();
    group.hooks = Some(autoscaling.hooks(name).await);
    group.activities = Some(autoscaling.activities(name).await);
    group.refreshes = Some(autoscaling.refreshes(name).await);
    group.warm_pool = Some(autoscaling.warm_pool(name, group.has_warm_pool).await);
    group
}

#[tokio::test]
async fn a_group_page_reads_that_group_by_name_and_each_tab_on_its_own() {
    let (autoscaling, seen) = client(page_answer);
    let group = autoscaling.group("web").await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1, "the group alone");
    assert_eq!(group, expected_web(), "no tab is read");
    let group = with_tabs(&autoscaling, "web").await;
    let hook = LifecycleHook {
        name: "drain".into(),
        transition: "autoscaling:EC2_INSTANCE_TERMINATING".into(),
        heartbeat_timeout: Some(600),
        default_result: "CONTINUE".into(),
    };
    let activity = Activity {
        status: "Successful".into(),
        description: "Launching a new EC2 instance: i-0c".into(),
        cause: "At 2026-01-01 an instance was started".into(),
        start: "2026-01-01 00:00:00 (UTC)".into(),
        end: "2026-01-01 00:01:00 (UTC)".into(),
    };
    let refresh = InstanceRefresh {
        id: "ir-1".into(),
        status: "InProgress".into(),
        start: "2026-01-01 00:00:00 (UTC)".into(),
        percentage_complete: Some(50),
        instances_to_update: Some(2),
        ..Default::default()
    };
    let warmed = GroupInstance {
        id: "i-0w".into(),
        instance_type: "t3.micro".into(),
        lifecycle: "Warmed:Stopped".into(),
        health: "Healthy".into(),
        ..Default::default()
    };
    let expected = AutoScalingGroup {
        hooks: Some(Ok(vec![hook])),
        activities: Some(Ok(vec![activity])),
        refreshes: Some(Ok(vec![refresh])),
        warm_pool: Some(Ok(vec![warmed])),
        ..expected_web()
    };
    assert_eq!(group, expected);
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 6, "{seen:?}");
    assert!(
        seen[0].contains("AutoScalingGroupNames.member.1=web"),
        "{seen:?}"
    );
    for action in [
        "DescribeLifecycleHooks",
        "DescribeScalingActivities",
        "DescribeInstanceRefreshes",
        "DescribeWarmPool",
    ] {
        let one = seen.iter().any(|b| {
            b.contains(&format!("Action={action}")) && b.contains("AutoScalingGroupName=web")
        });
        assert!(one, "{action}: {seen:?}");
    }
    // A denied section leaves the page and fills only its own section.
    let (autoscaling, _) = client(|body| {
        if body.contains("Action=DescribeLifecycleHooks")
            || body.contains("Action=DescribeInstanceRefreshes")
        {
            (403, denied())
        } else {
            page_answer(body)
        }
    });
    let group = with_tabs(&autoscaling, "web").await;
    let error = group.hooks.unwrap().unwrap_err();
    assert!(
        error.starts_with("Auto Scaling DescribeLifecycleHooks:"),
        "{error}"
    );
    assert!(group.refreshes.unwrap().is_err());
    assert_eq!(group.activities.unwrap().unwrap().len(), 1);
    // No warm pool configured: nothing is read for it.
    let (autoscaling, seen) =
        client(
            |body| match body.contains("Action=DescribeAutoScalingGroups") {
                true => (200, groups(BATCH, None)),
                false => page_answer(body),
            },
        );
    let group = with_tabs(&autoscaling, "batch").await;
    assert_eq!(group.warm_pool, Some(Ok(vec![])));
    let seen = seen.lock().unwrap().clone();
    assert!(
        !seen.iter().any(|b| b.contains("DescribeWarmPool")),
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
