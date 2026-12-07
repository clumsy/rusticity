//! IAM per-row reads against a canned IAM (query protocol, XML).
use super::*;
use aws_smithy_http_client::test_util::infallible_client_fn;
use chrono::TimeZone;
use std::sync::{Arc, Mutex};

pub(super) const DATE: &str = "2024-01-01T00:00:00Z";

pub(super) fn param(body: &str, key: &str) -> Option<String> {
    body.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key).then(|| {
            percent_encoding::percent_decode_str(v)
                .decode_utf8_lossy()
                .into_owned()
        })
    })
}

pub(super) fn ok(action: &str, result: &str) -> http::Response<Vec<u8>> {
    let body = format!(
        "<{action}Response xmlns=\"https://iam.amazonaws.com/doc/2010-05-08/\">\
         <{action}Result>{result}</{action}Result>\
         <ResponseMetadata><RequestId>r</RequestId></ResponseMetadata>\
         </{action}Response>"
    );
    http::Response::builder()
        .status(200)
        .body(body.into_bytes())
        .unwrap()
}

pub(super) fn error(status: u16, code: &str) -> http::Response<Vec<u8>> {
    let body = format!(
        "<ErrorResponse xmlns=\"https://iam.amazonaws.com/doc/2010-05-08/\">\
         <Error><Type>Sender</Type><Code>{code}</Code><Message>{code}</Message></Error>\
         <RequestId>r</RequestId></ErrorResponse>"
    );
    http::Response::builder()
        .status(status)
        .body(body.into_bytes())
        .unwrap()
}

fn group(name: &str) -> String {
    format!(
        "<member><Path>/</Path><GroupName>{name}</GroupName><GroupId>AGPA{name}</GroupId>\
         <Arn>arn:aws:iam::123456789012:group/{name}</Arn><CreateDate>{DATE}</CreateDate></member>"
    )
}

pub(super) fn user(name: &str) -> String {
    format!(
        "<member><Path>/</Path><UserName>{name}</UserName><UserId>AIDA{name}</UserId>\
         <Arn>arn:aws:iam::123456789012:user/{name}</Arn><CreateDate>{DATE}</CreateDate></member>"
    )
}

/// An IAM client answering with `respond(action, form body)`; every
/// request's action and first identifier are recorded.
pub(super) fn client(
    respond: impl Fn(&str, &str) -> http::Response<Vec<u8>> + Send + Sync + 'static,
) -> (IamClient, Arc<Mutex<Vec<String>>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let http = infallible_client_fn(move |request| {
        let body = std::str::from_utf8(request.body().bytes().unwrap())
            .unwrap()
            .to_string();
        let action = param(&body, "Action").unwrap();
        seen.lock().unwrap().push(action.clone());
        respond(&action, &body)
    });
    let sdk = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_iam::config::SharedCredentialsProvider::new(
            aws_sdk_iam::config::Credentials::new("test", "test", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    let config = AwsConfig::from_sdk_config(sdk, "us-east-1", "123456789012");
    (IamClient::new(config), calls)
}

pub(super) fn at(y: i32, m: u32, d: u32) -> Option<DateTime<Utc>> {
    Utc.with_ymd_and_hms(y, m, d, 0, 0, 0).single()
}

#[tokio::test]
async fn user_credentials_read_each_part_and_keep_a_failed_part_apart() {
    let (client, calls) = client(|action, body| {
        let user = param(body, "UserName").unwrap_or_default();
        match (action, user.as_str()) {
            ("ListGroupsForUser", "alice") => ok(
                action,
                &format!(
                    "<Groups>{}{}</Groups><IsTruncated>false</IsTruncated>",
                    group("admins"),
                    group("dev")
                ),
            ),
            ("ListGroupsForUser", _) => {
                ok(action, "<Groups/><IsTruncated>false</IsTruncated>")
            }
            ("ListMFADevices", "alice") => ok(
                action,
                &format!(
                    "<MFADevices>\
                     <member><UserName>alice</UserName><SerialNumber>arn:aws:iam::123456789012:mfa/phone</SerialNumber><EnableDate>{DATE}</EnableDate></member>\
                     <member><UserName>alice</UserName><SerialNumber>GAHT12345678</SerialNumber><EnableDate>{DATE}</EnableDate></member>\
                     </MFADevices><IsTruncated>false</IsTruncated>"
                ),
            ),
            ("ListMFADevices", _) => error(403, "AccessDenied"),
            ("ListAccessKeys", "alice") => ok(
                action,
                &format!(
                    "<AccessKeyMetadata>\
                     <member><UserName>alice</UserName><AccessKeyId>AKIAOLD</AccessKeyId><Status>Active</Status><CreateDate>{DATE}</CreateDate></member>\
                     <member><UserName>alice</UserName><AccessKeyId>AKIANEW</AccessKeyId><Status>Inactive</Status><CreateDate>2024-03-01T00:00:00Z</CreateDate></member>\
                     </AccessKeyMetadata><IsTruncated>false</IsTruncated>"
                ),
            ),
            ("ListAccessKeys", _) => {
                ok(action, "<AccessKeyMetadata/><IsTruncated>false</IsTruncated>")
            }
            ("GetAccessKeyLastUsed", _) => {
                let used = if param(body, "AccessKeyId").as_deref() == Some("AKIAOLD") {
                    "<LastUsedDate>2024-05-01T00:00:00Z</LastUsedDate>"
                } else {
                    ""
                };
                ok(
                    action,
                    &format!(
                        "<UserName>alice</UserName><AccessKeyLastUsed>{used}\
                         <ServiceName>N/A</ServiceName><Region>N/A</Region></AccessKeyLastUsed>"
                    ),
                )
            }
            ("GetLoginProfile", "alice") => ok(
                action,
                &format!(
                    "<LoginProfile><UserName>alice</UserName><CreateDate>{DATE}</CreateDate></LoginProfile>"
                ),
            ),
            ("GetLoginProfile", "bob") => error(404, "NoSuchEntity"),
            ("GetLoginProfile", _) => error(403, "AccessDenied"),
            _ => panic!("unexpected {action} {body}"),
        }
    });
    let read = client
        .user_credentials(&["alice".into(), "bob".into(), "carol".into()])
        .await;
    assert_eq!(read.len(), 3, "one per user, in order");
    let alice = &read[0];
    assert_eq!(alice.groups, Ok(vec!["admins".into(), "dev".into()]));
    assert_eq!(
        alice.mfa_devices,
        Ok(vec![
            "arn:aws:iam::123456789012:mfa/phone".into(),
            "GAHT12345678".into()
        ])
    );
    assert_eq!(
        alice.access_keys,
        Ok(vec![
            AccessKey {
                id: "AKIAOLD".into(),
                active: true,
                created: at(2024, 1, 1),
                last_used: Ok(at(2024, 5, 1)),
            },
            AccessKey {
                id: "AKIANEW".into(),
                active: false,
                created: at(2024, 3, 1),
                last_used: Ok(None),
            },
        ])
    );
    assert_eq!(alice.console_access, Ok(true));

    let bob = &read[1];
    assert_eq!(bob.groups, Ok(vec![]));
    assert!(
        bob.mfa_devices
            .as_ref()
            .unwrap_err()
            .contains("AccessDenied"),
        "a failed read stays a failure, never no devices"
    );
    assert_eq!(bob.access_keys, Ok(vec![]));
    assert_eq!(
        bob.console_access,
        Ok(false),
        "no login profile: no password"
    );
    // Any other failure is not a missing password.
    assert!(read[2].console_access.is_err());

    let calls = calls.lock().unwrap();
    assert_eq!(
        calls
            .iter()
            .filter(|call| *call == "GetAccessKeyLastUsed")
            .count(),
        2,
        "one last-used read a key"
    );
}

#[tokio::test]
async fn roles_last_used_come_from_get_role_and_a_failure_stays_one() {
    let (client, _) = client(|action, body| {
        assert_eq!(action, "GetRole");
        let role = param(body, "RoleName").unwrap();
        let used = match role.as_str() {
            "web" => "<RoleLastUsed><LastUsedDate>2024-06-01T00:00:00Z</LastUsedDate><Region>us-east-1</Region></RoleLastUsed>",
            "idle" => "<RoleLastUsed/>",
            _ => return error(403, "AccessDenied"),
        };
        ok(
            action,
            &format!(
                "<Role><Path>/</Path><RoleName>{role}</RoleName><RoleId>AROA1</RoleId>\
                 <Arn>arn:aws:iam::123456789012:role/{role}</Arn><CreateDate>{DATE}</CreateDate>{used}</Role>"
            ),
        )
    });
    let read = client
        .roles_last_used(&["web".into(), "idle".into(), "denied".into()])
        .await;
    assert_eq!(read[0], Ok(at(2024, 6, 1)));
    assert_eq!(read[1], Ok(None), "not used in the tracked period");
    assert!(read[2].as_ref().unwrap_err().contains("AccessDenied"));
}

#[tokio::test]
async fn group_facts_count_every_member_page_and_any_policy() {
    let (client, calls) = client(|action, body| {
        let group = param(body, "GroupName").unwrap();
        match (action, group.as_str()) {
            ("GetGroup", "denied") => error(403, "AccessDenied"),
            ("GetGroup", _) => {
                let (users, more) = match (group.as_str(), param(body, "Marker")) {
                    ("big", None) => (format!("{}{}", user("a"), user("b")), "<IsTruncated>true</IsTruncated><Marker>page-2</Marker>"),
                    ("big", Some(_)) => (user("c"), "<IsTruncated>false</IsTruncated>"),
                    _ => (String::new(), "<IsTruncated>false</IsTruncated>"),
                };
                ok(
                    action,
                    &format!(
                        "<Group><Path>/</Path><GroupName>{group}</GroupName><GroupId>AGPA1</GroupId>\
                         <Arn>arn:aws:iam::123456789012:group/{group}</Arn><CreateDate>{DATE}</CreateDate></Group>\
                         <Users>{users}</Users>{more}"
                    ),
                )
            }
            ("ListAttachedGroupPolicies", "managed") => ok(
                action,
                "<AttachedPolicies><member><PolicyName>ReadOnlyAccess</PolicyName>\
                 <PolicyArn>arn:aws:iam::aws:policy/ReadOnlyAccess</PolicyArn></member></AttachedPolicies>\
                 <IsTruncated>false</IsTruncated>",
            ),
            ("ListAttachedGroupPolicies", "denied") => error(403, "AccessDenied"),
            ("ListAttachedGroupPolicies", _) => {
                ok(action, "<AttachedPolicies/><IsTruncated>false</IsTruncated>")
            }
            ("ListGroupPolicies", "big") => ok(
                action,
                "<PolicyNames><member>inline</member></PolicyNames><IsTruncated>false</IsTruncated>",
            ),
            ("ListGroupPolicies", _) => {
                ok(action, "<PolicyNames/><IsTruncated>false</IsTruncated>")
            }
            _ => panic!("unexpected {action} {body}"),
        }
    });
    let read = client
        .group_facts(&[
            "big".into(),
            "managed".into(),
            "empty".into(),
            "denied".into(),
        ])
        .await;
    assert_eq!(read[0].users, Ok(3), "every member page counts");
    assert_eq!(read[0].permissions, Ok(true), "an inline policy defines it");
    assert_eq!(read[1].permissions, Ok(true), "a managed policy defines it");
    assert_eq!(
        read[2],
        GroupFacts {
            users: Ok(0),
            permissions: Ok(false)
        }
    );
    assert!(read[3].users.is_err() && read[3].permissions.is_err());
    // A managed policy decides without an inline read.
    let inline_reads = calls
        .lock()
        .unwrap()
        .iter()
        .filter(|call| *call == "ListGroupPolicies")
        .count();
    assert_eq!(inline_reads, 2, "big and empty only");
}

#[tokio::test]
async fn policy_facts_read_description_attachments_and_dates() {
    let (client, _) = client(|action, body| {
        assert_eq!(action, "GetPolicy");
        if param(body, "PolicyArn").unwrap().ends_with("Denied") {
            return error(403, "AccessDenied");
        }
        ok(
            action,
            "<Policy><PolicyName>ReadOnlyAccess</PolicyName>\
             <Arn>arn:aws:iam::aws:policy/ReadOnlyAccess</Arn><AttachmentCount>3</AttachmentCount>\
             <Description>Read only</Description><CreateDate>2015-02-06T00:00:00Z</CreateDate>\
             <UpdateDate>2024-01-01T00:00:00Z</UpdateDate></Policy>",
        )
    });
    assert_eq!(
        client
            .policy_facts("arn:aws:iam::aws:policy/ReadOnlyAccess")
            .await,
        Ok(PolicyFacts {
            description: "Read only".into(),
            attachments: 3,
            created: at(2015, 2, 6),
            updated: at(2024, 1, 1),
        })
    );
    assert!(client
        .policy_facts("arn:aws:iam::123456789012:policy/Denied")
        .await
        .is_err());
}

#[tokio::test]
async fn rows_not_read_in_time_are_late_and_the_rest_still_read() {
    let rows: Vec<String> = (0..20).map(|i| i.to_string()).collect();
    let timeout = std::time::Duration::from_millis(200);
    let read = per_row(
        &rows,
        timeout,
        |row| async move {
            if row == "3" {
                // Holds the read past the deadline.
                tokio::time::sleep(timeout * 10).await;
            }
            Ok::<_, String>(row.to_string())
        },
        || Err("late".to_string()),
    )
    .await;
    assert_eq!(read.len(), 20);
    assert_eq!(read[3], Err("late".into()));
    assert_eq!(read[0], Ok("0".into()));
    // Rows read while the slow one waited are kept.
    assert_eq!(read[10], Ok("10".into()));
}
