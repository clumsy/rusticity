//! The tabs of an IAM user, role or group page, each read on its own: a
//! failed read is that tab's error, never an empty tab.
use super::{sdk_error, utc, IamClient, PolicyFacts};
use chrono::{DateTime, Utc};
use std::time::Duration;

/// Bound on the Access Advisor job: IAM builds the report in seconds.
const JOB_TIMEOUT: Duration = Duration::from_secs(30);
const JOB_POLL: Duration = Duration::from_secs(1);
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
            })
            .collect())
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
