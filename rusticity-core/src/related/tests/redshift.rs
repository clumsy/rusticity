//! Related resources of a Redshift cluster: its key, network, roles,
//! password secret and audit log destination.
use super::*;

const CLUSTER: &str = "arn:aws:redshift:us-east-1:123456789012:cluster:warehouse";
const NS: &str = r#"xmlns="http://redshift.amazonaws.com/doc/2012-12-01/""#;
const KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";

type Respond = fn(&str) -> (u16, String);

async fn discover_with(respond: Respond) -> (Vec<Resource>, Vec<String>) {
    let config = test_config(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        let (status, answer) = respond(&body);
        http::Response::builder()
            .status(status)
            .header("content-type", "text/xml")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(CLUSTER).unwrap();
    assert_eq!(source.kind, ResourceKind::RedshiftCluster);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    (resources, warnings)
}

fn response(action: &str, result: &str) -> String {
    format!(
        "<{action}Response {NS}><{action}Result>{result}</{action}Result>\
<ResponseMetadata><RequestId>1</RequestId></ResponseMetadata></{action}Response>"
    )
}

fn cluster() -> String {
    response(
        "DescribeClusters",
        &format!(
            "<Clusters><Cluster><ClusterIdentifier>warehouse</ClusterIdentifier><VpcId>vpc-0dw</VpcId>\
<VpcSecurityGroups><VpcSecurityGroup><VpcSecurityGroupId>sg-0dw</VpcSecurityGroupId></VpcSecurityGroup></VpcSecurityGroups>\
<Encrypted>true</Encrypted><KmsKeyId>{KEY}</KmsKeyId>\
<IamRoles><ClusterIamRole><IamRoleArn>arn:aws:iam::123456789012:role/redshift-copy</IamRoleArn></ClusterIamRole></IamRoles>\
<MasterPasswordSecretArn>arn:aws:secretsmanager:us-east-1:123456789012:secret:redshift!warehouse-admin-AbCdEf</MasterPasswordSecretArn>\
</Cluster></Clusters>"
        ),
    )
}

fn answer(body: &str) -> (u16, String) {
    if body.contains("Action=DescribeClusters") {
        (200, cluster())
    } else if body.contains("Action=DescribeLoggingStatus") {
        (
            200,
            response(
                "DescribeLoggingStatus",
                "<LoggingEnabled>true</LoggingEnabled><LogDestinationType>cloudwatch</LogDestinationType>\
<LogExports><member>connectionlog</member><member>userlog</member></LogExports>",
            ),
        )
    } else {
        (400, format!("<ErrorResponse {NS}><Error><Code>AccessDenied</Code><Message>no</Message></Error></ErrorResponse>"))
    }
}

#[test]
fn redshift_clusters_have_related_resources() {
    assert!(supported(ResourceKind::RedshiftCluster));
}

#[tokio::test]
async fn a_cluster_names_its_key_network_roles_secret_and_log_groups() {
    let (resources, warnings) = discover_with(answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.name.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::Key, "1234abcd-12ab-34cd-56ef-1234567890ab"),
            (ResourceKind::Vpc, "vpc-0dw"),
            (ResourceKind::SecurityGroup, "sg-0dw"),
            (ResourceKind::Role, "redshift-copy"),
            (ResourceKind::Secret, "redshift!warehouse-admin-AbCdEf"),
            (
                ResourceKind::LogGroup,
                "/aws/redshift/cluster/warehouse/connectionlog"
            ),
            (
                ResourceKind::LogGroup,
                "/aws/redshift/cluster/warehouse/userlog"
            ),
        ]
    );
}

#[tokio::test]
async fn an_unreadable_logging_status_warns_and_keeps_the_rest() {
    let (resources, warnings) = discover_with(|body| {
        if body.contains("Action=DescribeLoggingStatus") {
            (400, format!("<ErrorResponse {NS}><Error><Code>AccessDenied</Code><Message>no</Message></Error></ErrorResponse>"))
        } else {
            answer(body)
        }
    })
    .await;
    assert!(
        warnings.iter().any(|w| w.contains("DescribeLoggingStatus")),
        "{warnings:?}"
    );
    assert_eq!(resources.len(), 5, "{resources:?}");
}
