//! Page tab reads against a canned IAM (query protocol, XML).
use super::super::tests::{at, client, error, ok, param, user, DATE};
use super::*;

const GET_POLICY: &str = "<Policy><PolicyName>p</PolicyName><Arn>arn</Arn>\
    <AttachmentCount>2</AttachmentCount><Description>read</Description>\
    <CreateDate>2024-01-01T00:00:00Z</CreateDate><UpdateDate>2024-02-01T00:00:00Z</UpdateDate></Policy>";

fn attached(policies: &[(&str, &str)]) -> String {
    let members: String = policies
        .iter()
        .map(|(name, arn)| {
            format!("<member><PolicyName>{name}</PolicyName><PolicyArn>{arn}</PolicyArn></member>")
        })
        .collect();
    format!("<AttachedPolicies>{members}</AttachedPolicies><IsTruncated>false</IsTruncated>")
}

fn names(names: &[&str]) -> String {
    let members: String = names
        .iter()
        .map(|n| format!("<member>{n}</member>"))
        .collect();
    format!("<PolicyNames>{members}</PolicyNames><IsTruncated>false</IsTruncated>")
}

fn groups(names: &[&str]) -> String {
    let members: String = names
        .iter()
        .map(|n| {
            format!(
                "<member><Path>/</Path><GroupName>{n}</GroupName><GroupId>AGPA{n}</GroupId>\
                 <Arn>arn:aws:iam::123456789012:group/{n}</Arn><CreateDate>{DATE}</CreateDate></member>"
            )
        })
        .collect();
    format!("<Groups>{members}</Groups><IsTruncated>false</IsTruncated>")
}

#[tokio::test]
async fn a_user_lists_its_own_policies_then_those_of_its_groups() {
    let (client, _) = client(|action, body| match action {
        "ListAttachedUserPolicies" => ok(
            action,
            &attached(&[("ReadOnlyAccess", "arn:aws:iam::aws:policy/ReadOnlyAccess")]),
        ),
        "ListUserPolicies" => ok(action, &names(&["deploy"])),
        "ListGroupsForUser" => ok(action, &groups(&["admins"])),
        "ListAttachedGroupPolicies" => ok(
            action,
            &attached(&[(
                "AdministratorAccess",
                "arn:aws:iam::aws:policy/AdministratorAccess",
            )]),
        ),
        "ListGroupPolicies" => ok(action, &names(&[])),
        "GetPolicy" => ok(action, GET_POLICY),
        _ => panic!("unexpected {action} {body}"),
    });
    let policies = client.user_policies("alice").await.unwrap();
    let rows: Vec<_> = policies
        .iter()
        .map(|p| (p.name.as_str(), p.arn.is_some(), p.via_group.as_deref()))
        .collect();
    assert_eq!(
        rows,
        [
            ("ReadOnlyAccess", true, None),
            ("deploy", false, None),
            ("AdministratorAccess", true, Some("admins")),
        ]
    );
    assert_eq!(
        policies[0]
            .facts
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .attachments,
        2
    );
    assert!(
        policies[1].facts.is_none(),
        "an inline policy has no GetPolicy"
    );
}

#[tokio::test]
async fn memberships_keep_a_failed_group_apart() {
    let (client, _) = client(|action, body| match action {
        "ListGroupsForUser" => ok(action, &groups(&["admins", "dev"])),
        "ListAttachedGroupPolicies" if param(body, "GroupName").as_deref() == Some("dev") => {
            error(403, "AccessDenied")
        }
        "ListAttachedGroupPolicies" => ok(
            action,
            &attached(&[(
                "AdministratorAccess",
                "arn:aws:iam::aws:policy/AdministratorAccess",
            )]),
        ),
        _ => panic!("unexpected {action} {body}"),
    });
    let memberships = client.user_memberships("alice").await.unwrap();
    assert_eq!(memberships[0].group, "admins");
    assert_eq!(
        memberships[0].attached,
        Ok(vec!["AdministratorAccess".to_string()])
    );
    assert!(memberships[1].attached.is_err(), "never no policies");
}

#[tokio::test]
async fn group_members_come_from_every_page() {
    let (client, _) = client(|action, body| {
        assert_eq!(action, "GetGroup");
        let (members, more) = match param(body, "Marker") {
            None => (
                format!("{}{}", user("alice"), user("bob")),
                "<IsTruncated>true</IsTruncated><Marker>m2</Marker>",
            ),
            Some(_) => (user("carol"), "<IsTruncated>false</IsTruncated>"),
        };
        ok(
            action,
            &format!(
                "<Group><Path>/</Path><GroupName>admins</GroupName><GroupId>AGPA1</GroupId>\
                 <Arn>arn:aws:iam::123456789012:group/admins</Arn><CreateDate>{DATE}</CreateDate></Group>\
                 <Users>{members}</Users>{more}"
            ),
        )
    });
    let members = client.group_members("admins").await.unwrap();
    let names: Vec<_> = members.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["alice", "bob", "carol"]);
    assert_eq!(members[0].created, at(2024, 1, 1));
    assert_eq!(members[0].signed_in, None, "never signed in");
}

#[tokio::test]
async fn member_credentials_are_one_read_set_per_member_in_order() {
    let (client, _) = client(
        |action, body| match (action, param(body, "UserName").as_deref()) {
            ("ListGroupsForUser", Some("alice")) => ok(action, &groups(&["admins"])),
            ("ListGroupsForUser", _) => error(403, "AccessDenied"),
            ("ListMFADevices", _) => ok(action, "<MFADevices/><IsTruncated>false</IsTruncated>"),
            ("ListAccessKeys", _) => ok(
                action,
                "<AccessKeyMetadata/><IsTruncated>false</IsTruncated>",
            ),
            ("GetLoginProfile", _) => error(404, "NoSuchEntity"),
            _ => panic!("unexpected {action} {body}"),
        },
    );
    let read = client
        .member_credentials(&["alice".into(), "bob".into()])
        .await;
    assert_eq!(read[0].groups, Ok(vec!["admins".to_string()]));
    assert!(read[1].groups.is_err(), "bob's groups were not read");
}

#[tokio::test]
async fn last_accessed_waits_for_the_report_and_names_the_granting_policies() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let polls = std::sync::Arc::new(AtomicUsize::new(0));
    let seen = polls.clone();
    let (client, _) = client(move |action, body| {
        match action {
        "GenerateServiceLastAccessedDetails" => {
            assert_eq!(param(body, "Granularity").as_deref(), Some("SERVICE_LEVEL"));
            ok(action, "<JobId>job-1</JobId>")
        }
        "GetServiceLastAccessedDetails" => {
            assert_eq!(param(body, "JobId").as_deref(), Some("job-1"));
            if seen.fetch_add(1, Ordering::SeqCst) == 0 {
                return ok(
                    action,
                    &format!("<JobStatus>IN_PROGRESS</JobStatus><JobCreationDate>{DATE}</JobCreationDate><ServicesLastAccessed/>"),
                );
            }
            ok(
                action,
                &format!(
                    "<JobStatus>COMPLETED</JobStatus><JobCreationDate>{DATE}</JobCreationDate>\
                     <JobCompletionDate>{DATE}</JobCompletionDate><IsTruncated>false</IsTruncated>\
                     <ServicesLastAccessed>\
                     <member><ServiceName>Amazon S3</ServiceName><ServiceNamespace>s3</ServiceNamespace>\
                     <LastAuthenticated>2024-05-01T00:00:00Z</LastAuthenticated></member>\
                     <member><ServiceName>Amazon EC2</ServiceName><ServiceNamespace>ec2</ServiceNamespace></member>\
                     </ServicesLastAccessed>"
                ),
            )
        }
        "ListPoliciesGrantingServiceAccess" => ok(
            action,
            "<PoliciesGrantingServiceAccess>\
             <member><ServiceNamespace>s3</ServiceNamespace><Policies>\
             <member><PolicyName>ReadOnlyAccess</PolicyName><PolicyType>MANAGED</PolicyType></member>\
             <member><PolicyName>buckets</PolicyName><PolicyType>INLINE</PolicyType></member>\
             </Policies></member>\
             <member><ServiceNamespace>ec2</ServiceNamespace><Policies>\
             <member><PolicyName>ReadOnlyAccess</PolicyName><PolicyType>MANAGED</PolicyType></member>\
             </Policies></member>\
             </PoliciesGrantingServiceAccess><IsTruncated>false</IsTruncated>",
        ),
        _ => panic!("unexpected {action} {body}"),
    }
    });
    let services = client
        .last_accessed("arn:aws:iam::123456789012:role/web")
        .await
        .unwrap();
    assert_eq!(polls.load(Ordering::SeqCst), 2, "read again until ready");
    assert_eq!(
        services,
        [
            ServiceAccess {
                name: "Amazon S3".into(),
                namespace: "s3".into(),
                last_accessed: at(2024, 5, 1),
                policies: vec!["ReadOnlyAccess".into(), "buckets".into()],
            },
            ServiceAccess {
                name: "Amazon EC2".into(),
                namespace: "ec2".into(),
                last_accessed: None,
                policies: vec!["ReadOnlyAccess".into()],
            },
        ]
    );
}

#[tokio::test]
async fn a_failed_report_is_an_error_never_no_services() {
    let (client, _) = client(|action, _| {
        match action {
        "GenerateServiceLastAccessedDetails" => ok(action, "<JobId>job-2</JobId>"),
        _ => ok(
            action,
            &format!(
                "<JobStatus>FAILED</JobStatus><JobCreationDate>{DATE}</JobCreationDate>\
                 <ServicesLastAccessed/><Error><Message>no access</Message><Code>Denied</Code></Error>"
            ),
        ),
    }
    });
    assert_eq!(
        client.last_accessed("arn").await,
        Err("no access".to_string())
    );
}

#[tokio::test]
async fn inline_documents_of_users_and_groups_read_pretty() {
    let (client, _) = client(|action, body| {
        let document = url_encoded(r#"{"Version":"2012-10-17","Statement":[]}"#);
        match action {
            "GetUserPolicy" => {
                assert_eq!(param(body, "UserName").as_deref(), Some("alice"));
                ok(
                    action,
                    &format!("<UserName>alice</UserName><PolicyName>deploy</PolicyName><PolicyDocument>{document}</PolicyDocument>"),
                )
            }
            "GetGroupPolicy" => {
                assert_eq!(param(body, "GroupName").as_deref(), Some("admins"));
                ok(
                    action,
                    &format!("<GroupName>admins</GroupName><PolicyName>deploy</PolicyName><PolicyDocument>{document}</PolicyDocument>"),
                )
            }
            _ => panic!("unexpected {action} {body}"),
        }
    });
    for source in [
        PolicySource::UserInline {
            user: "alice".into(),
            policy: "deploy".into(),
        },
        PolicySource::GroupInline {
            group: "admins".into(),
            policy: "deploy".into(),
        },
    ] {
        let text = client.policy_document(&source).await.unwrap();
        assert!(text.contains("\"Version\": \"2012-10-17\""), "{text}");
    }
}

/// IAM sends policy documents URL-encoded, which also keeps the XML valid.
fn url_encoded(json: &str) -> String {
    percent_encoding::utf8_percent_encode(json, percent_encoding::NON_ALPHANUMERIC).to_string()
}

#[tokio::test]
async fn security_credentials_list_metadata_and_keep_a_failed_kind_apart() {
    use super::super::tests::at;
    let (client, calls) = client(|action, body| {
        match action {
        "GetLoginProfile" => ok(
            action,
            &format!("<LoginProfile><UserName>alice</UserName><CreateDate>{DATE}</CreateDate><PasswordResetRequired>true</PasswordResetRequired></LoginProfile>"),
        ),
        "GetUser" => ok(
            action,
            &format!("<User><UserName>alice</UserName><UserId>AIDA</UserId><Path>/</Path><Arn>arn:aws:iam::123456789012:user/alice</Arn><CreateDate>{DATE}</CreateDate><PasswordLastUsed>2024-06-01T00:00:00Z</PasswordLastUsed><PermissionsBoundary><PermissionsBoundaryType>Policy</PermissionsBoundaryType><PermissionsBoundaryArn>arn:aws:iam::123456789012:policy/Bound</PermissionsBoundaryArn></PermissionsBoundary></User>"),
        ),
        "ListMFADevices" => ok(
            action,
            &format!("<MFADevices><member><UserName>alice</UserName><SerialNumber>arn:aws:iam::123456789012:mfa/phone</SerialNumber><EnableDate>{DATE}</EnableDate></member></MFADevices><IsTruncated>false</IsTruncated>"),
        ),
        "ListAccessKeys" => ok(
            action,
            &format!("<AccessKeyMetadata><member><UserName>alice</UserName><AccessKeyId>AKIAOLD</AccessKeyId><Status>Active</Status><CreateDate>{DATE}</CreateDate></member></AccessKeyMetadata><IsTruncated>false</IsTruncated>"),
        ),
        "GetAccessKeyLastUsed" => ok(
            action,
            "<UserName>alice</UserName><AccessKeyLastUsed><LastUsedDate>2024-05-01T00:00:00Z</LastUsedDate><ServiceName>s3</ServiceName><Region>us-west-2</Region></AccessKeyLastUsed>",
        ),
        "ListSSHPublicKeys" => error(403, "AccessDenied"),
        "ListServiceSpecificCredentials" => ok(
            action,
            &format!("<ServiceSpecificCredentials><member><UserName>alice</UserName><Status>Inactive</Status><ServiceUserName>alice-at-123</ServiceUserName><CreateDate>{DATE}</CreateDate><ServiceSpecificCredentialId>ACCA1</ServiceSpecificCredentialId><ServiceName>codecommit.amazonaws.com</ServiceName></member></ServiceSpecificCredentials>"),
        ),
        "ListSigningCertificates" => ok(
            action,
            &format!("<Certificates><member><UserName>alice</UserName><CertificateId>CERT1</CertificateId><CertificateBody>BODY</CertificateBody><Status>Active</Status><UploadDate>{DATE}</UploadDate></member></Certificates><IsTruncated>false</IsTruncated>"),
        ),
        _ => panic!("unexpected {action} {body}"),
    }
    });
    let read = client.security_credentials("alice").await;
    let found: Vec<_> = read
        .iter()
        .filter_map(|r| match r {
            CredentialRead::Found(c) => Some((c.kind, c.id.as_str(), c.status.as_str())),
            CredentialRead::Failed { .. } => None,
        })
        .collect();
    assert_eq!(
        found,
        [
            ("Console password", "", "Enabled, reset required"),
            ("MFA device", "arn:aws:iam::123456789012:mfa/phone", ""),
            ("Access key", "AKIAOLD", "Active"),
            (
                "Service-specific credential",
                "alice-at-123 (codecommit.amazonaws.com)",
                "Inactive"
            ),
            ("Signing certificate", "CERT1", "Active"),
        ]
    );
    let CredentialRead::Found(console) = &read[0] else {
        panic!("{read:?}")
    };
    assert_eq!(
        console.last_used,
        at(2024, 6, 1),
        "the last console sign-in"
    );
    let CredentialRead::Found(key) = &read[2] else {
        panic!("{read:?}")
    };
    assert_eq!(
        (
            key.last_used,
            key.last_used_region.as_str(),
            key.last_used_service.as_str()
        ),
        (at(2024, 5, 1), "us-west-2", "s3")
    );
    assert!(
        read.iter().any(|r| matches!(r, CredentialRead::Failed { kind: "SSH public key", error } if error.contains("AccessDenied"))),
        "{read:?}"
    );
    // Metadata only: never a read that returns a key, password or body.
    let seen = calls.lock().unwrap().clone();
    for secret in [
        "GetSSHPublicKey",
        "GetSigningCertificate",
        "CreateAccessKey",
        "GetCredentialReport",
    ] {
        assert!(!seen.iter().any(|c| c == secret), "{secret}");
    }

    let summary = client.user_summary("alice").await.unwrap();
    assert_eq!(summary.boundary, "arn:aws:iam::123456789012:policy/Bound");
    assert_eq!(summary.signed_in, at(2024, 6, 1));
}

#[tokio::test]
async fn a_role_summary_reads_last_use_boundary_and_instance_profiles() {
    use super::super::tests::at;
    let (client, _) = client(|action, body| {
        match action {
        "GetRole" => ok(
            action,
            &format!("<Role><Path>/</Path><RoleName>ops</RoleName><RoleId>AROA</RoleId><Arn>arn:aws:iam::123456789012:role/ops</Arn><CreateDate>{DATE}</CreateDate><AssumeRolePolicyDocument>%7B%22Version%22%3A%222012-10-17%22%7D</AssumeRolePolicyDocument><PermissionsBoundary><PermissionsBoundaryType>Policy</PermissionsBoundaryType><PermissionsBoundaryArn>arn:aws:iam::123456789012:policy/Bound</PermissionsBoundaryArn></PermissionsBoundary><RoleLastUsed><LastUsedDate>2024-06-01T00:00:00Z</LastUsedDate><Region>us-west-2</Region></RoleLastUsed></Role>"),
        ),
        "ListInstanceProfilesForRole" => ok(
            action,
            &format!("<InstanceProfiles><member><Path>/</Path><InstanceProfileName>ops</InstanceProfileName><InstanceProfileId>AIPA</InstanceProfileId><Arn>arn:aws:iam::123456789012:instance-profile/ops</Arn><CreateDate>{DATE}</CreateDate><Roles/></member></InstanceProfiles><IsTruncated>false</IsTruncated>"),
        ),
        _ => panic!("unexpected {action} {body}"),
    }
    });
    let summary = client.role_summary("ops").await.unwrap();
    assert!(summary.trust.unwrap().contains("2012-10-17"));
    assert_eq!(summary.last_used, at(2024, 6, 1));
    assert_eq!(summary.last_used_region, "us-west-2");
    assert_eq!(summary.boundary, "arn:aws:iam::123456789012:policy/Bound");
    assert_eq!(
        client.instance_profiles_of_role("ops").await.unwrap(),
        ["arn:aws:iam::123456789012:instance-profile/ops"]
    );
}
