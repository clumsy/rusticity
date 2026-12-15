//! Related resources of an IAM managed policy: the users, groups and roles
//! it is attached to, as a permissions policy or a boundary.
use super::*;

const POLICY: &str = "arn:aws:iam::aws:policy/ReadOnlyAccess";

fn param(body: &str, key: &str) -> Option<String> {
    body.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key).then(|| v.to_string())
    })
}

fn ok(action: &str, result: &str) -> (u16, String) {
    (
        200,
        format!(
            "<{action}Response xmlns=\"https://iam.amazonaws.com/doc/2010-05-08/\">\
             <{action}Result>{result}</{action}Result>\
             <ResponseMetadata><RequestId>r</RequestId></ResponseMetadata></{action}Response>"
        ),
    )
}

type Respond = fn(&str, &str) -> (u16, String);

async fn discover_with(respond: Respond) -> (Vec<Resource>, Vec<String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let config = test_config(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap_or_default())
            .unwrap_or_default()
            .to_string();
        let action = param(&body, "Action").unwrap_or_default();
        log.lock().unwrap().push(action.clone());
        let (status, answer) = respond(&action, &body);
        http::Response::builder()
            .status(status)
            .header("content-type", "text/xml")
            .body(answer.into_bytes())
            .unwrap()
    });
    let source = Resource::from_arn(POLICY).unwrap();
    assert_eq!(source.kind, ResourceKind::IamPolicy);
    let (tx, mut rx) = mpsc::channel(16);
    let task = tokio::spawn(discover(config, source, tx));
    let (resources, warnings, finished) = collect_all(&mut rx).await;
    task.await.unwrap();
    assert!(finished);
    let seen = seen.lock().unwrap().clone();
    (resources, warnings, seen)
}

fn answer(action: &str, body: &str) -> (u16, String) {
    match (action, param(body, "PolicyUsageFilter").as_deref()) {
        ("ListEntitiesForPolicy", Some("PermissionsBoundary")) => ok(
            action,
            "<PolicyRoles><member><RoleName>app</RoleName><RoleId>r</RoleId></member></PolicyRoles>\
             <PolicyUsers/><PolicyGroups/><IsTruncated>false</IsTruncated>",
        ),
        ("ListEntitiesForPolicy", _) => ok(
            action,
            "<PolicyRoles><member><RoleName>app</RoleName><RoleId>r</RoleId></member></PolicyRoles>\
             <PolicyUsers><member><UserName>alice</UserName><UserId>u</UserId></member></PolicyUsers>\
             <PolicyGroups><member><GroupName>devs</GroupName><GroupId>g</GroupId></member></PolicyGroups>\
             <IsTruncated>false</IsTruncated>",
        ),
        _ => (
            403,
            "<ErrorResponse><Error><Type>Sender</Type><Code>AccessDenied</Code>\
             <Message>not authorized</Message></Error><RequestId>r</RequestId></ErrorResponse>"
                .into(),
        ),
    }
}

#[test]
fn policies_have_related_resources() {
    assert!(supported(ResourceKind::IamPolicy));
}

#[tokio::test]
async fn a_policy_names_its_users_groups_and_roles_once_each() {
    let (resources, warnings, seen) = discover_with(answer).await;
    assert!(warnings.is_empty(), "{warnings:?}");
    let found: Vec<(ResourceKind, &str, &str)> = resources
        .iter()
        .map(|r| (r.kind, r.id.as_str(), r.region.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (ResourceKind::User, "alice", "global"),
            (ResourceKind::Group, "devs", "global"),
            (ResourceKind::Role, "app", "global"),
        ]
    );
    assert!(
        seen.iter().all(|a| a == "ListEntitiesForPolicy"),
        "read-only: {seen:?}"
    );
}

#[tokio::test]
async fn a_denied_read_fails_the_search() {
    let (resources, warnings, _) =
        discover_with(
            |action, body| match param(body, "PolicyUsageFilter").as_deref() {
                Some("PermissionsBoundary") => (
                    403,
                    "<ErrorResponse><Error><Type>Sender</Type><Code>AccessDenied</Code>\
             <Message>not authorized</Message></Error><RequestId>r</RequestId></ErrorResponse>"
                        .into(),
                ),
                _ => answer(action, body),
            },
        )
        .await;
    assert!(resources.is_empty(), "{resources:?}");
    assert!(
        warnings.iter().any(|w| w.contains("ListEntitiesForPolicy")),
        "{warnings:?}"
    );
}
