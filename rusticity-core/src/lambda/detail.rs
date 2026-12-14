//! One Lambda function, version or alias as its console page shows it. Every
//! field comes from a read-only call: GetFunctionConfiguration for the
//! configuration, ListTags for the application, GetRuntimeManagementConfig
//! for the runtime update mode, GetLayerVersionByArn for each layer and, for
//! an alias, GetFunctionUrlConfig. Only the configuration read is required;
//! each other part fails on its own. Never a mutating call.
use super::LambdaClient;
use crate::time::utc_text;
use anyhow::{anyhow, Result};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(30);
/// The tag a CloudFormation stack puts on each function it creates; a Lambda
/// application is such a stack.
pub const STACK_TAG: &str = "aws:cloudformation:stack-name";

/// One part of the page: its value, or why it is unavailable.
pub type Part<T> = Result<T, String>;

/// One layer of the function, read with GetLayerVersionByArn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LambdaLayerDetail {
    pub arn: String,
    pub compatible_runtimes: Vec<String>,
    pub compatible_architectures: Vec<String>,
}

/// The configuration of one function, version or alias. An empty string is
/// a field the API did not return.
#[derive(Clone, Debug, PartialEq)]
pub struct LambdaFunctionDetail {
    pub description: String,
    pub package_type: String,
    /// As `format!("{:?}")` of the SDK runtime, as the function list has it.
    pub runtime: String,
    pub handler: String,
    pub architecture: String,
    pub code_size: i64,
    pub code_sha256: String,
    pub memory_mb: Option<i32>,
    pub timeout_seconds: Option<i32>,
    pub ephemeral_storage_mb: Option<i32>,
    /// `None` or `PublishedVersions`.
    pub snap_start: String,
    /// The customer managed key that encrypts the code; empty when the
    /// function uses the AWS managed key.
    pub kms_key_arn: String,
    pub runtime_version_arn: String,
    pub last_modified: String,
    /// The stack of the function, from its tags; `None` when it has none.
    pub application: Part<Option<String>>,
    /// `Auto`, `Function update` or `Manual`; `None` for a container image.
    pub runtime_update: Part<Option<String>>,
    pub layers: Part<Vec<LambdaLayerDetail>>,
    /// Read for an alias only: its function URL, `None` when it has none.
    pub function_url: Option<Part<Option<String>>>,
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn update_mode(raw: &str) -> String {
    match raw {
        "FunctionUpdate" => "Function update".into(),
        other => other.into(),
    }
}

async fn bounded<T>(what: &str, read: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    tokio::time::timeout(TIMEOUT, read)
        .await
        .map_err(|_| anyhow!("{what} read timed out after {}s", TIMEOUT.as_secs()))?
}

impl LambdaClient {
    /// Read `name` at `qualifier` (a version or an alias; `None` is
    /// `$LATEST`). `arn` is the unqualified function ARN, for its tags.
    /// `alias` also reads the function URL of the alias.
    pub async fn function_details(
        &self,
        name: &str,
        arn: &str,
        qualifier: Option<&str>,
        alias: bool,
    ) -> Result<LambdaFunctionDetail> {
        let client = self.config.lambda_client();
        let qualifier = qualifier.map(str::to_owned);
        let config = bounded("Function configuration", async {
            Ok(client
                .get_function_configuration()
                .function_name(name)
                .set_qualifier(qualifier.clone())
                .send()
                .await?)
        })
        .await?;

        let runtime = config
            .runtime()
            .map(|r| format!("{r:?}"))
            .unwrap_or_default();
        let tags = bounded("Tags", async {
            Ok(client.list_tags().resource(arn).send().await?)
        });
        let runtime_update = async {
            if runtime.is_empty() {
                return Ok(None);
            }
            let out = bounded("Runtime management", async {
                Ok(client
                    .get_runtime_management_config()
                    .function_name(name)
                    .set_qualifier(qualifier.clone())
                    .send()
                    .await?)
            })
            .await?;
            anyhow::Ok(out.update_runtime_on().map(|u| update_mode(u.as_str())))
        };
        let layers = futures::future::try_join_all(config.layers().iter().map(|layer| {
            let layer_arn = layer.arn().unwrap_or_default().to_string();
            let client = &client;
            async move {
                let out = bounded("Layer", async {
                    Ok(client
                        .get_layer_version_by_arn()
                        .arn(&layer_arn)
                        .send()
                        .await?)
                })
                .await?;
                anyhow::Ok(LambdaLayerDetail {
                    compatible_runtimes: out
                        .compatible_runtimes()
                        .iter()
                        .map(|r| r.as_str().to_string())
                        .collect(),
                    compatible_architectures: out
                        .compatible_architectures()
                        .iter()
                        .map(|a| a.as_str().to_string())
                        .collect(),
                    arn: layer_arn,
                })
            }
        }));
        let url = async {
            if !alias {
                return None;
            }
            let read = client
                .get_function_url_config()
                .function_name(name)
                .set_qualifier(qualifier.clone())
                .send();
            Some(match tokio::time::timeout(TIMEOUT, read).await {
                Err(_) => Err(format!(
                    "Function URL read timed out after {}s",
                    TIMEOUT.as_secs()
                )),
                Ok(Ok(out)) => Ok(Some(out.function_url().to_string())),
                Ok(Err(error))
                    if error
                        .as_service_error()
                        .is_some_and(|e| e.is_resource_not_found_exception()) =>
                {
                    Ok(None)
                }
                Ok(Err(error)) => Err(message(aws_sdk_lambda::error::DisplayErrorContext(error))),
            })
        };
        let (tags, runtime_update, layers, function_url) =
            tokio::join!(tags, runtime_update, layers, url);

        Ok(LambdaFunctionDetail {
            description: config.description().unwrap_or_default().into(),
            package_type: config
                .package_type()
                .map(|p| format!("{p:?}"))
                .unwrap_or_default(),
            handler: config.handler().unwrap_or_default().into(),
            architecture: config
                .architectures()
                .first()
                .map(|a| format!("{a:?}"))
                .unwrap_or_default(),
            code_size: config.code_size(),
            code_sha256: config.code_sha256().unwrap_or_default().into(),
            memory_mb: config.memory_size(),
            timeout_seconds: config.timeout(),
            ephemeral_storage_mb: config.ephemeral_storage().map(|e| e.size()),
            snap_start: config
                .snap_start()
                .and_then(|s| s.apply_on())
                .map(|a| a.as_str().to_string())
                .unwrap_or_default(),
            kms_key_arn: config.kms_key_arn().unwrap_or_default().into(),
            runtime_version_arn: config
                .runtime_version_config()
                .and_then(|r| r.runtime_version_arn())
                .unwrap_or_default()
                .into(),
            last_modified: config.last_modified().map(utc_text).unwrap_or_default(),
            application: tags
                .map(|out| out.tags().and_then(|t| t.get(STACK_TAG)).cloned())
                .map_err(|e| format!("{e:#}")),
            runtime_update: runtime_update.map_err(|e| format!("{e:#}")),
            layers: layers.map_err(|e| format!("{e:#}")),
            function_url,
            runtime,
        })
    }
}

#[cfg(test)]
mod tests;
