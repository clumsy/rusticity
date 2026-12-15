//! Read-only AWS Organizations member accounts, as the console AWS accounts
//! list and account page show them: ListAccounts, every page; then
//! DescribeAccount for one, with where it sits (ListParents, then
//! DescribeOrganizationalUnit), the services it administers
//! (ListDelegatedServicesForAccount), the policies attached to it
//! (ListPoliciesForTarget, by policy type) and its tags
//! (ListTagsForResource), each failing on its own. Only a management or
//! delegated administrator account can read them. Nothing is ever moved,
//! closed, invited or attached.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};
use aws_sdk_organizations::types::PolicyType;

/// The most accounts one ListAccounts call returns.
const PAGE_SIZE: i32 = 20;
/// The pages read before a list stops.
const PAGES: usize = 500;
/// The policy types an account page lists, as the console's Policies tab.
const POLICY_TYPES: [PolicyType; 4] = [
    PolicyType::ServiceControlPolicy,
    PolicyType::ResourceControlPolicy,
    PolicyType::TagPolicy,
    PolicyType::BackupPolicy,
];

/// The Region that answers for the organization of the partition of
/// `region`: us-east-1, cn-northwest-1 or us-gov-west-1.
pub fn home_region(region: &str) -> &'static str {
    match crate::arn::partition_for_region(region) {
        "aws-cn" => "cn-northwest-1",
        "aws-us-gov" => "us-gov-west-1",
        _ => "us-east-1",
    }
}

/// One member account, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub arn: String,
    pub email: String,
    /// `ACTIVE`, `SUSPENDED`, `PENDING_ACTIVATION`, `PENDING_CLOSURE` or
    /// `CLOSED`.
    pub state: String,
    /// `INVITED` or `CREATED`.
    pub joined_method: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub joined: String,
}

/// One policy attached to an account itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttachedPolicy {
    pub id: String,
    pub name: String,
    pub arn: String,
    /// `SERVICE_CONTROL_POLICY`, `RESOURCE_CONTROL_POLICY`, ...
    pub kind: String,
    pub aws_managed: bool,
    pub description: String,
}

/// The page of one account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountDetail {
    pub account: Account,
    /// The organizational unit or root it sits in: its name and ID, the
    /// error alone when the read failed.
    pub parent: std::result::Result<(String, String), String>,
    /// The error alone when the read failed.
    pub policies: std::result::Result<Vec<AttachedPolicy>, String>,
    /// The service principals the account is a delegated administrator
    /// for, sorted; the error alone when the read failed.
    pub delegated: std::result::Result<Vec<String>, String>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

fn account(a: &aws_sdk_organizations::types::Account) -> Account {
    Account {
        id: text(a.id()),
        name: text(a.name()),
        arn: text(a.arn()),
        email: text(a.email()),
        state: text(a.state().map(|s| s.as_str())),
        joined_method: text(a.joined_method().map(|m| m.as_str())),
        joined: utc(a.joined_timestamp()),
    }
}

pub struct OrganizationsClient {
    config: AwsConfig,
}

impl OrganizationsClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every account of the organization, by name.
    pub async fn list_accounts(&self) -> Result<Vec<Account>> {
        let client = self.config.organizations_client();
        let what = "Organizations ListAccounts";
        let mut accounts: Vec<Account> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client
                .list_accounts()
                .max_results(PAGE_SIZE)
                .set_next_token(token)
                .send();
            async move {
                let page = bounded(what, call).await?;
                let rows = page.accounts().iter().map(account).collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        accounts.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(accounts)
    }

    /// The organizational unit or root the account `id` sits in.
    async fn parent(&self, id: &str) -> std::result::Result<(String, String), String> {
        let client = self.config.organizations_client();
        let call = client.list_parents().child_id(id).send();
        let out = section("Organizations ListParents", call).await?;
        let Some(parent) = out.parents().first() else {
            return Ok(Default::default());
        };
        let parent_id = text(parent.id());
        if parent.r#type().map(|t| t.as_str()) != Some("ORGANIZATIONAL_UNIT") {
            return Ok(("Root".into(), parent_id));
        }
        let call = client
            .describe_organizational_unit()
            .organizational_unit_id(&parent_id)
            .send();
        let out = section("Organizations DescribeOrganizationalUnit", call).await?;
        let name = text(out.organizational_unit().and_then(|u| u.name()));
        Ok((name, parent_id))
    }

    /// The policies attached to the account `id` itself, of each type the
    /// organization has turned on.
    pub async fn policies(&self, id: &str) -> std::result::Result<Vec<AttachedPolicy>, String> {
        let client = self.config.organizations_client();
        let what = "Organizations ListPoliciesForTarget";
        let mut policies = Vec::new();
        for kind in POLICY_TYPES {
            let read: std::result::Result<Vec<AttachedPolicy>, String> =
                every_page(what, PAGES, String::from, |token| {
                    let call = client
                        .list_policies_for_target()
                        .target_id(id)
                        .filter(kind.clone())
                        .set_next_token(token)
                        .send();
                    async move {
                        let page = section(what, call).await?;
                        let rows = page
                            .policies()
                            .iter()
                            .map(|p| AttachedPolicy {
                                id: text(p.id()),
                                name: text(p.name()),
                                arn: text(p.arn()),
                                kind: text(p.r#type().map(|t| t.as_str())),
                                aws_managed: p.aws_managed(),
                                description: text(p.description()),
                            })
                            .collect();
                        Ok((rows, page.next_token().map(str::to_string)))
                    }
                })
                .await;
            match read {
                Ok(found) => policies.extend(found),
                // A type the organization has not turned on has no policies.
                Err(error) if error.contains("PolicyTypeNotEnabledException") => {}
                Err(error) => return Err(error),
            }
        }
        Ok(policies)
    }

    /// The services the account `id` is a delegated administrator for.
    async fn delegated(&self, id: &str) -> std::result::Result<Vec<String>, String> {
        let client = self.config.organizations_client();
        let what = "Organizations ListDelegatedServicesForAccount";
        let mut services: Vec<String> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_delegated_services_for_account()
                .account_id(id)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .delegated_services()
                    .iter()
                    .filter_map(|s| s.service_principal().map(str::to_string))
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        services.sort();
        Ok(services)
    }

    async fn tags(&self, id: &str) -> std::result::Result<Vec<(String, String)>, String> {
        let client = self.config.organizations_client();
        let what = "Organizations ListTagsForResource";
        let tags: Vec<(String, String)> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_tags_for_resource()
                .resource_id(id)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let tags = page
                    .tags()
                    .iter()
                    .map(|t| (t.key().to_string(), t.value().to_string()))
                    .collect();
                Ok((tags, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        Ok(crate::tags::sorted(tags.iter().map(|(k, v)| (k, v))))
    }

    /// The account `id`, read fresh.
    pub async fn account(&self, id: &str) -> Result<Account> {
        let call = self
            .config
            .organizations_client()
            .describe_account()
            .account_id(id)
            .send();
        let out = bounded("Organizations DescribeAccount", call).await?;
        out.account()
            .filter(|a| !a.id().unwrap_or_default().is_empty())
            .map(account)
            .ok_or_else(|| anyhow!("Organizations account not found or not accessible: {id}"))
    }

    /// The page of the account `id`: the account, where it sits, its
    /// policies and its tags at once.
    pub async fn account_details(&self, id: &str) -> Result<AccountDetail> {
        let (read, parent, policies, delegated, tags) = tokio::join!(
            self.account(id),
            self.parent(id),
            self.policies(id),
            self.delegated(id),
            self.tags(id)
        );
        Ok(AccountDetail {
            account: read?,
            parent,
            policies,
            delegated,
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
