//! Related resources of an OpenSearch domain: its key, network, log groups,
//! certificate and user pool.
use super::*;

const DOMAIN: &str = "arn:aws:es:us-east-1:123456789012:domain/logs";
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";

async fn discover_with(respond: fn(&str) -> (u16, String)) -> (Vec<Resource>, Vec<String>) {
    let config = test_config(move |request| {
        let uri = request.uri().to_string();
        let (status, answer) = respond(&uri);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(DOMAIN).unwrap();
    assert_eq!(source.kind, ResourceKind::OpenSearchDomain);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    (resources, warnings)
}

fn domain(uri: &str) -> (u16, String) {
    assert!(uri.contains("/opensearch/domain/logs"), "{uri}");
    (
        200,
        format!(
            r#"{{"DomainStatus":{{"DomainId":"123456789012/logs","DomainName":"logs","ARN":"{DOMAIN}",
"AccessPolicies":"{{\"Statement\":\"secret\"}}",
"EncryptionAtRestOptions":{{"Enabled":true,"KmsKeyId":"{KEY}"}},
"VPCOptions":{{"VPCId":"vpc-0logs","SubnetIds":["subnet-0a","subnet-0b"],"SecurityGroupIds":["sg-0logs"]}},
"DomainEndpointOptions":{{"CustomEndpointEnabled":true,"CustomEndpoint":"search.example.com",
 "CustomEndpointCertificateArn":"arn:aws:acm:us-east-1:123456789012:certificate/c1"}},
"CognitoOptions":{{"Enabled":true,"UserPoolId":"us-east-1_Logs123","IdentityPoolId":"us-east-1:p1","RoleArn":"arn:aws:iam::123456789012:role/cognito"}},
"LogPublishingOptions":{{
 "ES_APPLICATION_LOGS":{{"CloudWatchLogsLogGroupArn":"arn:aws:logs:us-east-1:123456789012:log-group:/aws/opensearch/logs","Enabled":true}},
 "AUDIT_LOGS":{{"CloudWatchLogsLogGroupArn":"arn:aws:logs:us-east-1:123456789012:log-group:/aws/opensearch/logs","Enabled":true}},
 "SEARCH_SLOW_LOGS":{{"CloudWatchLogsLogGroupArn":"arn:aws:logs:us-east-1:123456789012:log-group:/aws/opensearch/off","Enabled":false}}}}}}}}"#
        ),
    )
}

#[test]
fn opensearch_domains_have_related_resources() {
    assert!(supported(ResourceKind::OpenSearchDomain));
}

#[tokio::test]
async fn a_domain_names_its_key_network_logs_certificate_and_pool_once_each() {
    let (resources, warnings) = discover_with(domain).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> =
        resources.iter().map(|r| (r.kind, r.id.as_str())).collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
            (ResourceKind::Vpc, "vpc-0logs"),
            (ResourceKind::Subnet, "subnet-0a"),
            (ResourceKind::Subnet, "subnet-0b"),
            (ResourceKind::SecurityGroup, "sg-0logs"),
            (ResourceKind::LogGroup, "/aws/opensearch/logs"),
            (ResourceKind::UserPool, "us-east-1_Logs123"),
            (ResourceKind::Certificate, "c1"),
        ],
        "one log group once; a disabled log is none"
    );
    assert!(
        !format!("{resources:?}").contains("secret"),
        "never the policy"
    );
}

#[tokio::test]
async fn a_public_domain_names_no_network_and_a_gone_one_warns() {
    let (resources, warnings) = discover_with(|_| {
        (
            200,
            format!(
                r#"{{"DomainStatus":{{"DomainId":"1/logs","DomainName":"logs","ARN":"{DOMAIN}"}}}}"#
            ),
        )
    })
    .await;
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(resources.is_empty(), "{resources:?}");

    let (resources, warnings) =
        discover_with(|_| (409, r#"{"message":"Domain not found: logs"}"#.into())).await;
    assert!(resources.is_empty());
    assert!(
        warnings.iter().any(|w| w.contains("DescribeDomain")),
        "{warnings:?}"
    );
}
