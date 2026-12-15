//! Read-only Amazon SES identities, as the console Identities list and
//! identity page show them: ListEmailIdentities, every page; then
//! GetEmailIdentity for one, with its DNS records and tags; related
//! resources also read where its configuration set sends events
//! (GetConfigurationSetEventDestinations). No message is ever sent or
//! read, and no sending authorization policy is shown.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use anyhow::{anyhow, Result};

/// The most identities one ListEmailIdentities call returns.
const PAGE_SIZE: i32 = 1000;
/// The pages read before a list stops.
const PAGES: usize = 100;

/// One identity, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    /// A domain or an email address.
    pub name: String,
    /// Built from the Region, account and name: the API names none.
    pub arn: String,
    /// `DOMAIN`, `EMAIL_ADDRESS` or `MANAGED_DOMAIN`.
    pub kind: String,
    /// `SUCCESS`, `PENDING`, `FAILED`, `TEMPORARY_FAILURE` or `NOT_STARTED`.
    pub status: String,
    pub sending: bool,
}

/// One DNS record that proves a domain, to publish as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DnsRecord {
    pub name: String,
    /// `CNAME` for DKIM; `MX` or `TXT` for the MAIL FROM domain.
    pub kind: String,
    pub value: String,
}

/// The page of one identity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdentityDetail {
    pub identity: Identity,
    /// The Region the identity is read in.
    pub region: String,
    pub feedback_forwarding: bool,
    pub dkim_signing: bool,
    /// `SUCCESS`, `PENDING`, `FAILED`, `TEMPORARY_FAILURE` or `NOT_STARTED`.
    pub dkim_status: String,
    /// `AWS_SES` (Easy DKIM) or `EXTERNAL` (your own key).
    pub dkim_origin: String,
    /// `RSA_2048_BIT` or `RSA_1024_BIT`.
    pub dkim_key_length: String,
    /// The key length the next rotation of the key uses; empty when none.
    pub dkim_next_key_length: String,
    /// When the signing key was last generated; empty when not returned.
    pub dkim_last_generated: String,
    pub mail_from: String,
    pub mail_from_status: String,
    /// `USE_DEFAULT_VALUE` or `REJECT_MESSAGE`.
    pub mail_from_failure: String,
    pub configuration_set: String,
    /// The Easy DKIM CNAME records of a domain, then the MX and TXT records
    /// of its custom MAIL FROM domain.
    pub dkim_records: Vec<DnsRecord>,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

pub struct SesClient {
    config: AwsConfig,
}

impl SesClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    fn arn(&self, name: &str) -> String {
        crate::arn::regional(&self.config, "ses", &format!("identity/{name}"))
    }

    /// Every identity of the Region, by name.
    pub async fn list_identities(&self) -> Result<Vec<Identity>> {
        let client = self.config.sesv2_client();
        let what = "SES ListEmailIdentities";
        let mut identities: Vec<Identity> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client
                .list_email_identities()
                .page_size(PAGE_SIZE)
                .set_next_token(token)
                .send();
            async move {
                let page = bounded(what, call).await?;
                let rows = page
                    .email_identities()
                    .iter()
                    .map(|i| {
                        let name = text(i.identity_name());
                        Identity {
                            arn: self.arn(&name),
                            name,
                            kind: text(i.identity_type().map(|t| t.as_str())),
                            status: text(i.verification_status().map(|s| s.as_str())),
                            sending: i.sending_enabled(),
                        }
                    })
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        identities.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(identities)
    }

    /// Where the configuration set `name` sends events, by ARN: SNS topics,
    /// Firehose streams and the roles they write with, event buses and
    /// Pinpoint projects. CloudWatch destinations name no resource.
    pub async fn event_destinations(&self, name: &str) -> std::result::Result<Vec<String>, String> {
        let call = self
            .config
            .sesv2_client()
            .get_configuration_set_event_destinations()
            .configuration_set_name(name)
            .send();
        let out = section("SES GetConfigurationSetEventDestinations", call).await?;
        let mut arns = Vec::new();
        for d in out.event_destinations() {
            arns.extend(d.sns_destination().map(|s| s.topic_arn().to_string()));
            if let Some(f) = d.kinesis_firehose_destination() {
                arns.push(f.delivery_stream_arn().to_string());
                arns.push(f.iam_role_arn().to_string());
            }
            arns.extend(
                d.event_bridge_destination()
                    .map(|e| e.event_bus_arn().to_string()),
            );
            arns.extend(
                d.pinpoint_destination()
                    .and_then(|p| p.application_arn())
                    .map(str::to_string),
            );
        }
        Ok(arns)
    }

    /// The page of the identity `name`: its verification, DKIM, MAIL FROM
    /// domain and tags, in one read.
    pub async fn identity_details(&self, name: &str) -> Result<IdentityDetail> {
        let call = self
            .config
            .sesv2_client()
            .get_email_identity()
            .email_identity(name)
            .send();
        let out = bounded("SES GetEmailIdentity", call).await?;
        // The SDK fills in a response the API left out: one with no type is
        // none.
        let kind = out
            .identity_type()
            .map(|t| t.as_str().to_string())
            .ok_or_else(|| anyhow!("SES identity not found or not accessible: {name}"))?;
        let dkim = out.dkim_attributes();
        let mail_from = out.mail_from_attributes();
        // Easy DKIM: each token is published as a CNAME of the domain.
        let mut dkim_records = match kind.as_str() {
            "EMAIL_ADDRESS" => Vec::new(),
            _ => dkim
                .map(|d| d.tokens())
                .unwrap_or_default()
                .iter()
                .map(|token| DnsRecord {
                    name: format!("{token}._domainkey.{name}"),
                    kind: "CNAME".into(),
                    value: format!("{token}.dkim.amazonses.com"),
                })
                .collect(),
        };
        // The MAIL FROM domain is proven by an MX record to the Region's
        // feedback endpoint and an SPF record.
        if let Some(domain) = mail_from
            .map(|m| m.mail_from_domain())
            .filter(|d| !d.is_empty())
        {
            dkim_records.push(DnsRecord {
                name: domain.to_string(),
                kind: "MX".into(),
                value: format!("10 feedback-smtp.{}.amazonses.com", self.config.region),
            });
            dkim_records.push(DnsRecord {
                name: domain.to_string(),
                kind: "TXT".into(),
                value: "\"v=spf1 include:amazonses.com ~all\"".into(),
            });
        }
        Ok(IdentityDetail {
            region: self.config.region.clone(),
            identity: Identity {
                name: name.to_string(),
                arn: self.arn(name),
                kind,
                status: text(out.verification_status().map(|s| s.as_str())),
                sending: out.verified_for_sending_status(),
            },
            feedback_forwarding: out.feedback_forwarding_status(),
            dkim_signing: dkim.is_some_and(|d| d.signing_enabled()),
            dkim_status: text(dkim.and_then(|d| d.status()).map(|s| s.as_str())),
            dkim_origin: text(
                dkim.and_then(|d| d.signing_attributes_origin())
                    .map(|o| o.as_str()),
            ),
            dkim_key_length: text(
                dkim.and_then(|d| d.current_signing_key_length())
                    .map(|k| k.as_str()),
            ),
            dkim_next_key_length: text(
                dkim.and_then(|d| d.next_signing_key_length())
                    .map(|k| k.as_str()),
            ),
            dkim_last_generated: crate::time::utc(
                dkim.and_then(|d| d.last_key_generation_timestamp()),
            ),
            mail_from: text(mail_from.map(|m| m.mail_from_domain())),
            mail_from_status: text(mail_from.map(|m| m.mail_from_domain_status().as_str())),
            mail_from_failure: text(mail_from.map(|m| m.behavior_on_mx_failure().as_str())),
            configuration_set: text(out.configuration_set_name()),
            dkim_records,
            tags: crate::tags::sorted(out.tags().iter().map(|t| (t.key(), t.value()))),
        })
    }
}

#[cfg(test)]
mod tests;
