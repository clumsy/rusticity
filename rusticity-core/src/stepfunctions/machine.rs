//! One state machine's page: `DescribeStateMachine` fills the Details pane.
//! Read-only; the definition is text, never run.
use super::{parse_state_machine_arn, validate_scope, StepFunctionsClient};
use crate::call::bounded;
use anyhow::Result;

/// What `DescribeStateMachine` returns of one state machine, as the console's
/// Details pane shows it. Empty text is a value the service did not return.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateMachineDetail {
    pub name: String,
    pub arn: String,
    /// `ACTIVE` or `DELETING`.
    pub status: String,
    /// `STANDARD` or `EXPRESS`.
    pub machine_type: String,
    pub role_arn: String,
    pub description: String,
    /// `2024-01-02 03:04:05 (UTC)`, or empty.
    pub creation_date: String,
    /// `None` when the service returned no tracing configuration.
    pub tracing: Option<bool>,
    /// `ALL`, `ERROR`, `FATAL` or `OFF`; empty when no logging configuration.
    pub log_level: String,
    pub include_execution_data: Option<bool>,
    /// The CloudWatch Logs log group ARNs of the logging configuration.
    pub log_groups: Vec<String>,
    /// `AWS_OWNED_KEY` or `CUSTOMER_MANAGED_KMS_KEY`; empty when not returned.
    pub encryption_type: String,
    pub kms_key: String,
    pub revision_id: String,
    /// The Amazon States Language definition, as the service holds it.
    pub definition: String,
}

impl StepFunctionsClient {
    /// `DescribeStateMachine` of the state machine `arn` (unqualified).
    pub async fn state_machine_detail(&self, arn: &str) -> Result<StateMachineDetail> {
        let (region, account, _) = parse_state_machine_arn(arn)?;
        validate_scope(&self.config, region, account)?;
        let out = bounded(
            "Step Functions DescribeStateMachine",
            self.config
                .sfn_client()
                .describe_state_machine()
                .state_machine_arn(arn)
                .send(),
        )
        .await?;
        let logging = out.logging_configuration();
        let encryption = out.encryption_configuration();
        Ok(StateMachineDetail {
            name: out.name().into(),
            arn: out.state_machine_arn().into(),
            status: out.status().map(|s| s.as_str().into()).unwrap_or_default(),
            machine_type: out.r#type().as_str().into(),
            role_arn: out.role_arn().into(),
            description: out.description().unwrap_or_default().into(),
            creation_date: crate::time::utc(Some(out.creation_date())),
            tracing: out.tracing_configuration().map(|t| t.enabled()),
            log_level: logging
                .and_then(|l| l.level())
                .map(|l| l.as_str().into())
                .unwrap_or_default(),
            include_execution_data: logging.map(|l| l.include_execution_data()),
            log_groups: logging
                .map(|l| l.destinations())
                .unwrap_or_default()
                .iter()
                .filter_map(|d| d.cloud_watch_logs_log_group()?.log_group_arn())
                .map(String::from)
                .collect(),
            encryption_type: encryption
                .map(|e| e.r#type().as_str().into())
                .unwrap_or_default(),
            kms_key: encryption
                .and_then(|e| e.kms_key_id())
                .unwrap_or_default()
                .into(),
            revision_id: out.revision_id().unwrap_or_default().into(),
            definition: out.definition().into(),
        })
    }
}

#[cfg(test)]
mod tests;
