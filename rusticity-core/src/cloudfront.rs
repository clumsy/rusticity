//! Read-only CloudFront distribution metadata, as the console Distributions
//! list shows it: ListDistributions alone, every page, `PAGE_SIZE` a call.
//! CloudFront is global: every Region lists the same distributions, and the
//! SDK sends each call to the partition's global endpoint.
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_cloudfront::types::DistributionSummary;

use crate::call::{Lazy, TIMEOUT};
use crate::text::text;
/// The ListDistributions default page size.
const PAGE_SIZE: i32 = 100;

/// One distribution from its ListDistributions summary. Enum values keep
/// the API names (`InProgress`, `PriceClass_100`); empty strings are fields
/// the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Distribution {
    pub id: String,
    pub arn: String,
    /// `d111111abcdef8.cloudfront.net`.
    pub domain_name: String,
    /// The alternate domain names (CNAMEs).
    pub aliases: Vec<String>,
    /// The domain name of each origin.
    pub origins: Vec<String>,
    pub comment: String,
    /// `Deployed` or `InProgress`.
    pub status: String,
    pub enabled: bool,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub last_modified: String,
    /// `PriceClass_100`, `PriceClass_200`, `PriceClass_All` or `None`.
    pub price_class: String,
    /// `http1.1`, `http2`, `http3` or `http2and3`.
    pub http_version: String,
    pub ipv6: bool,
    pub staging: bool,
    /// The AWS WAF web ACL; empty with none.
    pub web_acl: String,
    /// The ACM certificate ARN or IAM certificate ID; empty with the
    /// default CloudFront certificate.
    pub certificate: String,
    /// The minimum TLS version for viewers, such as `TLSv1.2_2021`.
    pub security_policy: String,
    /// `connection-group` or `tenant-only`; empty when not returned.
    pub connection_mode: String,
    pub anycast_ip_list_id: String,
}

impl Distribution {
    fn from_sdk(d: &DistributionSummary) -> Self {
        let viewer = d.viewer_certificate();
        Self {
            id: d.id().into(),
            arn: d.arn().into(),
            domain_name: d.domain_name().into(),
            aliases: d.aliases().map(|a| a.items().to_vec()).unwrap_or_default(),
            origins: d
                .origins()
                .map(|o| {
                    o.items()
                        .iter()
                        .map(|o| o.domain_name().to_string())
                        .collect()
                })
                .unwrap_or_default(),
            comment: d.comment().into(),
            status: d.status().into(),
            enabled: d.enabled(),
            // The SDK fills a missing time with the epoch; never show it.
            last_modified: crate::time::utc(Some(d.last_modified_time()).filter(|t| t.secs() > 0)),
            price_class: d.price_class().as_str().into(),
            http_version: d.http_version().as_str().into(),
            ipv6: d.is_ipv6_enabled(),
            staging: d.staging(),
            web_acl: d.web_acl_id().into(),
            certificate: viewer
                .and_then(|v| v.acm_certificate_arn().or(v.iam_certificate_id()))
                .unwrap_or_default()
                .into(),
            security_policy: text(
                viewer
                    .and_then(|v| v.minimum_protocol_version())
                    .map(|p| p.as_str()),
            ),
            connection_mode: text(d.connection_mode().map(|m| m.as_str())),
            anycast_ip_list_id: text(d.anycast_ip_list_id()),
        }
    }
}

/// One origin, as the Origins tab shows it. Never its custom headers: their
/// values may hold a secret the origin checks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Origin {
    /// The origin ID, which the console calls its name.
    pub name: String,
    pub domain_name: String,
    pub path: String,
    /// `S3`, `Custom` or `VPC`.
    pub kind: String,
    /// The origin access control ID; empty with none.
    pub access_control: String,
    /// The name of that origin access control; empty when it is not known.
    pub access_control_name: String,
    /// The Origin Shield Region; empty when Origin Shield is off.
    pub shield_region: String,
    /// `http-only`, `match-viewer` or `https-only`; empty for an S3 or VPC
    /// origin.
    pub protocol: String,
    pub http_port: Option<i32>,
    pub https_port: Option<i32>,
    /// The SSL protocols CloudFront may use to the origin, such as `TLSv1.2`.
    pub ssl_protocols: Vec<String>,
    /// Seconds the origin may take to respond.
    pub read_timeout: Option<i32>,
    pub keepalive_timeout: Option<i32>,
    pub connection_attempts: Option<i32>,
    pub connection_timeout: Option<i32>,
    pub response_completion_timeout: Option<i32>,
    /// The VPC origin ID; empty for any other origin.
    pub vpc_origin_id: String,
}

/// One cache behavior, in precedence order: the default one is last.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Behavior {
    /// 0 for the first behavior.
    pub precedence: usize,
    /// Empty for the default behavior.
    pub path_pattern: String,
    /// The origin or origin group ID.
    pub origin: String,
    /// `allow-all`, `https-only` or `redirect-to-https`.
    pub viewer_protocol: String,
    pub cache_policy: String,
    pub origin_request_policy: String,
    pub response_headers_policy: String,
    /// The names of those policies; empty when not known.
    pub cache_policy_name: String,
    pub origin_request_policy_name: String,
    pub response_headers_policy_name: String,
    pub allowed_methods: Vec<String>,
    pub compress: Option<bool>,
    pub smooth_streaming: Option<bool>,
    /// `viewer-request: arn`, one per CloudFront Function association.
    pub function_associations: Vec<String>,
    /// `origin-request: arn`, one per Lambda@Edge association.
    pub lambda_associations: Vec<String>,
    pub trusted_key_groups: Vec<String>,
    pub field_level_encryption_id: String,
    pub realtime_log_config: String,
    pub grpc: Option<bool>,
}

/// One origin group, as the Origins tab's second table shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OriginGroup {
    pub name: String,
    /// The origin IDs, primary first.
    pub members: Vec<String>,
    /// The HTTP status codes that fail over to the next member.
    pub failover_codes: Vec<i32>,
    /// `default` or `media-quality-based`; empty when not returned.
    pub selection_criteria: String,
}

/// One invalidation, newest first as the API lists them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Invalidation {
    pub id: String,
    /// `Completed` or `InProgress`.
    pub status: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
}

/// One custom error response.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ErrorPage {
    pub error_code: i32,
    pub response_page_path: String,
    pub response_code: String,
    pub min_ttl: Option<i64>,
}

/// The page of one distribution: GetDistribution, and its tags on their
/// own. Nothing from the configuration beyond these fields is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DistributionDetail {
    /// The fresh distribution, in the list's shape.
    pub distribution: Distribution,
    pub default_root_object: String,
    /// The minimum TLS version for viewers, such as `TLSv1.2_2021`.
    pub security_policy: String,
    /// The bucket and prefix standard logging writes to; empty when off.
    pub logging: String,
    /// `sni-only`, `vip` or `static-ip`; empty with the default certificate.
    pub ssl_support_method: String,
    /// Whether standard logging includes cookies; not returned with no
    /// logging configuration.
    pub include_cookies: Option<bool>,
    pub continuous_deployment_policy_id: String,
    /// `none`, `whitelist` or `blacklist`; empty when not returned.
    pub geo_restriction: String,
    pub geo_countries: Vec<String>,
    pub in_progress_invalidations: i32,
    /// The key group IDs that can sign URLs for this distribution.
    pub trusted_key_groups: Vec<String>,
    /// The AWS account numbers that can sign URLs for this distribution.
    pub trusted_signers: Vec<String>,
    pub origins: Vec<Origin>,
    pub origin_groups: Vec<OriginGroup>,
    pub behaviors: Vec<Behavior>,
    pub error_pages: Vec<ErrorPage>,
    /// Sorted by key; the error alone when the tags read failed. Read when
    /// its tab is first shown, as are the invalidations.
    pub tags: Lazy<Vec<(String, String)>>,
    /// The first page of ListInvalidations; the error alone when it failed.
    pub invalidations: Lazy<Vec<Invalidation>>,
    /// Why the policy and access control names could not be read; the
    /// origins and behaviors then show IDs only.
    pub policy_names_error: Option<String>,
}

/// Every tab read empty: a starting point for fixtures.
impl Default for DistributionDetail {
    fn default() -> Self {
        Self {
            distribution: Distribution::default(),
            default_root_object: String::new(),
            security_policy: String::new(),
            logging: String::new(),
            ssl_support_method: String::new(),
            include_cookies: None,
            continuous_deployment_policy_id: String::new(),
            geo_restriction: String::new(),
            geo_countries: Vec::new(),
            in_progress_invalidations: 0,
            trusted_key_groups: Vec::new(),
            trusted_signers: Vec::new(),
            origins: Vec::new(),
            origin_groups: Vec::new(),
            behaviors: Vec::new(),
            error_pages: Vec::new(),
            tags: Some(Ok(Vec::new())),
            invalidations: Some(Ok(Vec::new())),
            policy_names_error: None,
        }
    }
}

impl Origin {
    /// The S3 bucket of an S3 or website origin, by its domain.
    pub fn bucket(&self) -> Option<&str> {
        crate::related::s3_bucket(&self.domain_name)
    }

    fn from_sdk(o: &aws_sdk_cloudfront::types::Origin) -> Self {
        let custom = o.custom_origin_config();
        let vpc = o.vpc_origin_config();
        let kind = if o.vpc_origin_config().is_some() {
            "VPC"
        } else if custom.is_some() {
            "Custom"
        } else {
            "S3"
        };
        Self {
            name: o.id().into(),
            domain_name: o.domain_name().into(),
            path: text(o.origin_path()),
            kind: kind.into(),
            access_control: text(o.origin_access_control_id()),
            access_control_name: String::new(),
            shield_region: o
                .origin_shield()
                .filter(|s| s.enabled())
                .and_then(|s| s.origin_shield_region())
                .unwrap_or_default()
                .into(),
            protocol: custom
                .map(|c| c.origin_protocol_policy().as_str().to_string())
                .unwrap_or_default(),
            http_port: custom.map(|c| c.http_port()),
            https_port: custom.map(|c| c.https_port()),
            ssl_protocols: custom
                .and_then(|c| c.origin_ssl_protocols())
                .map(|p| p.items().iter().map(|p| p.as_str().to_string()).collect())
                .unwrap_or_default(),
            read_timeout: custom
                .and_then(|c| c.origin_read_timeout())
                .or(vpc.and_then(|v| v.origin_read_timeout())),
            keepalive_timeout: custom
                .and_then(|c| c.origin_keepalive_timeout())
                .or(vpc.and_then(|v| v.origin_keepalive_timeout())),
            connection_attempts: o.connection_attempts(),
            connection_timeout: o.connection_timeout(),
            response_completion_timeout: o.response_completion_timeout(),
            vpc_origin_id: vpc
                .map(|v| v.vpc_origin_id().to_string())
                .unwrap_or_default(),
        }
    }
}

/// A behavior row from a cache behavior or the default one: the SDK types
/// have the same getters and no common trait.
macro_rules! behavior {
    ($b:expr, $path:expr) => {{
        let b = $b;
        Behavior {
            path_pattern: $path,
            origin: b.target_origin_id().into(),
            viewer_protocol: b.viewer_protocol_policy().as_str().into(),
            cache_policy: text(b.cache_policy_id()),
            origin_request_policy: text(b.origin_request_policy_id()),
            response_headers_policy: text(b.response_headers_policy_id()),
            allowed_methods: b
                .allowed_methods()
                .map(|m| m.items().iter().map(|m| m.as_str().to_string()).collect())
                .unwrap_or_default(),
            compress: b.compress(),
            smooth_streaming: b.smooth_streaming(),
            function_associations: b
                .function_associations()
                .map(|f| {
                    f.items()
                        .iter()
                        .map(|f| format!("{}: {}", f.event_type().as_str(), f.function_arn()))
                        .collect()
                })
                .unwrap_or_default(),
            lambda_associations: b
                .lambda_function_associations()
                .map(|f| {
                    f.items()
                        .iter()
                        .map(|f| {
                            format!("{}: {}", f.event_type().as_str(), f.lambda_function_arn())
                        })
                        .collect()
                })
                .unwrap_or_default(),
            trusted_key_groups: b
                .trusted_key_groups()
                .filter(|g| g.enabled())
                .map(|g| g.items().to_vec())
                .unwrap_or_default(),
            field_level_encryption_id: text(b.field_level_encryption_id()),
            realtime_log_config: text(b.realtime_log_config_arn()),
            grpc: b.grpc_config().map(|g| g.enabled()),
            ..Default::default()
        }
    }};
}

/// The behaviors in precedence order, then the default one.
fn behaviors(config: &aws_sdk_cloudfront::types::DistributionConfig) -> Vec<Behavior> {
    let mut rows: Vec<Behavior> = config
        .cache_behaviors()
        .map(|b| b.items())
        .unwrap_or_default()
        .iter()
        .map(|b| behavior!(b, b.path_pattern().into()))
        .collect();
    if let Some(b) = config.default_cache_behavior() {
        rows.push(behavior!(b, String::new()));
    }
    for (precedence, row) in rows.iter_mut().enumerate() {
        row.precedence = precedence;
    }
    rows
}

impl DistributionDetail {
    fn from_sdk(d: &aws_sdk_cloudfront::types::Distribution) -> Self {
        let config = d.distribution_config();
        let viewer = config.and_then(|c| c.viewer_certificate());
        let origins: Vec<Origin> = config
            .and_then(|c| c.origins())
            .map(|o| o.items().iter().map(Origin::from_sdk).collect())
            .unwrap_or_default();
        let distribution = Distribution {
            id: d.id().into(),
            arn: d.arn().into(),
            domain_name: d.domain_name().into(),
            aliases: config
                .and_then(|c| c.aliases())
                .map(|a| a.items().to_vec())
                .unwrap_or_default(),
            origins: origins.iter().map(|o| o.domain_name.clone()).collect(),
            comment: config.map(|c| c.comment()).unwrap_or_default().into(),
            status: d.status().into(),
            enabled: config.is_some_and(|c| c.enabled()),
            last_modified: crate::time::utc(Some(d.last_modified_time()).filter(|t| t.secs() > 0)),
            price_class: text(config.and_then(|c| c.price_class()).map(|p| p.as_str())),
            http_version: text(config.and_then(|c| c.http_version()).map(|h| h.as_str())),
            ipv6: config.and_then(|c| c.is_ipv6_enabled()).unwrap_or_default(),
            staging: config.and_then(|c| c.staging()).unwrap_or_default(),
            web_acl: text(config.and_then(|c| c.web_acl_id())),
            certificate: text(
                viewer.and_then(|v| v.acm_certificate_arn().or(v.iam_certificate_id())),
            ),
            security_policy: text(
                viewer
                    .and_then(|v| v.minimum_protocol_version())
                    .map(|p| p.as_str()),
            ),
            connection_mode: text(config.and_then(|c| c.connection_mode()).map(|m| m.as_str())),
            anycast_ip_list_id: text(config.and_then(|c| c.anycast_ip_list_id())),
        };
        let geo = config
            .and_then(|c| c.restrictions())
            .and_then(|r| r.geo_restriction());
        Self {
            distribution,
            default_root_object: text(config.and_then(|c| c.default_root_object())),
            security_policy: text(
                viewer
                    .and_then(|v| v.minimum_protocol_version())
                    .map(|p| p.as_str()),
            ),
            logging: config
                .and_then(|c| c.logging())
                .filter(|l| l.enabled())
                .map(|l| format!("{}/{}", l.bucket(), l.prefix()))
                .unwrap_or_default(),
            ssl_support_method: text(
                viewer
                    .and_then(|v| v.ssl_support_method())
                    .map(|m| m.as_str()),
            ),
            include_cookies: config
                .and_then(|c| c.logging())
                .map(|l| l.include_cookies()),
            continuous_deployment_policy_id: text(
                config.and_then(|c| c.continuous_deployment_policy_id()),
            ),
            geo_restriction: text(geo.map(|g| g.restriction_type().as_str())),
            geo_countries: geo.map(|g| g.items().to_vec()).unwrap_or_default(),
            in_progress_invalidations: d.in_progress_invalidation_batches(),
            trusted_key_groups: d
                .active_trusted_key_groups()
                .filter(|g| g.enabled())
                .map(|g| g.items().iter().map(|g| text(g.key_group_id())).collect())
                .unwrap_or_default(),
            trusted_signers: d
                .active_trusted_signers()
                .filter(|s| s.enabled())
                .map(|s| {
                    s.items()
                        .iter()
                        .map(|s| text(s.aws_account_number()))
                        .collect()
                })
                .unwrap_or_default(),
            origins,
            origin_groups: config
                .and_then(|c| c.origin_groups())
                .map(|g| {
                    g.items()
                        .iter()
                        .map(|g| OriginGroup {
                            name: g.id().into(),
                            members: g
                                .members()
                                .map(|m| m.items().iter().map(|m| m.origin_id().into()).collect())
                                .unwrap_or_default(),
                            failover_codes: g
                                .failover_criteria()
                                .and_then(|f| f.status_codes())
                                .map(|c| c.items().to_vec())
                                .unwrap_or_default(),
                            selection_criteria: text(g.selection_criteria().map(|c| c.as_str())),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            behaviors: config.map(behaviors).unwrap_or_default(),
            error_pages: config
                .and_then(|c| c.custom_error_responses())
                .map(|e| {
                    e.items()
                        .iter()
                        .map(|e| ErrorPage {
                            error_code: e.error_code(),
                            response_page_path: text(e.response_page_path()),
                            response_code: text(e.response_code()),
                            min_ttl: e.error_caching_min_ttl(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            tags: None,
            invalidations: None,
            policy_names_error: None,
        }
    }
}

pub struct CloudFrontClient {
    config: AwsConfig,
}

impl CloudFrontClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// The page of the distribution `id`: GetDistribution and the names of
    /// the policies it uses at once. Its invalidations and tags are each
    /// read when their tab is first shown.
    pub async fn distribution_details(&self, id: &str) -> Result<DistributionDetail> {
        let client = self.config.cloudfront_client();
        let (got, (names, names_error)) = tokio::join!(
            crate::call::bounded(
                "CloudFront GetDistribution",
                client.get_distribution().id(id).send()
            ),
            self.policy_names(),
        );
        let got = got?;
        let distribution = got
            .distribution()
            .ok_or_else(|| anyhow!("CloudFront GetDistribution {id}: no distribution returned"))?;
        let mut detail = DistributionDetail::from_sdk(distribution);
        detail.policy_names_error = names_error;
        let name = |id: &str| names.get(id).cloned().unwrap_or_default();
        for origin in &mut detail.origins {
            origin.access_control_name = name(&origin.access_control);
        }
        for behavior in &mut detail.behaviors {
            behavior.cache_policy_name = name(&behavior.cache_policy);
            behavior.origin_request_policy_name = name(&behavior.origin_request_policy);
            behavior.response_headers_policy_name = name(&behavior.response_headers_policy);
        }
        Ok(detail)
    }

    /// The tags of the distribution `arn`, by key.
    pub async fn tags(&self, arn: &str) -> std::result::Result<Vec<(String, String)>, String> {
        let call = self
            .config
            .cloudfront_client()
            .list_tags_for_resource()
            .resource(arn)
            .send();
        crate::call::bounded("CloudFront ListTagsForResource", call)
            .await
            .map(|out| {
                let items = out.tags().map(|t| t.items()).unwrap_or_default();
                crate::tags::sorted(items.iter().map(|t| (t.key(), t.value())))
            })
            .map_err(|e| format!("{e:#}"))
    }

    /// The invalidations of the distribution `id`, newest first.
    pub async fn invalidations(&self, id: &str) -> std::result::Result<Vec<Invalidation>, String> {
        // shortcut: the first page of up to 100 invalidations, newest
        // first; page on when a distribution needs the older ones.
        let call = self
            .config
            .cloudfront_client()
            .list_invalidations()
            .distribution_id(id)
            .send();
        crate::call::bounded("CloudFront ListInvalidations", call)
            .await
            .map(|out| {
                out.invalidation_list()
                    .map(|list| {
                        list.items()
                            .iter()
                            .map(|i| Invalidation {
                                id: i.id().into(),
                                status: i.status().into(),
                                created: crate::time::utc(Some(i.create_time())),
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .map_err(|e| format!("{e:#}"))
    }

    /// ID to name of the cache, origin request and response headers policies
    /// and origin access controls of the account: four list reads feeding
    /// every row of a page. One that fails leaves its names out, so those
    /// rows show only the ID; the first error comes back with the names.
    async fn policy_names(&self) -> (std::collections::BTreeMap<String, String>, Option<String>) {
        let mut error: Option<String> = None;
        let client = self.config.cloudfront_client();
        let mut names = std::collections::BTreeMap::new();
        // shortcut: 20 pages of 100 a list is far past any account's policies.
        let mut marker: Option<String> = None;
        for _ in 0..20 {
            let page = match crate::call::bounded(
                "CloudFront ListCachePolicies",
                client
                    .list_cache_policies()
                    .set_marker(marker.take())
                    .send(),
            )
            .await
            {
                Ok(page) => page,
                Err(e) => {
                    error.get_or_insert(format!("{e:#}"));
                    break;
                }
            };
            let Some(list) = page.cache_policy_list() else {
                break;
            };
            for item in list.items() {
                if let Some(policy) = item.cache_policy() {
                    let name = policy.cache_policy_config().map(|c| c.name());
                    names.insert(policy.id().to_string(), text(name));
                }
            }
            marker = list.next_marker().map(str::to_string);
            if marker.is_none() {
                break;
            }
        }
        let mut marker: Option<String> = None;
        for _ in 0..20 {
            let page = match crate::call::bounded(
                "CloudFront ListOriginRequestPolicies",
                client
                    .list_origin_request_policies()
                    .set_marker(marker.take())
                    .send(),
            )
            .await
            {
                Ok(page) => page,
                Err(e) => {
                    error.get_or_insert(format!("{e:#}"));
                    break;
                }
            };
            let Some(list) = page.origin_request_policy_list() else {
                break;
            };
            for item in list.items() {
                if let Some(policy) = item.origin_request_policy() {
                    let name = policy.origin_request_policy_config().map(|c| c.name());
                    names.insert(policy.id().to_string(), text(name));
                }
            }
            marker = list.next_marker().map(str::to_string);
            if marker.is_none() {
                break;
            }
        }
        let mut marker: Option<String> = None;
        for _ in 0..20 {
            let page = match crate::call::bounded(
                "CloudFront ListResponseHeadersPolicies",
                client
                    .list_response_headers_policies()
                    .set_marker(marker.take())
                    .send(),
            )
            .await
            {
                Ok(page) => page,
                Err(e) => {
                    error.get_or_insert(format!("{e:#}"));
                    break;
                }
            };
            let Some(list) = page.response_headers_policy_list() else {
                break;
            };
            for item in list.items() {
                if let Some(policy) = item.response_headers_policy() {
                    let name = policy.response_headers_policy_config().map(|c| c.name());
                    names.insert(policy.id().to_string(), text(name));
                }
            }
            marker = list.next_marker().map(str::to_string);
            if marker.is_none() {
                break;
            }
        }
        let mut marker: Option<String> = None;
        for _ in 0..20 {
            let page = match crate::call::bounded(
                "CloudFront ListOriginAccessControls",
                client
                    .list_origin_access_controls()
                    .set_marker(marker.take())
                    .send(),
            )
            .await
            {
                Ok(page) => page,
                Err(e) => {
                    error.get_or_insert(format!("{e:#}"));
                    break;
                }
            };
            let Some(list) = page.origin_access_control_list() else {
                break;
            };
            for item in list.items() {
                names.insert(item.id().to_string(), item.name().to_string());
            }
            marker = list.next_marker().map(str::to_string);
            if marker.is_none() {
                break;
            }
        }
        (names, error)
    }

    /// Every distribution of the account, by ID.
    pub async fn list_distributions(&self) -> Result<Vec<Distribution>> {
        let read = async {
            let mut pages = self
                .config
                .cloudfront_client()
                .list_distributions()
                .into_paginator()
                .page_size(PAGE_SIZE)
                .send();
            let mut distributions = Vec::new();
            while let Some(page) = pages.next().await {
                let page = page.map_err(|error| {
                    anyhow!(
                        "CloudFront ListDistributions: {}",
                        aws_sdk_cloudfront::error::DisplayErrorContext(error)
                    )
                })?;
                if let Some(list) = page.distribution_list() {
                    distributions.extend(list.items().iter().map(Distribution::from_sdk));
                }
            }
            Ok::<_, anyhow::Error>(distributions)
        };
        let mut distributions: Vec<Distribution> =
            tokio::time::timeout(TIMEOUT, read).await.map_err(|_| {
                anyhow!(
                    "CloudFront ListDistributions timed out after {}s",
                    TIMEOUT.as_secs()
                )
            })??;
        distributions.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(distributions)
    }
}

#[cfg(test)]
mod tests;
