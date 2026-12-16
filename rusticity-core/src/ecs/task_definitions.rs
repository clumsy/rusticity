//! ECS task definitions as the console Task definitions list and family
//! page show them. Read-only: ListTaskDefinitions (status ACTIVE, every
//! page) names every revision in the Region, grouped here by family; a
//! family page is DescribeTaskDefinition of its latest revision with its
//! tags. Environment variables are kept by name only and a secret by the
//! ARN it reads from: no value is ever kept. Nothing is registered,
//! deregistered or run.
use super::{rfc3339, EcsClient};
use crate::call::bounded;
use crate::pagination::every_page;
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_ecs::types::{ContainerDefinition, TaskDefinitionStatus};

/// The pages read before a list stops; ECS returns 100 ARNs a page.
const PAGES: usize = 500;
const PAGE_SIZE: i32 = 100;

/// One revision of a family.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Revision {
    pub revision: i32,
    pub arn: String,
}

/// One family of task definitions, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskDefinitionFamily {
    pub family: String,
    /// The highest revision.
    pub latest_revision: i32,
    /// The ARN of the highest revision.
    pub latest_arn: String,
    /// Every active revision, newest first.
    pub revisions: Vec<Revision>,
}

/// One container of a task definition.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Container {
    pub name: String,
    pub image: String,
    /// CPU units; 0 when not set.
    pub cpu: i32,
    /// The hard limit in MiB, and the soft limit.
    pub memory: Option<i32>,
    pub memory_reservation: Option<i32>,
    /// `80:8080/tcp`: container port, host port when set, protocol.
    pub ports: Vec<String>,
    pub essential: Option<bool>,
    pub log_driver: String,
    /// The `awslogs-group` option; empty for another driver.
    pub log_group: String,
    /// The NAMES of its environment variables, never their values.
    pub environment: Vec<String>,
    /// The ARN or parameter name each secret reads from.
    pub secrets: Vec<String>,
}

impl Container {
    fn from_sdk(c: &ContainerDefinition) -> Self {
        let log = c.log_configuration();
        Self {
            name: text(c.name()),
            image: text(c.image()),
            cpu: c.cpu(),
            memory: c.memory(),
            memory_reservation: c.memory_reservation(),
            ports: c
                .port_mappings()
                .iter()
                .map(|p| {
                    let container = match (p.container_port(), p.container_port_range()) {
                        (Some(port), _) => port.to_string(),
                        (None, Some(range)) => range.to_string(),
                        (None, None) => String::new(),
                    };
                    let host = p
                        .host_port()
                        .filter(|h| *h != 0)
                        .map(|h| format!(":{h}"))
                        .unwrap_or_default();
                    let protocol = p
                        .protocol()
                        .map(|t| format!("/{}", t.as_str()))
                        .unwrap_or_default();
                    format!("{container}{host}{protocol}")
                })
                .collect(),
            essential: c.essential(),
            log_driver: log
                .map(|l| l.log_driver().as_str().to_string())
                .unwrap_or_default(),
            log_group: text(
                log.and_then(|l| l.options())
                    .and_then(|o| o.get("awslogs-group"))
                    .map(String::as_str),
            ),
            environment: c
                .environment()
                .iter()
                .filter_map(|e| e.name().map(str::to_string))
                .collect(),
            secrets: c
                .secrets()
                .iter()
                .map(|s| s.value_from().to_string())
                .collect(),
        }
    }
}

/// The page of one family: its latest revision described.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskDefinitionDetail {
    pub family: TaskDefinitionFamily,
    pub arn: String,
    /// `ACTIVE`, `INACTIVE` or `DELETE_IN_PROGRESS`.
    pub status: String,
    /// `EC2`, `FARGATE`, `EXTERNAL`, `MANAGED_INSTANCES`: what it is
    /// compatible with, and what it requires.
    pub compatibilities: Vec<String>,
    pub launch_types: Vec<String>,
    pub network_mode: String,
    /// CPU units as the API gives them (`512`) and memory MiB (`1024`).
    pub cpu: String,
    pub memory: String,
    /// `LINUX`, `WINDOWS_SERVER_2019_CORE`; empty when not set.
    pub operating_system: String,
    /// `X86_64` or `ARM64`; empty when not set.
    pub architecture: String,
    pub task_role: String,
    pub execution_role: String,
    /// RFC 3339, in UTC.
    pub created: String,
    pub containers: Vec<Container>,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

/// `family:revision` of a task definition ARN, split.
pub fn parse_arn(arn: &str) -> Option<(&str, i32)> {
    let (_, name) = arn.split_once(":task-definition/")?;
    let (family, revision) = name.rsplit_once(':')?;
    Some((family, revision.parse().ok()?))
}

/// The ARNs of one list read as families by name, each with its revisions
/// newest first. An ARN that does not parse is left out.
pub fn group(arns: &[String]) -> Vec<TaskDefinitionFamily> {
    let mut families: Vec<TaskDefinitionFamily> = Vec::new();
    for arn in arns {
        let Some((family, revision)) = parse_arn(arn) else {
            continue;
        };
        let revision = Revision {
            revision,
            arn: arn.clone(),
        };
        match families.iter_mut().find(|f| f.family == family) {
            Some(known) => known.revisions.push(revision),
            None => families.push(TaskDefinitionFamily {
                family: family.to_string(),
                revisions: vec![revision],
                ..Default::default()
            }),
        }
    }
    for f in &mut families {
        f.revisions.sort_by_key(|r| std::cmp::Reverse(r.revision));
        if let Some(latest) = f.revisions.first() {
            f.latest_revision = latest.revision;
            f.latest_arn = latest.arn.clone();
        }
    }
    families.sort_by(|a, b| a.family.cmp(&b.family));
    families
}

impl EcsClient {
    /// Every active task definition in the Region, grouped by family. One
    /// region-wide read: the list names the ARNs and nothing is described
    /// per row.
    // shortcut: a Region with more than 50,000 active revisions fails with
    // the page limit; raise PAGES then.
    pub async fn list_task_definitions(&self) -> Result<Vec<TaskDefinitionFamily>> {
        let client = self.config.ecs_client();
        let what = "ECS ListTaskDefinitions";
        let arns: Vec<String> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client
                .list_task_definitions()
                .status(TaskDefinitionStatus::Active)
                .max_results(PAGE_SIZE)
                .set_next_token(token)
                .send();
            async move {
                let page = bounded(what, call).await?;
                let next = page.next_token().map(str::to_string);
                Ok((page.task_definition_arns().to_vec(), next))
            }
        })
        .await?;
        Ok(group(&arns))
    }

    /// What the task definition `id` (a family, `family:revision` or an
    /// ARN) runs with, by ARN: its task and execution roles, the ECR
    /// repositories of its images, its log groups and the secrets and
    /// parameters its containers read. No value is read.
    pub async fn task_definition_references(&self, id: &str) -> Result<Vec<String>> {
        let family = TaskDefinitionFamily {
            latest_arn: id.to_string(),
            ..Default::default()
        };
        let d = self.task_definition_details(&family).await?;
        let config = &self.config;
        let mut arns = vec![d.task_role.clone(), d.execution_role.clone()];
        for c in &d.containers {
            arns.extend(crate::arn::ecr_repository(config, &c.image));
            if !c.log_group.is_empty() {
                arns.push(crate::arn::regional(
                    config,
                    "logs",
                    &format!("log-group:{}", c.log_group),
                ));
            }
            for from in &c.secrets {
                arns.push(if from.starts_with("arn:") {
                    from.clone()
                } else {
                    let name = from.trim_start_matches('/');
                    crate::arn::regional(config, "ssm", &format!("parameter/{name}"))
                });
            }
        }
        arns.retain(|a| a.starts_with("arn:"));
        let mut seen = std::collections::HashSet::new();
        arns.retain(|a| seen.insert(a.clone()));
        Ok(arns)
    }

    /// The page of `family`: its latest revision with its tags.
    pub async fn task_definition_details(
        &self,
        family: &TaskDefinitionFamily,
    ) -> Result<TaskDefinitionDetail> {
        let client = self.config.ecs_client();
        let out = bounded(
            "ECS DescribeTaskDefinition",
            client
                .describe_task_definition()
                .task_definition(&family.latest_arn)
                .include(aws_sdk_ecs::types::TaskDefinitionField::Tags)
                .send(),
        )
        .await?;
        let Some(d) = out.task_definition() else {
            return Err(anyhow!(
                "ECS task definition {}: not returned",
                family.latest_arn
            ));
        };
        let runtime = d.runtime_platform();
        Ok(TaskDefinitionDetail {
            family: family.clone(),
            arn: text(d.task_definition_arn()),
            status: d
                .status()
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            compatibilities: d
                .compatibilities()
                .iter()
                .map(|c| c.as_str().to_string())
                .collect(),
            launch_types: d
                .requires_compatibilities()
                .iter()
                .map(|c| c.as_str().to_string())
                .collect(),
            network_mode: d
                .network_mode()
                .map(|m| m.as_str().to_string())
                .unwrap_or_default(),
            cpu: text(d.cpu()),
            memory: text(d.memory()),
            operating_system: runtime
                .and_then(|r| r.operating_system_family())
                .map(|o| o.as_str().to_string())
                .unwrap_or_default(),
            architecture: runtime
                .and_then(|r| r.cpu_architecture())
                .map(|a| a.as_str().to_string())
                .unwrap_or_default(),
            task_role: text(d.task_role_arn()),
            execution_role: text(d.execution_role_arn()),
            created: rfc3339(d.registered_at()),
            containers: d
                .container_definitions()
                .iter()
                .map(Container::from_sdk)
                .collect(),
            tags: crate::tags::sorted(out.tags().iter().map(|t| (t.key(), t.value()))),
        })
    }
}

#[cfg(test)]
mod tests;
