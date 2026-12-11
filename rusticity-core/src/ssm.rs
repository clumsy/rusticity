//! Systems Manager Parameter Store parameters as the console My parameters
//! list and a parameter page show them. Read-only metadata from
//! DescribeParameters, every page, `PAGE_SIZE` parameters a call, and the
//! tags of one parameter from ListTagsForResource; each call is bounded by
//! `TIMEOUT`. No value is ever read: GetParameter, GetParameters,
//! GetParametersByPath and GetParameterHistory are never called.
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_ssm::types::{ParameterMetadata, ParameterStringFilter, ResourceTypeForTagging};
use std::time::Duration;

/// The most parameters one DescribeParameters call returns.
const PAGE_SIZE: i32 = 50;
/// Bound on each of the reads.
const TIMEOUT: Duration = Duration::from_secs(30);

/// One parameter, without its value. Enum values keep the API names
/// (`SecureString`, `Intelligent-Tiering`); empty strings are fields the API
/// did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SsmParameter {
    pub name: String,
    pub arn: String,
    /// `String`, `StringList` or `SecureString`.
    pub parameter_type: String,
    /// `Standard`, `Advanced` or `Intelligent-Tiering`.
    pub tier: String,
    /// `text`, `aws:ec2:image` or `aws:ssm:integration`.
    pub data_type: String,
    pub description: String,
    pub version: i64,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub last_modified: String,
    /// The ARN of the user or role that changed it last.
    pub last_modified_user: String,
    /// The KMS key that encrypts a `SecureString` parameter.
    pub key_id: String,
    /// The regular expression a value must match.
    pub allowed_pattern: String,
    /// The parameter policies, as (type, status) such as
    /// (`Expiration`, `Pending`).
    pub policies: Vec<(String, String)>,
}

impl SsmParameter {
    fn from_sdk(parameter: &ParameterMetadata) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            name: text(parameter.name()),
            arn: text(parameter.arn()),
            parameter_type: text(parameter.r#type().map(|t| t.as_str())),
            tier: text(parameter.tier().map(|t| t.as_str())),
            data_type: text(parameter.data_type()),
            description: text(parameter.description()),
            version: parameter.version(),
            last_modified: crate::ec2::utc(parameter.last_modified_date()),
            last_modified_user: text(parameter.last_modified_user()),
            key_id: text(parameter.key_id()),
            allowed_pattern: text(parameter.allowed_pattern()),
            policies: parameter
                .policies()
                .iter()
                .map(|p| (text(p.policy_type()), text(p.policy_status())))
                .collect(),
        }
    }
}

/// The page of one parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SsmParameterDetail {
    /// The fresh DescribeParameters of its name.
    pub parameter: SsmParameter,
    /// Sorted by key; the error alone when the tags read failed.
    pub tags: Result<Vec<(String, String)>, String>,
}

/// No tags read: a starting point for fixtures.
impl Default for SsmParameterDetail {
    fn default() -> Self {
        Self {
            parameter: SsmParameter::default(),
            tags: Ok(Vec::new()),
        }
    }
}

/// A read bounded by [`TIMEOUT`], with the SDK error spelled out.
async fn bounded<T, E>(
    what: &str,
    read: impl std::future::Future<Output = Result<T, E>>,
) -> Result<T>
where
    E: std::error::Error + Send + Sync + 'static,
{
    match tokio::time::timeout(TIMEOUT, read).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(anyhow!(
            "{what}: {}",
            aws_sdk_ssm::error::DisplayErrorContext(error)
        )),
        Err(_) => Err(anyhow!("{what} timed out after {}s", TIMEOUT.as_secs())),
    }
}

pub struct SsmClient {
    config: AwsConfig,
}

impl SsmClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every parameter of the account in the Region, by name.
    pub async fn list_parameters(&self) -> Result<Vec<SsmParameter>> {
        let mut parameters = self.describe(None).await?;
        parameters.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(parameters)
    }

    /// The page of parameter `name`: its metadata, then its tags on their
    /// own. Never its value.
    pub async fn parameter_details(&self, name: &str) -> Result<SsmParameterDetail> {
        let parameter = self.parameter(name).await?;
        let tags = self.tags(name).await.map_err(|e| format!("{e:#}"));
        Ok(SsmParameterDetail { parameter, tags })
    }

    /// The metadata of parameter `name` alone. Never its value.
    pub async fn parameter(&self, name: &str) -> Result<SsmParameter> {
        let filter = ParameterStringFilter::builder()
            .key("Name")
            .option("Equals")
            .values(name)
            .build()?;
        self.describe(Some(filter))
            .await?
            .into_iter()
            .find(|p| p.name == name)
            .ok_or_else(|| anyhow!("Parameter not found or not accessible: {name}"))
    }

    /// DescribeParameters page after page, with `filter` if given. A
    /// filtered call may answer a page with none and a token for the next.
    async fn describe(&self, filter: Option<ParameterStringFilter>) -> Result<Vec<SsmParameter>> {
        let mut pages = self
            .config
            .ssm_client()
            .describe_parameters()
            .set_parameter_filters(filter.map(|f| vec![f]))
            .into_paginator()
            .page_size(PAGE_SIZE)
            .send();
        let mut parameters = Vec::new();
        while let Some(page) = tokio::time::timeout(TIMEOUT, pages.next())
            .await
            .map_err(|_| {
                anyhow!(
                    "SSM DescribeParameters timed out after {}s",
                    TIMEOUT.as_secs()
                )
            })?
        {
            let page = page.map_err(|error| {
                anyhow!(
                    "SSM DescribeParameters: {}",
                    aws_sdk_ssm::error::DisplayErrorContext(error)
                )
            })?;
            parameters.extend(page.parameters().iter().map(SsmParameter::from_sdk));
        }
        Ok(parameters)
    }

    /// The tags of parameter `name`, by key.
    async fn tags(&self, name: &str) -> Result<Vec<(String, String)>> {
        let out = bounded(
            "SSM ListTagsForResource",
            self.config
                .ssm_client()
                .list_tags_for_resource()
                .resource_type(ResourceTypeForTagging::Parameter)
                .resource_id(name)
                .send(),
        )
        .await?;
        let mut tags: Vec<(String, String)> = out
            .tag_list()
            .iter()
            .map(|t| (t.key().to_string(), t.value().to_string()))
            .collect();
        tags.sort();
        Ok(tags)
    }
}

#[cfg(test)]
mod tests;
