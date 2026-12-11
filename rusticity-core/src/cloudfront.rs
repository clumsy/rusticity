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

pub struct CloudFrontClient {
    config: AwsConfig,
}

impl CloudFrontClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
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
