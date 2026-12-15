//! Read-only Amazon Cognito user pools, as the console User pools list and
//! user pool page show them: ListUserPools, every page, for the list; then
//! DescribeUserPool for one pool, with its app clients (ListUserPoolClients),
//! groups (ListGroups), identity providers, resource servers and MFA methods
//! (GetUserPoolMfaConfig), each failing on its own. No user, client secret
//! or token is ever read.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::text::text;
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

/// One identity provider of a pool.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdentityProvider {
    pub name: String,
    /// `SAML`, `Facebook`, `Google`, `LoginWithAmazon`, `SignInWithApple`, `OIDC`.
    pub provider_type: String,
    pub created: String,
    pub last_modified: String,
}

/// One resource server of a pool.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResourceServer {
    pub name: String,
    pub identifier: String,
    /// Custom scope names.
    pub scopes: Vec<String>,
}

/// One MFA method and whether the pool has it set up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MfaMethod {
    pub name: &'static str,
    pub enabled: bool,
}

/// What a pool's settings say, from the one DescribeUserPool read: raw API
/// values, `None` and empty for what the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PoolSettings {
    pub case_sensitive: Option<bool>,
    pub required_attributes: Vec<String>,
    pub custom_attributes: Vec<String>,
    /// Users may sign themselves up; unknown without the admin config.
    pub self_sign_up: Option<bool>,
    /// Attributes whose change waits for verification.
    pub verify_before_update: Vec<String>,
    pub require_uppercase: Option<bool>,
    pub require_lowercase: Option<bool>,
    pub require_numbers: Option<bool>,
    pub require_symbols: Option<bool>,
    pub temporary_password_days: Option<i32>,
    pub password_history: Option<i32>,
    /// Whether the pool remembers devices; `None` without the setting.
    pub device_challenge_on_new: Option<bool>,
    pub device_only_on_prompt: Option<bool>,
    /// By priority: `verified_email`, `verified_phone_number`, `admin_only`.
    pub recovery: Vec<String>,
    /// `COGNITO_DEFAULT` or `DEVELOPER`.
    pub email_account: String,
    pub email_from: String,
    pub email_reply_to: String,
    pub email_source_arn: String,
    pub sms_role_arn: String,
    pub sms_external_id: String,
    /// `AUDIT`, `ENFORCED` or `OFF`.
    pub threat_protection: String,
    /// Lambda triggers as (`PreSignUp`, function ARN), in API order.
    pub lambda_triggers: Vec<(&'static str, String)>,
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
    pub settings: PoolSettings,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
    /// By name; the error alone when the read failed.
    pub clients: std::result::Result<Vec<AppClient>, String>,
    /// By precedence, then name; the error alone when the read failed.
    pub groups: std::result::Result<Vec<PoolGroup>, String>,
    /// By name; the error alone when the read failed.
    pub identity_providers: std::result::Result<Vec<IdentityProvider>, String>,
    /// By identifier; the error alone when the read failed.
    pub resource_servers: std::result::Result<Vec<ResourceServer>, String>,
    /// GetUserPoolMfaConfig; the error alone when the read failed.
    pub mfa_methods: std::result::Result<Vec<MfaMethod>, String>,
}

impl UserPool {
    fn from_list(p: &UserPoolDescriptionType, config: &AwsConfig) -> Self {
        let id = text(p.id());
        Self {
            arn: arn(config, &id),
            name: text(p.name()),
            created: crate::time::utc(p.creation_date()),
            last_modified: crate::time::utc(p.last_modified_date()),
            id,
        }
    }

    fn from_describe(p: &UserPoolType) -> Self {
        Self {
            id: text(p.id()),
            name: text(p.name()),
            arn: text(p.arn()),
            created: crate::time::utc(p.creation_date()),
            last_modified: crate::time::utc(p.last_modified_date()),
        }
    }
}

/// `arn:aws:cognito-idp:{region}:{account}:userpool/{id}`, empty while the
/// account is unknown.
fn arn(config: &AwsConfig, id: &str) -> String {
    if id.is_empty() {
        return String::new();
    }
    crate::arn::regional(config, "cognito-idp", &format!("userpool/{id}"))
}

impl PoolSettings {
    fn from_sdk(p: &UserPoolType) -> Self {
        let password = p.policies().and_then(|p| p.password_policy());
        let admin = p.admin_create_user_config();
        let device = p.device_configuration();
        let email = p.email_configuration();
        let sms = p.sms_configuration();
        let names = |required: bool| -> Vec<String> {
            p.schema_attributes()
                .iter()
                .filter(|a| {
                    let custom = a.name().is_some_and(|n| n.starts_with("custom:"));
                    if required {
                        a.required() == Some(true)
                    } else {
                        custom
                    }
                })
                .filter_map(|a| a.name().map(str::to_string))
                .collect()
        };
        let l = p.lambda_config();
        let triggers = [
            ("PreSignUp", l.and_then(|l| l.pre_sign_up())),
            ("CustomMessage", l.and_then(|l| l.custom_message())),
            ("PostConfirmation", l.and_then(|l| l.post_confirmation())),
            ("PreAuthentication", l.and_then(|l| l.pre_authentication())),
            (
                "PostAuthentication",
                l.and_then(|l| l.post_authentication()),
            ),
            (
                "DefineAuthChallenge",
                l.and_then(|l| l.define_auth_challenge()),
            ),
            (
                "CreateAuthChallenge",
                l.and_then(|l| l.create_auth_challenge()),
            ),
            (
                "VerifyAuthChallengeResponse",
                l.and_then(|l| l.verify_auth_challenge_response()),
            ),
            (
                "PreTokenGeneration",
                l.and_then(|l| l.pre_token_generation()),
            ),
            ("UserMigration", l.and_then(|l| l.user_migration())),
        ];
        Self {
            case_sensitive: p.username_configuration().map(|u| u.case_sensitive()),
            required_attributes: names(true),
            custom_attributes: names(false),
            self_sign_up: admin.map(|a| !a.allow_admin_create_user_only()),
            verify_before_update: p
                .user_attribute_update_settings()
                .map(|u| {
                    u.attributes_require_verification_before_update()
                        .iter()
                        .map(|a| a.as_str().to_string())
                        .collect()
                })
                .unwrap_or_default(),
            require_uppercase: password.map(|p| p.require_uppercase()),
            require_lowercase: password.map(|p| p.require_lowercase()),
            require_numbers: password.map(|p| p.require_numbers()),
            require_symbols: password.map(|p| p.require_symbols()),
            temporary_password_days: password.map(|p| p.temporary_password_validity_days()),
            password_history: password.and_then(|p| p.password_history_size()),
            device_challenge_on_new: device.map(|d| d.challenge_required_on_new_device()),
            device_only_on_prompt: device.map(|d| d.device_only_remembered_on_user_prompt()),
            recovery: p
                .account_recovery_setting()
                .map(|a| {
                    let mut options: Vec<_> = a.recovery_mechanisms().iter().collect();
                    options.sort_by_key(|o| o.priority());
                    options
                        .iter()
                        .map(|o| o.name().as_str().to_string())
                        .collect()
                })
                .unwrap_or_default(),
            email_account: text(
                email
                    .and_then(|e| e.email_sending_account())
                    .map(|a| a.as_str()),
            ),
            email_from: text(email.and_then(|e| e.from())),
            email_reply_to: text(email.and_then(|e| e.reply_to_email_address())),
            email_source_arn: text(email.and_then(|e| e.source_arn())),
            sms_role_arn: text(sms.map(|s| s.sns_caller_arn())),
            sms_external_id: text(sms.and_then(|s| s.external_id())),
            threat_protection: text(
                p.user_pool_add_ons()
                    .map(|a| a.advanced_security_mode().as_str()),
            ),
            lambda_triggers: triggers
                .into_iter()
                .filter_map(|(n, a)| a.map(|a| (n, a.to_string())))
                .collect(),
        }
    }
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
            settings: PoolSettings::from_sdk(p),
            tags: crate::tags::sorted(p.user_pool_tags().into_iter().flatten()),
            clients: Ok(Vec::new()),
            groups: Ok(Vec::new()),
            identity_providers: Ok(Vec::new()),
            resource_servers: Ok(Vec::new()),
            mfa_methods: Ok(Vec::new()),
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
                created: crate::time::utc(g.creation_date()),
                last_modified: crate::time::utc(g.last_modified_date()),
            })
            .collect();
        // Lower precedence wins; a group without one comes last.
        groups.sort_by(|a, b| {
            let rank = |g: &PoolGroup| g.precedence.map_or(i64::MAX, i64::from);
            rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name))
        });
        Ok(groups)
    }

    async fn identity_providers(
        &self,
        id: &str,
    ) -> std::result::Result<Vec<IdentityProvider>, String> {
        let pages = self
            .config
            .cognito_client()
            .list_identity_providers()
            .user_pool_id(id)
            .max_results(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = section("Cognito ListIdentityProviders", pages).await?;
        let mut rows: Vec<IdentityProvider> = pages
            .iter()
            .flat_map(|page| page.providers())
            .map(|p| IdentityProvider {
                name: text(p.provider_name()),
                provider_type: text(p.provider_type().map(|t| t.as_str())),
                created: crate::time::utc(p.creation_date()),
                last_modified: crate::time::utc(p.last_modified_date()),
            })
            .collect();
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(rows)
    }

    async fn resource_servers(&self, id: &str) -> std::result::Result<Vec<ResourceServer>, String> {
        let pages = self
            .config
            .cognito_client()
            .list_resource_servers()
            .user_pool_id(id)
            .max_results(PAGE_SIZE)
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = section("Cognito ListResourceServers", pages).await?;
        let mut rows: Vec<ResourceServer> = pages
            .iter()
            .flat_map(|page| page.resource_servers())
            .map(|r| ResourceServer {
                name: text(r.name()),
                identifier: text(r.identifier()),
                scopes: r
                    .scopes()
                    .iter()
                    .map(|s| s.scope_name().to_string())
                    .collect(),
            })
            .collect();
        rows.sort_by(|a, b| a.identifier.cmp(&b.identifier));
        Ok(rows)
    }

    async fn mfa_methods(&self, id: &str) -> std::result::Result<Vec<MfaMethod>, String> {
        let call = self
            .config
            .cognito_client()
            .get_user_pool_mfa_config()
            .user_pool_id(id)
            .send();
        let out = section("Cognito GetUserPoolMfaConfig", call).await?;
        Ok(vec![
            MfaMethod {
                name: "SMS message",
                enabled: out.sms_mfa_configuration().is_some(),
            },
            MfaMethod {
                name: "Authenticator apps",
                enabled: out
                    .software_token_mfa_configuration()
                    .is_some_and(|s| s.enabled()),
            },
            MfaMethod {
                name: "Email message",
                enabled: out.email_mfa_configuration().is_some(),
            },
        ])
    }

    /// The page of the pool `id`: the pool and its app clients, groups,
    /// identity providers, resource servers and MFA methods at once.
    pub async fn user_pool_details(&self, id: &str) -> Result<UserPoolDetail> {
        let call = self
            .config
            .cognito_client()
            .describe_user_pool()
            .user_pool_id(id)
            .send();
        let (pool, clients, groups, identity_providers, resource_servers, mfa_methods) = tokio::join!(
            bounded("Cognito DescribeUserPool", call),
            self.clients(id),
            self.groups(id),
            self.identity_providers(id),
            self.resource_servers(id),
            self.mfa_methods(id)
        );
        let pool = pool?;
        let pool = pool
            .user_pool()
            .ok_or_else(|| anyhow!("Cognito user pool not found or not accessible: {id}"))?;
        Ok(UserPoolDetail {
            clients,
            groups,
            identity_providers,
            resource_servers,
            mfa_methods,
            ..UserPoolDetail::from_sdk(pool)
        })
    }
}

#[cfg(test)]
mod tests;
