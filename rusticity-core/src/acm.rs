//! Read-only ACM certificate metadata. The inventory comes from
//! ListCertificates alone; the page of one certificate from
//! DescribeCertificate and ListTagsForCertificate. Never GetCertificate or
//! ExportCertificate: no certificate body, chain or private key is read.
//!
//! ListCertificates returns only RSA_2048 certificates unless key types are
//! requested explicitly, so every key algorithm the SDK knows is included.
//! Every certificate status is listed (none is filtered out).
use crate::call::Lazy;
use crate::config::AwsConfig;
use crate::pagination::{Pagination, StopReason};
use anyhow::{bail, Context, Result};
use aws_sdk_acm::types::{Filters, KeyAlgorithm};
use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use std::time::Duration;

const LIST_TIMEOUT: Duration = Duration::from_secs(30);
/// Fail explicitly at the bound rather than present an incomplete inventory.
const MAX_PAGES: usize = 1000;
/// ListCertificates permits MaxItems 1..=1000.
const PAGE_SIZE: i32 = 1000;

/// Metadata for one certificate, entirely from ListCertificates. Never the
/// certificate body, chain or private key. Enum values keep their AWS wire
/// form (e.g. `AMAZON_ISSUED`); absent values stay `None`/empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Certificate {
    pub arn: String,
    /// The final ARN segment after `certificate/`.
    pub id: String,
    pub domain_name: String,
    pub additional_names: Vec<String>,
    /// AWS truncated `additional_names` in the summary.
    pub more_names: bool,
    pub cert_type: String,
    pub status: String,
    pub in_use: Option<bool>,
    pub exported: Option<bool>,
    pub renewal_eligibility: String,
    pub key_algorithm: String,
    pub managed_by: String,
    /// RFC3339 UTC, or empty when the SDK omitted it.
    pub not_before: String,
    pub not_after: String,
    pub created_at: String,
    pub issued_at: String,
    pub imported_at: String,
    pub revoked_at: String,
    /// `ENABLED` or `DISABLED`.
    pub export_option: String,
    pub key_usages: Vec<String>,
    pub extended_key_usages: Vec<String>,
    /// `CLIENT_AND_SERVER_AUTH`, `CLIENT_AUTH_ONLY` or a similar value.
    pub certificate_usage: String,
    /// Where the key pair came from, as AWS names it.
    pub key_pair_origin: String,
}

/// One domain of a certificate, as its page lists it. Enum values keep
/// their AWS wire form; empty strings are fields the API did not return.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DomainValidation {
    pub domain: String,
    /// `SUCCESS`, `PENDING_VALIDATION` or `FAILED`.
    pub status: String,
    /// Its status in the latest managed renewal; empty with none.
    pub renewal_status: String,
    /// `DNS`, `EMAIL` or `HTTP`.
    pub method: String,
    /// The DNS record ACM looks up to validate the domain.
    pub record_name: String,
    pub record_type: String,
    pub record_value: String,
    /// The domain the validation emails go to (email validation).
    pub validation_domain: String,
    pub validation_emails: Vec<String>,
    /// HTTP validation: the redirect ACM follows.
    pub redirect_from: String,
    pub redirect_to: String,
}

/// The page of one certificate: DescribeCertificate, then its tags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertificateDetail {
    /// The fresh metadata, in the list's shape.
    pub certificate: Certificate,
    pub serial: String,
    pub issuer: String,
    pub signature_algorithm: String,
    /// Why a request failed, such as `CAA_ERROR`.
    pub failure_reason: String,
    /// `PENDING_AUTO_RENEWAL`, `PENDING_VALIDATION`, `SUCCESS` or `FAILED`.
    pub renewal_status: String,
    /// Why a managed renewal failed, such as `CAA_ERROR`.
    pub renewal_status_reason: String,
    /// RFC3339 UTC of the last renewal status change.
    pub renewal_updated_at: String,
    pub subject: String,
    pub revocation_reason: String,
    /// The private CA that issued it.
    pub authority_arn: String,
    /// The ARNs of the resources that use it.
    pub in_use_by: Vec<String>,
    pub domains: Vec<DomainValidation>,
    /// Sorted by key; the error alone when the tags read failed.
    pub tags: Lazy<Vec<(String, String)>>,
}

/// Every tab read empty: a starting point for fixtures.
impl Default for CertificateDetail {
    fn default() -> Self {
        Self {
            certificate: Certificate::default(),
            serial: String::new(),
            issuer: String::new(),
            signature_algorithm: String::new(),
            failure_reason: String::new(),
            renewal_status: String::new(),
            renewal_status_reason: String::new(),
            renewal_updated_at: String::new(),
            subject: String::new(),
            revocation_reason: String::new(),
            authority_arn: String::new(),
            in_use_by: Vec::new(),
            domains: Vec::new(),
            tags: Some(Ok(Vec::new())),
        }
    }
}

fn rfc3339(ts: Option<&DateTime>) -> String {
    ts.and_then(|dt| dt.fmt(Format::DateTime).ok())
        .unwrap_or_default()
}

/// `arn:<partition>:acm:<region>:<account>:certificate/<id>`; returns the id.
pub fn certificate_id(arn: &str) -> Result<&str> {
    let parts: Vec<_> = arn.splitn(6, ':').collect();
    if parts.first() != Some(&"arn") || parts.get(2) != Some(&"acm") {
        bail!("not an ACM certificate ARN: {arn:?}");
    }
    let id = parts
        .get(5)
        .and_then(|resource| resource.strip_prefix("certificate/"));
    match id {
        Some(id)
            if !parts[1].is_empty()
                && !parts[3].is_empty()
                && parts[4].len() == 12
                && parts[4].bytes().all(|c| c.is_ascii_digit())
                && !id.is_empty()
                && !id.contains('/')
                && !arn.chars().any(char::is_control) =>
        {
            Ok(id)
        }
        _ => bail!("malformed ACM certificate ARN: {arn:?}"),
    }
}

pub struct AcmClient {
    config: AwsConfig,
}

/// The domains of a certificate with their validation, and each one's
/// status in the latest managed renewal.
fn domains(detail: &aws_sdk_acm::types::CertificateDetail) -> Vec<DomainValidation> {
    let renewal = detail
        .renewal_summary()
        .map(|r| r.domain_validation_options())
        .unwrap_or_default();
    detail
        .domain_validation_options()
        .iter()
        .map(|d| {
            let record = d.resource_record();
            let redirect = d.http_redirect();
            DomainValidation {
                domain: d.domain_name().to_string(),
                status: d
                    .validation_status()
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_default(),
                renewal_status: renewal
                    .iter()
                    .find(|r| r.domain_name() == d.domain_name())
                    .and_then(|r| r.validation_status())
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_default(),
                method: d
                    .validation_method()
                    .map(|m| m.as_str().to_string())
                    .unwrap_or_default(),
                record_name: record.map(|r| r.name().to_string()).unwrap_or_default(),
                record_type: record
                    .map(|r| r.r#type().as_str().to_string())
                    .unwrap_or_default(),
                record_value: record.map(|r| r.value().to_string()).unwrap_or_default(),
                validation_domain: d.validation_domain().unwrap_or_default().to_string(),
                validation_emails: d.validation_emails().to_vec(),
                redirect_from: redirect
                    .and_then(|r| r.redirect_from())
                    .unwrap_or_default()
                    .to_string(),
                redirect_to: redirect
                    .and_then(|r| r.redirect_to())
                    .unwrap_or_default()
                    .to_string(),
            }
        })
        .collect()
}

impl AcmClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// The page of certificate `arn`: DescribeCertificate. Its tags are read
    /// when their tab is first shown. Never its body, chain or private key.
    pub async fn certificate_details(&self, arn: &str) -> Result<CertificateDetail> {
        let id = certificate_id(arn)?.to_string();
        let client = self.config.acm_client();
        let described = crate::call::bounded(
            "ACM DescribeCertificate",
            client.describe_certificate().certificate_arn(arn).send(),
        )
        .await?;
        let detail = described
            .certificate()
            .with_context(|| format!("ACM DescribeCertificate {arn}: no certificate returned"))?;
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        let in_use_by = detail.in_use_by().to_vec();
        let certificate = Certificate {
            arn: arn.into(),
            id,
            domain_name: text(detail.domain_name()),
            additional_names: detail.subject_alternative_names().to_vec(),
            more_names: false,
            cert_type: text(detail.r#type().map(|v| v.as_str())),
            status: text(detail.status().map(|v| v.as_str())),
            in_use: Some(!in_use_by.is_empty()),
            exported: None,
            renewal_eligibility: text(detail.renewal_eligibility().map(|v| v.as_str())),
            key_algorithm: text(detail.key_algorithm().map(|v| v.as_str())),
            managed_by: text(detail.managed_by().map(|v| v.as_str())),
            not_before: rfc3339(detail.not_before()),
            not_after: rfc3339(detail.not_after()),
            created_at: rfc3339(detail.created_at()),
            issued_at: rfc3339(detail.issued_at()),
            imported_at: rfc3339(detail.imported_at()),
            revoked_at: rfc3339(detail.revoked_at()),
            export_option: text(
                detail
                    .options()
                    .and_then(|o| o.export())
                    .map(|v| v.as_str()),
            ),
            key_usages: detail
                .key_usages()
                .iter()
                .filter_map(|k| k.name())
                .map(|k| k.as_str().to_string())
                .collect(),
            extended_key_usages: detail
                .extended_key_usages()
                .iter()
                .filter_map(|k| k.name().map(|n| n.as_str()).or(k.oid()))
                .map(String::from)
                .collect(),
            certificate_usage: text(detail.certificate_usage().map(|v| v.as_str())),
            key_pair_origin: text(detail.certificate_key_pair_origin().map(|v| v.as_str())),
        };
        Ok(CertificateDetail {
            certificate,
            serial: text(detail.serial()),
            issuer: text(detail.issuer()),
            signature_algorithm: text(detail.signature_algorithm()),
            failure_reason: text(detail.failure_reason().map(|v| v.as_str())),
            renewal_status: text(
                detail
                    .renewal_summary()
                    .map(|r| r.renewal_status().as_str()),
            ),
            renewal_status_reason: text(
                detail
                    .renewal_summary()
                    .and_then(|r| r.renewal_status_reason())
                    .map(|v| v.as_str()),
            ),
            renewal_updated_at: rfc3339(detail.renewal_summary().map(|r| r.updated_at())),
            subject: text(detail.subject()),
            revocation_reason: text(detail.revocation_reason().map(|v| v.as_str())),
            authority_arn: text(detail.certificate_authority_arn()),
            in_use_by,
            domains: domains(detail),
            tags: None,
        })
    }

    /// The tags of certificate `arn`, by key.
    pub async fn tags(&self, arn: &str) -> std::result::Result<Vec<(String, String)>, String> {
        crate::call::bounded(
            "ACM ListTagsForCertificate",
            self.config
                .acm_client()
                .list_tags_for_certificate()
                .certificate_arn(arn)
                .send(),
        )
        .await
        .map(|out| crate::tags::sorted(out.tags().iter().map(|t| (t.key(), t.value()))))
        .map_err(|e| format!("{e:#}"))
    }

    /// All certificates in the Region, sorted by domain name then ARN. The
    /// whole read is bounded by 30s; a repeated token or the page cap is an
    /// error, never a partial success.
    pub async fn list_certificates(&self) -> Result<Vec<Certificate>> {
        tokio::time::timeout(LIST_TIMEOUT, self.list_inner(MAX_PAGES))
            .await
            .map_err(|_| anyhow::anyhow!("ACM ListCertificates timed out after {LIST_TIMEOUT:?}"))?
    }

    async fn list_inner(&self, max_pages: usize) -> Result<Vec<Certificate>> {
        let client = self.config.acm_client();
        let includes = Filters::builder()
            .set_key_types(Some(
                KeyAlgorithm::values()
                    .iter()
                    .map(|v| KeyAlgorithm::from(*v))
                    .collect(),
            ))
            .build();
        let mut certificates = Vec::new();
        let mut token = None;
        let mut pagination = Pagination::new(max_pages);
        for _ in 0..max_pages {
            let page = client
                .list_certificates()
                .includes(includes.clone())
                .max_items(PAGE_SIZE)
                .set_next_token(token)
                .send()
                .await
                .context("ACM ListCertificates request failed")?;
            for entry in page.certificate_summary_list() {
                let arn = entry
                    .certificate_arn()
                    .filter(|arn| !arn.is_empty())
                    .context("ACM ListCertificates returned a certificate with no ARN")?;
                let id = certificate_id(arn)?;
                let text = |value: Option<&str>| value.unwrap_or_default().to_string();
                certificates.push(Certificate {
                    arn: arn.into(),
                    id: id.into(),
                    domain_name: text(entry.domain_name()),
                    additional_names: entry.subject_alternative_name_summaries().to_vec(),
                    more_names: entry
                        .has_additional_subject_alternative_names()
                        .unwrap_or(false),
                    cert_type: text(entry.r#type().map(|v| v.as_str())),
                    status: text(entry.status().map(|v| v.as_str())),
                    in_use: entry.in_use(),
                    exported: entry.exported(),
                    renewal_eligibility: text(entry.renewal_eligibility().map(|v| v.as_str())),
                    key_algorithm: text(entry.key_algorithm().map(|v| v.as_str())),
                    managed_by: text(entry.managed_by().map(|v| v.as_str())),
                    not_before: rfc3339(entry.not_before()),
                    not_after: rfc3339(entry.not_after()),
                    created_at: rfc3339(entry.created_at()),
                    issued_at: rfc3339(entry.issued_at()),
                    imported_at: rfc3339(entry.imported_at()),
                    revoked_at: rfc3339(entry.revoked_at()),
                    export_option: text(entry.export_option().map(|v| v.as_str())),
                    key_usages: entry
                        .key_usages()
                        .iter()
                        .map(|k| k.as_str().to_string())
                        .collect(),
                    extended_key_usages: entry
                        .extended_key_usages()
                        .iter()
                        .map(|k| k.as_str().to_string())
                        .collect(),
                    certificate_usage: text(entry.certificate_usage().map(|v| v.as_str())),
                    key_pair_origin: text(entry.certificate_key_pair_origin().map(|v| v.as_str())),
                });
            }
            match pagination.advance(page.next_token) {
                Ok(Some(next)) => token = Some(next),
                Ok(None) => {
                    certificates.sort_by(|a, b| {
                        a.domain_name
                            .cmp(&b.domain_name)
                            .then_with(|| a.arn.cmp(&b.arn))
                    });
                    return Ok(certificates);
                }
                Err(StopReason::RepeatedToken) => {
                    bail!("ACM ListCertificates returned a repeated pagination token; aborting")
                }
                Err(StopReason::PageLimit | StopReason::ResultLimit) => break,
            }
        }
        bail!("ACM ListCertificates exceeded {max_pages} pages; inventory is incomplete")
    }
}

#[cfg(test)]
mod tests;
