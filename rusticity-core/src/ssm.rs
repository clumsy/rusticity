//! Systems Manager Parameter Store parameters as the console My parameters
//! list shows them. Read-only metadata from DescribeParameters, every page,
//! `PAGE_SIZE` parameters a call. No value is ever read: GetParameter,
//! GetParameters and GetParametersByPath are never called.
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_ssm::types::ParameterMetadata;

/// The most parameters one DescribeParameters call returns.
const PAGE_SIZE: i32 = 50;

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
        }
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
        let mut pages = self
            .config
            .ssm_client()
            .describe_parameters()
            .into_paginator()
            .page_size(PAGE_SIZE)
            .send();
        let mut parameters = Vec::new();
        while let Some(page) = pages.next().await {
            let page = page.map_err(|error| {
                anyhow!(
                    "SSM DescribeParameters: {}",
                    aws_sdk_ssm::error::DisplayErrorContext(error)
                )
            })?;
            parameters.extend(page.parameters().iter().map(SsmParameter::from_sdk));
        }
        parameters.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(parameters)
    }
}

#[cfg(test)]
mod tests;
