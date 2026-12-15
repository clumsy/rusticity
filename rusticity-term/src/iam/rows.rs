//! IAM list values from what was read. A failed or timed-out read shows
//! "Unavailable", never a value; "-" is a value read and absent.
use super::{GroupUser, IamUser, LastAccessedService, Policy, SecurityCredential, UserGroup};
use crate::common::format_optional_timestamp;
use chrono::{DateTime, Utc};
use rusticity_core::iam::page::{
    Credential, CredentialRead, Member, Membership, PolicySource, RoleSummary, ServiceAccess,
    UserSummary,
};
use rusticity_core::iam::{AccessKey, GroupFacts, PolicyFacts, UserCredentials};

pub(crate) const UNAVAILABLE: &str = "Unavailable";

/// What ListUsers returns for one user.
pub(crate) struct ListedUser {
    pub name: String,
    pub path: String,
    pub arn: String,
    pub created: Option<DateTime<Utc>>,
    /// PasswordLastUsed: the last console sign-in, when IAM has one.
    pub signed_in: Option<DateTime<Utc>>,
}

/// The users list row of `listed`, with what it signs in with as of `now`.
pub(crate) fn user(listed: ListedUser, read: &UserCredentials, now: DateTime<Utc>) -> IamUser {
    let keys = read.access_keys.as_deref().map_err(|_| ());
    IamUser {
        user_name: listed.name,
        path: listed.path,
        groups: shown(read.groups.as_deref().map_err(|_| ()), |groups| {
            if groups.is_empty() {
                "-".into()
            } else {
                groups.join(", ")
            }
        }),
        // The last console sign-in or access key use, whichever is later.
        last_activity: shown(
            keys.and_then(last_used)
                .map(|keys_used| listed.signed_in.max(keys_used)),
            format_optional_timestamp,
        ),
        mfa: shown(read.mfa_devices.as_deref().map_err(|_| ()), mfa),
        console_last_sign_in: format_optional_timestamp(listed.signed_in),
        access_key_id: shown(keys, key_ids),
        active_key_age: shown(keys, |keys| active_key_age(keys, now)),
        access_key_last_used: shown(keys.and_then(last_used), format_optional_timestamp),
        arn: listed.arn,
        creation_time: format_optional_timestamp(listed.created),
        console_access: match read.console_access {
            Ok(true) => "Enabled".into(),
            Ok(false) => "Disabled".into(),
            Err(_) => UNAVAILABLE.into(),
        },
    }
}

fn shown<T>(read: Result<T, ()>, text: impl FnOnce(T) -> String) -> String {
    read.map(text).unwrap_or_else(|()| UNAVAILABLE.into())
}

/// The latest use of any of `keys`; unknown when one could not be read.
fn last_used(keys: &[AccessKey]) -> Result<Option<DateTime<Utc>>, ()> {
    keys.iter()
        .try_fold(None, |latest, key| match key.last_used {
            Ok(used) => Ok(latest.max(used)),
            Err(_) => Err(()),
        })
}

/// The MFA column of the console: each device type, or None.
fn mfa(serials: &[String]) -> String {
    let mut kinds: Vec<&str> = Vec::new();
    for serial in serials {
        let kind = mfa_type(serial);
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    if kinds.is_empty() {
        "None".into()
    } else {
        kinds.join(", ")
    }
}

/// A virtual device or security key is known by its ARN, a hardware TOTP
/// token by the serial number on it.
fn mfa_type(serial: &str) -> &str {
    let Some(resource) = serial
        .strip_prefix("arn:")
        .and_then(|arn| arn.splitn(5, ':').nth(4))
    else {
        return "Hardware";
    };
    match resource.split('/').next().unwrap_or_default() {
        "mfa" => "Virtual",
        "u2f" => "Security key",
        "sms-mfa" => "SMS",
        other => other,
    }
}

/// `Active - AKIA...` for each key, as the console lists them.
fn key_ids(keys: &[AccessKey]) -> String {
    if keys.is_empty() {
        return "-".into();
    }
    keys.iter()
        .map(|key| {
            let status = if key.active { "Active" } else { "Inactive" };
            format!("{status} - {}", key.id)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Days since the oldest active key was created.
fn active_key_age(keys: &[AccessKey], now: DateTime<Utc>) -> String {
    keys.iter()
        .filter(|key| key.active)
        .filter_map(|key| key.created)
        .min()
        .map(|created| {
            let days = (now - created).num_days().max(0);
            if days == 1 {
                "1 day".into()
            } else {
                format!("{days} days")
            }
        })
        .unwrap_or_else(|| "-".into())
}

/// The roles list Last activity, from GetRole.
pub(crate) fn role_last_activity(read: &Result<Option<DateTime<Utc>>, String>) -> String {
    match read {
        Ok(used) => format_optional_timestamp(*used),
        Err(_) => UNAVAILABLE.into(),
    }
}

/// The user groups list Users column.
pub(crate) fn group_users(read: &GroupFacts) -> String {
    match read.users {
        Ok(users) => users.to_string(),
        Err(_) => UNAVAILABLE.into(),
    }
}

/// The user groups list Permissions column.
pub(crate) fn group_permissions(read: &GroupFacts) -> String {
    match read.permissions {
        Ok(true) => "Defined".into(),
        Ok(false) => "Not defined".into(),
        Err(_) => UNAVAILABLE.into(),
    }
}

/// AWS owns the policies of the `aws` account; any other is the customer's.
pub(crate) fn policy_type(arn: &str) -> &'static str {
    if arn.split(':').nth(4) == Some("aws") {
        "AWS managed"
    } else {
        "Customer managed"
    }
}

/// A managed policy attached directly, as GetPolicy reads it.
pub(crate) fn managed_policy(name: &str, arn: &str, read: &Result<PolicyFacts, String>) -> Policy {
    let (description, attached_entities, creation_time, edited_time) = match read {
        Ok(facts) => (
            if facts.description.is_empty() {
                "-".into()
            } else {
                facts.description.clone()
            },
            facts.attachments.to_string(),
            format_optional_timestamp(facts.created),
            format_optional_timestamp(facts.updated),
        ),
        Err(_) => (
            UNAVAILABLE.into(),
            UNAVAILABLE.into(),
            UNAVAILABLE.into(),
            UNAVAILABLE.into(),
        ),
    };
    Policy {
        policy_name: name.into(),
        policy_type: policy_type(arn).into(),
        attached_via: "Direct".into(),
        attached_entities,
        description,
        creation_time,
        edited_time,
        policy_arn: Some(arn.into()),
        source: Some(PolicySource::Managed(arn.into())),
    }
}

/// An inline policy: it has no description, attachments or dates.
pub(crate) fn inline_policy(name: String) -> Policy {
    Policy {
        policy_name: name,
        policy_type: "Inline".into(),
        attached_via: "Direct".into(),
        attached_entities: "-".into(),
        description: "-".into(),
        creation_time: "-".into(),
        edited_time: "-".into(),
        policy_arn: None,
        source: None,
    }
}

/// The Last accessed of a service the entity has not used lately, as the
/// console says it.
pub(crate) const NOT_ACCESSED: &str = "Not accessed in the tracking period";

/// A Groups tab row of a user.
pub(crate) fn membership(read: &Membership) -> UserGroup {
    UserGroup {
        group_name: read.group.clone(),
        attached_policies: match &read.attached {
            Ok(names) if names.is_empty() => "-".into(),
            Ok(names) => names.join(", "),
            Err(_) => UNAVAILABLE.into(),
        },
    }
}

/// A Users tab row of a group: its groups and last activity as the Users
/// list shows them.
pub(crate) fn member(
    read: &Member,
    credentials: &UserCredentials,
    now: DateTime<Utc>,
) -> GroupUser {
    let listed = ListedUser {
        name: read.name.clone(),
        path: String::new(),
        arn: String::new(),
        created: read.created,
        signed_in: read.signed_in,
    };
    let row = user(listed, credentials, now);
    GroupUser {
        user_name: row.user_name,
        groups: row.groups,
        last_activity: row.last_activity,
        creation_time: format_optional_timestamp(read.created),
    }
}

/// The Details fields of a user that GetUser adds to its list row.
pub(crate) fn user_summary(read: &Result<UserSummary, String>) -> Vec<(&'static str, String)> {
    vec![(
        "Permissions boundary",
        match read {
            Ok(summary) => boundary(&summary.boundary),
            Err(_) => UNAVAILABLE.into(),
        },
    )]
}

/// The Details fields of a role that GetRole and the instance profiles add
/// to its list row.
pub(crate) fn role_summary(
    read: &Result<RoleSummary, String>,
    profiles: &Result<Vec<String>, String>,
) -> Vec<(&'static str, String)> {
    let last_activity = match read {
        Ok(RoleSummary {
            last_used: Some(used),
            last_used_region,
            ..
        }) if !last_used_region.is_empty() => {
            format!(
                "{} ({last_used_region})",
                crate::common::format_timestamp(used)
            )
        }
        Ok(summary) => format_optional_timestamp(summary.last_used),
        Err(_) => UNAVAILABLE.into(),
    };
    let profile = match profiles {
        Ok(arns) if arns.is_empty() => "-".into(),
        Ok(arns) => arns.join(", "),
        Err(_) => UNAVAILABLE.into(),
    };
    let permissions_boundary = match read {
        Ok(summary) => boundary(&summary.boundary),
        Err(_) => UNAVAILABLE.into(),
    };
    vec![
        ("Last activity", last_activity),
        ("Instance profile ARN", profile),
        ("Permissions boundary", permissions_boundary),
    ]
}

/// The console link that switches to a role, from its ARN; `-` when the ARN
/// is not one.
pub(crate) fn switch_role_link(arn: &str) -> String {
    let mut parts = arn.splitn(6, ':');
    let (Some("arn"), Some(partition), _, _, Some(account), Some(resource)) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return "-".into();
    };
    let host = match partition {
        "aws" => "signin.aws.amazon.com",
        "aws-cn" => "signin.amazonaws.cn",
        "aws-us-gov" => "signin.amazonaws-us-gov.com",
        _ => return "-".into(),
    };
    // `role/path/name`: the console link takes the name alone.
    let name = resource.rsplit('/').next().unwrap_or_default();
    if account.is_empty() || name.is_empty() {
        return "-".into();
    }
    format!(
        "https://{host}/switchrole?roleName={}&account={account}",
        urlencoding::encode(name)
    )
}

/// The ARN of a permissions boundary, `-` without one.
fn boundary(arn: &str) -> String {
    if arn.is_empty() {
        "-".into()
    } else {
        arn.to_string()
    }
}

/// A Security credentials row. A time never set is `-`.
pub(crate) fn credential(read: &CredentialRead) -> SecurityCredential {
    match read {
        CredentialRead::Found(c) => found_credential(c),
        CredentialRead::Failed { kind, error } => SecurityCredential {
            kind: (*kind).into(),
            identifier: format!("{UNAVAILABLE}: {error}"),
            status: UNAVAILABLE.into(),
            created: UNAVAILABLE.into(),
            last_used: UNAVAILABLE.into(),
            last_used_region: UNAVAILABLE.into(),
            last_used_service: UNAVAILABLE.into(),
        },
    }
}

fn found_credential(c: &Credential) -> SecurityCredential {
    let dash = |text: &str| {
        if text.is_empty() {
            "-".into()
        } else {
            text.to_string()
        }
    };
    SecurityCredential {
        kind: if c.kind == "MFA device" {
            format!("MFA device ({})", mfa_type(&c.id))
        } else {
            c.kind.into()
        },
        identifier: dash(&c.id),
        status: dash(&c.status),
        created: format_optional_timestamp(c.created),
        last_used: format_optional_timestamp(c.last_used),
        last_used_region: dash(&c.last_used_region),
        last_used_service: dash(&c.last_used_service),
    }
}

/// A Last accessed (Access Advisor) row.
pub(crate) fn service_access(read: &ServiceAccess) -> LastAccessedService {
    LastAccessedService {
        service: read.name.clone(),
        policies_granting: if read.policies.is_empty() {
            "-".into()
        } else {
            read.policies.join(", ")
        },
        last_accessed: read
            .last_accessed
            .map(|at| crate::common::format_timestamp(&at))
            .unwrap_or_else(|| NOT_ACCESSED.into()),
    }
}

#[cfg(test)]
mod tests;
