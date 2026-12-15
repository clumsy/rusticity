//! One Lambda function, version or alias as its console page shows it. Every
//! field comes from a read-only call: GetFunctionConfiguration for the
//! configuration, ListTags for the application, GetRuntimeManagementConfig
//! for the runtime update mode, GetLayerVersionByArn for each layer and, for
//! an alias, GetFunctionUrlConfig. The function itself (no version, no
//! alias) also reads its reserved concurrency, asynchronous invocation
//! settings, function URL and triggers. Only the configuration read is
//! required; each other part fails on its own. Never a mutating call, and
//! never an environment variable value.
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

/// What GetFunctionConfiguration says besides the fields every page shows;
/// each empty string is a field the API did not return.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LambdaSettings {
    /// `Active`, `Pending`, `Inactive` or `Failed`.
    pub state: String,
    pub state_reason: String,
    /// `Successful`, `Failed` or `InProgress`.
    pub last_update_status: String,
    pub last_update_status_reason: String,
    pub role: String,
    /// `PER_TENANT`; empty without tenant isolation.
    pub tenancy: String,
    pub vpc_id: String,
    pub subnets: Vec<String>,
    pub security_groups: Vec<String>,
    /// `Text` or `JSON`.
    pub log_format: String,
    pub log_group: String,
    pub application_log_level: String,
    pub system_log_level: String,
    /// `Active` or `PassThrough`.
    pub tracing_mode: String,
    /// The SQS queue or SNS topic that takes failed asynchronous events.
    pub dead_letter_target: String,
    /// (ARN, local mount path).
    pub file_systems: Vec<(String, String)>,
    /// The names of the environment variables, sorted; never a value.
    pub environment_keys: Vec<String>,
    pub image_entry_point: Vec<String>,
    pub image_command: Vec<String>,
    pub image_working_directory: String,
    pub signing_profile_version_arn: String,
    pub signing_job_arn: String,
}

/// The asynchronous invocation settings of a function.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LambdaAsyncInvoke {
    pub maximum_retry_attempts: Option<i32>,
    pub maximum_event_age_seconds: Option<i32>,
    pub on_success: String,
    pub on_failure: String,
}

/// A function URL.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LambdaFunctionUrl {
    pub url: String,
    pub auth_type: String,
    pub invoke_mode: String,
}

/// One event source mapping (a trigger) of a function.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LambdaTrigger {
    pub source_arn: String,
    pub state: String,
    pub batch_size: Option<i32>,
}

/// One statement of the resource-based policy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LambdaPolicyStatement {
    pub sid: String,
    pub effect: String,
    pub principal: String,
    pub action: String,
    pub condition: String,
}

/// Provisioned concurrency of one alias or version.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LambdaProvisioned {
    /// The qualified function ARN.
    pub arn: String,
    pub requested: Option<i32>,
    pub available: Option<i32>,
    pub allocated: Option<i32>,
    pub status: String,
}

/// The code signing configuration of a function.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LambdaCodeSigning {
    pub arn: String,
    pub description: String,
    pub signing_profile_version_arns: Vec<String>,
    /// `Warn` or `Enforce`.
    pub untrusted_artifact_policy: String,
}

/// The parts only the function page itself (not a version or alias) reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LambdaFunctionExtras {
    /// `None` when no concurrency is reserved.
    pub reserved_concurrency: Part<Option<i32>>,
    /// `None` when none is set.
    pub async_invoke: Part<Option<LambdaAsyncInvoke>>,
    pub function_url: Part<Option<LambdaFunctionUrl>>,
    /// The first page (up to 100) of its event source mappings.
    pub triggers: Part<Vec<LambdaTrigger>>,
    /// The statements of the resource-based policy; empty when it has none.
    pub policy: Part<Vec<LambdaPolicyStatement>>,
    /// The first page of provisioned concurrency configurations.
    pub provisioned: Part<Vec<LambdaProvisioned>>,
    /// `None` when no code signing configuration is attached.
    pub code_signing: Part<Option<LambdaCodeSigning>>,
    /// `Allow` or `Terminate`.
    pub recursion: Part<Option<String>>,
}

/// A JSON policy value as one text: a string as it is, a list or object
/// as its values joined by `, `.
fn flat(value: &serde_json::Value) -> String {
    use serde_json::Value;
    match value {
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().map(flat).collect::<Vec<_>>().join(", "),
        Value::Object(map) => map.values().map(flat).collect::<Vec<_>>().join(", "),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// The statements of a policy document; text that is not a policy has none.
fn statements(policy: &str) -> Vec<LambdaPolicyStatement> {
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(policy) else {
        return Vec::new();
    };
    let list = match doc.get("Statement") {
        Some(serde_json::Value::Array(list)) => list.clone(),
        Some(one @ serde_json::Value::Object(_)) => vec![one.clone()],
        _ => Vec::new(),
    };
    list.iter()
        .map(|s| {
            let field = |key: &str| s.get(key).map(flat).unwrap_or_default();
            LambdaPolicyStatement {
                sid: field("Sid"),
                effect: field("Effect"),
                principal: field("Principal"),
                action: field("Action"),
                condition: s
                    .get("Condition")
                    .map(|c| c.to_string())
                    .unwrap_or_default(),
            }
        })
        .collect()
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
    pub settings: LambdaSettings,
    /// Read for the function itself only.
    pub extras: Option<LambdaFunctionExtras>,
}

fn settings(
    config: &aws_sdk_lambda::operation::get_function_configuration::GetFunctionConfigurationOutput,
) -> LambdaSettings {
    let words = |v: Option<&str>| v.unwrap_or_default().to_string();
    let vpc = config.vpc_config();
    let logging = config.logging_config();
    let image = config
        .image_config_response()
        .and_then(|i| i.image_config());
    let mut environment_keys: Vec<String> = config
        .environment()
        .and_then(|e| e.variables())
        .map(|v| v.keys().cloned().collect())
        .unwrap_or_default();
    environment_keys.sort();
    LambdaSettings {
        state: words(config.state().map(|s| s.as_str())),
        state_reason: words(config.state_reason()),
        last_update_status: words(config.last_update_status().map(|s| s.as_str())),
        last_update_status_reason: words(config.last_update_status_reason()),
        role: words(config.role()),
        tenancy: words(
            config
                .tenancy_config()
                .map(|t| t.tenant_isolation_mode().as_str()),
        ),
        vpc_id: words(vpc.and_then(|v| v.vpc_id())),
        subnets: vpc.map(|v| v.subnet_ids().to_vec()).unwrap_or_default(),
        security_groups: vpc
            .map(|v| v.security_group_ids().to_vec())
            .unwrap_or_default(),
        log_format: words(logging.and_then(|l| l.log_format()).map(|f| f.as_str())),
        log_group: words(logging.and_then(|l| l.log_group())),
        application_log_level: words(
            logging
                .and_then(|l| l.application_log_level())
                .map(|l| l.as_str()),
        ),
        system_log_level: words(
            logging
                .and_then(|l| l.system_log_level())
                .map(|l| l.as_str()),
        ),
        tracing_mode: words(
            config
                .tracing_config()
                .and_then(|t| t.mode())
                .map(|m| m.as_str()),
        ),
        dead_letter_target: words(config.dead_letter_config().and_then(|d| d.target_arn())),
        file_systems: config
            .file_system_configs()
            .iter()
            .map(|f| (f.arn().to_string(), f.local_mount_path().to_string()))
            .collect(),
        environment_keys,
        image_entry_point: image.map(|i| i.entry_point().to_vec()).unwrap_or_default(),
        image_command: image.map(|i| i.command().to_vec()).unwrap_or_default(),
        image_working_directory: words(image.and_then(|i| i.working_directory())),
        signing_profile_version_arn: words(config.signing_profile_version_arn()),
        signing_job_arn: words(config.signing_job_arn()),
    }
}

/// A read that says `ResourceNotFoundException` means the setting is not
/// there: `Ok(None)`.
fn absent_or<T, E, R>(
    result: Result<T, aws_sdk_lambda::error::SdkError<E, R>>,
) -> std::result::Result<Option<T>, String>
where
    E: aws_sdk_lambda::error::ProvideErrorMetadata + std::error::Error + Send + Sync + 'static,
    R: std::fmt::Debug,
{
    match result {
        Ok(out) => Ok(Some(out)),
        Err(error)
            if error
                .as_service_error()
                .and_then(|e| e.code())
                .is_some_and(|c| c == "ResourceNotFoundException") =>
        {
            Ok(None)
        }
        Err(error) => Err(message(aws_sdk_lambda::error::DisplayErrorContext(error))),
    }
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
        let extras = async {
            if alias || qualifier.is_some() {
                return None;
            }
            Some(self.function_extras(name).await)
        };
        let (tags, runtime_update, layers, function_url, extras) =
            tokio::join!(tags, runtime_update, layers, url, extras);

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
            settings: settings(&config),
            extras,
            runtime,
        })
    }

    /// The reserved concurrency, asynchronous invocation settings, URL and
    /// triggers of the function itself, each failing on its own.
    async fn function_extras(&self, name: &str) -> LambdaFunctionExtras {
        let client = self.config.lambda_client();
        let within = |what: &'static str| {
            move |_| format!("{what} read timed out after {}s", TIMEOUT.as_secs())
        };
        let concurrency = async {
            let read = client.get_function_concurrency().function_name(name).send();
            let out = tokio::time::timeout(TIMEOUT, read)
                .await
                .map_err(within("Concurrency"))?;
            absent_or(out).map(|o| o.and_then(|o| o.reserved_concurrent_executions()))
        };
        let invoke = async {
            let read = client
                .get_function_event_invoke_config()
                .function_name(name)
                .send();
            let out = tokio::time::timeout(TIMEOUT, read)
                .await
                .map_err(within("Asynchronous invocation"))?;
            absent_or(out).map(|o| {
                o.map(|o| {
                    let destination = |d: Option<&str>| d.unwrap_or_default().to_string();
                    let config = o.destination_config();
                    LambdaAsyncInvoke {
                        maximum_retry_attempts: o.maximum_retry_attempts(),
                        maximum_event_age_seconds: o.maximum_event_age_in_seconds(),
                        on_success: destination(
                            config
                                .and_then(|c| c.on_success())
                                .and_then(|d| d.destination()),
                        ),
                        on_failure: destination(
                            config
                                .and_then(|c| c.on_failure())
                                .and_then(|d| d.destination()),
                        ),
                    }
                })
            })
        };
        let url = async {
            let read = client.get_function_url_config().function_name(name).send();
            let out = tokio::time::timeout(TIMEOUT, read)
                .await
                .map_err(within("Function URL"))?;
            absent_or(out).map(|o| {
                o.map(|o| LambdaFunctionUrl {
                    url: o.function_url().to_string(),
                    auth_type: o.auth_type().as_str().to_string(),
                    invoke_mode: o
                        .invoke_mode()
                        .map(|m| m.as_str().to_string())
                        .unwrap_or_default(),
                })
            })
        };
        let triggers = async {
            let read = client
                .list_event_source_mappings()
                .function_name(name)
                .max_items(100)
                .send();
            let out = tokio::time::timeout(TIMEOUT, read)
                .await
                .map_err(within("Triggers"))?;
            absent_or(out).map(|o| {
                o.map(|o| {
                    o.event_source_mappings()
                        .iter()
                        .map(|m| LambdaTrigger {
                            source_arn: m.event_source_arn().unwrap_or_default().to_string(),
                            state: m.state().unwrap_or_default().to_string(),
                            batch_size: m.batch_size(),
                        })
                        .collect()
                })
                .unwrap_or_default()
            })
        };
        let policy = async {
            let read = client.get_policy().function_name(name).send();
            let out = tokio::time::timeout(TIMEOUT, read)
                .await
                .map_err(within("Permissions"))?;
            absent_or(out).map(|o| {
                o.and_then(|o| o.policy().map(statements))
                    .unwrap_or_default()
            })
        };
        let provisioned = async {
            let read = client
                .list_provisioned_concurrency_configs()
                .function_name(name)
                .max_items(50)
                .send();
            let out = tokio::time::timeout(TIMEOUT, read)
                .await
                .map_err(within("Provisioned concurrency"))?;
            absent_or(out).map(|o| {
                o.map(|o| {
                    o.provisioned_concurrency_configs()
                        .iter()
                        .map(|c| LambdaProvisioned {
                            arn: c.function_arn().unwrap_or_default().to_string(),
                            requested: c.requested_provisioned_concurrent_executions(),
                            available: c.available_provisioned_concurrent_executions(),
                            allocated: c.allocated_provisioned_concurrent_executions(),
                            status: c
                                .status()
                                .map(|s| s.as_str().to_string())
                                .unwrap_or_default(),
                        })
                        .collect()
                })
                .unwrap_or_default()
            })
        };
        let code_signing = async {
            let read = client
                .get_function_code_signing_config()
                .function_name(name)
                .send();
            let out = tokio::time::timeout(TIMEOUT, read)
                .await
                .map_err(within("Code signing"))?;
            let Some(out) = absent_or(out)? else {
                return Ok(None);
            };
            let arn = out.code_signing_config_arn().to_string();
            if arn.is_empty() {
                return Ok(None);
            }
            let read = client
                .get_code_signing_config()
                .code_signing_config_arn(&arn)
                .send();
            let detail = tokio::time::timeout(TIMEOUT, read)
                .await
                .map_err(within("Code signing"))?;
            let config = absent_or(detail)?.and_then(|d| d.code_signing_config().cloned());
            Ok(Some(LambdaCodeSigning {
                description: config
                    .as_ref()
                    .and_then(|c| c.description())
                    .unwrap_or_default()
                    .to_string(),
                signing_profile_version_arns: config
                    .as_ref()
                    .and_then(|c| c.allowed_publishers())
                    .map(|p| p.signing_profile_version_arns().to_vec())
                    .unwrap_or_default(),
                untrusted_artifact_policy: config
                    .as_ref()
                    .and_then(|c| c.code_signing_policies())
                    .and_then(|p| p.untrusted_artifact_on_deployment())
                    .map(|p| p.as_str().to_string())
                    .unwrap_or_default(),
                arn,
            }))
        };
        let recursion = async {
            let read = client
                .get_function_recursion_config()
                .function_name(name)
                .send();
            let out = tokio::time::timeout(TIMEOUT, read)
                .await
                .map_err(within("Recursion detection"))?;
            absent_or(out)
                .map(|o| o.and_then(|o| o.recursive_loop().map(|r| r.as_str().to_string())))
        };
        let (reserved_concurrency, async_invoke, function_url, triggers) =
            tokio::join!(concurrency, invoke, url, triggers);
        let (policy, provisioned, code_signing, recursion) =
            tokio::join!(policy, provisioned, code_signing, recursion);
        LambdaFunctionExtras {
            reserved_concurrency,
            async_invoke,
            function_url,
            triggers,
            policy,
            provisioned,
            code_signing,
            recursion,
        }
    }
}

#[cfg(test)]
mod tests;
