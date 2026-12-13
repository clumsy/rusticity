//! Related resources of an Auto Scaling group: its subnets, target groups,
//! instances and service-linked role.
use super::*;

const GROUP: &str = "arn:aws:autoscaling:us-east-1:123456789012:autoScalingGroup:1234-abcd:autoScalingGroupName/web";
const TG: &str =
    "arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/web-tg/73e2d6bc24d8a067";
const ROLE: &str = "arn:aws:iam::123456789012:role/aws-service-role/autoscaling.amazonaws.com/AWSServiceRoleForAutoScaling";
const NS: &str = r#"xmlns="http://autoscaling.amazonaws.com/doc/2011-01-01/""#;

fn answer(action: &str, groups: &str) -> (u16, String) {
    match action {
        "DescribeAutoScalingGroups" => (
            200,
            format!(
                r#"<DescribeAutoScalingGroupsResponse {NS}><DescribeAutoScalingGroupsResult><AutoScalingGroups>{groups}</AutoScalingGroups></DescribeAutoScalingGroupsResult><ResponseMetadata><RequestId>1</RequestId></ResponseMetadata></DescribeAutoScalingGroupsResponse>"#
            ),
        ),
        _ => (
            400,
            format!(
                r#"<ErrorResponse {NS}><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>not authorized: autoscaling:{action}</Message></Error><RequestId>1</RequestId></ErrorResponse>"#
            ),
        ),
    }
}

/// Discover what the group uses, DescribeAutoScalingGroups returning
/// `groups`; every call body, in order.
async fn discover_with(groups: String) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let config = test_config(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap())
            .unwrap()
            .to_string();
        let action = body
            .split('&')
            .find_map(|pair| pair.strip_prefix("Action="))
            .unwrap_or_default()
            .to_string();
        seen.lock().unwrap().push(body);
        let (status, answer) = answer(&action, &groups);
        http::Response::builder()
            .status(status)
            .header("content-type", "text/xml")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(GROUP).unwrap();
    assert_eq!(source.kind, ResourceKind::AutoScalingGroup);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let calls = calls.lock().unwrap().clone();
    (resources, warnings, calls)
}

#[test]
fn auto_scaling_groups_have_related_resources() {
    assert!(supported(ResourceKind::AutoScalingGroup));
}

#[tokio::test]
async fn a_group_names_its_subnets_target_groups_instances_and_role() {
    let group = format!(
        "<member><AutoScalingGroupName>web</AutoScalingGroupName><AutoScalingGroupARN>{GROUP}</AutoScalingGroupARN>\
         <VPCZoneIdentifier>subnet-0a, subnet-0b</VPCZoneIdentifier>\
         <TargetGroupARNs><member>{TG}</member></TargetGroupARNs>\
         <Instances><member><InstanceId>i-0web</InstanceId><LifecycleState>InService</LifecycleState></member></Instances>\
         <ServiceLinkedRoleARN>{ROLE}</ServiceLinkedRoleARN></member>"
    );
    let (resources, warnings, calls) = discover_with(group).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Subnet, "subnet-0a"),
            (ResourceKind::Subnet, "subnet-0b"),
            (ResourceKind::TargetGroup, "web-tg"),
            (ResourceKind::Instance, "i-0web"),
            (ResourceKind::Role, "AWSServiceRoleForAutoScaling"),
        ]
    );
    assert_eq!(calls.len(), 1, "one DescribeAutoScalingGroups: {calls:?}");
    assert!(
        calls[0].contains("AutoScalingGroupNames.member.1=web"),
        "by name: {calls:?}"
    );
}

#[tokio::test]
async fn a_group_that_is_gone_warns() {
    let (resources, warnings, _) = discover_with(String::new()).await;
    assert!(resources.is_empty());
    assert!(
        warnings.iter().any(|w| w.contains("not found")),
        "{warnings:?}"
    );
}
