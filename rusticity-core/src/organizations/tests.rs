use super::{Account, AccountDetail, AttachedPolicy};
use crate::config::AwsConfig;
use crate::OrganizationsClient;
use aws_smithy_http_client::test_util::infallible_client_fn;
use std::sync::{Arc, Mutex};

const PROD: &str = "111111111111";
const PROD_ARN: &str = "arn:aws:organizations::999999999999:account/o-abc123/111111111111";
const OU: &str = "ou-ab12-34cd56ef";

fn prod() -> String {
    format!(
        r#"{{"Id":"{PROD}","Arn":"{PROD_ARN}","Email":"prod@example.com","Name":"prod","Status":"ACTIVE",
"State":"ACTIVE","JoinedMethod":"CREATED","JoinedTimestamp":1700000000}}"#
    )
}

fn accounts(body: &str) -> String {
    if body.contains(r#""NextToken":"t2""#) {
        format!(r#"{{"Accounts":[{}]}}"#, prod())
    } else {
        r#"{"Accounts":[{"Id":"222222222222","Arn":"arn:aws:organizations::999999999999:account/o-abc123/222222222222",
"Email":"dev@example.com","Name":"dev","Status":"SUSPENDED","State":"SUSPENDED","JoinedMethod":"INVITED",
"JoinedTimestamp":1700000600}],"NextToken":"t2"}"#
            .into()
    }
}

fn policies(body: &str) -> (u16, String) {
    if body.contains("SERVICE_CONTROL_POLICY") && body.contains(r#""NextToken":"p2""#) {
        let deny = r#"{"Id":"p-deny1234","Arn":"arn:aws:organizations::999999999999:policy/o-abc123/service_control_policy/p-deny1234",
"Name":"DenyLeave","Type":"SERVICE_CONTROL_POLICY","AwsManaged":false}"#;
        (200, format!(r#"{{"Policies":[{deny}]}}"#))
    } else if body.contains("SERVICE_CONTROL_POLICY") {
        let full = r#"{"Id":"p-FullAWSAccess","Arn":"arn:aws:organizations::aws:policy/service_control_policy/p-FullAWSAccess",
"Name":"FullAWSAccess","Description":"Allows access to every operation","Type":"SERVICE_CONTROL_POLICY","AwsManaged":true}"#;
        (200, format!(r#"{{"Policies":[{full}],"NextToken":"p2"}}"#))
    } else if body.contains("TAG_POLICY") {
        let tags = r#"{"Id":"p-tag5678","Arn":"arn:aws:organizations::999999999999:policy/o-abc123/tag_policy/p-tag5678",
"Name":"CostCenter","Type":"TAG_POLICY","AwsManaged":false}"#;
        (200, format!(r#"{{"Policies":[{tags}]}}"#))
    } else {
        // Resource control and backup policies are not turned on.
        not_enabled()
    }
}

fn not_enabled() -> (u16, String) {
    (
        400,
        r#"{"__type":"PolicyTypeNotEnabledException","Message":"This operation can be performed only for enabled policy types."}"#
            .into(),
    )
}

fn denied(operation: &str) -> (u16, String) {
    (
        400,
        format!(
            r#"{{"__type":"AccessDeniedException","Message":"You don't have permissions to access this resource: organizations:{operation}"}}"#
        ),
    )
}

fn answer(operation: &str, body: &str) -> (u16, String) {
    match operation {
        "ListAccounts" => (200, accounts(body)),
        "DescribeAccount" => (200, format!(r#"{{"Account":{}}}"#, prod())),
        "ListParents" => (
            200,
            format!(r#"{{"Parents":[{{"Id":"{OU}","Type":"ORGANIZATIONAL_UNIT"}}]}}"#),
        ),
        "DescribeOrganizationalUnit" => (
            200,
            format!(
                r#"{{"OrganizationalUnit":{{"Id":"{OU}","Arn":"arn:aws:organizations::999999999999:ou/o-abc123/{OU}","Name":"Workloads"}}}}"#
            ),
        ),
        "ListPoliciesForTarget" => policies(body),
        "ListDelegatedServicesForAccount" => (
            200,
            r#"{"DelegatedServices":[{"ServicePrincipal":"ssm.amazonaws.com"},{"ServicePrincipal":"config.amazonaws.com"}]}"#.into(),
        ),
        "ListTagsForResource" => (
            200,
            r#"{"Tags":[{"Key":"team","Value":"core"},{"Key":"env","Value":"prod"}]}"#.into(),
        ),
        other => denied(other),
    }
}

type Respond = fn(&str, &str) -> (u16, String);

/// A client in `region` that answers each operation and body with
/// `respond`; it records each call as `host operation body`.
fn client_in(
    region: &'static str,
    respond: Respond,
) -> (OrganizationsClient, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let http = infallible_client_fn(move |request| {
        let host = request.uri().host().unwrap_or_default().to_string();
        let operation = request
            .headers()
            .get("x-amz-target")
            .and_then(|t| t.to_str().ok())
            .and_then(|t| t.strip_prefix("AWSOrganizationsV20161128."))
            .unwrap_or_default()
            .to_string();
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        log.lock()
            .unwrap()
            .push(format!("{host} {operation} {body}"));
        let (status, answer) = respond(&operation, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "application/x-amz-json-1.1")
            .body(answer)
            .unwrap()
    });
    let sdk_config = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new(region))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test-key", "test-secret", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    let config = AwsConfig::from_sdk_config(sdk_config, region, "999999999999");
    (OrganizationsClient::new(config), seen)
}

fn client(respond: Respond) -> (OrganizationsClient, Arc<Mutex<Vec<String>>>) {
    client_in("us-east-2", respond)
}

#[tokio::test]
async fn accounts_are_every_page_by_name_from_the_home_region() {
    let (organizations, seen) = client(answer);
    let accounts = organizations.list_accounts().await.unwrap();
    let names: Vec<&str> = accounts.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["dev", "prod"]);
    assert_eq!(
        accounts[1],
        Account {
            id: PROD.into(),
            name: "prod".into(),
            arn: PROD_ARN.into(),
            email: "prod@example.com".into(),
            state: "ACTIVE".into(),
            joined_method: "CREATED".into(),
            joined: "2023-11-14 22:13:20 (UTC)".into(),
        }
    );
    assert_eq!(accounts[0].state, "SUSPENDED");
    assert_eq!(accounts[0].joined_method, "INVITED");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "every page");
    assert!(
        seen.iter().all(|c| c.contains("us-east-1")),
        "an Ohio session reads the organization from us-east-1: {seen:?}"
    );
}

#[tokio::test]
async fn a_partition_reads_its_organization_from_its_own_home_region() {
    let (organizations, seen) = client_in("cn-north-1", answer);
    organizations.list_accounts().await.unwrap();
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter().all(|c| c.contains("cn-northwest-1")),
        "{seen:?}"
    );
    let (organizations, seen) = client_in("us-gov-east-1", answer);
    organizations.list_accounts().await.unwrap();
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().all(|c| c.contains("us-gov-west-1")), "{seen:?}");
}

/// The page of the account `id`, then the own read of each of its tabs.
async fn with_tabs(organizations: &OrganizationsClient, id: &str) -> AccountDetail {
    let mut detail = organizations.account_details(id).await.unwrap();
    detail.policies = Some(organizations.policies(id).await);
    detail.tags = Some(organizations.tags(id).await);
    detail
}

#[tokio::test]
async fn a_page_reads_where_it_sits_and_each_tab_its_policies_of_each_type_and_tags() {
    let (organizations, seen) = client(answer);
    let detail = organizations.account_details(PROD).await.unwrap();
    assert_eq!((&detail.policies, &detail.tags), (&None, &None));
    assert!(
        !seen
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.contains(" ListPoliciesForTarget ") || c.contains(" ListTagsForResource ")),
        "no tab is read with the page"
    );
    let detail = with_tabs(&organizations, PROD).await;
    assert_eq!(detail.account.arn, PROD_ARN);
    assert_eq!(detail.parent, Ok(("Workloads".into(), OU.into())));
    assert_eq!(
        detail.delegated,
        Ok(vec![
            "config.amazonaws.com".into(),
            "ssm.amazonaws.com".into()
        ])
    );
    let policies = detail.policies.unwrap().unwrap();
    let names: Vec<&str> = policies.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        ["FullAWSAccess", "DenyLeave", "CostCenter"],
        "every page of each type turned on; the others have none"
    );
    assert_eq!(
        policies[0],
        AttachedPolicy {
            id: "p-FullAWSAccess".into(),
            name: "FullAWSAccess".into(),
            arn: "arn:aws:organizations::aws:policy/service_control_policy/p-FullAWSAccess".into(),
            kind: "SERVICE_CONTROL_POLICY".into(),
            aws_managed: true,
            description: "Allows access to every operation".into(),
        }
    );
    assert!(!policies[1].aws_managed);
    assert_eq!(policies[2].kind, "TAG_POLICY");
    assert_eq!(
        detail.tags,
        Some(Ok(vec![
            ("env".into(), "prod".into()),
            ("team".into(), "core".into())
        ]))
    );
    let seen = seen.lock().unwrap().clone();
    let tags = seen
        .iter()
        .find(|c| c.contains(" ListTagsForResource "))
        .unwrap();
    assert!(tags.contains(PROD), "{tags}");
    let kinds = seen
        .iter()
        .filter(|c| c.contains(" ListPoliciesForTarget "))
        .count();
    assert_eq!(kinds, 5, "four types, the first on two pages");
    assert!(
        seen.iter()
            .all(|c| c.contains(" Describe") || c.contains(" List")),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn an_account_at_the_root_sits_in_root() {
    let (organizations, seen) = client(|operation, body| match operation {
        "ListParents" => (200, r#"{"Parents":[{"Id":"r-ab12","Type":"ROOT"}]}"#.into()),
        _ => answer(operation, body),
    });
    let detail = organizations.account_details(PROD).await.unwrap();
    assert_eq!(detail.parent, Ok(("Root".into(), "r-ab12".into())));
    let seen = seen.lock().unwrap().clone();
    assert!(
        !seen
            .iter()
            .any(|c| c.contains(" DescribeOrganizationalUnit ")),
        "a root needs no unit read: {seen:?}"
    );
}

#[tokio::test]
async fn failed_sections_keep_the_page_and_a_denied_read_fails_it() {
    let (organizations, _) = client(|operation, body| match operation {
        "ListParents" | "ListTagsForResource" => denied(operation),
        "ListPoliciesForTarget" if body.contains("TAG_POLICY") => denied(operation),
        _ => answer(operation, body),
    });
    let detail = with_tabs(&organizations, PROD).await;
    assert_eq!(detail.account.name, "prod", "the rest stays");
    let error = detail.parent.unwrap_err();
    assert!(error.starts_with("Organizations ListParents"), "{error}");
    let error = detail.policies.unwrap().unwrap_err();
    assert!(
        error.starts_with("Organizations ListPoliciesForTarget") && error.contains("permissions"),
        "a type that is on but unreadable fails the tab: {error}"
    );
    let error = detail.tags.unwrap().unwrap_err();
    assert!(
        error.starts_with("Organizations ListTagsForResource"),
        "{error}"
    );

    let (organizations, _) = client(|operation, _| denied(operation));
    let error = organizations.list_accounts().await.unwrap_err().to_string();
    assert!(
        error.starts_with("Organizations ListAccounts") && error.contains("permissions"),
        "{error}"
    );
    let error = organizations
        .account_details(PROD)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("Organizations DescribeAccount"),
        "{error}"
    );

    let (organizations, _) = client(|operation, body| match operation {
        "DescribeAccount" => (200, "{}".into()),
        _ => answer(operation, body),
    });
    let error = organizations
        .account_details("333333333333")
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("not found or not accessible: 333333333333"),
        "{error}"
    );
}

#[tokio::test]
async fn no_policy_type_turned_on_is_no_policies() {
    let (organizations, _) = client(|operation, body| match operation {
        "ListPoliciesForTarget" => not_enabled(),
        _ => answer(operation, body),
    });
    assert_eq!(organizations.policies(PROD).await, Ok(vec![]));
}
