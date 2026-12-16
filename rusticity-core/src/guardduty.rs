//! Read-only GuardDuty findings, as the console Findings list and finding
//! page show them: ListDetectors (the Region's detector), ListFindings for
//! the findings not archived, newest update first, at most [`PAGES`] pages,
//! and GetFindings in batches of [`BATCH`], one read for the whole list. A
//! finding's page reads it again with GetFindings and shows its resource
//! and action as the API wrote them. Findings are read from the JSON of
//! the answer, not the SDK types: GuardDuty adds and changes members, and
//! the SDK fails a whole answer on one it types differently. Nothing is
//! ever archived, marked or changed.
use crate::call::bounded;
use crate::config::AwsConfig;
use crate::pagination::{capped_pages, every_page, Capped};
use crate::time::utc_text;
use anyhow::{anyhow, Result};
use aws_sdk_guardduty::config::{
    interceptors::FinalizerInterceptorContextMut, ConfigBag, Intercept, RuntimeComponents,
};
use aws_sdk_guardduty::error::BoxError;
use aws_sdk_guardduty::operation::get_findings::GetFindingsOutput;
use aws_sdk_guardduty::types::{Condition, FindingCriteria, OrderBy, SortCriteria};
use aws_smithy_runtime_api::client::interceptors::context::Output;
use serde_json::Value;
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

/// The text at `path` under `value`; empty when it is not a string.
fn at(value: &Value, path: &[&str]) -> String {
    path.iter()
        .try_fold(value, |v, key| v.get(key))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The resource a finding names: type, ID and ARN.
fn resource(r: Option<&Value>, partition: &str, region: &str, account: &str) -> [String; 3] {
    let Some(r) = r else {
        return Default::default();
    };
    let kind = at(r, &["resourceType"]);
    let pair = |details: &str, id: &str, arn: &str| (at(r, &[details, id]), at(r, &[details, arn]));
    let (id, arn) = match kind.as_str() {
        "Instance" => {
            let id = at(r, &["instanceDetails", "instanceId"]);
            let arn = if id.is_empty() {
                String::new()
            } else {
                format!("arn:{partition}:ec2:{region}:{account}:instance/{id}")
            };
            (id, arn)
        }
        "AccessKey" => {
            let name = at(r, &["accessKeyDetails", "userName"]);
            let arn = match at(r, &["accessKeyDetails", "userType"]).as_str() {
                "IAMUser" if !name.is_empty() => {
                    format!("arn:{partition}:iam::{account}:user/{name}")
                }
                "Role" | "AssumedRole" if !name.is_empty() => {
                    format!("arn:{partition}:iam::{account}:role/{name}")
                }
                _ => String::new(),
            };
            (at(r, &["accessKeyDetails", "accessKeyId"]), arn)
        }
        "S3Bucket" => {
            let bucket = r
                .get("s3BucketDetails")
                .and_then(|b| b.get(0))
                .cloned()
                .unwrap_or_default();
            (at(&bucket, &["name"]), at(&bucket, &["arn"]))
        }
        "EKSCluster" => pair("eksClusterDetails", "name", "arn"),
        "Lambda" => pair("lambdaDetails", "functionName", "functionArn"),
        "RDSDBInstance" => pair(
            "rdsDbInstanceDetails",
            "dbInstanceIdentifier",
            "dbInstanceArn",
        ),
        "ECSCluster" => pair("ecsClusterDetails", "name", "arn"),
        _ => Default::default(),
    };
    [kind, id, arn]
}

/// One finding of a GetFindings answer, as the list shows it.
fn finding(f: &Value) -> Finding {
    let service = f.get("service").cloned().unwrap_or_default();
    let partition = Some(at(f, &["partition"]))
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "aws".into());
    let (account, region) = (at(f, &["accountId"]), at(f, &["region"]));
    let [resource_type, resource_id, resource_arn] =
        resource(f.get("resource"), &partition, &region, &account);
    let when = |t: String| {
        if t.is_empty() {
            t
        } else {
            utc_text(&t)
        }
    };
    Finding {
        id: at(f, &["id"]),
        arn: at(f, &["arn"]),
        detector_id: at(&service, &["detectorId"]),
        finding_type: at(f, &["type"]),
        title: at(f, &["title"]),
        description: at(f, &["description"]),
        severity: f.get("severity").and_then(Value::as_f64),
        account_id: account,
        region,
        created: when(at(f, &["createdAt"])),
        updated: when(at(f, &["updatedAt"])),
        first_seen: when(at(&service, &["eventFirstSeen"])),
        last_seen: when(at(&service, &["eventLastSeen"])),
        count: service
            .get("count")
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok()),
        archived: service.get("archived").and_then(Value::as_bool),
        resource_type,
        resource_id,
        resource_arn,
    }
}

/// The body of the answer, kept by [`KeepBody`].
type Body = Arc<Mutex<Vec<u8>>>;

/// Keeps the JSON of a GetFindings answer, which the findings are read
/// from. An answer the service sent but the SDK could not type is not a
/// failure: the SDK's output is left empty and the JSON is read instead.
/// The answer is read once.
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
        let answered = context.response().is_some_and(|r| r.status().is_success());
        if let Some(body) = context.response().and_then(|r| r.body().bytes()) {
            if let Ok(mut kept) = self.0.lock() {
                *kept = body.to_vec();
            }
        }
        let untyped = matches!(context.output_or_error(), Some(Err(e)) if !e.is_operation_error());
        if answered && untyped {
            if let Some(read) = context.output_or_error_mut() {
                *read = Ok(Output::erase(GetFindingsOutput::builder().build()));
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

    /// The findings not archived, newest update first, and whether they are
    /// all of them. No detector: none.
    pub async fn list_findings(&self) -> Result<Capped<Finding>> {
        let Some(detector) = self.detector().await? else {
            return Ok(Capped::complete(Vec::new()));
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
        let ids = capped_pages(what, PAGES, anyhow::Error::msg, |token| {
            let call = client
                .list_findings()
                .detector_id(&detector)
                .finding_criteria(criteria.clone())
                .sort_criteria(sort.clone())
                .max_results(BATCH as i32)
                .set_next_token(token)
                .send();
            async move {
                let page = bounded(what, call).await?;
                Ok((
                    page.finding_ids().to_vec(),
                    page.next_token().map(str::to_string),
                ))
            }
        })
        .await?;
        let mut findings = Vec::with_capacity(ids.rows.len());
        for batch in ids.rows.chunks(BATCH) {
            let raw = self.get_findings(&detector, batch.to_vec()).await?;
            findings.extend(raw.iter().map(finding));
        }
        // The newest update first; the text sorts as the time does.
        findings.sort_by(|a, b| b.updated.cmp(&a.updated));
        Ok(Capped {
            rows: findings,
            complete: ids.complete,
        })
    }

    /// The findings `ids` of `detector`, as the JSON of the answer.
    async fn get_findings(&self, detector: &str, ids: Vec<String>) -> Result<Vec<Value>> {
        let kept = Body::default();
        let call = self
            .config
            .guardduty_client()
            .get_findings()
            .detector_id(detector)
            .set_finding_ids(Some(ids))
            .customize()
            .interceptor(KeepBody(kept.clone()))
            .send();
        bounded("GuardDuty GetFindings", call).await?;
        let body = kept.lock().map(|b| b.clone()).unwrap_or_default();
        let answer: Value = serde_json::from_slice(&body)
            .map_err(|e| anyhow!("GuardDuty GetFindings: the answer is not JSON: {e}"))?;
        Ok(answer
            .get("findings")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    /// The finding `id` of `detector` as the JSON of the answer; an error
    /// when it is not returned.
    async fn one(&self, detector: &str, id: &str) -> Result<Value> {
        self.get_findings(detector, vec![id.to_string()])
            .await?
            .into_iter()
            .find(|f| !at(f, &["id"]).is_empty())
            .ok_or_else(|| anyhow!("GuardDuty finding not found or not accessible: {id}"))
    }

    /// The finding `id` of `detector`, read fresh, with its resource and
    /// action as the API wrote them.
    pub async fn finding_details(&self, detector: &str, id: &str) -> Result<FindingDetail> {
        let raw = self.one(detector, id).await?;
        let part = |path: &[&str]| {
            let value = path.iter().try_fold(&raw, |v, key| v.get(key));
            Ok(rows_of(value))
        };
        Ok(FindingDetail {
            finding: finding(&raw),
            resource: part(&["resource"]),
            action: part(&["service", "action"]),
        })
    }

    /// The ARN of the resource the finding `id` names, when it has one.
    pub async fn references(&self, detector: &str, id: &str) -> Result<Vec<String>> {
        let raw = self.one(detector, id).await?;
        Ok(Some(finding(&raw).resource_arn)
            .filter(|a| !a.is_empty())
            .into_iter()
            .collect())
    }
}

#[cfg(test)]
mod tests;
