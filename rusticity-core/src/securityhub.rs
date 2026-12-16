//! Read-only Security Hub findings, as the console Findings list and
//! finding page show them: GetFindings with the console's default filters
//! (record state ACTIVE, workflow status NEW or NOTIFIED), newest update
//! first, at most [`PAGES`] pages of [`BATCH`]. A finding's page reads it
//! again by its ID, and its resources, remediation and network come with
//! it. Security Hub turned off here is an empty list, not a failure.
//! Nothing is ever updated: not a finding, not its workflow.
use crate::call::bounded;
use crate::config::AwsConfig;
use crate::pagination::Capped;
use crate::text::text;
use crate::time::utc_text;
use anyhow::{anyhow, Result};
use aws_sdk_securityhub::operation::get_findings::GetFindingsOutput;
use aws_sdk_securityhub::types::{
    AwsSecurityFinding, AwsSecurityFindingFilters, SortCriterion, SortOrder, StringFilter,
    StringFilterComparison,
};

/// The pages of findings read before a list stops. shortcut: the list holds
/// the newest 1000 findings of 100 a page; upgrade by paging on demand.
const PAGES: usize = 10;
/// The most findings GetFindings returns in a page.
const BATCH: i32 = 100;

/// One resource a finding names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindingResource {
    /// `AwsEc2Instance`, `AwsS3Bucket`, `Other`, ...
    pub resource_type: String,
    /// An ARN for most types, else the ID the product gave it.
    pub id: String,
    /// `aws`, `aws-cn` or `aws-us-gov`.
    pub partition: String,
    pub region: String,
}

/// The network a finding was seen on: connection direction, protocol and
/// both ends.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindingNetwork {
    /// `IN` or `OUT`.
    pub direction: String,
    pub protocol: String,
    pub source_ipv4: String,
    pub source_ipv6: String,
    pub source_port: Option<i32>,
    pub source_domain: String,
    pub destination_ipv4: String,
    pub destination_ipv6: String,
    pub destination_port: Option<i32>,
    pub destination_domain: String,
}

/// One finding, as the list and the page show it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Finding {
    /// The finding ID the product gave it; an ARN for AWS products.
    pub id: String,
    pub generator_id: String,
    pub title: String,
    pub description: String,
    /// `CRITICAL`, `HIGH`, `MEDIUM`, `LOW`, `INFORMATIONAL`; empty when not
    /// returned.
    pub severity_label: String,
    /// 0 to 100.
    pub severity_score: Option<i32>,
    /// `NEW`, `NOTIFIED`, `SUPPRESSED` or `RESOLVED`.
    pub workflow_status: String,
    /// `ACTIVE` or `ARCHIVED`.
    pub record_state: String,
    pub region: String,
    pub account_id: String,
    pub company: String,
    pub product: String,
    /// `PASSED`, `FAILED`, `WARNING` or `NOT_AVAILABLE`; empty when the
    /// finding has no compliance.
    pub compliance_status: String,
    pub related_requirements: Vec<String>,
    /// `Software and Configuration Checks/Industry and Regulatory Standards`.
    pub types: Vec<String>,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub updated: String,
    pub first_observed: String,
    pub last_observed: String,
    pub resources: Vec<FindingResource>,
    pub recommendation_text: String,
    pub recommendation_url: String,
    pub network: Option<FindingNetwork>,
}

fn network(n: &aws_sdk_securityhub::types::Network) -> FindingNetwork {
    FindingNetwork {
        direction: text(n.direction().map(|d| d.as_str())),
        protocol: text(n.protocol()),
        source_ipv4: text(n.source_ipv4()),
        source_ipv6: text(n.source_ipv6()),
        source_port: n.source_port(),
        source_domain: text(n.source_domain()),
        destination_ipv4: text(n.destination_ipv4()),
        destination_ipv6: text(n.destination_ipv6()),
        destination_port: n.destination_port(),
        destination_domain: text(n.destination_domain()),
    }
}

fn finding(f: &AwsSecurityFinding) -> Finding {
    let when = |t: Option<&str>| t.map(utc_text).unwrap_or_default();
    let compliance = f.compliance();
    let recommendation = f.remediation().and_then(|r| r.recommendation());
    Finding {
        id: text(f.id()),
        generator_id: text(f.generator_id()),
        title: text(f.title()),
        description: text(f.description()),
        severity_label: text(f.severity().and_then(|s| s.label()).map(|l| l.as_str())),
        severity_score: f.severity().and_then(|s| s.normalized()),
        workflow_status: text(f.workflow().and_then(|w| w.status()).map(|s| s.as_str())),
        record_state: text(f.record_state().map(|s| s.as_str())),
        region: text(f.region()),
        account_id: text(f.aws_account_id()),
        company: text(f.company_name()),
        product: text(f.product_name()),
        compliance_status: text(compliance.and_then(|c| c.status()).map(|s| s.as_str())),
        related_requirements: compliance
            .map(|c| c.related_requirements().to_vec())
            .unwrap_or_default(),
        types: f.types().to_vec(),
        created: when(f.created_at()),
        updated: when(f.updated_at()),
        first_observed: when(f.first_observed_at()),
        last_observed: when(f.last_observed_at()),
        resources: f
            .resources()
            .iter()
            .map(|r| FindingResource {
                resource_type: text(r.r#type()),
                id: text(r.id()),
                partition: text(r.partition().map(|p| p.as_str())),
                region: text(r.region()),
            })
            .collect(),
        recommendation_text: text(recommendation.and_then(|r| r.text())),
        recommendation_url: text(recommendation.and_then(|r| r.url())),
        network: f.network().map(network),
    }
}

/// `value` equals, as one filter of a field.
fn equals(value: &str) -> StringFilter {
    StringFilter::builder()
        .value(value)
        .comparison(StringFilterComparison::Equals)
        .build()
}

/// `out` as findings; a finding the API returned with no ID is none.
fn findings(out: &GetFindingsOutput) -> impl Iterator<Item = Finding> + '_ {
    out.findings()
        .iter()
        .map(finding)
        .filter(|f| !f.id.is_empty())
}

pub struct SecurityHubClient {
    config: AwsConfig,
}

impl SecurityHubClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// The active findings not yet resolved or suppressed, newest update
    /// first, and whether they are all of them. Security Hub not turned on
    /// here (InvalidAccessException): none.
    pub async fn list_findings(&self) -> Result<Capped<Finding>> {
        let client = self.config.securityhub_client();
        let what = "Security Hub GetFindings";
        let filters = AwsSecurityFindingFilters::builder()
            .record_state(equals("ACTIVE"))
            .workflow_status(equals("NEW"))
            .workflow_status(equals("NOTIFIED"))
            .build();
        let sort = SortCriterion::builder()
            .field("UpdatedAt")
            .sort_order(SortOrder::Descending)
            .build();
        let mut rows = Vec::new();
        let mut token = None;
        for _ in 0..PAGES {
            let call = client
                .get_findings()
                .filters(filters.clone())
                .sort_criteria(sort.clone())
                .max_results(BATCH)
                .set_next_token(token.take())
                .send();
            let page = bounded(what, async {
                match call.await {
                    Err(e)
                        if e.as_service_error()
                            .is_some_and(|e| e.is_invalid_access_exception()) =>
                    {
                        Ok(None)
                    }
                    other => other.map(Some),
                }
            })
            .await?;
            let Some(page) = page else {
                return Ok(Capped::default());
            };
            rows.extend(findings(&page));
            token = page
                .next_token()
                .filter(|t| !t.is_empty())
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        Ok(Capped {
            rows,
            complete: token.is_none(),
        })
    }

    /// The finding `id`, whatever its state, read fresh.
    pub async fn finding_details(&self, id: &str) -> Result<Finding> {
        let filters = AwsSecurityFindingFilters::builder().id(equals(id)).build();
        let call = self
            .config
            .securityhub_client()
            .get_findings()
            .filters(filters)
            .max_results(1)
            .send();
        let out = bounded("Security Hub GetFindings", call).await?;
        let found = findings(&out).find(|f| f.id == id);
        found.ok_or_else(|| anyhow!("Security Hub finding not found or not accessible: {id}"))
    }

    /// The IDs of the resources the finding `id` names that are ARNs.
    pub async fn references(&self, id: &str) -> Result<Vec<String>> {
        Ok(self
            .finding_details(id)
            .await?
            .resources
            .into_iter()
            .map(|r| r.id)
            .filter(|id| id.starts_with("arn:"))
            .collect())
    }
}

#[cfg(test)]
mod tests;
