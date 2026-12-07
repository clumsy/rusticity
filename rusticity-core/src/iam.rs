use crate::config::AwsConfig;
use chrono::{DateTime, Utc};
use futures::stream::{self, StreamExt};
use std::future::Future;
use std::time::Duration;

/// Rows whose extra reads run at once: IAM throttles near 80 requests a
/// second, and 901 GetRole reads took 11 s at eight in flight.
const ROW_CONCURRENCY: usize = 8;

/// Bound on the extra reads of one list. A row not read by then has each
/// of its values unavailable, and the list still shows.
pub const ROW_READS_TIMEOUT: Duration = Duration::from_secs(90);

/// An IAM timestamp in UTC.
pub fn utc(time: &aws_sdk_iam::primitives::DateTime) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp(time.secs(), time.subsec_nanos())
}

/// An access key of a user: what ListAccessKeys returns and, from
/// GetAccessKeyLastUsed, when it was last used (None: never, or no data).
#[derive(Debug, Clone, PartialEq)]
pub struct AccessKey {
    pub id: String,
    pub active: bool,
    pub created: Option<DateTime<Utc>>,
    pub last_used: Result<Option<DateTime<Utc>>, String>,
}

/// What a user signs in with. Each part is read on its own: an Err is that
/// read failing or running out of time, never an empty value.
#[derive(Debug, Clone, PartialEq)]
pub struct UserCredentials {
    pub groups: Result<Vec<String>, String>,
    /// MFA device serial numbers: the device ARN, but for a hardware token.
    pub mfa_devices: Result<Vec<String>, String>,
    pub access_keys: Result<Vec<AccessKey>, String>,
    /// Whether the user has a console password (a login profile).
    pub console_access: Result<bool, String>,
}

impl UserCredentials {
    fn failed(error: &str) -> Self {
        Self {
            groups: Err(error.into()),
            mfa_devices: Err(error.into()),
            access_keys: Err(error.into()),
            console_access: Err(error.into()),
        }
    }
}

/// A user group as GetGroup and its policy lists read it.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupFacts {
    pub users: Result<usize, String>,
    /// Whether any policy is attached to the group or embedded in it.
    pub permissions: Result<bool, String>,
}

/// A managed policy as GetPolicy reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct PolicyFacts {
    pub description: String,
    pub attachments: i32,
    pub created: Option<DateTime<Utc>>,
    pub updated: Option<DateTime<Utc>>,
}

fn sdk_error<E, R>(error: aws_sdk_iam::error::SdkError<E, R>) -> String
where
    E: std::error::Error + 'static,
    R: std::fmt::Debug,
{
    aws_sdk_iam::error::DisplayErrorContext(error).to_string()
}

fn timed_out() -> String {
    format!("read timed out after {}s", ROW_READS_TIMEOUT.as_secs())
}

/// `read` for each of `rows`, in order, eight at a time, all within
/// `timeout`; a row not read in time gets `late`.
async fn per_row<'a, T, F>(
    rows: &'a [String],
    timeout: Duration,
    read: impl Fn(&'a str) -> F,
    late: impl Fn() -> T,
) -> Vec<T>
where
    F: Future<Output = T> + 'a,
{
    let deadline = tokio::time::Instant::now() + timeout;
    // Built up front, so the stream holds the reads only, not a closure
    // over a borrowed row (a list read must be a Send future).
    let reads: Vec<_> = rows
        .iter()
        .map(|row| tokio::time::timeout_at(deadline, read(row)))
        .collect();
    stream::iter(reads)
        .buffered(ROW_CONCURRENCY)
        .map(|read| read.unwrap_or_else(|_| late()))
        .collect()
        .await
}

pub struct IamClient {
    config: AwsConfig,
}

impl IamClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    pub async fn list_users(&self) -> Result<Vec<aws_sdk_iam::types::User>, String> {
        self.config
            .iam_client()
            .list_users()
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>()
            .await
            .map_err(|e| format!("Failed to list users: {}", e))
    }

    pub async fn list_roles(&self) -> Result<Vec<aws_sdk_iam::types::Role>, String> {
        self.config
            .iam_client()
            .list_roles()
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>()
            .await
            .map_err(|e| format!("Failed to list roles: {}", e))
    }

    pub async fn list_groups(&self) -> Result<Vec<aws_sdk_iam::types::Group>, String> {
        self.config
            .iam_client()
            .list_groups()
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>()
            .await
            .map_err(|e| format!("Failed to list groups: {}", e))
    }

    pub async fn list_attached_role_policies(
        &self,
        role_name: &str,
    ) -> Result<Vec<aws_sdk_iam::types::AttachedPolicy>, String> {
        let client = self.config.iam_client();

        let response = client
            .list_attached_role_policies()
            .role_name(role_name)
            .send()
            .await
            .map_err(|e| format!("Failed to list attached role policies: {}", e))?;

        Ok(response.attached_policies.unwrap_or_default())
    }

    pub async fn list_attached_group_policies(
        &self,
        group_name: &str,
    ) -> Result<Vec<aws_sdk_iam::types::AttachedPolicy>, String> {
        let client = self.config.iam_client();

        let response = client
            .list_attached_group_policies()
            .group_name(group_name)
            .send()
            .await
            .map_err(|e| format!("Failed to list attached group policies: {}", e))?;

        Ok(response.attached_policies.unwrap_or_default())
    }

    pub async fn list_role_policies(&self, role_name: &str) -> Result<Vec<String>, String> {
        let client = self.config.iam_client();

        let response = client
            .list_role_policies()
            .role_name(role_name)
            .send()
            .await
            .map_err(|e| format!("Failed to list role policies: {}", e))?;

        Ok(response.policy_names)
    }

    /// What each user signs in with, in order (see `UserCredentials`).
    pub async fn user_credentials(&self, users: &[String]) -> Vec<UserCredentials> {
        let client = self.config.iam_client();
        per_row(
            users,
            ROW_READS_TIMEOUT,
            |user| {
                let client = client.clone();
                async move { user_credentials(&client, user).await }
            },
            || UserCredentials::failed(&timed_out()),
        )
        .await
    }

    /// When each role was last used, in order: one GetRole a role, as
    /// ListRoles leaves RoleLastUsed out. None: not used in the period IAM
    /// tracks.
    pub async fn roles_last_used(
        &self,
        roles: &[String],
    ) -> Vec<Result<Option<DateTime<Utc>>, String>> {
        let client = self.config.iam_client();
        per_row(
            roles,
            ROW_READS_TIMEOUT,
            |role| {
                let client = client.clone();
                async move {
                    let out = client
                        .get_role()
                        .role_name(role)
                        .send()
                        .await
                        .map_err(sdk_error)?;
                    Ok(out
                        .role()
                        .and_then(|role| role.role_last_used())
                        .and_then(|used| used.last_used_date())
                        .and_then(utc))
                }
            },
            || Err(timed_out()),
        )
        .await
    }

    /// The members and policies of each group, in order (see `GroupFacts`).
    pub async fn group_facts(&self, groups: &[String]) -> Vec<GroupFacts> {
        let client = self.config.iam_client();
        per_row(
            groups,
            ROW_READS_TIMEOUT,
            |group| {
                let client = client.clone();
                async move { group_facts(&client, group).await }
            },
            || GroupFacts {
                users: Err(timed_out()),
                permissions: Err(timed_out()),
            },
        )
        .await
    }

    pub async fn get_group_users(
        &self,
        group_name: &str,
    ) -> Result<Vec<aws_sdk_iam::types::User>, String> {
        let client = self.config.iam_client();

        let response = client
            .get_group()
            .group_name(group_name)
            .send()
            .await
            .map_err(|e| format!("Failed to get group users: {}", e))?;

        Ok(response.users)
    }

    pub async fn list_group_policies(&self, group_name: &str) -> Result<Vec<String>, String> {
        let client = self.config.iam_client();

        let response = client
            .list_group_policies()
            .group_name(group_name)
            .send()
            .await
            .map_err(|e| format!("Failed to list group policies: {}", e))?;

        Ok(response.policy_names)
    }

    pub async fn get_role_policy(
        &self,
        role_name: &str,
        policy_name: &str,
    ) -> Result<String, String> {
        let client = self.config.iam_client();

        let response = client
            .get_role_policy()
            .role_name(role_name)
            .policy_name(policy_name)
            .send()
            .await
            .map_err(|e| format!("Failed to get role policy: {}", e))?;

        let policy_document = response.policy_document();

        // URL decode and pretty print JSON
        let decoded = percent_encoding::percent_decode_str(policy_document)
            .decode_utf8()
            .map_err(|e| format!("Failed to decode policy: {}", e))?;

        let json: serde_json::Value = serde_json::from_str(&decoded)
            .map_err(|e| format!("Failed to parse policy JSON: {}", e))?;

        serde_json::to_string_pretty(&json)
            .map_err(|e| format!("Failed to format policy JSON: {}", e))
    }

    pub async fn get_policy_version(&self, policy_arn: &str) -> Result<String, String> {
        let client = self.config.iam_client();

        // Get the policy to find the default version
        let policy_response = client
            .get_policy()
            .policy_arn(policy_arn)
            .send()
            .await
            .map_err(|e| format!("Failed to get policy: {}", e))?;

        let default_version = policy_response
            .policy()
            .and_then(|p| p.default_version_id())
            .ok_or_else(|| "No default version found".to_string())?;

        // Get the policy version document
        let version_response = client
            .get_policy_version()
            .policy_arn(policy_arn)
            .version_id(default_version)
            .send()
            .await
            .map_err(|e| format!("Failed to get policy version: {}", e))?;

        let policy_document = version_response
            .policy_version()
            .and_then(|v| v.document())
            .ok_or_else(|| "No policy document found".to_string())?;

        // URL decode and pretty print JSON
        let decoded = percent_encoding::percent_decode_str(policy_document)
            .decode_utf8()
            .map_err(|e| format!("Failed to decode policy: {}", e))?;

        let json: serde_json::Value = serde_json::from_str(&decoded)
            .map_err(|e| format!("Failed to parse policy JSON: {}", e))?;

        serde_json::to_string_pretty(&json)
            .map_err(|e| format!("Failed to format policy JSON: {}", e))
    }

    pub async fn get_role(&self, role_name: &str) -> Result<String, String> {
        let client = self.config.iam_client();

        let response = client
            .get_role()
            .role_name(role_name)
            .send()
            .await
            .map_err(|e| format!("Failed to get role: {}", e))?;

        let assume_role_policy = response
            .role()
            .and_then(|r| r.assume_role_policy_document())
            .ok_or_else(|| "No assume role policy document found".to_string())?;

        // URL decode and pretty print JSON
        let decoded = percent_encoding::percent_decode_str(assume_role_policy)
            .decode_utf8()
            .map_err(|e| format!("Failed to decode policy: {}", e))?;

        let json: serde_json::Value = serde_json::from_str(&decoded)
            .map_err(|e| format!("Failed to parse policy JSON: {}", e))?;

        serde_json::to_string_pretty(&json)
            .map_err(|e| format!("Failed to format policy JSON: {}", e))
    }

    pub async fn list_role_tags(&self, role_name: &str) -> Result<Vec<(String, String)>, String> {
        let client = self.config.iam_client();

        let response = client
            .list_role_tags()
            .role_name(role_name)
            .send()
            .await
            .map_err(|e| format!("Failed to list role tags: {}", e))?;

        Ok(response
            .tags()
            .iter()
            .map(|t| (t.key().to_string(), t.value().to_string()))
            .collect())
    }

    pub async fn list_user_tags(&self, user_name: &str) -> Result<Vec<(String, String)>, String> {
        let client = self.config.iam_client();

        let response = client
            .list_user_tags()
            .user_name(user_name)
            .send()
            .await
            .map_err(|e| format!("Failed to list user tags: {}", e))?;

        Ok(response
            .tags()
            .iter()
            .map(|t| (t.key().to_string(), t.value().to_string()))
            .collect())
    }

    /// A managed policy as GetPolicy reads it.
    pub async fn policy_facts(&self, policy_arn: &str) -> Result<PolicyFacts, String> {
        let out = self
            .config
            .iam_client()
            .get_policy()
            .policy_arn(policy_arn)
            .send()
            .await
            .map_err(sdk_error)?;
        let policy = out
            .policy()
            .ok_or_else(|| format!("GetPolicy returned no policy for {policy_arn}"))?;
        Ok(PolicyFacts {
            description: policy.description().unwrap_or_default().to_string(),
            attachments: policy.attachment_count().unwrap_or_default(),
            created: policy.create_date().and_then(utc),
            updated: policy.update_date().and_then(utc),
        })
    }
}

/// One read after another, so eight users at a time keep eight in flight.
async fn user_credentials(client: &aws_sdk_iam::Client, user: &str) -> UserCredentials {
    let groups = client
        .list_groups_for_user()
        .user_name(user)
        .into_paginator()
        .items()
        .send()
        .collect::<Result<Vec<_>, _>>()
        .await
        .map(|groups| {
            groups
                .iter()
                .map(|group| group.group_name().to_string())
                .collect()
        })
        .map_err(sdk_error);
    let mfa_devices = client
        .list_mfa_devices()
        .user_name(user)
        .into_paginator()
        .items()
        .send()
        .collect::<Result<Vec<_>, _>>()
        .await
        .map(|devices| {
            devices
                .iter()
                .map(|device| device.serial_number().to_string())
                .collect()
        })
        .map_err(sdk_error);
    let access_keys = match client
        .list_access_keys()
        .user_name(user)
        .into_paginator()
        .items()
        .send()
        .collect::<Result<Vec<_>, _>>()
        .await
    {
        Ok(keys) => {
            let mut read = Vec::with_capacity(keys.len());
            for key in keys {
                let id = key.access_key_id().unwrap_or_default().to_string();
                let last_used = client
                    .get_access_key_last_used()
                    .access_key_id(&id)
                    .send()
                    .await
                    .map(|out| {
                        out.access_key_last_used()
                            .and_then(|used| used.last_used_date())
                            .and_then(utc)
                    })
                    .map_err(sdk_error);
                read.push(AccessKey {
                    active: key.status() == Some(&aws_sdk_iam::types::StatusType::Active),
                    created: key.create_date().and_then(utc),
                    id,
                    last_used,
                });
            }
            Ok(read)
        }
        Err(error) => Err(sdk_error(error)),
    };
    let console_access = match client.get_login_profile().user_name(user).send().await {
        Ok(_) => Ok(true),
        Err(error)
            if error
                .as_service_error()
                .is_some_and(|e| e.is_no_such_entity_exception()) =>
        {
            Ok(false)
        }
        Err(error) => Err(sdk_error(error)),
    };
    UserCredentials {
        groups,
        mfa_devices,
        access_keys,
        console_access,
    }
}

async fn group_facts(client: &aws_sdk_iam::Client, group: &str) -> GroupFacts {
    let users = client
        .get_group()
        .group_name(group)
        .max_items(1000)
        .into_paginator()
        .items()
        .send()
        .collect::<Result<Vec<_>, _>>()
        .await
        .map(|users| users.len())
        .map_err(sdk_error);
    let attached = client
        .list_attached_group_policies()
        .group_name(group)
        .max_items(1)
        .send()
        .await
        .map(|out| !out.attached_policies().is_empty())
        .map_err(sdk_error);
    // Only when no managed policy is attached does an inline one decide.
    let permissions = match attached {
        Ok(false) => client
            .list_group_policies()
            .group_name(group)
            .max_items(1)
            .send()
            .await
            .map(|out| !out.policy_names().is_empty())
            .map_err(sdk_error),
        other => other,
    };
    GroupFacts { users, permissions }
}

#[cfg(test)]
mod tests;
