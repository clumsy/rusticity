//! IAM managed policy reads against a canned IAM (query protocol, XML).
use super::{Entity, EntityKind, ManagedPolicy, PolicyDetail, Version};
use crate::iam::tests::{client, error, ok, param, DATE};

const MINE: &str = "arn:aws:iam::123456789012:policy/team/deploy";
const AWS: &str = "arn:aws:iam::aws:policy/job-function/ViewOnlyAccess";

fn policy(name: &str, arn: &str, path: &str, extra: &str) -> String {
    format!(
        "<member><PolicyName>{name}</PolicyName><PolicyId>ANPA{name}</PolicyId><Arn>{arn}</Arn>\
         <Path>{path}</Path><DefaultVersionId>v2</DefaultVersionId><AttachmentCount>3</AttachmentCount>\
         <PermissionsBoundaryUsageCount>1</PermissionsBoundaryUsageCount><IsAttachable>true</IsAttachable>\
         <CreateDate>{DATE}</CreateDate><UpdateDate>2024-02-01T00:00:00Z</UpdateDate>{extra}</member>"
    )
}

fn deploy() -> ManagedPolicy {
    ManagedPolicy {
        name: "deploy".into(),
        id: "ANPAdeploy".into(),
        arn: MINE.into(),
        path: "/team/".into(),
        default_version: "v2".into(),
        attachments: Some(3),
        boundaries: Some(1),
        description: String::new(),
        created: "2024-01-01 00:00:00 (UTC)".into(),
        updated: "2024-02-01 00:00:00 (UTC)".into(),
    }
}

#[tokio::test]
async fn the_list_reads_every_page_of_all_scopes_by_name() {
    let (client, calls) = client(|action, body| {
        assert_eq!(param(body, "Scope").as_deref(), Some("All"));
        match param(body, "Marker").as_deref() {
            None => ok(
                action,
                &format!(
                    "<Policies>{}</Policies><IsTruncated>true</IsTruncated><Marker>m2</Marker>",
                    policy("deploy", MINE, "/team/", "")
                ),
            ),
            Some(_) => ok(
                action,
                &format!(
                    "<Policies>{}</Policies><IsTruncated>false</IsTruncated>",
                    policy("ViewOnlyAccess", AWS, "/job-function/", "")
                ),
            ),
        }
    });
    let rows = client.list_policies().await.unwrap();
    assert_eq!(calls.lock().unwrap().len(), 2);
    assert_eq!(rows[0].name, "ViewOnlyAccess");
    assert!(rows[0].aws_managed() && rows[0].job_function());
    assert_eq!(rows[1], deploy());
    assert!(!rows[1].aws_managed() && !rows[1].job_function());
}

#[tokio::test]
async fn a_failed_list_fails() {
    let (client, _) = client(|_, _| error(403, "AccessDenied"));
    let error = client.list_policies().await.unwrap_err().to_string();
    assert!(error.starts_with("IAM ListPolicies"), "{error}");
}

#[tokio::test]
async fn a_page_reads_each_part_and_keeps_a_failed_part_apart() {
    let (client, calls) = client(|action, body| {
        match action {
        "GetPolicy" => ok(
            action,
            &format!(
                "<Policy>{}</Policy>",
                policy("deploy", MINE, "/team/", "<Description>Ships it</Description>")
                    .replace("<member>", "")
                    .replace("</member>", "")
            ),
        ),
        "GetPolicyVersion" => {
            assert_eq!(param(body, "VersionId").as_deref(), Some("v2"));
            let document = "%7B%22Statement%22%3A%5B%7B%22Sid%22%3A%22s%22%2C%22Effect%22%3A%22Allow%22%2C%22Action%22%3A%22s3%3AGetObject%22%2C%22Resource%22%3A%22%2A%22%7D%5D%7D";
            ok(
                action,
                &format!(
                    "<PolicyVersion><Document>{document}</Document><VersionId>v2</VersionId>\
                     <IsDefaultVersion>true</IsDefaultVersion></PolicyVersion>"
                ),
            )
        }
        "ListEntitiesForPolicy" if param(body, "PolicyUsageFilter").as_deref() == Some("PermissionsBoundary") => ok(
            action,
            "<PolicyRoles><member><RoleName>ci</RoleName><RoleId>r</RoleId></member></PolicyRoles>\
             <PolicyUsers/><PolicyGroups/><IsTruncated>false</IsTruncated>",
        ),
        "ListEntitiesForPolicy" => ok(
            action,
            "<PolicyRoles><member><RoleName>app</RoleName><RoleId>r</RoleId></member></PolicyRoles>\
             <PolicyUsers><member><UserName>alice</UserName><UserId>u</UserId></member></PolicyUsers>\
             <PolicyGroups><member><GroupName>devs</GroupName><GroupId>g</GroupId></member></PolicyGroups>\
             <IsTruncated>false</IsTruncated>",
        ),
        "ListPolicyVersions" => ok(
            action,
            &format!(
                "<Versions>\
                 <member><VersionId>v9</VersionId><IsDefaultVersion>false</IsDefaultVersion><CreateDate>{DATE}</CreateDate></member>\
                 <member><VersionId>v10</VersionId><IsDefaultVersion>true</IsDefaultVersion><CreateDate>{DATE}</CreateDate></member>\
                 </Versions><IsTruncated>false</IsTruncated>"
            ),
        ),
        _ => error(403, "AccessDenied"),
    }
    });
    let detail = client.policy_details(MINE).await.unwrap();
    assert_eq!(calls.lock().unwrap().len(), 1, "the policy alone");
    assert_eq!((&detail.statements, &detail.tags), (&None, &None));
    let detail = with_tabs(&client, MINE).await;
    assert_eq!(detail.policy.description, "Ships it");
    let statements = detail.statements.unwrap().unwrap();
    assert_eq!(
        (statements[0].sid.as_str(), statements[0].action.as_str()),
        ("s", "s3:GetObject")
    );
    let entity = |name: &str, kind, boundary| Entity {
        name: name.into(),
        kind,
        boundary,
    };
    assert_eq!(
        detail.entities.unwrap().unwrap(),
        [
            entity("alice", EntityKind::User, false),
            entity("devs", EntityKind::Group, false),
            entity("app", EntityKind::Role, false),
            entity("ci", EntityKind::Role, true),
        ]
    );
    let versions = detail.versions.unwrap().unwrap();
    assert_eq!(
        versions[0],
        Version {
            id: "v10".into(),
            default: true,
            created: "2024-01-01 00:00:00 (UTC)".into(),
        }
    );
    assert_eq!(versions[1].id, "v9");
    let tags = detail.tags.unwrap().unwrap_err();
    assert!(tags.starts_with("IAM ListPolicyTags"), "{tags}");
    assert!(calls
        .lock()
        .unwrap()
        .contains(&"ListPolicyTags".to_string()));
}

#[tokio::test]
async fn an_aws_managed_policy_reads_no_tags_and_a_missing_one_fails() {
    let (aws, calls) = client(|action, _| match action {
        "GetPolicy" => ok(
            action,
            &format!(
                "<Policy>{}</Policy>",
                policy("ViewOnlyAccess", AWS, "/job-function/", "")
                    .replace("<member>", "")
                    .replace("</member>", "")
            ),
        ),
        _ => error(403, "AccessDenied"),
    });
    let detail = with_tabs(&aws, AWS).await;
    assert_eq!(detail.tags, Some(Ok(Vec::new())));
    assert!(detail.entities.unwrap().is_err() && detail.versions.unwrap().is_err());
    assert!(!calls
        .lock()
        .unwrap()
        .contains(&"ListPolicyTags".to_string()));
    let (missing, _) = client(|_, _| error(404, "NoSuchEntity"));
    assert!(missing.policy_details(MINE).await.is_err());
}

/// The page of the policy `arn`, then the own read of each of its tabs.
async fn with_tabs(client: &crate::IamClient, arn: &str) -> PolicyDetail {
    let mut detail = client.policy_details(arn).await.unwrap();
    let version = detail.policy.default_version.clone();
    detail.statements = Some(client.statements(arn, &version).await);
    detail.entities = Some(client.entities(arn).await);
    detail.versions = Some(client.versions(arn).await);
    detail.tags = Some(client.tags_of(&detail.policy).await);
    detail
}
