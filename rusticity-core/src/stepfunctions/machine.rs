//! One state machine's page: `DescribeStateMachine` fills the Details pane.
//! Read-only; the definition is text, never run.
use super::{parse_state_machine_arn, validate_scope, StepFunctionsClient};
use crate::call::{bounded, section};
use crate::pagination::{Pagination, StopReason};
use anyhow::Result;
use futures::{stream, StreamExt};

/// Aliases and versions list 100 at a time, the most the service returns.
const PAGE_SIZE: i32 = 100;
const MAX_PAGES: usize = 50;
/// The versions read for their description, newest first, and how many reads
/// run at once.
/// shortcut: a description is a read per version, so only the newest 100
/// have one; read the rest when a console field needs it.
const DESCRIBED_VERSIONS: usize = 100;
const PARALLEL: usize = 8;

/// What `DescribeStateMachine` returns of one state machine, as the console's
/// Details pane shows it. Empty text is a value the service did not return.
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// The aliases, or why they could not be read.
    pub aliases: Result<Vec<StateMachineAlias>, String>,
    /// The published versions, newest first, or why they could not be read.
    pub versions: Result<Vec<StateMachineVersion>, String>,
    /// The tags as `(key, value)`, or why they could not be read.
    pub tags: Result<Vec<(String, String)>, String>,
}

/// Nothing read: no field set, no alias and no version.
impl Default for StateMachineDetail {
    fn default() -> Self {
        Self {
            name: String::new(),
            arn: String::new(),
            status: String::new(),
            machine_type: String::new(),
            role_arn: String::new(),
            description: String::new(),
            creation_date: String::new(),
            tracing: None,
            log_level: String::new(),
            include_execution_data: None,
            log_groups: Vec::new(),
            encryption_type: String::new(),
            kms_key: String::new(),
            revision_id: String::new(),
            definition: String::new(),
            aliases: Ok(Vec::new()),
            versions: Ok(Vec::new()),
            tags: Ok(Vec::new()),
        }
    }
}

/// One alias of a state machine, as `DescribeStateMachineAlias` returns it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateMachineAlias {
    pub name: String,
    pub arn: String,
    pub description: String,
    /// The versions the alias sends executions to, and their weights in
    /// percent, as `(version, weight)`.
    pub routing: Vec<(String, i32)>,
    pub created: String,
    pub updated: String,
}

/// One published version of a state machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateMachineVersion {
    /// The version number, the end of its ARN.
    pub version: String,
    pub arn: String,
    pub description: String,
    pub created: String,
}

impl StepFunctionsClient {
    /// The state machine `arn` (unqualified) as the console's page shows it:
    /// `DescribeStateMachine`, then its aliases and versions, each failing on
    /// its own.
    pub async fn state_machine_detail(&self, arn: &str) -> Result<StateMachineDetail> {
        let mut detail = self.describe_state_machine(arn).await?;
        let (aliases, versions, tags) =
            futures::join!(self.aliases(arn), self.versions(arn), self.tags(arn));
        detail.tags = tags;
        detail.aliases = aliases;
        detail.versions = versions;
        Ok(detail)
    }

    /// `DescribeStateMachine` alone, with no alias and no version read.
    pub async fn describe_state_machine(&self, arn: &str) -> Result<StateMachineDetail> {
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
            aliases: Ok(Vec::new()),
            versions: Ok(Vec::new()),
            tags: Ok(Vec::new()),
        })
    }

    /// The tags of the machine (`ListTagsForResource`; one page, up to 50).
    async fn tags(&self, arn: &str) -> Result<Vec<(String, String)>, String> {
        let call = self
            .config
            .sfn_client()
            .list_tags_for_resource()
            .resource_arn(arn)
            .send();
        let out = section("Step Functions ListTagsForResource", call).await?;
        let mut tags: Vec<_> = out
            .tags()
            .iter()
            .map(|t| {
                (
                    t.key().unwrap_or_default().to_string(),
                    t.value().unwrap_or_default().to_string(),
                )
            })
            .collect();
        tags.sort();
        Ok(tags)
    }

    /// Every alias of the machine, each described for its routing.
    async fn aliases(&self, arn: &str) -> Result<Vec<StateMachineAlias>, String> {
        let client = self.config.sfn_client();
        let mut arns = Vec::new();
        let mut token = None;
        let mut pagination = Pagination::new(MAX_PAGES);
        loop {
            let call = client
                .list_state_machine_aliases()
                .state_machine_arn(arn)
                .max_results(PAGE_SIZE)
                .set_next_token(token)
                .send();
            let page = section("Step Functions ListStateMachineAliases", call).await?;
            arns.extend(
                page.state_machine_aliases()
                    .iter()
                    .map(|a| a.state_machine_alias_arn().to_string()),
            );
            match pagination.advance(page.next_token) {
                Ok(Some(next)) => token = Some(next),
                Ok(None) => break,
                Err(StopReason::RepeatedToken) => return Err(
                    "Step Functions ListStateMachineAliases returned a repeated pagination token"
                        .into(),
                ),
                Err(_) => {
                    return Err(
                        "Step Functions ListStateMachineAliases returned too many pages".into(),
                    )
                }
            }
        }
        let reads = arns.into_iter().map(|alias| {
            let client = client.clone();
            async move {
                let call = client
                    .describe_state_machine_alias()
                    .state_machine_alias_arn(&alias)
                    .send();
                let out = section("Step Functions DescribeStateMachineAlias", call).await?;
                Ok::<_, String>(StateMachineAlias {
                    name: out
                        .name()
                        .map(String::from)
                        .unwrap_or_else(|| name_of(&alias)),
                    arn: alias,
                    description: out.description().unwrap_or_default().into(),
                    routing: out
                        .routing_configuration()
                        .iter()
                        .map(|r| (name_of(r.state_machine_version_arn()), r.weight()))
                        .collect(),
                    created: crate::time::utc(out.creation_date()),
                    updated: crate::time::utc(out.update_date()),
                })
            }
        });
        let mut aliases: Vec<StateMachineAlias> = stream::iter(reads)
            .buffer_unordered(PARALLEL)
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .collect::<Result<_, _>>()?;
        aliases.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(aliases)
    }

    /// Every version of the machine, newest first; the newest few with the
    /// description they were published with.
    async fn versions(&self, arn: &str) -> Result<Vec<StateMachineVersion>, String> {
        let client = self.config.sfn_client();
        let mut versions: Vec<StateMachineVersion> = Vec::new();
        let mut token = None;
        let mut pagination = Pagination::new(MAX_PAGES);
        loop {
            let call = client
                .list_state_machine_versions()
                .state_machine_arn(arn)
                .max_results(PAGE_SIZE)
                .set_next_token(token)
                .send();
            let page = section("Step Functions ListStateMachineVersions", call).await?;
            versions.extend(
                page.state_machine_versions()
                    .iter()
                    .map(|v| StateMachineVersion {
                        version: name_of(v.state_machine_version_arn()),
                        arn: v.state_machine_version_arn().into(),
                        description: String::new(),
                        created: crate::time::utc(Some(v.creation_date())),
                    }),
            );
            match pagination.advance(page.next_token) {
                Ok(Some(next)) => token = Some(next),
                Ok(None) => break,
                Err(StopReason::RepeatedToken) => return Err(
                    "Step Functions ListStateMachineVersions returned a repeated pagination token"
                        .into(),
                ),
                Err(_) => {
                    return Err(
                        "Step Functions ListStateMachineVersions returned too many pages".into(),
                    )
                }
            }
        }
        // The service lists the newest first; keep it so for what is read.
        versions.sort_by_key(|v| std::cmp::Reverse(number(&v.version)));
        // Owned, so no borrow of `versions` is held across the reads.
        let arns: Vec<String> = versions
            .iter()
            .take(DESCRIBED_VERSIONS)
            .map(|v| v.arn.clone())
            .collect();
        let reads = arns.into_iter().map(|version| {
            let client = client.clone();
            async move {
                let call = client
                    .describe_state_machine()
                    .state_machine_arn(&version)
                    .send();
                let out = section("Step Functions DescribeStateMachine", call).await?;
                Ok::<_, String>(out.description().unwrap_or_default().to_string())
            }
        });
        let descriptions = stream::iter(reads)
            .buffered(PARALLEL)
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        for (version, description) in versions.iter_mut().zip(descriptions) {
            version.description = description;
        }
        Ok(versions)
    }
}

/// The last `:`-separated part of an ARN: a version number or an alias name.
fn name_of(arn: &str) -> String {
    arn.rsplit(':').next().unwrap_or_default().into()
}

/// A version number as a number, so 10 follows 9.
fn number(version: &str) -> u64 {
    version.parse().unwrap_or(0)
}

#[cfg(test)]
mod tests;
