//! The flow logs of one VPC, subnet or network interface, as the Flow logs
//! tab of its VPC console page lists them. One paginated DescribeFlowLogs
//! read filtered by resource ID; nothing is changed.
use super::{name_tag, VpcClient};
use aws_sdk_ec2::types::{Filter, FlowLog as SdkFlowLog};

/// One flow log. Empty strings and `None` are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlowLog {
    /// The `Name` tag.
    pub name: String,
    pub flow_log_id: String,
    /// `ACCEPT`, `REJECT` or `ALL`, as the API names the traffic type.
    pub filter: String,
    /// `cloud-watch-logs`, `s3` or `kinesis-data-firehose`, as the API
    /// names it.
    pub destination_type: String,
    /// The log group name, else the destination ARN.
    pub destination: String,
    pub iam_role: String,
    /// In seconds.
    pub max_aggregation_interval: Option<i32>,
    pub log_format: String,
}

impl FlowLog {
    fn from_sdk(log: &SdkFlowLog) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            name: name_tag(log.tags()),
            flow_log_id: text(log.flow_log_id()),
            filter: text(log.traffic_type().map(|t| t.as_str())),
            destination_type: text(log.log_destination_type().map(|t| t.as_str())),
            destination: text(
                log.log_group_name()
                    .filter(|name| !name.is_empty())
                    .or(log.log_destination()),
            ),
            iam_role: text(log.deliver_logs_permission_arn()),
            max_aggregation_interval: log.max_aggregation_interval(),
            log_format: text(log.log_format()),
        }
    }
}

impl VpcClient {
    /// The flow logs of the resource `resource_id`, sorted by ID, or why
    /// they are unavailable: a page section that fails on its own.
    pub(super) async fn flow_logs(&self, resource_id: &str) -> Result<Vec<FlowLog>, String> {
        let read = self
            .config
            .ec2_client()
            .describe_flow_logs()
            .filter(
                Filter::builder()
                    .name("resource-id")
                    .values(resource_id)
                    .build(),
            )
            .into_paginator()
            .items()
            .send()
            .collect::<Result<Vec<_>, _>>();
        let logs = crate::call::section("EC2 DescribeFlowLogs", read).await?;
        let mut rows: Vec<FlowLog> = logs.iter().map(FlowLog::from_sdk).collect();
        rows.sort_by(|a, b| a.flow_log_id.cmp(&b.flow_log_id));
        Ok(rows)
    }
}

#[cfg(test)]
mod tests;
