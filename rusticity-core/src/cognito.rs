//! Read-only Amazon Cognito user pools, as the console User pools list and
//! user pool page show them: ListUserPools, every page, for the list; then
//! DescribeUserPool for one pool, with its app clients (ListUserPoolClients)
//! and groups (ListGroups), each failing on its own. No user, client secret
//! or token is ever read.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_cognitoidentityprovider::types::{UserPoolDescriptionType, UserPoolType};

/// The most items one List call returns.
const PAGE_SIZE: i32 = 60;

/// One user pool, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserPool {
    /// `us-east-1_AbCdEf123`.
    pub id: String,
    pub name: String,
    /// Built from the Region, account and ID for a listed pool; as the API
    /// returns it on a pool page.
    pub arn: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub last_modified: String,
}

/// One app client of a pool; never its secret.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppClient {
    pub name: String,
    pub id: String,
}

/// One group of a pool.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PoolGroup {
    pub name: String,
    pub description: String,
    pub precedence: Option<i32>,
    pub role_arn: String,
    pub created: String,
    pub last_modified: String,
}

/// The page of one pool. Enum values keep the API names (`ESSENTIALS`,
/// `OPTIONAL`); empty strings and `None` are fields the API did not return.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserPoolDetail {
    pub pool: UserPool,
    /// `LITE`, `ESSENTIALS` or `PLUS`.
    pub tier: String,
    pub estimated_users: i32,
    /// `OFF`, `ON` or `OPTIONAL`.
    pub mfa: String,
    /// `ACTIVE` or `INACTIVE`.
    pub deletion_protection: String,
    /// What users sign in with: `email` and `phone_number` in place of a
    /// user name, else `username` and its aliases (`preferred_username`, ...).
    pub sign_in: Vec<String>,
    /// Attributes Cognito verifies: `email`, `phone_number`.
    pub verified: Vec<String>,
    /// The prefix of the Cognito domain.
    pub domain: String,
    pub custom_domain: String,
    pub min_password_length: Option<i32>,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
    /// By name; the error alone when the read failed.
    pub clients: std::result::Result<Vec<AppClient>, String>,
    /// By precedence, then name; the error alone when the read failed.
    pub groups: std::result::Result<Vec<PoolGroup>, String>,
}

fn text(value: Option<&str>) -> String {
    value.unwrap_or_default().to_string()
}

impl UserPool {
    fn from_list(p: &UserPoolDescriptionType, config: &AwsConfig) -> Self {
        let id = text(p.id());
        Self {
            arn: arn(config, &id),
            name: text(p.name()),
            created: crate::ec2::utc(p.creation_date()),
            last_modified: crate::ec2::utc(p.last_modified_date()),
            id,
        }
    }

    fn from_describe(p: &UserPoolType) -> Self {
        Self {
            id: text(p.id()),
            name: text(p.name()),
            arn: text(p.arn()),
            created: crate::ec2::utc(p.creation_date()),
            last_modified: crate::ec2::utc(p.last_modified_date()),
        }
    }
}

/// `arn:aws:cognito-idp:{region}:{account}:userpool/{id}`, empty while the
/// account is unknown.
fn arn(config: &AwsConfig, id: &str) -> String {
    if config.account_id.is_empty() || id.is_empty() {
        return String::new();
    }
    let partition = crate::vpc::partition_for_region(&config.region);
    format!(
        "arn:{partition}:cognito-idp:{}:{}:userpool/{id}",
        config.region, config.account_id
    )
}

impl UserPoolDetail {
    fn from_sdk(p: &UserPoolType) -> Self {
        let sign_in = if p.username_attributes().is_empty() {
            std::iter::once("username".to_string())
                .chain(p.alias_attributes().iter().map(|a| a.as_str().to_string()))
                .collect()
        } else {
            p.username_attributes()
                .iter()
                .map(|a| a.as_str().to_string())
                .collect()
        };
        Self {
            pool: UserPool::from_describe(p),
            tier: text(p.user_pool_tier().map(|t| t.as_str())),
            estimated_users: p.estimated_number_of_users(),
            mfa: text(p.mfa_configuration().map(|m| m.as_str())),
            deletion_protection: text(p.deletion_protection().map(|d| d.as_str())),
            sign_in,
            verified: p
                .auto_verified_attributes()
                .iter()
                .map(|a| a.as_str().to_string())
                .collect(),
            domain: text(p.domain()),
            custom_domain: text(p.custom_domain()),
            min_password_length: p
                .policies()
                .and_then(|p| p.password_policy())
                .and_then(|p| p.minimum_length()),
            tags: crate::tags::sorted(p.user_pool_tags().into_iter().flatten()),
            clients: Ok(Vec::new()),
            groups: Ok(Vec::new()),
        }
    }
}

pub struct CognitoClient {
    config: AwsConfig,
}

impl CognitoClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every user pool of the Region, by name.
    pub async fn list_user_pools(&self) -> Result<Vec<UserPool>> {
        let pages = self
            .config
            .cognito_client()
            .list_user_pools()
            .max_results(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = bounded("Cognito ListUserPools", pages).await?;
        let mut pools: Vec<UserPool> = pages
            .iter()
            .flat_map(|page| page.user_pools())
            .map(|p| UserPool::from_list(p, &self.config))
            .collect();
        pools.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(pools)
    }

    async fn clients(&self, id: &str) -> std::result::Result<Vec<AppClient>, String> {
        let pages = self
            .config
            .cognito_client()
            .list_user_pool_clients()
            .user_pool_id(id)
            .max_results(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = section("Cognito ListUserPoolClients", pages).await?;
        let mut clients: Vec<AppClient> = pages
            .iter()
            .flat_map(|page| page.user_pool_clients())
            .map(|c| AppClient {
                name: text(c.client_name()),
                id: text(c.client_id()),
            })
            .collect();
        clients.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(clients)
    }

    async fn groups(&self, id: &str) -> std::result::Result<Vec<PoolGroup>, String> {
        let pages = self
            .config
            .cognito_client()
            .list_groups()
            .user_pool_id(id)
            .limit(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = section("Cognito ListGroups", pages).await?;
        let mut groups: Vec<PoolGroup> = pages
            .iter()
            .flat_map(|page| page.groups())
            .map(|g| PoolGroup {
                name: text(g.group_name()),
                description: text(g.description()),
                precedence: g.precedence(),
                role_arn: text(g.role_arn()),
                created: crate::ec2::utc(g.creation_date()),
                last_modified: crate::ec2::utc(g.last_modified_date()),
            })
            .collect();
        // Lower precedence wins; a group without one comes last.
        groups.sort_by(|a, b| {
            let rank = |g: &PoolGroup| g.precedence.map_or(i64::MAX, i64::from);
            rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name))
        });
        Ok(groups)
    }

    /// The page of the pool `id`: the pool, its app clients and its groups
    /// at once.
    pub async fn user_pool_details(&self, id: &str) -> Result<UserPoolDetail> {
        let call = self
            .config
            .cognito_client()
            .describe_user_pool()
            .user_pool_id(id)
            .send();
        let (pool, clients, groups) = tokio::join!(
            bounded("Cognito DescribeUserPool", call),
            self.clients(id),
            self.groups(id)
        );
        let pool = pool?;
        let pool = pool
            .user_pool()
            .ok_or_else(|| anyhow!("Cognito user pool not found or not accessible: {id}"))?;
        Ok(UserPoolDetail {
            clients,
            groups,
            ..UserPoolDetail::from_sdk(pool)
        })
    }
}

#[cfg(test)]
mod tests;
