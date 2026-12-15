//! Related resources of a Systems Manager managed node: an EC2 node's
//! instance and instance profile, and the IAM role a node reports. Nothing
//! is sent to the node.
use super::*;

const LAB: &str = "arn:aws:ssm:us-east-1:123456789012:managed-instance/mi-0123";
const WEB: &str = "arn:aws:ec2:us-east-1:123456789012:instance/i-0abc";
const PROFILE: &str = "arn:aws:iam::123456789012:instance-profile/web";

type Respond = fn(&str, &str) -> (u16, String);

async fn discover_with(
    source: Resource,
    respond: Respond,
) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("AmazonSSM."))
            .map(str::to_string);
        let (operation, kind) = match target {
            Some(target) => (target, "application/x-amz-json-1.1"),
            None => (
                body.split('&')
                    .find_map(|p| p.strip_prefix("Action="))
                    .unwrap_or_default()
                    .to_string(),
                "text/xml",
            ),
        };
        log.lock().unwrap().push(format!("{operation} {body}"));
        let (status, answer) = respond(&operation, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", kind)
            .body(answer.into_bytes())
            .unwrap()
    });
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "DescribeInstanceInformation" if body.contains("mi-0123") => (
            200,
            r#"{"InstanceInformationList":[{"InstanceId":"mi-0123","IamRole":"SSMServiceRole"}]}"#
                .into(),
        ),
        "DescribeInstanceInformation" => (
            200,
            r#"{"InstanceInformationList":[{"InstanceId":"i-0abc"}]}"#.into(),
        ),
        "DescribeInstances" => (
            200,
            format!(
                r#"<DescribeInstancesResponse xmlns="http://ec2.amazonaws.com/doc/2016-11-15/">
<requestId>r</requestId><reservationSet><item><reservationId>r-1</reservationId>
<instancesSet><item><instanceId>i-0abc</instanceId>
<iamInstanceProfile><arn>{PROFILE}</arn><id>AIPA</id></iamInstanceProfile>
</item></instancesSet></item></reservationSet></DescribeInstancesResponse>"#
            ),
        ),
        _ => (
            400,
            r#"{"__type":"AccessDeniedException","message":"not authorized"}"#.into(),
        ),
    }
}

#[test]
fn managed_nodes_have_related_resources() {
    assert!(supported(ResourceKind::ManagedNode));
}

#[tokio::test]
async fn a_managed_instance_names_its_role() {
    let source = Resource::from_arn(LAB).unwrap();
    let (resources, warnings, seen) = discover_with(source, answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(found, [(ResourceKind::Role, "SSMServiceRole")]);
    assert_eq!(seen.len(), 1, "one read: {seen:?}");
}

#[tokio::test]
async fn an_ec2_node_names_its_instance_and_instance_profile() {
    let source = Resource {
        kind: ResourceKind::ManagedNode,
        id: "i-0abc".into(),
        name: "i-0abc".into(),
        arn: WEB.into(),
        region: "us-east-1".into(),
    };
    let (resources, warnings, seen) = discover_with(source, answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let arns: Vec<&str> = resources.iter().map(|r| r.arn.as_str()).collect();
    assert_eq!(arns, [WEB, PROFILE]);
    assert_eq!(resources[0].kind, ResourceKind::Instance);
    assert!(
        seen.iter()
            .all(|c| c.starts_with("Describe") && !c.contains("SendCommand")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn a_denied_read_fails_the_search() {
    let source = Resource::from_arn(LAB).unwrap();
    let (resources, warnings, _) = discover_with(source, |_, _| {
        (
            400,
            r#"{"__type":"AccessDeniedException","message":"not authorized"}"#.into(),
        )
    })
    .await;
    assert!(resources.is_empty(), "{resources:?}");
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("DescribeInstanceInformation")),
        "{warnings:?}"
    );
}
