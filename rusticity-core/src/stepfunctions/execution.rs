//! One execution's page: `DescribeExecution` fills Details, Input and
//! Output; `GetExecutionHistory`, every page, fills the Events table and
//! fails on its own. Read-only: an execution is never started, stopped or
//! redriven here.
use super::StepFunctionsClient;
use crate::call::{bounded, section};
use crate::json::Json;
use crate::pagination::{Pagination, StopReason};
use anyhow::{bail, Result};
use aws_sdk_sfn::types::HistoryEvent;

/// Events come 1000 a page, the most the service returns.
const PAGE_SIZE: i32 = 1000;
/// An execution holds at most 25000 events.
const MAX_PAGES: usize = 30;

/// One row of the Events table, as the console lists an execution event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecutionEvent {
    pub id: i64,
    /// `TaskStateEntered`, `LambdaFunctionSucceeded`... as the service names it.
    pub kind: String,
    /// The state the event belongs to.
    pub step: String,
    /// What a task event calls: the function, topic, table... or the
    /// integration (`lambda:invoke`).
    pub resource: String,
    /// Milliseconds after the execution started.
    pub elapsed_millis: Option<i64>,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub timestamp: String,
}

/// What `DescribeExecution` returns, and the events of the execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionDetail {
    pub name: String,
    pub arn: String,
    pub state_machine_arn: String,
    pub status: String,
    pub start_date: String,
    pub stop_date: String,
    pub duration_millis: Option<u64>,
    pub version_arn: String,
    pub alias_arn: String,
    pub input: String,
    /// False when the service holds no input for the execution (its logging
    /// excludes execution data).
    pub input_included: Option<bool>,
    pub output: String,
    pub output_included: Option<bool>,
    pub redrive_count: Option<i32>,
    pub redrive_date: String,
    pub redrive_status: String,
    pub redrive_status_reason: String,
    pub map_run_arn: String,
    pub error: String,
    pub cause: String,
    /// Every event, or why they could not be read.
    pub events: Result<Vec<ExecutionEvent>, String>,
    /// The Lambda functions the events called, as ARNs.
    pub functions: Vec<String>,
}

impl StepFunctionsClient {
    /// The execution `arn`: Details, input and output, then its events.
    pub async fn execution_detail(&self, arn: &str) -> Result<ExecutionDetail> {
        let (region, account) = parse_execution_arn(arn)?;
        super::validate_scope(&self.config, region, account)?;
        let client = self.config.sfn_client();
        let out = bounded(
            "Step Functions DescribeExecution",
            client.describe_execution().execution_arn(arn).send(),
        )
        .await?;
        let start = out.start_date();
        let mut detail = ExecutionDetail {
            name: out.name().unwrap_or_default().into(),
            arn: out.execution_arn().into(),
            state_machine_arn: out.state_machine_arn().into(),
            status: out.status().as_str().into(),
            start_date: crate::time::utc(Some(start)),
            stop_date: crate::time::utc(out.stop_date()),
            duration_millis: super::duration_millis(Some(start), out.stop_date()),
            version_arn: out.state_machine_version_arn().unwrap_or_default().into(),
            alias_arn: out.state_machine_alias_arn().unwrap_or_default().into(),
            input: out.input().unwrap_or_default().into(),
            input_included: out.input_details().map(|d| d.included()),
            output: out.output().unwrap_or_default().into(),
            output_included: out.output_details().map(|d| d.included()),
            redrive_count: out.redrive_count(),
            redrive_date: crate::time::utc(out.redrive_date()),
            redrive_status: out
                .redrive_status()
                .map(|s| s.as_str().into())
                .unwrap_or_default(),
            redrive_status_reason: out.redrive_status_reason().unwrap_or_default().into(),
            map_run_arn: out.map_run_arn().unwrap_or_default().into(),
            error: out.error().unwrap_or_default().into(),
            cause: out.cause().unwrap_or_default().into(),
            events: Ok(Vec::new()),
            functions: Vec::new(),
        };
        match history(
            &self.config,
            arn,
            start.secs() * 1000 + i64::from(start.subsec_nanos() / 1_000_000),
        )
        .await
        {
            Ok((events, functions)) => {
                detail.events = Ok(events);
                detail.functions = functions;
            }
            Err(error) => detail.events = Err(error),
        }
        Ok(detail)
    }
}

/// `(region, account)` of `arn:<partition>:states:<region>:<account>:execution:<machine>:<name>`.
pub(crate) fn parse_execution_arn(arn: &str) -> Result<(&str, &str)> {
    let parts: Vec<_> = arn.splitn(7, ':').collect();
    let machine_and_name = parts.get(6).and_then(|rest| rest.split_once(':'));
    if parts.len() != 7
        || parts[0] != "arn"
        || parts[2] != "states"
        || parts[3].is_empty()
        || parts[4].len() != 12
        || parts[5] != "execution"
        || !machine_and_name.is_some_and(|(m, n)| !m.is_empty() && !n.is_empty())
        || arn.chars().any(char::is_control)
    {
        bail!("not a Step Functions execution ARN: {arn:?}");
    }
    Ok((parts[3], parts[4]))
}

/// Every event of the execution, and the Lambda functions they called.
async fn history(
    config: &crate::config::AwsConfig,
    arn: &str,
    start_millis: i64,
) -> Result<(Vec<ExecutionEvent>, Vec<String>), String> {
    let client = config.sfn_client();
    let mut raw: Vec<HistoryEvent> = Vec::new();
    let mut token = None;
    let mut pagination = Pagination::new(MAX_PAGES);
    loop {
        let call = client
            .get_execution_history()
            .execution_arn(arn)
            .max_results(PAGE_SIZE)
            .set_next_token(token)
            .send();
        let page = section("Step Functions GetExecutionHistory", call).await?;
        raw.extend(page.events().iter().cloned());
        match pagination.advance(page.next_token) {
            Ok(Some(next)) => token = Some(next),
            Ok(None) => break,
            Err(StopReason::RepeatedToken) => {
                return Err("Step Functions GetExecutionHistory returned a repeated pagination token".into())
            }
            Err(_) => {
                return Err(format!(
                    "Step Functions GetExecutionHistory exceeded {MAX_PAGES} pages; the events are incomplete"
                ))
            }
        }
    }
    raw.sort_by_key(|e| e.id());
    Ok(rows(config, &raw, start_millis))
}

/// The rows of `events` (in order of ID) and the functions they called.
fn rows(
    config: &crate::config::AwsConfig,
    events: &[HistoryEvent],
    start_millis: i64,
) -> (Vec<ExecutionEvent>, Vec<String>) {
    let mut steps: std::collections::HashMap<i64, (String, String)> = Default::default();
    let mut functions = Vec::new();
    let mut rows = Vec::new();
    for event in events {
        let kind = event.r#type().as_str();
        let (mut step, mut resource) = steps
            .get(&event.previous_event_id())
            .cloned()
            .unwrap_or_default();
        if let Some(entered) = event.state_entered_event_details() {
            step = entered.name().into();
            resource.clear();
        }
        if let Some(exited) = event.state_exited_event_details() {
            step = exited.name().into();
            resource.clear();
        }
        // What a task is scheduled to call names its later events too; an
        // event of a task not seen scheduled names its integration.
        match scheduled(config, event) {
            Some((target, called)) => {
                resource = target;
                functions.extend(called);
            }
            None if resource.is_empty() => resource = integration(event),
            None => {}
        }
        steps.insert(event.id(), (step.clone(), resource.clone()));
        let at = event.timestamp();
        rows.push(ExecutionEvent {
            id: event.id(),
            kind: kind.into(),
            step,
            resource,
            elapsed_millis: Some(
                at.secs() * 1000 + i64::from(at.subsec_nanos() / 1_000_000) - start_millis,
            ),
            timestamp: crate::time::utc(Some(at)),
        });
    }
    let mut seen = std::collections::HashSet::new();
    functions.retain(|f| !f.is_empty() && seen.insert(f.clone()));
    (rows, functions)
}

/// What a scheduled task calls, and the Lambda function ARNs among it.
fn scheduled(
    config: &crate::config::AwsConfig,
    event: &HistoryEvent,
) -> Option<(String, Vec<String>)> {
    if let Some(d) = event.task_scheduled_event_details() {
        let service = d
            .resource_type()
            .strip_prefix("aws-sdk:")
            .unwrap_or(d.resource_type());
        let params = Json::parse(d.parameters());
        let targets = params
            .as_ref()
            .map(|p| super::definition::integration_targets(config, service, p))
            .unwrap_or_default();
        let functions = if service == "lambda" {
            targets.clone()
        } else {
            Vec::new()
        };
        let shown = match targets.first() {
            Some(target) => target
                .rsplit([':', '/'])
                .next()
                .unwrap_or(target)
                .to_string(),
            None => format!("{}:{}", d.resource_type(), d.resource()),
        };
        return Some((shown, functions));
    }
    let d = event.lambda_function_scheduled_event_details()?;
    let name = d.resource().rsplit(':').next().unwrap_or_default();
    Some((name.into(), vec![d.resource().into()]))
}

/// `lambda:invoke`: the integration a task event names.
fn integration(event: &HistoryEvent) -> String {
    let typed = [
        event
            .task_started_event_details()
            .map(|d| (d.resource_type(), d.resource())),
        event
            .task_submitted_event_details()
            .map(|d| (d.resource_type(), d.resource())),
        event
            .task_succeeded_event_details()
            .map(|d| (d.resource_type(), d.resource())),
        event
            .task_failed_event_details()
            .map(|d| (d.resource_type(), d.resource())),
    ];
    match typed.into_iter().flatten().next() {
        Some((kind, resource)) => format!("{kind}:{resource}"),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests;
