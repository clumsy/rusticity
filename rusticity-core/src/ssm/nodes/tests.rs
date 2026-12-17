use super::{ManagedNode, ManagedNodeDetail, NodeAssociation, NodeCommand, PatchState};
use crate::config::AwsConfig;
use crate::SsmClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

/// Two pages: an EC2 node, then a managed instance and a bare one.
const PAGE_1: &str = r#"{"InstanceInformationList":[{"InstanceId":"i-0abc",
 "PingStatus":"Online","LastPingDateTime":1700000000,"AgentVersion":"3.3.40.0",
 "IsLatestVersion":true,"PlatformType":"Linux","PlatformName":"Amazon Linux",
 "PlatformVersion":"2023","ResourceType":"EC2Instance","IPAddress":"10.0.0.5",
 "ComputerName":"ip-10-0-0-5.ec2.internal","AssociationStatus":"Success",
 "LastAssociationExecutionDate":1700000100,"SourceId":"i-0abc",
 "SourceType":"AWS::EC2::Instance"}],"NextToken":"t2"}"#;
const PAGE_2: &str = r#"{"InstanceInformationList":[{"InstanceId":"mi-0123",
 "PingStatus":"ConnectionLost","AgentVersion":"3.2.0.0","IsLatestVersion":false,
 "PlatformType":"Windows","Name":"lab-server","ResourceType":"ManagedInstance",
 "IamRole":"SSMServiceRole","ActivationId":"act-1","RegistrationDate":1690000000,
 "SourceType":"AWS::SSM::ManagedInstance"}, {"InstanceId":"i-0bare"}]}"#;
const ONE: &str = r#"{"InstanceInformationList":[{"InstanceId":"i-0abc",
 "PingStatus":"Online","PlatformType":"Linux","ResourceType":"EC2Instance"}]}"#;
const NAMES: &str = r#"<DescribeTagsResponse xmlns="http://ec2.amazonaws.com/doc/2016-11-15/">
 <requestId>r</requestId><tagSet><item><resourceId>i-0abc</resourceId>
 <resourceType>instance</resourceType><key>Name</key><value>web-1</value></item></tagSet>
 </DescribeTagsResponse>"#;
const INSTANCE_TAGS: &str = r#"<DescribeTagsResponse xmlns="http://ec2.amazonaws.com/doc/2016-11-15/">
 <requestId>r</requestId><tagSet>
 <item><resourceId>i-0abc</resourceId><resourceType>instance</resourceType><key>team</key><value>web</value></item>
 <item><resourceId>i-0abc</resourceId><resourceType>instance</resourceType><key>Name</key><value>web-1</value></item>
 </tagSet></DescribeTagsResponse>"#;
const ASSOCIATIONS: &str = r#"{"InstanceAssociationStatusInfos":[{"AssociationId":"a-1",
 "AssociationName":"inventory","Name":"AWS-GatherSoftwareInventory","DocumentVersion":"1",
 "InstanceId":"i-0abc","ExecutionDate":1700000200,"Status":"Success",
 "DetailedStatus":"Success","ExecutionSummary":"1 out of 1 plugin processed"}]}"#;
const PATCH: &str = r#"{"InstancePatchStates":[{"InstanceId":"i-0abc","PatchGroup":"web",
 "BaselineId":"pb-1","InstalledCount":40,"InstalledOtherCount":2,"MissingCount":3,
 "FailedCount":0,"NotApplicableCount":100,"OperationStartTime":1700000300,
 "OperationEndTime":1700000400,"Operation":"Scan","RebootOption":"RebootIfNeeded",
 "CriticalNonCompliantCount":1}]}"#;
const COMMANDS: &str = r#"{"CommandInvocations":[
 {"CommandId":"c-old","InstanceId":"i-0abc","DocumentName":"AWS-RunShellScript",
  "RequestedDateTime":1700000000,"Status":"Success","Comment":"uptime"},
 {"CommandId":"c-new","InstanceId":"i-0abc","DocumentName":"AWS-RunPatchBaseline",
  "RequestedDateTime":1700009000,"Status":"Failed"}]}"#;
const MI_TAGS: &str = r#"{"TagList":[{"Key":"site","Value":"lab"}]}"#;
const DENIED: &str = r#"{"__type":"AccessDeniedException","message":"not authorized"}"#;
const EC2_DENIED: &str = r#"<Response><Errors><Error><Code>UnauthorizedOperation</Code>
 <Message>not authorized</Message></Error></Errors><RequestID>r</RequestID></Response>"#;

type Respond = fn(&str, &str) -> (u16, &'static str);

/// A client in us-east-1 that answers each SSM (by `x-amz-target`) and EC2
/// (by `Action=`) request with `respond(operation, body)`, recording each
/// operation and body.
fn client(respond: Respond) -> (SsmClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        let target = request
            .headers()
            .get("x-amz-target")
            .and_then(|v| v.to_str().ok())
            .map(|t| t.rsplit('.').next().unwrap_or_default().to_string());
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
    let client = SsmClient::new(AwsConfig::from_sdk_config(
        sdk_config,
        "us-east-1",
        "123456789012",
    ));
    (client, seen)
}

fn answer(operation: &str, body: &str) -> (u16, &'static str) {
    match operation {
        "DescribeInstanceInformation" if body.contains("InstanceIds") => (200, ONE),
        "DescribeInstanceInformation" if body.contains("t2") => (200, PAGE_2),
        "DescribeInstanceInformation" => (200, PAGE_1),
        "DescribeTags" if body.contains("resource-id") => (200, INSTANCE_TAGS),
        "DescribeTags" => (200, NAMES),
        "DescribeInstanceAssociationsStatus" => (200, ASSOCIATIONS),
        "DescribeInstancePatchStates" => (200, PATCH),
        "ListCommandInvocations" => (200, COMMANDS),
        "ListTagsForResource" => (200, MI_TAGS),
        _ => (400, DENIED),
    }
}

/// The operations seen, in order.
fn operations(seen: &[String]) -> Vec<String> {
    seen.iter()
        .map(|r| r.split(' ').next().unwrap_or_default().to_string())
        .collect()
}

fn web() -> ManagedNode {
    ManagedNode {
        id: "i-0abc".into(),
        name: "web-1".into(),
        arn: "arn:aws:ec2:us-east-1:123456789012:instance/i-0abc".into(),
        ping_status: "Online".into(),
        last_ping: "2023-11-14 22:13:20 (UTC)".into(),
        agent_version: "3.3.40.0".into(),
        latest_agent: Some(true),
        platform_type: "Linux".into(),
        platform_name: "Amazon Linux".into(),
        platform_version: "2023".into(),
        resource_type: "EC2Instance".into(),
        ip_address: "10.0.0.5".into(),
        computer_name: "ip-10-0-0-5.ec2.internal".into(),
        association_status: "Success".into(),
        last_association: "2023-11-14 22:15:00 (UTC)".into(),
        source_type: "AWS::EC2::Instance".into(),
        source_id: "i-0abc".into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn every_page_of_nodes_is_read_and_ec2_nodes_take_their_name_tag() {
    let (client, seen) = client(answer);
    let nodes = client.list_managed_nodes().await.unwrap();
    let ids: Vec<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["i-0abc", "i-0bare", "mi-0123"], "by ID");
    assert_eq!(nodes[0], web());
    let lab = &nodes[2];
    assert_eq!(lab.name, "lab-server", "a managed instance keeps its name");
    assert_eq!(
        lab.arn,
        "arn:aws:ssm:us-east-1:123456789012:managed-instance/mi-0123"
    );
    assert_eq!(lab.ping_status, "ConnectionLost");
    assert_eq!(lab.latest_agent, Some(false));
    assert_eq!(lab.iam_role, "SSMServiceRole");
    assert_eq!(lab.activation_id, "act-1");
    assert_eq!(lab.registration_date, "2023-07-22 04:26:40 (UTC)");
    assert_eq!(nodes[1].name, "", "no Name tag, no name");
    assert_eq!(nodes[1].latest_agent, None);
    let seen = seen.lock().unwrap();
    let mut ops = operations(&seen);
    ops.sort();
    assert_eq!(
        ops,
        [
            "DescribeInstanceInformation",
            "DescribeInstanceInformation",
            "DescribeTags"
        ],
        "one region-wide tag read, none per node"
    );
    assert!(
        seen.iter().any(|r| r.contains("Filter.2.Value.1=Name")),
        "{seen:?}"
    );
}

#[tokio::test]
async fn a_failed_name_read_leaves_the_nodes_as_listed() {
    let (client, _) = client(|operation, body| match operation {
        "DescribeTags" => (403, EC2_DENIED),
        _ => answer(operation, body),
    });
    let nodes = client.list_managed_nodes().await.unwrap();
    assert_eq!(nodes.len(), 3);
    assert_eq!(nodes[0].name, "");
}

#[tokio::test]
async fn a_failed_node_read_fails_the_list() {
    let (client, _) = client(|operation, body| match operation {
        "DescribeInstanceInformation" => (400, DENIED),
        _ => answer(operation, body),
    });
    let error = format!("{:#}", client.list_managed_nodes().await.unwrap_err());
    assert!(
        error.starts_with("SSM DescribeInstanceInformation: "),
        "{error}"
    );
}

/// The page of node `id`, then the own read of each of its tabs.
async fn with_tabs(client: &SsmClient, id: &str) -> ManagedNodeDetail {
    let mut detail = Box::pin(client.managed_node_details(id)).await.unwrap();
    detail.associations = Some(client.associations(id).await);
    detail.patch = Some(client.patch_state(id).await);
    detail.commands = Some(client.commands(id).await);
    detail
}

#[tokio::test]
async fn a_node_page_reads_the_node_and_its_tags_and_each_tab_on_its_own() {
    let (client, seen) = client(answer);
    let detail = Box::pin(client.managed_node_details("i-0abc"))
        .await
        .unwrap();
    assert_eq!(
        (&detail.associations, &detail.patch, &detail.commands),
        (&None, &None, &None)
    );
    let page = seen.lock().unwrap().clone();
    assert!(
        page.iter()
            .all(|r| r.starts_with("DescribeInstanceInformation") || r.starts_with("DescribeTags")),
        "the node and its tags alone: {page:?}"
    );
    let detail = with_tabs(&client, "i-0abc").await;
    assert_eq!(detail.node.id, "i-0abc");
    assert_eq!(detail.node.name, "web-1", "named by its Name tag");
    assert_eq!(
        detail.associations.unwrap().unwrap(),
        [NodeAssociation {
            id: "a-1".into(),
            name: "inventory".into(),
            document: "AWS-GatherSoftwareInventory".into(),
            document_version: "1".into(),
            status: "Success".into(),
            detailed_status: "Success".into(),
            last_execution: "2023-11-14 22:16:40 (UTC)".into(),
            summary: "1 out of 1 plugin processed".into(),
            error_code: String::new(),
        }]
    );
    assert_eq!(
        detail.patch.unwrap().unwrap(),
        Some(PatchState {
            patch_group: "web".into(),
            baseline_id: "pb-1".into(),
            installed: 40,
            installed_other: 2,
            missing: 3,
            not_applicable: 100,
            critical_non_compliant: Some(1),
            operation: "Scan".into(),
            operation_start: "2023-11-14 22:18:20 (UTC)".into(),
            operation_end: "2023-11-14 22:20:00 (UTC)".into(),
            reboot_option: "RebootIfNeeded".into(),
            ..Default::default()
        })
    );
    let commands = detail.commands.unwrap().unwrap();
    assert!(commands.complete);
    let commands = commands.rows;
    assert_eq!(
        commands[0],
        NodeCommand {
            command_id: "c-new".into(),
            document: "AWS-RunPatchBaseline".into(),
            status: "Failed".into(),
            requested: "2023-11-15 00:43:20 (UTC)".into(),
            comment: String::new(),
        },
        "newest first"
    );
    assert_eq!(commands[1].command_id, "c-old");
    assert_eq!(
        detail.tags.unwrap(),
        [
            ("Name".to_string(), "web-1".to_string()),
            ("team".to_string(), "web".to_string())
        ],
        "an EC2 node's tags are its instance's"
    );
    let seen = seen.lock().unwrap();
    let commands = seen
        .iter()
        .find(|r| r.starts_with("ListCommandInvocations"))
        .unwrap();
    assert!(commands.contains(r#""InstanceId":"i-0abc""#), "{commands}");
    assert!(commands.contains(r#""MaxResults":25"#), "{commands}");
    assert!(!seen.iter().any(|r| r.starts_with("ListTagsForResource")));
}

#[tokio::test]
async fn a_managed_instance_reads_its_tags_from_systems_manager() {
    let (client, seen) = client(|operation, body| match operation {
        "DescribeInstanceInformation" => (200, PAGE_2),
        _ => answer(operation, body),
    });
    let detail = Box::pin(client.managed_node_details("mi-0123"))
        .await
        .unwrap();
    assert_eq!(detail.node.name, "lab-server");
    assert_eq!(
        detail.tags.unwrap(),
        [("site".to_string(), "lab".to_string())]
    );
    let seen = seen.lock().unwrap();
    let tags = seen
        .iter()
        .find(|r| r.starts_with("ListTagsForResource"))
        .unwrap();
    assert!(
        tags.contains(r#""ResourceType":"ManagedInstance""#),
        "{tags}"
    );
    assert!(!seen.iter().any(|r| r.starts_with("DescribeTags")));
}

#[tokio::test]
async fn each_tab_read_fails_on_its_own() {
    let (client, _) = client(|operation, body| match operation {
        "DescribeInstanceInformation" => answer(operation, body),
        "DescribeTags" => (403, EC2_DENIED),
        _ => (400, DENIED),
    });
    let detail = with_tabs(&client, "i-0abc").await;
    assert_eq!(detail.node.name, "", "no tags, no name");
    let error = detail.associations.unwrap().unwrap_err();
    assert!(
        error.starts_with("SSM DescribeInstanceAssociationsStatus: "),
        "{error}"
    );
    assert!(detail
        .patch
        .unwrap()
        .unwrap_err()
        .starts_with("SSM DescribeInstancePatchStates: "));
    assert!(detail
        .commands
        .unwrap()
        .unwrap_err()
        .starts_with("SSM ListCommandInvocations: "));
    assert!(detail.tags.unwrap_err().starts_with("EC2 DescribeTags: "));
}

#[tokio::test]
async fn a_node_not_found_fails_the_page() {
    let (client, _) = client(|operation, body| match operation {
        "DescribeInstanceInformation" => (200, r#"{"InstanceInformationList":[]}"#),
        _ => answer(operation, body),
    });
    let error = Box::pin(client.managed_node_details("i-0gone"))
        .await
        .unwrap_err()
        .to_string();
    assert_eq!(error, "Managed node not found or not accessible: i-0gone");
}

#[tokio::test]
async fn a_node_without_a_patch_state_has_none() {
    let (client, _) = client(|operation, body| match operation {
        "DescribeInstancePatchStates" => (200, r#"{"InstancePatchStates":[]}"#),
        _ => answer(operation, body),
    });
    assert_eq!(client.patch_state("i-0abc").await, Ok(None));
}
