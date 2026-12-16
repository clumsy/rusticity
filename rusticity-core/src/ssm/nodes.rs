//! Systems Manager › Fleet Manager managed nodes as the console Managed
//! nodes list and a node page show them. The list is DescribeInstanceInformation,
//! every page, with the `Name` tag of the EC2 nodes from one region-wide
//! EC2 DescribeTags; a page adds the node's associations, patch state,
//! latest Run Command invocations and tags, each failing on its own. Each
//! call is bounded by `TIMEOUT`. Nothing is sent, started or changed, and
//! no command output is read.
use super::SsmClient;
use crate::call::{bounded, section, TIMEOUT};
use crate::pagination::Capped;
use anyhow::{anyhow, Result};
use aws_sdk_ssm::types::{
    CommandInvocation, InstanceAssociationStatusInfo, InstanceInformation,
    InstanceInformationStringFilter, InstancePatchState, ResourceTypeForTagging,
};

/// The most nodes one DescribeInstanceInformation call returns.
const PAGE_SIZE: i32 = 50;
/// The Run Command invocations a node page shows, newest first.
pub const COMMANDS: i32 = 25;

/// One managed node. Enum values keep the API names (`ConnectionLost`,
/// `ManagedInstance`); empty strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManagedNode {
    /// `i-…` for an EC2 instance, `mi-…` for a managed instance.
    pub id: String,
    /// The `Name` tag of an EC2 instance, else the name given at activation.
    pub name: String,
    /// `arn:…:ssm:…:managed-instance/mi-…`, or the EC2 instance ARN.
    pub arn: String,
    /// `Online`, `ConnectionLost` or `Inactive`.
    pub ping_status: String,
    pub last_ping: String,
    pub agent_version: String,
    /// Whether the SSM Agent is the latest; None when not returned.
    pub latest_agent: Option<bool>,
    /// `Linux`, `Windows` or `MacOS`.
    pub platform_type: String,
    pub platform_name: String,
    pub platform_version: String,
    /// `EC2Instance` or `ManagedInstance`.
    pub resource_type: String,
    pub ip_address: String,
    pub computer_name: String,
    pub association_status: String,
    pub last_association: String,
    pub last_successful_association: String,
    /// `AWS::EC2::Instance`, `AWS::IoT::Thing` or `AWS::SSM::ManagedInstance`.
    pub source_type: String,
    pub source_id: String,
    pub registration_date: String,
    /// The role name of a managed instance or of a Quick Setup EC2 node.
    pub iam_role: String,
    pub activation_id: String,
}

impl ManagedNode {
    fn from_sdk(node: &InstanceInformation, config: &crate::config::AwsConfig) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        let id = text(node.instance_id());
        Self {
            arn: arn(config, &id),
            id,
            name: text(node.name()),
            ping_status: text(node.ping_status().map(|s| s.as_str())),
            last_ping: crate::time::utc(node.last_ping_date_time()),
            agent_version: text(node.agent_version()),
            latest_agent: node.is_latest_version(),
            platform_type: text(node.platform_type().map(|t| t.as_str())),
            platform_name: text(node.platform_name()),
            platform_version: text(node.platform_version()),
            resource_type: text(node.resource_type().map(|t| t.as_str())),
            ip_address: text(node.ip_address()),
            computer_name: text(node.computer_name()),
            association_status: text(node.association_status()),
            last_association: crate::time::utc(node.last_association_execution_date()),
            last_successful_association: crate::time::utc(
                node.last_successful_association_execution_date(),
            ),
            source_type: text(node.source_type().map(|t| t.as_str())),
            source_id: text(node.source_id()),
            registration_date: crate::time::utc(node.registration_date()),
            iam_role: text(node.iam_role()),
            activation_id: text(node.activation_id()),
        }
    }

    /// A node registered by activation rather than an EC2 instance.
    pub fn is_managed_instance(&self) -> bool {
        self.id.starts_with("mi-")
    }
}

/// The ARN a node goes by: the SSM managed instance ARN of an `mi-` node,
/// the EC2 instance ARN of any other; empty while either part is unknown.
pub fn arn(config: &crate::config::AwsConfig, id: &str) -> String {
    if id.starts_with("mi-") {
        crate::arn::regional(config, "ssm", &format!("managed-instance/{id}"))
    } else if id.is_empty() {
        String::new()
    } else {
        crate::arn::regional(config, "ec2", &format!("instance/{id}"))
    }
}

/// One association of a node, as DescribeInstanceAssociationsStatus
/// returns it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeAssociation {
    pub id: String,
    /// The association name, else empty.
    pub name: String,
    /// The SSM document it runs.
    pub document: String,
    pub document_version: String,
    pub status: String,
    pub detailed_status: String,
    pub last_execution: String,
    pub summary: String,
    pub error_code: String,
}

impl NodeAssociation {
    fn from_sdk(a: &InstanceAssociationStatusInfo) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            id: text(a.association_id()),
            name: text(a.association_name()),
            document: text(a.name()),
            document_version: text(a.document_version()),
            status: text(a.status()),
            detailed_status: text(a.detailed_status()),
            last_execution: crate::time::utc(a.execution_date()),
            summary: text(a.execution_summary()),
            error_code: text(a.error_code()),
        }
    }
}

/// The patch state of a node, as DescribeInstancePatchStates returns it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatchState {
    pub patch_group: String,
    pub baseline_id: String,
    pub installed: i32,
    pub installed_other: i32,
    pub installed_pending_reboot: Option<i32>,
    pub installed_rejected: Option<i32>,
    pub missing: i32,
    pub failed: i32,
    pub not_applicable: i32,
    pub critical_non_compliant: Option<i32>,
    pub security_non_compliant: Option<i32>,
    pub other_non_compliant: Option<i32>,
    /// `Scan` or `Install`.
    pub operation: String,
    pub operation_start: String,
    /// When the last scan or install ended.
    pub operation_end: String,
    /// `RebootIfNeeded` or `NoReboot`.
    pub reboot_option: String,
}

impl PatchState {
    fn from_sdk(p: &InstancePatchState) -> Self {
        Self {
            patch_group: p.patch_group().to_string(),
            baseline_id: p.baseline_id().to_string(),
            installed: p.installed_count(),
            installed_other: p.installed_other_count(),
            installed_pending_reboot: p.installed_pending_reboot_count(),
            installed_rejected: p.installed_rejected_count(),
            missing: p.missing_count(),
            failed: p.failed_count(),
            not_applicable: p.not_applicable_count(),
            critical_non_compliant: p.critical_non_compliant_count(),
            security_non_compliant: p.security_non_compliant_count(),
            other_non_compliant: p.other_non_compliant_count(),
            operation: p.operation().as_str().to_string(),
            operation_start: crate::time::utc(Some(p.operation_start_time())),
            operation_end: crate::time::utc(Some(p.operation_end_time())),
            reboot_option: p
                .reboot_option()
                .map(|r| r.as_str().to_string())
                .unwrap_or_default(),
        }
    }
}

/// One Run Command invocation on a node. No output is read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeCommand {
    pub command_id: String,
    pub document: String,
    /// `Success`, `InProgress`, `Failed`, …
    pub status: String,
    pub requested: String,
    pub comment: String,
}

impl NodeCommand {
    fn from_sdk(c: &CommandInvocation) -> Self {
        let text = |value: Option<&str>| value.unwrap_or_default().to_string();
        Self {
            command_id: text(c.command_id()),
            document: text(c.document_name()),
            status: text(c.status().map(|s| s.as_str())),
            requested: crate::time::utc(c.requested_date_time()),
            comment: text(c.comment()),
        }
    }
}

/// The page of one node: its fresh information, then each tab's read,
/// the error alone when that read failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedNodeDetail {
    pub node: ManagedNode,
    pub associations: Result<Vec<NodeAssociation>, String>,
    /// None when the node has never reported a patch state.
    pub patch: Result<Option<PatchState>, String>,
    /// The latest [`COMMANDS`], newest first.
    pub commands: Result<Capped<NodeCommand>, String>,
    /// Sorted by key.
    pub tags: Result<Vec<(String, String)>, String>,
}

/// Every read empty: a starting point for fixtures.
impl Default for ManagedNodeDetail {
    fn default() -> Self {
        Self {
            node: ManagedNode::default(),
            associations: Ok(Vec::new()),
            patch: Ok(None),
            commands: Ok(Capped::default()),
            tags: Ok(Vec::new()),
        }
    }
}

impl SsmClient {
    /// Every managed node of the Region, by ID, the EC2 nodes named by
    /// their `Name` tag. A failed tag read leaves those names as the API
    /// gave them.
    pub async fn list_managed_nodes(&self) -> Result<Vec<ManagedNode>> {
        let (nodes, names) = tokio::join!(self.describe_nodes(None), self.instance_names());
        let mut nodes = nodes?;
        let names = names.unwrap_or_default();
        for node in &mut nodes {
            if let Some((_, name)) = names.iter().find(|(id, _)| *id == node.id) {
                node.name = name.clone();
            }
        }
        nodes.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(nodes)
    }

    /// The page of node `id`: its information, then its associations,
    /// patch state, latest commands and tags, each on its own.
    pub async fn managed_node_details(&self, id: &str) -> Result<ManagedNodeDetail> {
        let (node, associations, patch, commands, tags) = tokio::join!(
            self.managed_node(id),
            self.associations(id),
            self.patch_state(id),
            self.commands(id),
            self.node_tags(id),
        );
        let mut node = node?;
        if let Ok(tags) = &tags {
            if let Some((_, name)) = tags.iter().find(|(k, _)| k == "Name") {
                if !node.is_managed_instance() {
                    node.name = name.clone();
                }
            }
        }
        Ok(ManagedNodeDetail {
            node,
            associations,
            patch,
            commands,
            tags,
        })
    }

    /// The information of node `id` alone, as the API names it.
    pub async fn managed_node(&self, id: &str) -> Result<ManagedNode> {
        let filter = InstanceInformationStringFilter::builder()
            .key("InstanceIds")
            .values(id)
            .build()?;
        self.describe_nodes(Some(filter))
            .await?
            .into_iter()
            .find(|n| n.id == id)
            .ok_or_else(|| anyhow!("Managed node not found or not accessible: {id}"))
    }

    /// What node `id` is and runs as, as ARNs: an EC2 node's instance and
    /// instance profile, then the IAM role the node reports.
    pub async fn references(&self, id: &str) -> Result<Vec<String>> {
        let node = self.managed_node(id).await?;
        let mut arns = Vec::new();
        if !node.is_managed_instance() {
            arns.push(node.arn.clone());
            let call = self
                .config
                .ec2_client()
                .describe_instances()
                .instance_ids(id)
                .send();
            let out = bounded("EC2 DescribeInstances", call).await?;
            arns.extend(
                out.reservations()
                    .iter()
                    .flat_map(|r| r.instances())
                    .filter_map(|i| i.iam_instance_profile()?.arn())
                    .map(str::to_string),
            );
        }
        match node.iam_role.as_str() {
            "" => {}
            arn if arn.starts_with("arn:") => arns.push(arn.to_string()),
            name => arns.push(crate::arn::format(
                &self.config,
                "iam",
                "",
                &format!("role/{name}"),
            )),
        }
        Ok(arns)
    }

    /// DescribeInstanceInformation page after page, with `filter` if given.
    async fn describe_nodes(
        &self,
        filter: Option<InstanceInformationStringFilter>,
    ) -> Result<Vec<ManagedNode>> {
        let mut pages = self
            .config
            .ssm_client()
            .describe_instance_information()
            .set_filters(filter.map(|f| vec![f]))
            .into_paginator()
            .page_size(PAGE_SIZE)
            .send();
        let mut nodes = Vec::new();
        while let Some(page) = tokio::time::timeout(TIMEOUT, pages.next())
            .await
            .map_err(|_| {
                anyhow!(
                    "SSM DescribeInstanceInformation timed out after {}s",
                    TIMEOUT.as_secs()
                )
            })?
        {
            let page = page.map_err(|error| {
                anyhow!(
                    "SSM DescribeInstanceInformation: {}",
                    aws_sdk_ssm::error::DisplayErrorContext(error)
                )
            })?;
            nodes.extend(
                page.instance_information_list()
                    .iter()
                    .map(|n| ManagedNode::from_sdk(n, &self.config)),
            );
        }
        Ok(nodes)
    }

    /// The `Name` tag of every EC2 instance of the Region: one paged read.
    async fn instance_names(&self) -> Result<Vec<(String, String)>> {
        use aws_sdk_ec2::types::Filter;
        let tags = self
            .config
            .ec2_client()
            .describe_tags()
            .filters(
                Filter::builder()
                    .name("resource-type")
                    .values("instance")
                    .build(),
            )
            .filters(Filter::builder().name("key").values("Name").build())
            .into_paginator()
            .items()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let tags = bounded("EC2 DescribeTags", tags).await?;
        Ok(tags
            .iter()
            .map(|t| {
                (
                    t.resource_id().unwrap_or_default().to_string(),
                    t.value().unwrap_or_default().to_string(),
                )
            })
            .collect())
    }

    /// Every association of node `id`.
    async fn associations(&self, id: &str) -> Result<Vec<NodeAssociation>, String> {
        let pages = self
            .config
            .ssm_client()
            .describe_instance_associations_status()
            .instance_id(id)
            .into_paginator()
            .items()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let found = section("SSM DescribeInstanceAssociationsStatus", pages).await?;
        Ok(found.iter().map(NodeAssociation::from_sdk).collect())
    }

    /// The patch state of node `id`, if it has one.
    async fn patch_state(&self, id: &str) -> Result<Option<PatchState>, String> {
        let out = section(
            "SSM DescribeInstancePatchStates",
            self.config
                .ssm_client()
                .describe_instance_patch_states()
                .instance_ids(id)
                .send(),
        )
        .await?;
        Ok(out
            .instance_patch_states()
            .iter()
            .find(|p| p.instance_id() == id)
            .map(PatchState::from_sdk))
    }

    /// The latest [`COMMANDS`] invocations on node `id`, newest first.
    async fn commands(&self, id: &str) -> Result<Capped<NodeCommand>, String> {
        let out = section(
            "SSM ListCommandInvocations",
            self.config
                .ssm_client()
                .list_command_invocations()
                .instance_id(id)
                .max_results(COMMANDS)
                .send(),
        )
        .await?;
        let mut commands: Vec<NodeCommand> = out
            .command_invocations()
            .iter()
            .map(NodeCommand::from_sdk)
            .collect();
        // The times sort as text: `2024-01-02 03:04:05 (UTC)`.
        commands.sort_by(|a, b| b.requested.cmp(&a.requested));
        Ok(Capped {
            rows: commands,
            complete: out.next_token().is_none_or(str::is_empty),
        })
    }

    /// The tags of node `id`: ListTagsForResource for a managed instance,
    /// the EC2 instance's own tags for an EC2 node.
    async fn node_tags(&self, id: &str) -> Result<Vec<(String, String)>, String> {
        if id.starts_with("mi-") {
            let out = section(
                "SSM ListTagsForResource",
                self.config
                    .ssm_client()
                    .list_tags_for_resource()
                    .resource_type(ResourceTypeForTagging::ManagedInstance)
                    .resource_id(id)
                    .send(),
            )
            .await?;
            return Ok(crate::tags::sorted(
                out.tag_list().iter().map(|t| (t.key(), t.value())),
            ));
        }
        use aws_sdk_ec2::types::Filter;
        let tags = self
            .config
            .ec2_client()
            .describe_tags()
            .filters(Filter::builder().name("resource-id").values(id).build())
            .into_paginator()
            .items()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let tags = section("EC2 DescribeTags", tags).await?;
        Ok(crate::tags::sorted(
            tags.iter().map(|t| (t.key(), t.value())),
        ))
    }
}

#[cfg(test)]
mod tests;
