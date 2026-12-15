//! Read-only IAM managed policies, as the console Policies list and policy
//! page show them: ListPolicies Scope=All, every page; then one policy with
//! GetPolicy, the statements of its default version (GetPolicyVersion), the
//! entities it is attached to (ListEntitiesForPolicy, as a permissions
//! policy and as a permissions boundary), its versions (ListPolicyVersions)
//! and its tags (ListPolicyTags, none for an AWS managed policy), each part
//! failing on its own. Nothing is ever attached, detached or edited.
use super::IamClient;
use crate::call::{bounded, section};
use crate::pagination::every_page;
use crate::policy::Statement;
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};
use aws_sdk_iam::types::{Policy, PolicyScopeType, PolicyUsageType};

/// The pages read before a list stops.
const PAGES: usize = 500;
/// The most items IAM returns a page.
const PAGE_SIZE: i32 = 1000;

/// One managed policy, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManagedPolicy {
    pub name: String,
    pub id: String,
    pub arn: String,
    pub path: String,
    /// `v3`.
    pub default_version: String,
    /// How many users, groups and roles it is attached to as a permissions
    /// policy; None when not returned.
    pub attachments: Option<i32>,
    /// How many users and roles it bounds; None when not returned.
    pub boundaries: Option<i32>,
    /// Only GetPolicy returns it, so it is empty in the list.
    pub description: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub updated: String,
}

impl ManagedPolicy {
    /// An AWS managed policy: its ARN names the account `aws`.
    pub fn aws_managed(&self) -> bool {
        self.arn.contains(":iam::aws:policy/")
    }

    /// An AWS managed policy for a job function, under `/job-function/`.
    pub fn job_function(&self) -> bool {
        self.aws_managed() && self.path == "/job-function/"
    }
}

/// What an entity is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityKind {
    User,
    Group,
    Role,
}

/// One user, group or role a policy is attached to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entity {
    pub name: String,
    pub kind: EntityKind,
    /// Attached as a permissions boundary, not a permissions policy.
    pub boundary: bool,
}

/// One version of a policy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Version {
    /// `v3`.
    pub id: String,
    pub default: bool,
    pub created: String,
}

/// The page of one policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyDetail {
    pub policy: ManagedPolicy,
    /// The statements of the default version; the error alone when the
    /// read failed.
    pub statements: std::result::Result<Vec<Statement>, String>,
    /// Users, then groups, then roles, each by name.
    pub entities: std::result::Result<Vec<Entity>, String>,
    /// Newest first.
    pub versions: std::result::Result<Vec<Version>, String>,
    /// Sorted by key; none for an AWS managed policy.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

fn managed(p: &Policy) -> ManagedPolicy {
    ManagedPolicy {
        name: text(p.policy_name()),
        id: text(p.policy_id()),
        arn: text(p.arn()),
        path: text(p.path()),
        default_version: text(p.default_version_id()),
        attachments: p.attachment_count(),
        boundaries: p.permissions_boundary_usage_count(),
        description: text(p.description()),
        created: utc(p.create_date()),
        updated: utc(p.update_date()),
    }
}

/// `v12` after `v9`: the number, then the text.
fn version_number(id: &str) -> u64 {
    id.trim_start_matches('v').parse().unwrap_or_default()
}

impl IamClient {
    /// Every managed policy, AWS and customer managed, by name.
    pub async fn list_policies(&self) -> Result<Vec<ManagedPolicy>> {
        let client = self.config.iam_client();
        let what = "IAM ListPolicies";
        let mut rows: Vec<ManagedPolicy> = every_page(what, PAGES, anyhow::Error::msg, |marker| {
            let call = client
                .list_policies()
                .scope(PolicyScopeType::All)
                .max_items(PAGE_SIZE)
                .set_marker(marker)
                .send();
            async move {
                let page = bounded(what, call).await?;
                let next = page
                    .is_truncated()
                    .then(|| page.marker().map(str::to_string))
                    .flatten();
                Ok((page.policies().iter().map(managed).collect(), next))
            }
        })
        .await?;
        rows.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.arn.cmp(&b.arn)));
        Ok(rows)
    }

    /// The policy `arn`, read fresh.
    pub async fn policy(&self, arn: &str) -> Result<ManagedPolicy> {
        let call = self.config.iam_client().get_policy().policy_arn(arn).send();
        let out = bounded("IAM GetPolicy", call).await?;
        out.policy()
            .filter(|p| !p.policy_name().unwrap_or_default().is_empty())
            .map(managed)
            .ok_or_else(|| anyhow!("IAM policy not found or not accessible: {arn}"))
    }

    async fn statements(
        &self,
        arn: &str,
        version: &str,
    ) -> std::result::Result<Vec<Statement>, String> {
        let call = self
            .config
            .iam_client()
            .get_policy_version()
            .policy_arn(arn)
            .version_id(version)
            .send();
        let out = section("IAM GetPolicyVersion", call).await?;
        let document = out
            .policy_version()
            .and_then(|v| v.document())
            .unwrap_or_default();
        let decoded = percent_encoding::percent_decode_str(document)
            .decode_utf8()
            .map_err(|e| format!("The policy is not UTF-8: {e}"))?;
        crate::policy::statements(&decoded)
    }

    /// The entities `arn` is attached to as `usage`.
    async fn entities_as(
        &self,
        arn: &str,
        usage: PolicyUsageType,
    ) -> std::result::Result<Vec<Entity>, String> {
        let client = self.config.iam_client();
        let what = "IAM ListEntitiesForPolicy";
        let boundary = usage == PolicyUsageType::PermissionsBoundary;
        every_page(what, PAGES, String::from, |marker| {
            let call = client
                .list_entities_for_policy()
                .policy_arn(arn)
                .policy_usage_filter(usage.clone())
                .max_items(PAGE_SIZE)
                .set_marker(marker)
                .send();
            async move {
                let page = section(what, call).await?;
                let entity = |name: Option<&str>, kind| Entity {
                    name: text(name),
                    kind,
                    boundary,
                };
                let mut rows: Vec<Entity> = page
                    .policy_users()
                    .iter()
                    .map(|u| entity(u.user_name(), EntityKind::User))
                    .collect();
                rows.extend(
                    page.policy_groups()
                        .iter()
                        .map(|g| entity(g.group_name(), EntityKind::Group)),
                );
                rows.extend(
                    page.policy_roles()
                        .iter()
                        .map(|r| entity(r.role_name(), EntityKind::Role)),
                );
                let next = page
                    .is_truncated()
                    .then(|| page.marker().map(str::to_string))
                    .flatten();
                Ok((rows, next))
            }
        })
        .await
    }

    /// The users, groups and roles the policy `arn` is attached to, as a
    /// permissions policy or a permissions boundary.
    pub async fn entities(&self, arn: &str) -> std::result::Result<Vec<Entity>, String> {
        let (permissions, boundaries) = tokio::join!(
            self.entities_as(arn, PolicyUsageType::PermissionsPolicy),
            self.entities_as(arn, PolicyUsageType::PermissionsBoundary)
        );
        let mut rows = permissions?;
        rows.extend(boundaries?);
        let order = |e: &Entity| (e.kind as u8, e.boundary, e.name.clone());
        rows.sort_by_key(order);
        Ok(rows)
    }

    async fn versions(&self, arn: &str) -> std::result::Result<Vec<Version>, String> {
        let client = self.config.iam_client();
        let what = "IAM ListPolicyVersions";
        let mut rows: Vec<Version> = every_page(what, PAGES, String::from, |marker| {
            let call = client
                .list_policy_versions()
                .policy_arn(arn)
                .set_marker(marker)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .versions()
                    .iter()
                    .map(|v| Version {
                        id: text(v.version_id()),
                        default: v.is_default_version(),
                        created: utc(v.create_date()),
                    })
                    .collect();
                let next = page
                    .is_truncated()
                    .then(|| page.marker().map(str::to_string))
                    .flatten();
                Ok((rows, next))
            }
        })
        .await?;
        rows.sort_by_key(|v| std::cmp::Reverse(version_number(&v.id)));
        Ok(rows)
    }

    async fn policy_tags(&self, arn: &str) -> std::result::Result<Vec<(String, String)>, String> {
        let client = self.config.iam_client();
        let what = "IAM ListPolicyTags";
        let tags: Vec<(String, String)> = every_page(what, PAGES, String::from, |marker| {
            let call = client
                .list_policy_tags()
                .policy_arn(arn)
                .set_marker(marker)
                .send();
            async move {
                let page = section(what, call).await?;
                let tags = page
                    .tags()
                    .iter()
                    .map(|t| (t.key().to_string(), t.value().to_string()))
                    .collect();
                let next = page
                    .is_truncated()
                    .then(|| page.marker().map(str::to_string))
                    .flatten();
                Ok((tags, next))
            }
        })
        .await?;
        Ok(crate::tags::sorted(tags.iter().map(|(k, v)| (k, v))))
    }

    /// The page of the policy `arn`: the policy, then its statements,
    /// entities, versions and tags at once.
    pub async fn policy_details(&self, arn: &str) -> Result<PolicyDetail> {
        let policy = self.policy(arn).await?;
        let aws_managed = policy.aws_managed();
        let tags = async {
            if aws_managed {
                Ok(Vec::new())
            } else {
                self.policy_tags(arn).await
            }
        };
        let (statements, entities, versions, tags) = tokio::join!(
            self.statements(arn, &policy.default_version),
            self.entities(arn),
            self.versions(arn),
            tags
        );
        Ok(PolicyDetail {
            policy,
            statements,
            entities,
            versions,
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
