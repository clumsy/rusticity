//! The tabs of an IAM user, role or group page, each read on its own: a
//! failed read is that tab's error, never an empty tab.
use super::{sdk_error, utc, IamClient, PolicyFacts, UserCredentials};
use chrono::{DateTime, Utc};
use std::time::Duration;

/// Bound on the Access Advisor job: IAM builds the report in seconds.
const JOB_TIMEOUT: Duration = Duration::from_secs(30);
const JOB_POLL: Duration = Duration::from_secs(1);
/// Bound on the per-member reads of a group page.
const MEMBERS_TIMEOUT: Duration = Duration::from_secs(45);
/// ListPoliciesGrantingServiceAccess takes at most 200 namespaces a call.
const NAMESPACES_PER_CALL: usize = 200;

/// A policy on a page: managed (with what GetPolicy reads) or inline.
#[derive(Debug, Clone, PartialEq)]
pub struct PagePolicy {
    pub name: String,
    /// The ARN of a managed policy; None for an inline one.
    pub arn: Option<String>,
    /// GetPolicy of a managed policy; None for an inline one.
    pub facts: Option<Result<PolicyFacts, String>>,
    /// The group a user has the policy through; None when attached to the
    /// user, role or group itself.
    pub via_group: Option<String>,
}

/// A group of a user, and the managed policies attached to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Membership {
    pub group: String,
    pub attached: Result<Vec<String>, String>,
}

/// A member of a group.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub name: String,
    pub created: Option<DateTime<Utc>>,
    /// The last console sign-in, when IAM has one.
    pub signed_in: Option<DateTime<Utc>>,
}

/// What the Details pane of a user adds to its list row.
#[derive(Debug, Clone, PartialEq)]
pub struct UserSummary {
    /// The ARN of the permissions boundary; empty when none is set.
    pub boundary: String,
    /// The last console sign-in.
    pub signed_in: Option<DateTime<Utc>>,
}

/// What the Details pane and Trust relationships of a role read with GetRole.
#[derive(Debug, Clone, PartialEq)]
pub struct RoleSummary {
    /// The trust policy, pretty JSON.
    pub trust: Result<String, String>,
    pub last_used: Option<DateTime<Utc>>,
    /// The Region of the last use.
    pub last_used_region: String,
    /// The ARN of the permissions boundary; empty when none is set.
    pub boundary: String,
}

/// One security credential of a user: metadata only, never a secret.
#[derive(Debug, Clone, PartialEq)]
pub struct Credential {
    /// `Console password`, `MFA device`, `Access key`, `SSH public key`,
    /// `Service-specific credential` or `Signing certificate`.
    pub kind: &'static str,
    /// The device serial number, key ID, service user name or certificate ID.
    pub id: String,
    /// `Active`, `Inactive`, `Expired`, `Enabled`, `Disabled`; empty for a
    /// device.
    pub status: String,
    pub created: Option<DateTime<Utc>>,
    pub last_used: Option<DateTime<Utc>>,
    pub last_used_region: String,
    pub last_used_service: String,
}

/// A kind of credential read, or the reason it could not be.
#[derive(Debug, Clone, PartialEq)]
pub enum CredentialRead {
    Found(Credential),
    Failed { kind: &'static str, error: String },
}

/// A service the entity may use, from the Access Advisor report.
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceAccess {
    pub name: String,
    pub namespace: String,
    /// None: not used in the tracking period.
    pub last_accessed: Option<DateTime<Utc>>,
    /// The policies that grant access to it.
    pub policies: Vec<String>,
}

/// Where a policy document is: a managed policy, or one embedded in a user,
/// role or group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicySource {
    Managed(String),
    UserInline { user: String, policy: String },
    RoleInline { role: String, policy: String },
    GroupInline { group: String, policy: String },
}

fn names_of(policies: &[aws_sdk_iam::types::AttachedPolicy]) -> Vec<(String, String)> {
    policies
        .iter()
        .filter_map(|p| Some((p.policy_name()?.to_string(), p.policy_arn()?.to_string())))
        .collect()
}

fn boundary(attached: Option<&aws_sdk_iam::types::AttachedPermissionsBoundary>) -> String {
    attached
        .and_then(|b| b.permissions_boundary_arn())
        .unwrap_or_default()
        .to_string()
}

fn empty() -> Credential {
    Credential {
        kind: "",
        id: String::new(),
        status: String::new(),
        created: None,
        last_used: None,
        last_used_region: String::new(),
        last_used_service: String::new(),
    }
}

fn failed<E, R>(kind: &'static str, error: aws_sdk_iam::error::SdkError<E, R>) -> CredentialRead
where
    E: std::error::Error + 'static,
    R: std::fmt::Debug,
{
    CredentialRead::Failed {
        kind,
        error: sdk_error(error),
    }
}

fn pretty(document: &str) -> Result<String, String> {
    let decoded = percent_encoding::percent_decode_str(document)
        .decode_utf8()
        .map_err(|e| format!("Failed to decode policy: {e}"))?;
    let json: serde_json::Value =
        serde_json::from_str(&decoded).map_err(|e| format!("Failed to parse policy JSON: {e}"))?;
    serde_json::to_string_pretty(&json).map_err(|e| format!("Failed to format policy JSON: {e}"))
}

impl IamClient {
    /// Managed policies (name, ARN) attached to a user.
    async fn attached_user_policies(&self, user: &str) -> Result<Vec<(String, String)>, String> {
        let attached = self
            .config
            .iam_client()
            .list_attached_user_policies()
            .user_name(user)
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>()
            .await
            .map_err(sdk_error)?;
        Ok(names_of(&attached))
    }

    async fn user_policy_names(&self, user: &str) -> Result<Vec<String>, String> {
        self.config
            .iam_client()
            .list_user_policies()
            .user_name(user)
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>()
            .await
            .map_err(sdk_error)
    }

    async fn attached_group_policy_names(
        &self,
        group: &str,
    ) -> Result<Vec<(String, String)>, String> {
        let attached = self
            .config
            .iam_client()
            .list_attached_group_policies()
            .group_name(group)
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>()
            .await
            .map_err(sdk_error)?;
        Ok(names_of(&attached))
    }

    async fn group_policy_names(&self, group: &str) -> Result<Vec<String>, String> {
        self.config
            .iam_client()
            .list_group_policies()
            .group_name(group)
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>()
            .await
            .map_err(sdk_error)
    }

    /// The groups a user belongs to.
    pub async fn groups_of_user(&self, user: &str) -> Result<Vec<String>, String> {
        let groups = self
            .config
            .iam_client()
            .list_groups_for_user()
            .user_name(user)
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>()
            .await
            .map_err(sdk_error)?;
        Ok(groups.iter().map(|g| g.group_name().to_string()).collect())
    }

    /// Managed policies with GetPolicy, then inline ones, `via` a group or not.
    async fn page_policies(
        &self,
        managed: Vec<(String, String)>,
        inline: Vec<String>,
        via_group: Option<&str>,
    ) -> Vec<PagePolicy> {
        let mut policies = Vec::with_capacity(managed.len() + inline.len());
        for (name, arn) in managed {
            let facts = self.policy_facts(&arn).await;
            policies.push(PagePolicy {
                name,
                arn: Some(arn),
                facts: Some(facts),
                via_group: via_group.map(str::to_string),
            });
        }
        policies.extend(inline.into_iter().map(|name| PagePolicy {
            name,
            arn: None,
            facts: None,
            via_group: via_group.map(str::to_string),
        }));
        policies
    }

    /// The Permissions tab of a user: the policies attached to the user,
    /// then those of each of its groups, as the console lists them.
    pub async fn user_policies(&self, user: &str) -> Result<Vec<PagePolicy>, String> {
        let managed = self.attached_user_policies(user).await?;
        let inline = self.user_policy_names(user).await?;
        let mut policies = self.page_policies(managed, inline, None).await;
        for group in self.groups_of_user(user).await? {
            let managed = self.attached_group_policy_names(&group).await?;
            let inline = self.group_policy_names(&group).await?;
            policies.extend(self.page_policies(managed, inline, Some(&group)).await);
        }
        Ok(policies)
    }

    /// The Permissions tab of a role.
    pub async fn role_policies(&self, role: &str) -> Result<Vec<PagePolicy>, String> {
        let managed = self
            .config
            .iam_client()
            .list_attached_role_policies()
            .role_name(role)
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>()
            .await
            .map_err(sdk_error)?;
        let inline = self
            .config
            .iam_client()
            .list_role_policies()
            .role_name(role)
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>()
            .await
            .map_err(sdk_error)?;
        Ok(self.page_policies(names_of(&managed), inline, None).await)
    }

    /// The Permissions tab of a group.
    pub async fn group_policies(&self, group: &str) -> Result<Vec<PagePolicy>, String> {
        let managed = self.attached_group_policy_names(group).await?;
        let inline = self.group_policy_names(group).await?;
        Ok(self.page_policies(managed, inline, None).await)
    }

    /// The Groups tab of a user: each group and its attached policies.
    pub async fn user_memberships(&self, user: &str) -> Result<Vec<Membership>, String> {
        let mut memberships = Vec::new();
        for group in self.groups_of_user(user).await? {
            let attached = self
                .attached_group_policy_names(&group)
                .await
                .map(|policies| policies.into_iter().map(|(name, _)| name).collect());
            memberships.push(Membership { group, attached });
        }
        Ok(memberships)
    }

    /// The Users tab of a group: every member, over all GetGroup pages.
    pub async fn group_members(&self, group: &str) -> Result<Vec<Member>, String> {
        let users = self
            .config
            .iam_client()
            .get_group()
            .group_name(group)
            .max_items(1000)
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>()
            .await
            .map_err(sdk_error)?;
        Ok(users
            .iter()
            .map(|u| Member {
                name: u.user_name().to_string(),
                created: utc(u.create_date()),
                signed_in: u.password_last_used().and_then(utc),
            })
            .collect())
    }

    /// What each member of a group signs in with, in order: the groups and
    /// last activity of its Users tab. Bound well under the page read, so a
    /// large group leaves the rest of the page standing.
    pub async fn member_credentials(&self, users: &[String]) -> Vec<UserCredentials> {
        let client = self.config.iam_client();
        super::per_row(
            users,
            MEMBERS_TIMEOUT,
            |user| {
                let client = client.clone();
                async move { super::user_credentials(&client, user).await }
            },
            || UserCredentials::failed("read timed out"),
        )
        .await
    }

    /// The permissions boundary and last console sign-in of a user: GetUser.
    pub async fn user_summary(&self, user: &str) -> Result<UserSummary, String> {
        let out = self
            .config
            .iam_client()
            .get_user()
            .user_name(user)
            .send()
            .await
            .map_err(sdk_error)?;
        let user = out.user().ok_or("GetUser returned no user")?;
        Ok(UserSummary {
            boundary: boundary(user.permissions_boundary()),
            signed_in: user.password_last_used().and_then(utc),
        })
    }

    /// The metadata of every credential of a user: the console password,
    /// MFA devices, access keys, SSH public keys, service-specific
    /// credentials and signing certificates. A kind that cannot be read is a
    /// row of its own saying why; nothing secret is read.
    pub async fn security_credentials(&self, user: &str) -> Vec<CredentialRead> {
        let client = self.config.iam_client();
        let (profile, summary, mfa, keys, ssh, service, certs) = tokio::join!(
            client.get_login_profile().user_name(user).send(),
            self.user_summary(user),
            client.list_mfa_devices().user_name(user).send(),
            client.list_access_keys().user_name(user).send(),
            client.list_ssh_public_keys().user_name(user).send(),
            client
                .list_service_specific_credentials()
                .user_name(user)
                .send(),
            client.list_signing_certificates().user_name(user).send(),
        );
        let mut read = Vec::new();
        let signed_in = summary.as_ref().ok().and_then(|s| s.signed_in);
        match profile {
            Ok(out) => read.push(CredentialRead::Found(Credential {
                kind: "Console password",
                id: String::new(),
                status: if out
                    .login_profile()
                    .is_some_and(|p| p.password_reset_required())
                {
                    "Enabled, reset required".into()
                } else {
                    "Enabled".into()
                },
                created: out.login_profile().and_then(|p| utc(p.create_date())),
                last_used: signed_in,
                ..empty()
            })),
            Err(error)
                if error
                    .as_service_error()
                    .is_some_and(|e| e.is_no_such_entity_exception()) =>
            {
                read.push(CredentialRead::Found(Credential {
                    kind: "Console password",
                    status: "Disabled".into(),
                    last_used: signed_in,
                    ..empty()
                }));
            }
            Err(error) => read.push(failed("Console password", error)),
        }
        match mfa {
            Ok(out) => read.extend(out.mfa_devices().iter().map(|d| {
                CredentialRead::Found(Credential {
                    kind: "MFA device",
                    id: d.serial_number().to_string(),
                    created: utc(d.enable_date()),
                    ..empty()
                })
            })),
            Err(error) => read.push(failed("MFA device", error)),
        }
        match keys {
            Ok(out) => {
                for key in out.access_key_metadata() {
                    let id = key.access_key_id().unwrap_or_default().to_string();
                    let used = client
                        .get_access_key_last_used()
                        .access_key_id(&id)
                        .send()
                        .await;
                    let used = used.as_ref().ok().and_then(|u| u.access_key_last_used());
                    // IAM words a key never used `N/A`.
                    let known = |text: Option<&str>| {
                        text.filter(|t| *t != "N/A").unwrap_or_default().to_string()
                    };
                    read.push(CredentialRead::Found(Credential {
                        kind: "Access key",
                        status: key.status().map(|s| s.as_str().into()).unwrap_or_default(),
                        created: key.create_date().and_then(utc),
                        last_used: used.and_then(|u| u.last_used_date()).and_then(utc),
                        last_used_region: known(used.map(|u| u.region())),
                        last_used_service: known(used.map(|u| u.service_name())),
                        id,
                    }));
                }
            }
            Err(error) => read.push(failed("Access key", error)),
        }
        match ssh {
            Ok(out) => read.extend(out.ssh_public_keys().iter().map(|k| {
                CredentialRead::Found(Credential {
                    kind: "SSH public key",
                    id: k.ssh_public_key_id().to_string(),
                    status: k.status().as_str().into(),
                    created: utc(k.upload_date()),
                    ..empty()
                })
            })),
            Err(error) => read.push(failed("SSH public key", error)),
        }
        match service {
            Ok(out) => read.extend(out.service_specific_credentials().iter().map(|c| {
                CredentialRead::Found(Credential {
                    kind: "Service-specific credential",
                    id: format!("{} ({})", c.service_user_name(), c.service_name()),
                    status: c.status().as_str().into(),
                    created: utc(c.create_date()),
                    ..empty()
                })
            })),
            Err(error) => read.push(failed("Service-specific credential", error)),
        }
        match certs {
            Ok(out) => read.extend(out.certificates().iter().map(|c| {
                CredentialRead::Found(Credential {
                    kind: "Signing certificate",
                    id: c.certificate_id().to_string(),
                    status: c.status().as_str().into(),
                    created: c.upload_date().and_then(utc),
                    ..empty()
                })
            })),
            Err(error) => read.push(failed("Signing certificate", error)),
        }
        read
    }

    /// GetRole: the trust policy, last use and permissions boundary.
    pub async fn role_summary(&self, role: &str) -> Result<RoleSummary, String> {
        let out = self
            .config
            .iam_client()
            .get_role()
            .role_name(role)
            .send()
            .await
            .map_err(sdk_error)?;
        let role = out.role().ok_or("GetRole returned no role")?;
        let used = role.role_last_used();
        Ok(RoleSummary {
            trust: role
                .assume_role_policy_document()
                .ok_or_else(|| "No assume role policy document found".to_string())
                .and_then(pretty),
            last_used: used.and_then(|u| u.last_used_date()).and_then(utc),
            last_used_region: used
                .and_then(|u| u.region())
                .unwrap_or_default()
                .to_string(),
            boundary: boundary(role.permissions_boundary()),
        })
    }

    /// The ARN of each instance profile the role is in.
    pub async fn instance_profiles_of_role(&self, role: &str) -> Result<Vec<String>, String> {
        let profiles = self
            .config
            .iam_client()
            .list_instance_profiles_for_role()
            .role_name(role)
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>()
            .await
            .map_err(sdk_error)?;
        Ok(profiles.iter().map(|p| p.arn().to_string()).collect())
    }

    /// The services `arn` may use and when it last used each: the Access
    /// Advisor report, which IAM builds as a job the console starts too.
    pub async fn last_accessed(&self, arn: &str) -> Result<Vec<ServiceAccess>, String> {
        let client = self.config.iam_client();
        let job = client
            .generate_service_last_accessed_details()
            .arn(arn)
            .granularity(aws_sdk_iam::types::AccessAdvisorUsageGranularityType::ServiceLevel)
            .send()
            .await
            .map_err(sdk_error)?;
        let job_id = job
            .job_id()
            .ok_or("GenerateServiceLastAccessedDetails returned no job")?
            .to_string();
        let deadline = tokio::time::Instant::now() + JOB_TIMEOUT;
        let mut services = Vec::new();
        let mut marker: Option<String> = None;
        loop {
            let page = client
                .get_service_last_accessed_details()
                .job_id(&job_id)
                .max_items(1000)
                .set_marker(marker.clone())
                .send()
                .await
                .map_err(sdk_error)?;
            match page.job_status() {
                aws_sdk_iam::types::JobStatusType::Completed => {}
                aws_sdk_iam::types::JobStatusType::Failed => {
                    return Err(page
                        .error()
                        .map(|e| e.message().to_string())
                        .unwrap_or_else(|| "The Access Advisor report failed".into()));
                }
                _ => {
                    if tokio::time::Instant::now() >= deadline {
                        return Err(format!(
                            "The Access Advisor report was not ready after {}s",
                            JOB_TIMEOUT.as_secs()
                        ));
                    }
                    tokio::time::sleep(JOB_POLL).await;
                    continue;
                }
            }
            services.extend(page.services_last_accessed().iter().map(|s| ServiceAccess {
                name: s.service_name().to_string(),
                namespace: s.service_namespace().to_string(),
                last_accessed: s.last_authenticated().and_then(utc),
                policies: Vec::new(),
            }));
            match page.marker().filter(|_| page.is_truncated()) {
                Some(next) => marker = Some(next.to_string()),
                None => break,
            }
        }
        let namespaces: Vec<String> = services.iter().map(|s| s.namespace.clone()).collect();
        for chunk in namespaces.chunks(NAMESPACES_PER_CALL) {
            let mut marker: Option<String> = None;
            loop {
                let page = client
                    .list_policies_granting_service_access()
                    .arn(arn)
                    .set_service_namespaces(Some(chunk.to_vec()))
                    .set_marker(marker.clone())
                    .send()
                    .await
                    .map_err(sdk_error)?;
                for entry in page.policies_granting_service_access() {
                    let Some(namespace) = entry.service_namespace() else {
                        continue;
                    };
                    for service in services.iter_mut().filter(|s| s.namespace == namespace) {
                        for policy in entry.policies() {
                            let name = policy.policy_name().to_string();
                            if !service.policies.contains(&name) {
                                service.policies.push(name);
                            }
                        }
                    }
                }
                match page.marker().filter(|_| page.is_truncated()) {
                    Some(next) => marker = Some(next.to_string()),
                    None => break,
                }
            }
        }
        Ok(services)
    }

    /// A policy document, pretty JSON.
    pub async fn policy_document(&self, source: &PolicySource) -> Result<String, String> {
        let client = self.config.iam_client();
        match source {
            PolicySource::Managed(arn) => self.get_policy_version(arn).await,
            PolicySource::RoleInline { role, policy } => self.get_role_policy(role, policy).await,
            PolicySource::UserInline { user, policy } => {
                let out = client
                    .get_user_policy()
                    .user_name(user)
                    .policy_name(policy)
                    .send()
                    .await
                    .map_err(sdk_error)?;
                pretty(out.policy_document())
            }
            PolicySource::GroupInline { group, policy } => {
                let out = client
                    .get_group_policy()
                    .group_name(group)
                    .policy_name(policy)
                    .send()
                    .await
                    .map_err(sdk_error)?;
                pretty(out.policy_document())
            }
        }
    }
}

#[cfg(test)]
mod tests;
