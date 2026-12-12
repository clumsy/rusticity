//! Read-only CloudFront distribution metadata, as the console Distributions
//! list shows it: ListDistributions alone, every page, `PAGE_SIZE` a call.
//! CloudFront is global: every Region lists the same distributions, and the
//! SDK sends each call to the partition's global endpoint.
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_cloudfront::types::DistributionSummary;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(30);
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
            last_modified: crate::ec2::utc(Some(d.last_modified_time()).filter(|t| t.secs() > 0)),
            price_class: d.price_class().as_str().into(),
            http_version: d.http_version().as_str().into(),
            ipv6: d.is_ipv6_enabled(),
            staging: d.staging(),
            web_acl: d.web_acl_id().into(),
            certificate: viewer
                .and_then(|v| v.acm_certificate_arn().or(v.iam_certificate_id()))
                .unwrap_or_default()
                .into(),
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
    /// The Origin Shield Region; empty when Origin Shield is off.
    pub shield_region: String,
    /// `http-only`, `match-viewer` or `https-only`; empty for an S3 or VPC
    /// origin.
    pub protocol: String,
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
    pub origins: Vec<Origin>,
    pub behaviors: Vec<Behavior>,
    pub error_pages: Vec<ErrorPage>,
    /// Sorted by key; the error alone when the tags read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

/// Every tab read empty: a starting point for fixtures.
impl Default for DistributionDetail {
    fn default() -> Self {
        Self {
            distribution: Distribution::default(),
            default_root_object: String::new(),
            security_policy: String::new(),
            logging: String::new(),
            origins: Vec::new(),
            behaviors: Vec::new(),
            error_pages: Vec::new(),
            tags: Ok(Vec::new()),
        }
    }
}

fn text(value: Option<&str>) -> String {
    value.unwrap_or_default().to_string()
}

impl Origin {
    /// The S3 bucket of an S3 or website origin, by its domain.
    pub fn bucket(&self) -> Option<&str> {
        crate::related::s3_bucket(&self.domain_name)
    }

    fn from_sdk(o: &aws_sdk_cloudfront::types::Origin) -> Self {
        let custom = o.custom_origin_config();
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
            shield_region: o
                .origin_shield()
                .filter(|s| s.enabled())
                .and_then(|s| s.origin_shield_region())
                .unwrap_or_default()
                .into(),
            protocol: custom
                .map(|c| c.origin_protocol_policy().as_str().to_string())
                .unwrap_or_default(),
        }
    }
}

/// The behaviors in precedence order, then the default one.
fn behaviors(config: &aws_sdk_cloudfront::types::DistributionConfig) -> Vec<Behavior> {
    let mut rows: Vec<Behavior> = config
        .cache_behaviors()
        .map(|b| b.items())
        .unwrap_or_default()
        .iter()
        .map(|b| Behavior {
            path_pattern: b.path_pattern().into(),
            origin: b.target_origin_id().into(),
            viewer_protocol: b.viewer_protocol_policy().as_str().into(),
            cache_policy: text(b.cache_policy_id()),
            origin_request_policy: text(b.origin_request_policy_id()),
            response_headers_policy: text(b.response_headers_policy_id()),
            ..Default::default()
        })
        .collect();
    if let Some(b) = config.default_cache_behavior() {
        rows.push(Behavior {
            origin: b.target_origin_id().into(),
            viewer_protocol: b.viewer_protocol_policy().as_str().into(),
            cache_policy: text(b.cache_policy_id()),
            origin_request_policy: text(b.origin_request_policy_id()),
            response_headers_policy: text(b.response_headers_policy_id()),
            ..Default::default()
        });
    }
    for (precedence, row) in rows.iter_mut().enumerate() {
        row.precedence = precedence;
    }
    rows
}

impl DistributionDetail {
    fn from_sdk(
        d: &aws_sdk_cloudfront::types::Distribution,
        tags: std::result::Result<Vec<(String, String)>, String>,
    ) -> Self {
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
            last_modified: crate::ec2::utc(Some(d.last_modified_time()).filter(|t| t.secs() > 0)),
            price_class: text(config.and_then(|c| c.price_class()).map(|p| p.as_str())),
            http_version: text(config.and_then(|c| c.http_version()).map(|h| h.as_str())),
            ipv6: config.and_then(|c| c.is_ipv6_enabled()).unwrap_or_default(),
            staging: config.and_then(|c| c.staging()).unwrap_or_default(),
            web_acl: text(config.and_then(|c| c.web_acl_id())),
            certificate: text(
                viewer.and_then(|v| v.acm_certificate_arn().or(v.iam_certificate_id())),
            ),
        };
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
            origins,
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
            tags,
        }
    }
}

/// A call bounded by [`TIMEOUT`], with the SDK error spelled out.
async fn bounded<T, E>(
    what: &str,
    call: impl std::future::Future<Output = Result<T, E>>,
) -> Result<T>
where
    E: std::error::Error + Send + Sync + 'static,
{
    match tokio::time::timeout(TIMEOUT, call).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(anyhow!(
            "{what}: {}",
            aws_sdk_cloudfront::error::DisplayErrorContext(error)
        )),
        Err(_) => Err(anyhow!("{what} timed out after {}s", TIMEOUT.as_secs())),
    }
}

pub struct CloudFrontClient {
    config: AwsConfig,
}

impl CloudFrontClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// The page of the distribution `id`: GetDistribution, and
    /// ListTagsForResource on `arn` at once, which fails on its own.
    pub async fn distribution_details(&self, id: &str, arn: &str) -> Result<DistributionDetail> {
        let client = self.config.cloudfront_client();
        let (got, tags) = tokio::join!(
            bounded(
                "CloudFront GetDistribution",
                client.get_distribution().id(id).send()
            ),
            bounded(
                "CloudFront ListTagsForResource",
                client.list_tags_for_resource().resource(arn).send()
            ),
        );
        let got = got?;
        let distribution = got
            .distribution()
            .ok_or_else(|| anyhow!("CloudFront GetDistribution {id}: no distribution returned"))?;
        let tags = tags
            .map(|out| {
                let mut tags: Vec<(String, String)> = out
                    .tags()
                    .map(|t| t.items())
                    .unwrap_or_default()
                    .iter()
                    .map(|t| (t.key().to_string(), text(t.value())))
                    .collect();
                tags.sort();
                tags
            })
            .map_err(|e| format!("{e:#}"));
        Ok(DistributionDetail::from_sdk(distribution, tags))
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
