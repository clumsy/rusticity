//! Read-only CodeDeploy applications, as the console Applications list and
//! application page show them: ListApplications, every page, then
//! BatchGetApplications in batches of 100; then one application with its
//! deployment groups (ListDeploymentGroups, then BatchGetDeploymentGroups),
//! its latest deployments (ListDeployments, then BatchGetDeployments) and
//! its tags (ListTagsForResource), each failing on its own. Nothing is ever
//! deployed, stopped, rolled back or deleted.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::{every_page, Capped};
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};
use aws_sdk_codedeploy::types::{
    ApplicationInfo, DeploymentGroupInfo, DeploymentInfo, RevisionInfo, RevisionLocation, SortOrder,
};

/// The pages read before a list stops.
const PAGES: usize = 500;
/// The most applications or deployment groups a batch read takes.
const BATCH: usize = 100;
/// The most deployments BatchGetDeployments takes, and the latest ones a
/// page lists. shortcut: only the first page of deployments (newest first),
/// upgrade by paging to a larger count.
const DEPLOYMENTS: usize = 25;

/// One application, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Application {
    pub name: String,
    pub id: String,
    pub arn: String,
    /// `ECS`, `Lambda` or `Server`.
    pub compute_platform: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub linked_to_github: bool,
    pub github_account: String,
}

/// One deployment group of an application.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeploymentGroup {
    pub name: String,
    pub id: String,
    pub deployment_config: String,
    pub service_role: String,
    pub compute_platform: String,
    /// `Succeeded`, `Failed`, ... of the last attempted deployment.
    pub last_status: String,
    pub last_deployment_id: String,
    pub last_attempted: String,
    pub last_succeeded: String,
    /// Auto Scaling group names.
    pub auto_scaling_groups: Vec<String>,
    /// Target group names and classic load balancer names.
    pub load_balancers: Vec<String>,
    /// Target group names alone.
    pub target_groups: Vec<String>,
    /// `cluster/service`.
    pub ecs_services: Vec<String>,
    /// Trigger target ARNs (SNS topics).
    pub trigger_targets: Vec<String>,
}

/// One deployment of an application.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Deployment {
    pub id: String,
    /// `CREATED`, `QUEUED`, `IN_PROGRESS`, `BAKING`, `SUCCEEDED`, `FAILED`,
    /// `STOPPED` or `READY`.
    pub status: String,
    pub group: String,
    pub config: String,
    pub created: String,
    pub completed: String,
}

/// One revision registered for an application. Its content is never read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Revision {
    /// `S3`, `GitHub`, `String` or `AppSpecContent`.
    pub kind: String,
    /// `s3://bucket/key`, `repository@commit`, empty for inline content.
    pub location: String,
    pub description: String,
    /// Deployment groups it was deployed to.
    pub groups: Vec<String>,
    pub registered: String,
    pub first_used: String,
    pub last_used: String,
}

/// The page of one application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplicationDetail {
    pub application: Application,
    /// The error alone when the read failed.
    pub groups: std::result::Result<Vec<DeploymentGroup>, String>,
    /// Last used first; the error alone when the read failed.
    pub revisions: std::result::Result<Capped<Revision>, String>,
    /// Newest first; the error alone when the read failed.
    pub deployments: std::result::Result<Capped<Deployment>, String>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

fn application(a: &ApplicationInfo, arn: String) -> Application {
    Application {
        name: text(a.application_name()),
        arn,
        id: text(a.application_id()),
        compute_platform: text(a.compute_platform().map(|p| p.as_str())),
        created: utc(a.create_time()),
        linked_to_github: a.linked_to_git_hub(),
        github_account: text(a.git_hub_account_name()),
    }
}

fn group(g: &DeploymentGroupInfo) -> DeploymentGroup {
    let last = g.last_attempted_deployment();
    let load_balancers = g.load_balancer_info();
    let mut balancers: Vec<String> = Vec::new();
    let mut target_groups: Vec<String> = Vec::new();
    if let Some(info) = load_balancers {
        balancers.extend(info.elb_info_list().iter().map(|e| text(e.name())));
        target_groups.extend(info.target_group_info_list().iter().map(|t| text(t.name())));
        for pair in info.target_group_pair_info_list() {
            target_groups.extend(pair.target_groups().iter().map(|t| text(t.name())));
        }
        balancers.extend(target_groups.iter().cloned());
    }
    DeploymentGroup {
        name: text(g.deployment_group_name()),
        id: text(g.deployment_group_id()),
        deployment_config: text(g.deployment_config_name()),
        service_role: text(g.service_role_arn()),
        compute_platform: text(g.compute_platform().map(|p| p.as_str())),
        last_status: text(last.and_then(|l| l.status()).map(|s| s.as_str())),
        last_deployment_id: text(last.and_then(|l| l.deployment_id())),
        last_attempted: utc(last.and_then(|l| l.create_time())),
        last_succeeded: utc(g.last_successful_deployment().and_then(|l| l.end_time())),
        auto_scaling_groups: g
            .auto_scaling_groups()
            .iter()
            .map(|a| text(a.name()))
            .collect(),
        load_balancers: balancers,
        target_groups,
        ecs_services: g
            .ecs_services()
            .iter()
            .map(|s| format!("{}/{}", text(s.cluster_name()), text(s.service_name())))
            .collect(),
        trigger_targets: g
            .trigger_configurations()
            .iter()
            .map(|t| text(t.trigger_target_arn()))
            .collect(),
    }
}

fn deployment(d: &DeploymentInfo) -> Deployment {
    Deployment {
        id: text(d.deployment_id()),
        status: text(d.status().map(|s| s.as_str())),
        group: text(d.deployment_group_name()),
        config: text(d.deployment_config_name()),
        created: utc(d.create_time()),
        completed: utc(d.complete_time()),
    }
}

fn revision_location(l: Option<&RevisionLocation>) -> (String, String) {
    let Some(l) = l else {
        return Default::default();
    };
    let kind = text(l.revision_type().map(|t| t.as_str()));
    let location = if let Some(s3) = l.s3_location() {
        let version = s3
            .version()
            .map(|v| format!("?versionId={v}"))
            .unwrap_or_default();
        format!("s3://{}/{}{version}", text(s3.bucket()), text(s3.key()))
    } else if let Some(git) = l.git_hub_location() {
        format!("{}@{}", text(git.repository()), text(git.commit_id()))
    } else {
        String::new()
    };
    (kind, location)
}

fn revision(r: &RevisionInfo) -> Revision {
    let (kind, location) = revision_location(r.revision_location());
    let info = r.generic_revision_info();
    Revision {
        kind,
        location,
        description: text(info.and_then(|i| i.description())),
        groups: info
            .map(|i| i.deployment_groups().to_vec())
            .unwrap_or_default(),
        registered: utc(info.and_then(|i| i.register_time())),
        first_used: utc(info.and_then(|i| i.first_used_time())),
        last_used: utc(info.and_then(|i| i.last_used_time())),
    }
}

pub struct CodeDeployClient {
    config: AwsConfig,
}

impl CodeDeployClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every application, by name.
    pub async fn list_applications(&self) -> Result<Vec<Application>> {
        let client = self.config.codedeploy_client();
        let what = "CodeDeploy ListApplications";
        let names: Vec<String> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client.list_applications().set_next_token(token).send();
            async move {
                let page = bounded(what, call).await?;
                Ok((
                    page.applications().to_vec(),
                    page.next_token().map(str::to_string),
                ))
            }
        })
        .await?;
        let mut applications = Vec::with_capacity(names.len());
        for batch in names.chunks(BATCH) {
            let call = client
                .batch_get_applications()
                .set_application_names(Some(batch.to_vec()))
                .send();
            let out = bounded("CodeDeploy BatchGetApplications", call).await?;
            applications.extend(
                out.applications_info()
                    .iter()
                    .map(|a| application(a, self.arn(a.application_name().unwrap_or_default()))),
            );
        }
        applications.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(applications)
    }

    /// The application `name`, read fresh.
    pub async fn application(&self, name: &str) -> Result<Application> {
        let call = self
            .config
            .codedeploy_client()
            .get_application()
            .application_name(name)
            .send();
        let out = bounded("CodeDeploy GetApplication", call).await?;
        out.application()
            .filter(|a| !a.application_name().unwrap_or_default().is_empty())
            .map(|a| application(a, self.arn(name)))
            .ok_or_else(|| anyhow!("CodeDeploy application not found or not accessible: {name}"))
    }

    /// The deployment groups of the application `name`, by name.
    pub async fn groups(&self, name: &str) -> std::result::Result<Vec<DeploymentGroup>, String> {
        let client = self.config.codedeploy_client();
        let what = "CodeDeploy ListDeploymentGroups";
        let names: Vec<String> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_deployment_groups()
                .application_name(name)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                Ok((
                    page.deployment_groups().to_vec(),
                    page.next_token().map(str::to_string),
                ))
            }
        })
        .await?;
        let mut groups = Vec::with_capacity(names.len());
        for batch in names.chunks(BATCH) {
            let call = client
                .batch_get_deployment_groups()
                .application_name(name)
                .set_deployment_group_names(Some(batch.to_vec()))
                .send();
            let out = section("CodeDeploy BatchGetDeploymentGroups", call).await?;
            groups.extend(out.deployment_groups_info().iter().map(group));
        }
        groups.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(groups)
    }

    async fn deployments(&self, name: &str) -> std::result::Result<Capped<Deployment>, String> {
        let client = self.config.codedeploy_client();
        let call = client.list_deployments().application_name(name).send();
        let listed = section("CodeDeploy ListDeployments", call).await?;
        let complete = listed.deployments().len() <= DEPLOYMENTS
            && listed.next_token().is_none_or(str::is_empty);
        let ids: Vec<String> = listed
            .deployments()
            .iter()
            .take(DEPLOYMENTS)
            .cloned()
            .collect();
        if ids.is_empty() {
            return Ok(Capped::default());
        }
        let call = client
            .batch_get_deployments()
            .set_deployment_ids(Some(ids))
            .send();
        let out = section("CodeDeploy BatchGetDeployments", call).await?;
        let mut rows: Vec<Deployment> = out.deployments_info().iter().map(deployment).collect();
        // The ISO-like created text sorts as time, newest first.
        rows.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.id.cmp(&a.id)));
        Ok(Capped { rows, complete })
    }

    /// The latest registered revisions of the application `name`, last used
    /// first: where each is, never what it holds.
    async fn revisions(&self, name: &str) -> std::result::Result<Capped<Revision>, String> {
        let client = self.config.codedeploy_client();
        let call = client
            .list_application_revisions()
            .application_name(name)
            .sort_by(aws_sdk_codedeploy::types::ApplicationRevisionSortBy::LastUsedTime)
            .sort_order(SortOrder::Descending)
            .send();
        let out = section("CodeDeploy ListApplicationRevisions", call).await?;
        let complete =
            out.revisions().len() <= DEPLOYMENTS && out.next_token().is_none_or(str::is_empty);
        let found: Vec<RevisionLocation> =
            out.revisions().iter().take(DEPLOYMENTS).cloned().collect();
        if found.is_empty() {
            return Ok(Capped::default());
        }
        let call = client
            .batch_get_application_revisions()
            .application_name(name)
            .set_revisions(Some(found))
            .send();
        let out = section("CodeDeploy BatchGetApplicationRevisions", call).await?;
        let mut rows: Vec<Revision> = out.revisions().iter().map(revision).collect();
        rows.sort_by(|a, b| {
            b.last_used
                .cmp(&a.last_used)
                .then_with(|| a.location.cmp(&b.location))
        });
        Ok(Capped { rows, complete })
    }

    async fn tags(&self, arn: &str) -> std::result::Result<Vec<(String, String)>, String> {
        let client = self.config.codedeploy_client();
        let what = "CodeDeploy ListTagsForResource";
        let tags: Vec<(String, String)> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_tags_for_resource()
                .resource_arn(arn)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let tags = page
                    .tags()
                    .iter()
                    .map(|t| (text(t.key()), text(t.value())))
                    .collect();
                Ok((tags, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        Ok(crate::tags::sorted(tags.iter().map(|(k, v)| (k, v))))
    }

    /// The ARN of the application `name` in the session's account and Region.
    fn arn(&self, name: &str) -> String {
        format!(
            "arn:{}:codedeploy:{}:{}:application:{name}",
            crate::arn::partition_for_region(&self.config.region),
            self.config.region,
            self.config.account_id
        )
    }

    /// The page of the application `name`: the application, its deployment
    /// groups, its latest deployments and its tags at once.
    pub async fn application_details(&self, name: &str) -> Result<ApplicationDetail> {
        let arn = self.arn(name);
        let (application, groups, revisions, deployments, tags) = tokio::join!(
            self.application(name),
            self.groups(name),
            self.revisions(name),
            self.deployments(name),
            self.tags(&arn)
        );
        Ok(ApplicationDetail {
            application: application?,
            groups,
            revisions,
            deployments,
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
