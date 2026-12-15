//! Read-only GuardDuty findings, as the console Findings list and finding
//! page show them: ListDetectors (the Region's detector), ListFindings for
//! the findings not archived, newest update first, at most [`PAGES`] pages,
//! and GetFindings in batches of [`BATCH`], one read for the whole list. A
//! finding's page reads it again with GetFindings and shows its resource
//! and action as the API wrote them. Nothing is ever archived, marked or
//! changed.
use crate::call::bounded;
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use crate::time::utc_text;
use anyhow::{anyhow, Result};
use aws_sdk_guardduty::config::{
    interceptors::FinalizerInterceptorContextMut, ConfigBag, Intercept, RuntimeComponents,
};
use aws_sdk_guardduty::error::BoxError;
use aws_sdk_guardduty::types::{Condition, FindingCriteria, OrderBy, Resource, SortCriteria};
use std::sync::{Arc, Mutex};

/// The pages of finding IDs read before a list stops. shortcut: the list
/// holds the newest 500 findings of 50 a page; upgrade by paging on demand.
const PAGES: usize = 10;
/// The most IDs ListFindings returns in a page, and GetFindings takes.
const BATCH: usize = 50;

/// One finding, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Finding {
    pub id: String,
    pub arn: String,
    pub detector_id: String,
    /// `Recon:EC2/PortProbeUnprotectedPort`.
    pub finding_type: String,
    pub title: String,
    pub description: String,
    /// 0.1 to 10; None when not returned.
    pub severity: Option<f64>,
    pub account_id: String,
    pub region: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub updated: String,
    pub first_seen: String,
    pub last_seen: String,
    pub count: Option<i32>,
    pub archived: Option<bool>,
    /// `Instance`, `AccessKey`, `S3Bucket`, ...
    pub resource_type: String,
    /// The instance ID, access key ID, bucket name, ...; empty for a type
    /// that has none here.
    pub resource_id: String,
    /// The ARN of the affected resource when it has one or is built from
    /// its parts; empty otherwise.
    pub resource_arn: String,
}

/// The page of one finding: Field and value rows, nested keys joined
/// with `.`, each failing on its own.
#[derive(Debug, Clone, PartialEq)]
pub struct FindingDetail {
    pub finding: Finding,
    pub resource: std::result::Result<Vec<(String, String)>, String>,
    pub action: std::result::Result<Vec<(String, String)>, String>,
}

/// The resource a finding names: type, ID and ARN.
fn resource(r: Option<&Resource>, partition: &str, region: &str, account: &str) -> [String; 3] {
    let Some(r) = r else {
        return Default::default();
    };
    let kind = text(r.resource_type());
    let (id, arn) = match kind.as_str() {
        "Instance" => {
            let id = text(r.instance_details().and_then(|i| i.instance_id()));
            let arn = if id.is_empty() {
                String::new()
            } else {
                format!("arn:{partition}:ec2:{region}:{account}:instance/{id}")
            };
            (id, arn)
        }
        "AccessKey" => {
            let key = r.access_key_details();
            let name = text(key.and_then(|k| k.user_name()));
            let arn = match key.and_then(|k| k.user_type()) {
                Some("IAMUser") if !name.is_empty() => {
                    format!("arn:{partition}:iam::{account}:user/{name}")
                }
                Some("Role" | "AssumedRole") if !name.is_empty() => {
                    format!("arn:{partition}:iam::{account}:role/{name}")
                }
                _ => String::new(),
            };
            (text(key.and_then(|k| k.access_key_id())), arn)
        }
        "S3Bucket" => {
            let bucket = r.s3_bucket_details().first();
            (
                text(bucket.and_then(|b| b.name())),
                text(bucket.and_then(|b| b.arn())),
            )
        }
        "EKSCluster" => {
            let cluster = r.eks_cluster_details();
            (
                text(cluster.and_then(|c| c.name())),
                text(cluster.and_then(|c| c.arn())),
            )
        }
        "Lambda" => {
            let function = r.lambda_details();
            (
                text(function.and_then(|f| f.function_name())),
                text(function.and_then(|f| f.function_arn())),
            )
        }
        "RDSDBInstance" => {
            let db = r.rds_db_instance_details();
            (
                text(db.and_then(|d| d.db_instance_identifier())),
                text(db.and_then(|d| d.db_instance_arn())),
            )
        }
        "ECSCluster" => {
            let cluster = r.ecs_cluster_details();
            (
                text(cluster.and_then(|c| c.name())),
                text(cluster.and_then(|c| c.arn())),
            )
        }
        _ => Default::default(),
    };
    [kind, id, arn]
}

fn finding(f: &aws_sdk_guardduty::types::Finding) -> Finding {
    let service = f.service();
    let partition = f.partition().filter(|p| !p.is_empty()).unwrap_or("aws");
    let (account, region) = (text(f.account_id()), text(f.region()));
    let [resource_type, resource_id, resource_arn] =
        resource(f.resource(), partition, &region, &account);
    let when = |t: Option<&str>| t.map(utc_text).unwrap_or_default();
    Finding {
        id: text(f.id()),
        arn: text(f.arn()),
        detector_id: text(service.and_then(|s| s.detector_id())),
        finding_type: text(f.r#type()),
        title: text(f.title()),
        description: text(f.description()),
        severity: f.severity(),
        account_id: account,
        region,
        created: when(f.created_at()),
        updated: when(f.updated_at()),
        first_seen: when(service.and_then(|s| s.event_first_seen())),
        last_seen: when(service.and_then(|s| s.event_last_seen())),
        count: service.and_then(|s| s.count()),
        archived: service.and_then(|s| s.archived()),
        resource_type,
        resource_id,
        resource_arn,
    }
}

/// The body of the answer, kept by [`KeepBody`].
type Body = Arc<Mutex<Vec<u8>>>;

/// Keeps the JSON of a GetFindings answer: the SDK types name a finding's
/// resource and action field by field, and the page shows them as the API
/// wrote them, whatever the finding type. The answer is read once.
#[derive(Debug)]
struct KeepBody(Body);

impl Intercept for KeepBody {
    fn name(&self) -> &'static str {
        "KeepBody"
    }

    fn modify_before_attempt_completion(
        &self,
        context: &mut FinalizerInterceptorContextMut<'_>,
        _: &RuntimeComponents,
        _: &mut ConfigBag,
    ) -> std::result::Result<(), BoxError> {
        if let Some(body) = context.response().and_then(|r| r.body().bytes()) {
            if let Ok(mut kept) = self.0.lock() {
                *kept = body.to_vec();
            }
        }
        Ok(())
    }
}

/// `value` as Field and value rows: keys joined with `.`, array items by
/// their position, no null and no empty object or array.
fn flatten(prefix: &str, value: &serde_json::Value, rows: &mut Vec<(String, String)>) {
    use serde_json::Value;
    let key = |name: &str| {
        if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix}.{name}")
        }
    };
    match value {
        Value::Null => {}
        Value::Object(fields) => fields.iter().for_each(|(k, v)| flatten(&key(k), v, rows)),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .for_each(|(i, v)| flatten(&key(&i.to_string()), v, rows)),
        Value::String(s) => rows.push((prefix.to_string(), s.clone())),
        other => rows.push((prefix.to_string(), other.to_string())),
    }
}

fn rows_of(value: Option<&serde_json::Value>) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    if let Some(value) = value {
        flatten("", value, &mut rows);
    }
    rows
}

/// The detector and the finding ID of a finding ARN,
/// `arn:aws:guardduty:<r>:<a>:detector/<d>/finding/<f>`.
pub fn parse_arn(arn: &str) -> Option<(&str, &str)> {
    let tail = arn.splitn(6, ':').nth(5)?;
    let (detector, finding) = tail.strip_prefix("detector/")?.split_once("/finding/")?;
    (!detector.is_empty() && !finding.is_empty()).then_some((detector, finding))
}

pub struct GuardDutyClient {
    config: AwsConfig,
}

impl GuardDutyClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// The detector of the Region; None when GuardDuty is not turned on.
    async fn detector(&self) -> Result<Option<String>> {
        let client = self.config.guardduty_client();
        let what = "GuardDuty ListDetectors";
        let ids: Vec<String> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client.list_detectors().set_next_token(token).send();
            async move {
                let page = bounded(what, call).await?;
                Ok((
                    page.detector_ids().to_vec(),
                    page.next_token().map(str::to_string),
                ))
            }
        })
        .await?;
        Ok(ids.into_iter().next())
    }

    /// The findings not archived, newest update first. No detector: none.
    pub async fn list_findings(&self) -> Result<Vec<Finding>> {
        let Some(detector) = self.detector().await? else {
            return Ok(Vec::new());
        };
        let client = self.config.guardduty_client();
        let what = "GuardDuty ListFindings";
        let archived = Condition::builder().equals("false").build();
        let criteria = FindingCriteria::builder()
            .criterion("service.archived", archived)
            .build();
        let sort = SortCriteria::builder()
            .attribute_name("updatedAt")
            .order_by(OrderBy::Desc)
            .build();
        let mut ids: Vec<String> = Vec::new();
        let mut token = None;
        for _ in 0..PAGES {
            let call = client
                .list_findings()
                .detector_id(&detector)
                .finding_criteria(criteria.clone())
                .sort_criteria(sort.clone())
                .max_results(BATCH as i32)
                .set_next_token(token.take())
                .send();
            let page = bounded(what, call).await?;
            ids.extend(page.finding_ids().iter().cloned());
            token = page
                .next_token()
                .filter(|t| !t.is_empty())
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        let mut findings = Vec::with_capacity(ids.len());
        for batch in ids.chunks(BATCH) {
            let call = client
                .get_findings()
                .detector_id(&detector)
                .set_finding_ids(Some(batch.to_vec()))
                .send();
            let out = bounded("GuardDuty GetFindings", call).await?;
            findings.extend(out.findings().iter().map(finding));
        }
        // The newest update first; the text sorts as the time does.
        findings.sort_by(|a, b| b.updated.cmp(&a.updated));
        Ok(findings)
    }

    /// The finding `id` of `detector`, read fresh, with its resource and
    /// action as the API wrote them.
    pub async fn finding_details(&self, detector: &str, id: &str) -> Result<FindingDetail> {
        let kept = Body::default();
        let call = self
            .config
            .guardduty_client()
            .get_findings()
            .detector_id(detector)
            .finding_ids(id)
            .customize()
            .interceptor(KeepBody(kept.clone()))
            .send();
        let out = bounded("GuardDuty GetFindings", call).await?;
        // The SDK fills in a response the API left out: one with no ID is
        // none.
        let found = out
            .findings()
            .iter()
            .find(|f| f.id().is_some_and(|i| !i.is_empty()))
            .ok_or_else(|| anyhow!("GuardDuty finding not found or not accessible: {id}"))?;
        let body = kept.lock().map(|b| b.clone()).unwrap_or_default();
        let raw: std::result::Result<serde_json::Value, String> =
            serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .and_then(|answer| answer.get("findings")?.get(0).cloned())
                .ok_or_else(|| "GuardDuty GetFindings: the answer could not be read".into());
        let part = |path: &[&str]| {
            raw.as_ref().map_err(String::clone).map(|finding| {
                let value = path.iter().try_fold(finding, |v, key| v.get(key));
                rows_of(value)
            })
        };
        Ok(FindingDetail {
            finding: finding(found),
            resource: part(&["resource"]),
            action: part(&["service", "action"]),
        })
    }

    /// The ARN of the resource the finding `id` names, when it has one.
    pub async fn references(&self, detector: &str, id: &str) -> Result<Vec<String>> {
        let call = self
            .config
            .guardduty_client()
            .get_findings()
            .detector_id(detector)
            .finding_ids(id)
            .send();
        let out = bounded("GuardDuty GetFindings", call).await?;
        let found = out
            .findings()
            .first()
            .filter(|f| f.id().is_some_and(|i| !i.is_empty()))
            .ok_or_else(|| anyhow!("GuardDuty finding not found or not accessible: {id}"))?;
        Ok(Some(finding(found).resource_arn)
            .filter(|a| !a.is_empty())
            .into_iter()
            .collect())
    }
}

#[cfg(test)]
mod tests;
