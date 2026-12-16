//! Related resources of a Security Hub finding: the resources it names that
//! are ARNs.
use super::*;

const FINDING: &str = "arn:aws:securityhub:us-east-1:123456789012:subscription/aws-foundational-security-best-practices/v/1.0.0/EC2.1/finding/f1";

async fn discover_with(resources: &'static str) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let route = format!("{} {}", request.method(), request.uri());
        log.lock().unwrap().push(route.clone());
        let (status, answer) = if route.ends_with("/findings") {
            (
                200,
                format!(
                    r#"{{"Findings":[{{"SchemaVersion":"2018-10-08","Id":"{FINDING}","ProductArn":"arn:aws:securityhub:us-east-1::product/aws/securityhub","GeneratorId":"g","AwsAccountId":"123456789012","CreatedAt":"2023-11-14T22:13:20.000Z","UpdatedAt":"2023-11-14T22:13:20.000Z","Title":"t","Description":"d","Resources":{resources}}}]}}"#
                ),
            )
        } else {
            (
                400,
                r#"{"__type":"InvalidInputException","message":"not authorized"}"#.into(),
            )
        };
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(FINDING).unwrap();
    assert_eq!(source.kind, ResourceKind::SecurityHubFinding);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

#[test]
fn findings_have_related_resources() {
    assert!(supported(ResourceKind::SecurityHubFinding));
}

#[tokio::test]
async fn a_finding_names_each_resource_that_is_an_arn_and_only_reads() {
    let (resources, warnings, seen) = discover_with(
        r#"[{"Type":"AwsEc2Instance","Id":"arn:aws:ec2:us-east-1:123456789012:instance/i-0abc"},{"Type":"AwsS3Bucket","Id":"arn:aws:s3:::logs"},{"Type":"Other","Id":"plain"}]"#,
    )
    .await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Instance, "i-0abc"),
            (ResourceKind::Bucket, "logs")
        ]
    );
    assert!(
        seen.iter()
            .all(|c| c.starts_with("POST") && c.ends_with("/findings")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn resources_that_are_not_arns_name_nothing() {
    let (resources, warnings, _) = discover_with(r#"[{"Type":"Other","Id":"plain"}]"#).await;
    assert!(resources.is_empty() && warnings.is_empty(), "{resources:?}");
}
