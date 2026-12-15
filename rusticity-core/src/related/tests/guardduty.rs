//! Related resources of a GuardDuty finding: the resource it names.
use super::*;

const FINDING: &str = "arn:aws:guardduty:us-east-1:123456789012:detector/d1/finding/f1";

async fn discover_with(resource: &'static str) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let route = format!("{} {}", request.method(), request.uri());
        log.lock().unwrap().push(route.clone());
        let (status, answer) = if route.ends_with("/detector/d1/findings/get") {
            (
                200,
                format!(
                    r#"{{"findings":[{{"id":"f1","arn":"{FINDING}","accountId":"123456789012","region":"us-east-1","partition":"aws","resource":{resource}}}]}}"#
                ),
            )
        } else {
            (
                400,
                r#"{"__type":"BadRequestException","message":"not authorized"}"#.into(),
            )
        };
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(FINDING).unwrap();
    assert_eq!(source.kind, ResourceKind::GuardDutyFinding);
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
    assert!(supported(ResourceKind::GuardDutyFinding));
}

#[tokio::test]
async fn a_finding_names_the_resource_it_is_about_and_only_reads() {
    let cases = [
        (
            r#"{"resourceType":"Instance","instanceDetails":{"instanceId":"i-0abc"}}"#,
            (ResourceKind::Instance, "i-0abc"),
        ),
        (
            r#"{"resourceType":"AccessKey","accessKeyDetails":{"accessKeyId":"AKIAX","userName":"alex","userType":"IAMUser"}}"#,
            (ResourceKind::User, "alex"),
        ),
        (
            r#"{"resourceType":"AccessKey","accessKeyDetails":{"accessKeyId":"ASIAX","userName":"deploy","userType":"AssumedRole"}}"#,
            (ResourceKind::Role, "deploy"),
        ),
        (
            r#"{"resourceType":"S3Bucket","s3BucketDetails":[{"name":"logs","arn":"arn:aws:s3:::logs"}]}"#,
            (ResourceKind::Bucket, "logs"),
        ),
        (
            r#"{"resourceType":"Lambda","lambdaDetails":{"functionName":"hook","functionArn":"arn:aws:lambda:us-east-1:123456789012:function:hook"}}"#,
            (ResourceKind::Function, "hook"),
        ),
    ];
    for (resource, expected) in cases {
        let (resources, warnings, seen) = discover_with(resource).await;
        assert!(warnings.is_empty(), "{warnings:?}");
        let found: Vec<(ResourceKind, &str)> = resources
            .iter()
            .map(|r| (r.kind, r.name.as_str()))
            .collect();
        assert_eq!(found, [expected], "{resource}");
        assert!(
            seen.iter()
                .all(|c| c.starts_with("POST") && c.contains("/findings/get")),
            "read-only: {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_resource_with_no_arn_and_a_denied_read_name_nothing() {
    let (resources, warnings, _) = discover_with(r#"{"resourceType":"Container"}"#).await;
    assert!(resources.is_empty() && warnings.is_empty(), "{resources:?}");
}
