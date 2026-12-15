//! Read-only ECR repository page reads: the repository itself, its
//! permissions policy, its lifecycle policy and its tags. Each read stands
//! alone; a repository with no policy reads as no rows. No policy text is
//! ever written back and no image is touched.
use super::EcrClient;
use anyhow::{anyhow, ensure, Result};
use aws_sdk_ecr::error::ProvideErrorMetadata;
use serde_json::Value;
use tokio::time::{timeout, Duration};

const TIMEOUT: Duration = Duration::from_secs(30);

/// One repository tab: its rows, each a list of `(column, value)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepositoryRows {
    pub rows: Vec<Vec<(String, String)>>,
}

fn row(pairs: &[(&str, String)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

fn failed<E>(call: &str, error: E) -> anyhow::Error
where
    E: ProvideErrorMetadata + std::error::Error + Send + Sync + 'static,
{
    match error.code() {
        Some(code) => anyhow!(
            "{call}: {code}: {}",
            error.message().unwrap_or("No details reported")
        ),
        None => anyhow!("{call}: {:#}", anyhow::Error::new(error)),
    }
}

fn timed_out(call: &str) -> anyhow::Error {
    anyhow!("{call}: request timed out after 30 seconds")
}

/// A JSON string or array of strings, or an object of them (`Principal`),
/// as one comma separated text.
fn flat(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| flat(Some(v)))
            .collect::<Vec<_>>()
            .join(", "),
        Some(Value::Object(map)) => map
            .iter()
            .map(|(k, v)| format!("{k}: {}", flat(Some(v))))
            .collect::<Vec<_>>()
            .join("; "),
        Some(other) => other.to_string(),
    }
}

/// The statements of a repository policy document.
pub(crate) fn policy_rows(document: &str) -> Result<RepositoryRows> {
    let json: Value = serde_json::from_str(document)
        .map_err(|e| anyhow!("The repository policy is not valid JSON: {e}"))?;
    let statements = match json.get("Statement") {
        Some(Value::Array(items)) => items.clone(),
        Some(one @ Value::Object(_)) => vec![one.clone()],
        _ => Vec::new(),
    };
    let rows = statements
        .iter()
        .map(|s| {
            row(&[
                ("Sid", flat(s.get("Sid"))),
                ("Effect", flat(s.get("Effect"))),
                ("Principal", flat(s.get("Principal"))),
                ("Actions", flat(s.get("Action"))),
            ])
        })
        .collect();
    Ok(RepositoryRows { rows })
}

/// The rules of a lifecycle policy document, by priority.
pub(crate) fn lifecycle_rows(document: &str) -> Result<RepositoryRows> {
    let json: Value = serde_json::from_str(document)
        .map_err(|e| anyhow!("The lifecycle policy is not valid JSON: {e}"))?;
    let mut rules: Vec<&Value> = json
        .get("rules")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    rules.sort_by_key(|r| r.get("rulePriority").and_then(Value::as_i64));
    let rows = rules
        .iter()
        .map(|r| {
            let selection = r.get("selection");
            let part = |name: &str| flat(selection.and_then(|s| s.get(name)));
            let criteria = [part("countType"), part("countNumber"), part("countUnit")]
                .into_iter()
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            row(&[
                ("Rule priority", flat(r.get("rulePriority"))),
                ("Description", flat(r.get("description"))),
                ("Image status", part("tagStatus")),
                ("Match criteria", criteria),
                ("Action", flat(r.get("action").and_then(|a| a.get("type")))),
            ])
        })
        .collect();
    Ok(RepositoryRows { rows })
}

impl EcrClient {
    /// The private repository `name`, read fresh, as `Field` and `Value`
    /// rows.
    pub async fn repository_details(&self, name: &str) -> Result<RepositoryRows> {
        ensure!(!name.is_empty(), "Missing ECR repository name");
        let call = self
            .config
            .ecr_client()
            .describe_repositories()
            .repository_names(name)
            .send();
        let out = match timeout(TIMEOUT, call).await {
            Ok(Ok(out)) => out,
            Ok(Err(e)) => return Err(failed("ECR DescribeRepositories", e)),
            Err(_) => return Err(timed_out("ECR DescribeRepositories")),
        };
        let repo = out
            .repositories()
            .iter()
            .find(|r| r.repository_name() == Some(name))
            .ok_or_else(|| anyhow!("ECR repository not found or not accessible: {name}"))?;
        let text = |v: Option<&str>| v.unwrap_or_default().to_string();
        let filters = repo
            .image_tag_mutability_exclusion_filters()
            .iter()
            .map(|f| format!("{}: {}", f.filter_type().as_str(), f.filter()))
            .collect::<Vec<_>>()
            .join(", ");
        let encryption = repo.encryption_configuration();
        let fields = [
            ("Repository name", text(repo.repository_name())),
            ("URI", text(repo.repository_uri())),
            ("ARN", text(repo.repository_arn())),
            ("Registry ID", text(repo.registry_id())),
            ("Created at", crate::time::utc(repo.created_at())),
            (
                "Tag immutability",
                repo.image_tag_mutability()
                    .map(|m| m.as_str().to_string())
                    .unwrap_or_default(),
            ),
            ("Tag immutability exclusions", filters),
            (
                "Scan on push",
                repo.image_scanning_configuration()
                    .map(|c| c.scan_on_push().to_string())
                    .unwrap_or_default(),
            ),
            (
                "Encryption type",
                encryption
                    .map(|e| e.encryption_type().as_str().to_string())
                    .unwrap_or_default(),
            ),
            ("KMS key", text(encryption.and_then(|e| e.kms_key()))),
        ];
        Ok(RepositoryRows {
            rows: fields
                .iter()
                .map(|(k, v)| row(&[("Field", k.to_string()), ("Value", v.clone())]))
                .collect(),
        })
    }

    /// The statements of the permissions policy; none when it has none.
    pub async fn repository_permissions(&self, name: &str) -> Result<RepositoryRows> {
        ensure!(!name.is_empty(), "Missing ECR repository name");
        let call = self
            .config
            .ecr_client()
            .get_repository_policy()
            .repository_name(name)
            .send();
        match timeout(TIMEOUT, call).await {
            Ok(Ok(out)) => policy_rows(out.policy_text().unwrap_or_default()),
            Ok(Err(e)) => {
                if e.as_service_error()
                    .is_some_and(|s| s.is_repository_policy_not_found_exception())
                {
                    Ok(RepositoryRows::default())
                } else {
                    Err(failed("ECR GetRepositoryPolicy", e))
                }
            }
            Err(_) => Err(timed_out("ECR GetRepositoryPolicy")),
        }
    }

    /// The rules of the lifecycle policy; none when it has none.
    pub async fn repository_lifecycle(&self, name: &str) -> Result<RepositoryRows> {
        ensure!(!name.is_empty(), "Missing ECR repository name");
        let call = self
            .config
            .ecr_client()
            .get_lifecycle_policy()
            .repository_name(name)
            .send();
        match timeout(TIMEOUT, call).await {
            Ok(Ok(out)) => lifecycle_rows(out.lifecycle_policy_text().unwrap_or_default()),
            Ok(Err(e)) => {
                if e.as_service_error()
                    .is_some_and(|s| s.is_lifecycle_policy_not_found_exception())
                {
                    Ok(RepositoryRows::default())
                } else {
                    Err(failed("ECR GetLifecyclePolicy", e))
                }
            }
            Err(_) => Err(timed_out("ECR GetLifecyclePolicy")),
        }
    }

    /// The tags of the repository `arn`, by key.
    pub async fn repository_tags(&self, arn: &str) -> Result<RepositoryRows> {
        ensure!(
            !arn.is_empty(),
            "Repository ARN unavailable; refresh the list"
        );
        let call = self
            .config
            .ecr_client()
            .list_tags_for_resource()
            .resource_arn(arn)
            .send();
        let out = match timeout(TIMEOUT, call).await {
            Ok(Ok(out)) => out,
            Ok(Err(e)) => return Err(failed("ECR ListTagsForResource", e)),
            Err(_) => return Err(timed_out("ECR ListTagsForResource")),
        };
        let mut tags: Vec<(String, String)> = out
            .tags()
            .iter()
            .map(|t| (t.key().to_string(), t.value().to_string()))
            .collect();
        tags.sort();
        Ok(RepositoryRows {
            rows: tags
                .into_iter()
                .map(|(k, v)| row(&[("Key", k), ("Value", v)]))
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests;
