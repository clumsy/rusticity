//! Read-only AWS WAF web ACLs, as the console Web ACLs list and web ACL
//! page show them: ListWebACLs, every page, for the Region (REGIONAL) and
//! for CloudFront (CLOUDFRONT, in us-east-1); then GetWebACL for one, with
//! the resources it protects (ListResourcesForWebACL for each regional
//! resource type, or CloudFront ListDistributionsByWebACLId) and its tags
//! (ListTagsForResource), each failing on its own. Nothing is ever
//! associated, changed or unblocked.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::Pagination;
use anyhow::{anyhow, Result};
use aws_sdk_wafv2::types::{ResourceType, Rule, Scope, Statement};

/// The most web ACLs one ListWebACLs call returns.
const PAGE_SIZE: i32 = 100;
/// The pages read before a list stops.
const PAGES: usize = 100;
/// The regional resource types a web ACL can protect, as its page lists
/// them.
const RESOURCE_TYPES: [ResourceType; 5] = [
    ResourceType::ApplicationLoadBalancer,
    ResourceType::ApiGateway,
    ResourceType::Appsync,
    ResourceType::CognitioUserPool,
    ResourceType::AppRunnerService,
];

/// `CLOUDFRONT`: a web ACL for CloudFront distributions, read in us-east-1.
pub const CLOUDFRONT: &str = "CLOUDFRONT";
/// `REGIONAL`: a web ACL of the Region in use.
pub const REGIONAL: &str = "REGIONAL";

/// One web ACL, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebAcl {
    pub name: String,
    pub id: String,
    pub arn: String,
    pub description: String,
    /// [`REGIONAL`] or [`CLOUDFRONT`].
    pub scope: String,
}

/// One rule of a web ACL, in priority order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WafRule {
    pub priority: i32,
    pub name: String,
    /// `Block`, `Allow`, `Count`, `CAPTCHA`, `Challenge`, `Use rule
    /// actions` or `Override to count`.
    pub action: String,
    /// What it matches: `AWS AWSManagedRulesCommonRuleSet`, `Rate-based`,
    /// `IP set`, ...
    pub kind: String,
}

/// The page of one web ACL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebAclDetail {
    pub acl: WebAcl,
    /// `Allow` or `Block`.
    pub default_action: String,
    /// Web ACL capacity units in use.
    pub capacity: i64,
    pub metric: String,
    pub sampled_requests: Option<bool>,
    pub firewall_manager: bool,
    pub rules: Vec<WafRule>,
    /// The ARNs of what it protects; the error alone when a read failed.
    pub resources: std::result::Result<Vec<String>, String>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

fn text(value: Option<&str>) -> String {
    value.unwrap_or_default().to_string()
}

/// What a rule matches, as the console's Type column names it.
fn kind(statement: Option<&Statement>) -> String {
    let Some(s) = statement else {
        return String::new();
    };
    if let Some(m) = s.managed_rule_group_statement() {
        format!("{} {}", m.vendor_name(), m.name())
    } else if s.rule_group_reference_statement().is_some() {
        "Rule group".into()
    } else if let Some(r) = s.rate_based_statement() {
        format!("Rate-based, {} requests", r.limit())
    } else if s.ip_set_reference_statement().is_some() {
        "IP set".into()
    } else if s.geo_match_statement().is_some() {
        "Geo match".into()
    } else {
        "Custom".into()
    }
}

/// A rule's own action, else what it does to its rule group's actions.
fn action(rule: &Rule) -> String {
    if let Some(a) = rule.action() {
        let name = if a.block().is_some() {
            "Block"
        } else if a.allow().is_some() {
            "Allow"
        } else if a.count().is_some() {
            "Count"
        } else if a.captcha().is_some() {
            "CAPTCHA"
        } else if a.challenge().is_some() {
            "Challenge"
        } else {
            ""
        };
        return name.into();
    }
    match rule.override_action() {
        Some(o) if o.count().is_some() => "Override to count".into(),
        Some(_) => "Use rule actions".into(),
        None => String::new(),
    }
}

pub struct WafClient {
    config: AwsConfig,
}

impl WafClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// The client that reads `scope`: CloudFront's in us-east-1.
    fn client(&self, scope: &str) -> aws_sdk_wafv2::Client {
        if scope == CLOUDFRONT {
            self.config.wafv2_global_client()
        } else {
            self.config.wafv2_client()
        }
    }

    async fn list_scope(&self, scope: &str) -> Result<Vec<WebAcl>> {
        let client = self.client(scope);
        let mut pagination = Pagination::new(PAGES);
        let mut marker: Option<String> = None;
        let mut acls = Vec::new();
        loop {
            let call = client
                .list_web_acls()
                .scope(Scope::from(scope))
                .limit(PAGE_SIZE)
                .set_next_marker(marker.clone())
                .send();
            let page = bounded("WAF ListWebACLs", call).await?;
            acls.extend(page.web_acls().iter().map(|a| WebAcl {
                name: text(a.name()),
                id: text(a.id()),
                arn: text(a.arn()),
                description: text(a.description()),
                scope: scope.to_string(),
            }));
            match pagination.advance(page.next_marker().map(str::to_string)) {
                Ok(Some(next)) => marker = Some(next),
                Ok(None) => break,
                Err(_) => anyhow::bail!("WAF ListWebACLs: the pages did not end"),
            }
        }
        Ok(acls)
    }

    /// Every web ACL of the Region, then every CloudFront one, by name.
    pub async fn list_web_acls(&self) -> Result<Vec<WebAcl>> {
        let (regional, global) =
            tokio::join!(self.list_scope(REGIONAL), self.list_scope(CLOUDFRONT));
        let mut acls = regional?;
        acls.extend(global?);
        acls.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.scope.cmp(&b.scope)));
        Ok(acls)
    }

    async fn resources(&self, acl: &WebAcl) -> std::result::Result<Vec<String>, String> {
        if acl.scope == CLOUDFRONT {
            let call = self
                .config
                .cloudfront_client()
                .list_distributions_by_web_acl_id()
                .web_acl_id(&acl.arn)
                .send();
            let out = section("CloudFront ListDistributionsByWebACLId", call).await?;
            let items = out
                .distribution_list()
                .map(|l| l.items())
                .unwrap_or_default();
            return Ok(items.iter().map(|d| d.arn().to_string()).collect());
        }
        let client = self.client(REGIONAL);
        let calls = RESOURCE_TYPES.iter().map(|kind| {
            let call = client
                .list_resources_for_web_acl()
                .web_acl_arn(&acl.arn)
                .resource_type(kind.clone())
                .send();
            section("WAF ListResourcesForWebACL", call)
        });
        let mut resources = Vec::new();
        for out in futures::future::join_all(calls).await {
            resources.extend(out?.resource_arns().iter().cloned());
        }
        Ok(resources)
    }

    async fn tags(&self, acl: &WebAcl) -> std::result::Result<Vec<(String, String)>, String> {
        let client = self.client(&acl.scope);
        let mut pagination = Pagination::new(PAGES);
        let mut marker: Option<String> = None;
        let mut tags = Vec::new();
        loop {
            let call = client
                .list_tags_for_resource()
                .resource_arn(&acl.arn)
                .set_next_marker(marker.clone())
                .send();
            let page = section("WAF ListTagsForResource", call).await?;
            let list = page
                .tag_info_for_resource()
                .map(|t| t.tag_list())
                .unwrap_or_default();
            tags.extend(
                list.iter()
                    .map(|t| (t.key().to_string(), t.value().to_string())),
            );
            match pagination.advance(page.next_marker().map(str::to_string)) {
                Ok(Some(next)) => marker = Some(next),
                Ok(None) => break,
                Err(_) => return Err("WAF ListTagsForResource: the pages did not end".into()),
            }
        }
        Ok(crate::tags::sorted(tags.iter().map(|(k, v)| (k, v))))
    }

    /// The page of the web ACL `acl`: the web ACL, what it protects and its
    /// tags at once.
    pub async fn web_acl_details(&self, acl: &WebAcl) -> Result<WebAclDetail> {
        let call = self
            .client(&acl.scope)
            .get_web_acl()
            .name(&acl.name)
            .scope(Scope::from(acl.scope.as_str()))
            .id(&acl.id)
            .send();
        let (out, resources, tags) = tokio::join!(
            bounded("WAF GetWebACL", call),
            self.resources(acl),
            self.tags(acl)
        );
        let out = out?;
        let web_acl = out
            .web_acl()
            .filter(|w| !w.name().is_empty())
            .ok_or_else(|| anyhow!("WAF web ACL not found or not accessible: {}", acl.name))?;
        let default = web_acl.default_action();
        let visibility = web_acl.visibility_config();
        let mut rules: Vec<WafRule> = web_acl
            .rules()
            .iter()
            .map(|r| WafRule {
                priority: r.priority(),
                name: r.name().to_string(),
                action: action(r),
                kind: kind(r.statement()),
            })
            .collect();
        rules.sort_by_key(|r| r.priority);
        Ok(WebAclDetail {
            acl: WebAcl {
                name: web_acl.name().to_string(),
                id: web_acl.id().to_string(),
                arn: web_acl.arn().to_string(),
                description: text(web_acl.description()),
                scope: acl.scope.clone(),
            },
            default_action: if default.and_then(|d| d.block()).is_some() {
                "Block".into()
            } else if default.and_then(|d| d.allow()).is_some() {
                "Allow".into()
            } else {
                String::new()
            },
            capacity: web_acl.capacity(),
            metric: text(visibility.map(|v| v.metric_name())),
            sampled_requests: visibility.map(|v| v.sampled_requests_enabled()),
            firewall_manager: web_acl.managed_by_firewall_manager(),
            rules,
            resources,
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
