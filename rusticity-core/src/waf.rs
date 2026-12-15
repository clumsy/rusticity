//! Read-only AWS WAF web ACLs, as the console Web ACLs list and web ACL
//! page show them: ListWebACLs, every page, for the Region (REGIONAL) and
//! for CloudFront (CLOUDFRONT, in us-east-1); then GetWebACL for one, with
//! the resources it protects (ListResourcesForWebACL for each regional
//! resource type, or CloudFront ListDistributionsByWebACLId) and its tags
//! (ListTagsForResource), each failing on its own; related resources also
//! read where it logs (GetLoggingConfiguration). Nothing is ever
//! associated, changed or unblocked.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_wafv2::types::{FieldToMatch, ResourceType, Rule, Scope, Statement};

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
    /// The IP set, rule group or regex pattern set it references, by ARN.
    pub reference: String,
    /// What a blocking rule answers with: `403`, or `403 (body key)`; empty
    /// when it answers as WAF does by default or does not block.
    pub custom_response: String,
}

/// A rule group Firewall Manager runs before (`First`) or after (`Last`) the
/// rules of the web ACL.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FirewallManagerGroup {
    /// `First` or `Last`.
    pub position: String,
    pub priority: i32,
    pub name: String,
    /// `Use rule actions` or `Override to count`.
    pub action: String,
    /// `AWS AWSManagedRulesCommonRuleSet` or `Rule group`.
    pub kind: String,
}

/// Where a web ACL logs and what it logs, as its Logging and metrics tab
/// shows it. All empty when logging is off.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WafLogging {
    /// The log destination ARNs.
    pub destinations: Vec<String>,
    /// The redacted request parts, such as `URI path`, `Single header: cookie`.
    pub redacted_fields: Vec<String>,
    /// `Keep, 2 filters` or `Drop, 1 filter`: the default behavior and the
    /// filters; empty when none is set.
    pub filtering: String,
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
    pub metrics_enabled: Option<bool>,
    pub token_domains: Vec<String>,
    /// Seconds a solved CAPTCHA is accepted for; none when not set.
    pub captcha_immunity: Option<i64>,
    /// Seconds a solved challenge is accepted for; none when not set.
    pub challenge_immunity: Option<i64>,
    /// The custom response bodies as (key, content type), by key.
    pub custom_response_bodies: Vec<(String, String)>,
    /// The rule groups Firewall Manager adds, first ones then last ones.
    pub firewall_manager_groups: Vec<FirewallManagerGroup>,
    /// Where it logs; the error alone when the read failed.
    pub logging: std::result::Result<WafLogging, String>,
    /// The ARNs of what it protects; the error alone when a read failed.
    pub resources: std::result::Result<Vec<String>, String>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

/// The scope of the web ACL `arn`: [`CLOUDFRONT`] for a `global/webacl`.
pub fn scope_of(arn: &str) -> &'static str {
    let tail = arn.splitn(6, ':').nth(5).unwrap_or_default();
    if tail.starts_with("global/") {
        CLOUDFRONT
    } else {
        REGIONAL
    }
}

/// The set a rule references, by ARN.
fn reference(statement: Option<&Statement>) -> String {
    let Some(s) = statement else {
        return String::new();
    };
    let arn = s
        .ip_set_reference_statement()
        .map(|r| r.arn())
        .or_else(|| s.rule_group_reference_statement().map(|r| r.arn()))
        .or_else(|| s.regex_pattern_set_reference_statement().map(|r| r.arn()));
    text(arn)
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

/// A blocking rule's custom response.
fn custom_response(rule: &Rule) -> String {
    let custom = rule
        .action()
        .and_then(|a| a.block())
        .and_then(|b| b.custom_response());
    match custom {
        Some(r) => match r.custom_response_body_key() {
            Some(key) => format!("{} ({key})", r.response_code()),
            None => r.response_code().to_string(),
        },
        None => String::new(),
    }
}

/// The name of a redacted request part.
fn redacted(field: &FieldToMatch) -> String {
    if let Some(h) = field.single_header() {
        format!("Single header: {}", h.name())
    } else if field.uri_path().is_some() {
        "URI path".into()
    } else if field.query_string().is_some() {
        "Query string".into()
    } else if field.method().is_some() {
        "HTTP method".into()
    } else if field.body().is_some() {
        "Body".into()
    } else {
        "Other".into()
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
        let what = "WAF ListWebACLs";
        every_page(what, PAGES, anyhow::Error::msg, |marker| {
            let call = client
                .list_web_acls()
                .scope(Scope::from(scope))
                .limit(PAGE_SIZE)
                .set_next_marker(marker)
                .send();
            async move {
                let page = bounded(what, call).await?;
                let acls = page
                    .web_acls()
                    .iter()
                    .map(|a| WebAcl {
                        name: text(a.name()),
                        id: text(a.id()),
                        arn: text(a.arn()),
                        description: text(a.description()),
                        scope: scope.to_string(),
                    })
                    .collect();
                Ok((acls, page.next_marker().map(str::to_string)))
            }
        })
        .await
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
        let what = "WAF ListTagsForResource";
        let tags: Vec<(String, String)> = every_page(what, PAGES, String::from, |marker| {
            let call = client
                .list_tags_for_resource()
                .resource_arn(&acl.arn)
                .set_next_marker(marker)
                .send();
            async move {
                let page = section(what, call).await?;
                let list = page
                    .tag_info_for_resource()
                    .map(|t| t.tag_list())
                    .unwrap_or_default();
                let tags = list
                    .iter()
                    .map(|t| (t.key().to_string(), t.value().to_string()))
                    .collect();
                Ok((tags, page.next_marker().map(str::to_string)))
            }
        })
        .await?;
        Ok(crate::tags::sorted(tags.iter().map(|(k, v)| (k, v))))
    }

    /// Where `acl` logs and what it logs: all empty when it does not log.
    async fn logging_config(&self, acl: &WebAcl) -> std::result::Result<WafLogging, String> {
        let client = self.client(&acl.scope);
        let call = async move {
            let read = client
                .get_logging_configuration()
                .resource_arn(&acl.arn)
                .send()
                .await;
            match read {
                Err(e)
                    if e.as_service_error()
                        .is_some_and(|e| e.is_waf_nonexistent_item_exception()) =>
                {
                    Ok(None)
                }
                read => read.map(Some),
            }
        };
        let out = section("WAF GetLoggingConfiguration", call).await?;
        let Some(logging) = out.as_ref().and_then(|o| o.logging_configuration()) else {
            return Ok(WafLogging::default());
        };
        let filtering = logging
            .logging_filter()
            .map(|f| {
                let n = f.filters().len();
                let s = if n == 1 { "" } else { "s" };
                let behavior = match f.default_behavior().as_str() {
                    "KEEP" => "Keep",
                    "DROP" => "Drop",
                    other => other,
                };
                format!("{behavior}, {n} filter{s}")
            })
            .unwrap_or_default();
        Ok(WafLogging {
            destinations: logging.log_destination_configs().to_vec(),
            redacted_fields: logging.redacted_fields().iter().map(redacted).collect(),
            filtering,
        })
    }

    /// Where the web ACL `acl` logs, by ARN: none when it does not.
    pub async fn logging(&self, acl: &WebAcl) -> std::result::Result<Vec<String>, String> {
        Ok(self.logging_config(acl).await?.destinations)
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
        let (out, resources, tags, logging) = tokio::join!(
            bounded("WAF GetWebACL", call),
            self.resources(acl),
            self.tags(acl),
            self.logging_config(acl)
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
                reference: reference(r.statement()),
                custom_response: custom_response(r),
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
            metrics_enabled: visibility.map(|v| v.cloud_watch_metrics_enabled()),
            token_domains: web_acl.token_domains().to_vec(),
            captcha_immunity: web_acl
                .captcha_config()
                .and_then(|c| c.immunity_time_property())
                .map(|i| i.immunity_time()),
            challenge_immunity: web_acl
                .challenge_config()
                .and_then(|c| c.immunity_time_property())
                .map(|i| i.immunity_time()),
            custom_response_bodies: {
                let mut bodies: Vec<(String, String)> = web_acl
                    .custom_response_bodies()
                    .map(|m| {
                        m.iter()
                            .map(|(k, v)| (k.clone(), v.content_type().as_str().to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                bodies.sort();
                bodies
            },
            firewall_manager_groups: {
                let group = |position: &str, g: &aws_sdk_wafv2::types::FirewallManagerRuleGroup| {
                    let s = g.firewall_manager_statement();
                    FirewallManagerGroup {
                        position: position.into(),
                        priority: g.priority(),
                        name: g.name().to_string(),
                        action: match g.override_action() {
                            Some(o) if o.count().is_some() => "Override to count".into(),
                            Some(_) => "Use rule actions".into(),
                            None => String::new(),
                        },
                        kind: if let Some(m) = s.and_then(|s| s.managed_rule_group_statement()) {
                            format!("{} {}", m.vendor_name(), m.name())
                        } else if s.and_then(|s| s.rule_group_reference_statement()).is_some() {
                            "Rule group".into()
                        } else {
                            String::new()
                        },
                    }
                };
                let mut groups: Vec<_> = web_acl
                    .pre_process_firewall_manager_rule_groups()
                    .iter()
                    .map(|g| group("First", g))
                    .collect();
                groups.sort_by_key(|g| g.priority);
                let mut last: Vec<_> = web_acl
                    .post_process_firewall_manager_rule_groups()
                    .iter()
                    .map(|g| group("Last", g))
                    .collect();
                last.sort_by_key(|g| g.priority);
                groups.extend(last);
                groups
            },
            logging,
            resources,
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
