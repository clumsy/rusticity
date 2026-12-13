//! Read-only CodeBuild build projects, as the console Build projects list
//! and project page show them: ListProjects, every page, and
//! BatchGetProjects, 100 a call, for the list; then the one project read
//! again, with its latest builds (one ListBuildsForProject page, then
//! BatchGetBuilds), which fail on their own. No build is ever started, and
//! no environment variable, buildspec or log is read out.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_codebuild::types::{Build, Project as SdkProject, SortOrderType};

/// The most projects one BatchGetProjects call takes.
const BATCH: usize = 100;
/// The builds a project page shows: the latest, as the console does.
pub const BUILDS: usize = 25;

/// One build project. Enum values keep the API names (`GITHUB`,
/// `LINUX_CONTAINER`); empty strings and `None` are fields the API did not
/// return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Project {
    pub name: String,
    pub arn: String,
    pub description: String,
    /// `GITHUB`, `CODECOMMIT`, `S3`, `CODEPIPELINE`, `NO_SOURCE`, ...
    pub source_type: String,
    /// The repository URL or bucket path.
    pub location: String,
    pub source_version: String,
    pub image: String,
    /// `BUILD_GENERAL1_SMALL`, ...
    pub compute_type: String,
    /// `LINUX_CONTAINER`, `ARM_CONTAINER`, ...
    pub environment_type: String,
    pub service_role: String,
    pub timeout_minutes: Option<i32>,
    pub queued_timeout_minutes: Option<i32>,
    /// `NO_ARTIFACTS`, `S3`, `CODEPIPELINE`.
    pub artifacts_type: String,
    pub encryption_key: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub modified: String,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
}

/// One build of a project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectBuild {
    pub id: String,
    pub number: Option<i64>,
    /// `SUCCEEDED`, `FAILED`, `IN_PROGRESS`, `STOPPED`, ...
    pub status: String,
    /// The commit it built, else the version it asked for.
    pub source_version: String,
    /// Who or what started it: a user, `codepipeline/web`, `GitHub-Hookshot`.
    pub initiator: String,
    pub started: String,
    /// Seconds from start to end; `None` while it runs.
    pub duration: Option<i64>,
}

/// The page of one project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDetail {
    pub project: Project,
    /// The latest, newest first; the error alone when the read failed.
    pub builds: std::result::Result<Vec<ProjectBuild>, String>,
}

fn text(value: Option<&str>) -> String {
    value.unwrap_or_default().to_string()
}

impl Project {
    fn from_sdk(p: &SdkProject) -> Self {
        let source = p.source();
        let environment = p.environment();
        Self {
            name: text(p.name()),
            arn: text(p.arn()),
            description: text(p.description()),
            source_type: text(source.map(|s| s.r#type().as_str())),
            location: text(source.and_then(|s| s.location())),
            source_version: text(p.source_version()),
            image: text(environment.map(|e| e.image())),
            compute_type: text(environment.map(|e| e.compute_type().as_str())),
            environment_type: text(environment.map(|e| e.r#type().as_str())),
            service_role: text(p.service_role()),
            timeout_minutes: p.timeout_in_minutes(),
            queued_timeout_minutes: p.queued_timeout_in_minutes(),
            artifacts_type: text(p.artifacts().map(|a| a.r#type().as_str())),
            encryption_key: text(p.encryption_key()),
            created: crate::ec2::utc(p.created()),
            modified: crate::ec2::utc(p.last_modified()),
            tags: crate::tags::sorted(p.tags().iter().map(|t| (t.key(), t.value()))),
        }
    }
}

impl ProjectBuild {
    fn from_sdk(b: &Build) -> Self {
        let duration = match (b.start_time(), b.end_time()) {
            (Some(start), Some(end)) => Some(end.secs() - start.secs()),
            _ => None,
        };
        Self {
            id: text(b.id()),
            number: b.build_number(),
            status: text(b.build_status().map(|s| s.as_str())),
            source_version: text(b.resolved_source_version().or(b.source_version())),
            initiator: text(b.initiator()),
            started: crate::ec2::utc(b.start_time()),
            duration,
        }
    }
}

pub struct CodeBuildClient {
    config: AwsConfig,
}

impl CodeBuildClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    async fn projects(&self, names: &[String]) -> Result<Vec<Project>> {
        let call = self
            .config
            .codebuild_client()
            .batch_get_projects()
            .set_names(Some(names.to_vec()))
            .send();
        let out = bounded("CodeBuild BatchGetProjects", call).await?;
        Ok(out.projects().iter().map(Project::from_sdk).collect())
    }

    /// Every build project of the Region, by name.
    pub async fn list_projects(&self) -> Result<Vec<Project>> {
        let pages = self
            .config
            .codebuild_client()
            .list_projects()
            .into_paginator()
            .send()
            .collect::<std::result::Result<Vec<_>, _>>();
        let pages = bounded("CodeBuild ListProjects", pages).await?;
        let names: Vec<String> = pages
            .iter()
            .flat_map(|page| page.projects())
            .cloned()
            .collect();
        let mut projects = Vec::new();
        for batch in names.chunks(BATCH) {
            projects.extend(self.projects(batch).await?);
        }
        projects.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(projects)
    }

    async fn builds(&self, name: &str) -> std::result::Result<Vec<ProjectBuild>, String> {
        let call = self
            .config
            .codebuild_client()
            .list_builds_for_project()
            .project_name(name)
            .sort_order(SortOrderType::Descending)
            .send();
        let out = section("CodeBuild ListBuildsForProject", call).await?;
        let ids: Vec<String> = out.ids().iter().take(BUILDS).cloned().collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let call = self
            .config
            .codebuild_client()
            .batch_get_builds()
            .set_ids(Some(ids.clone()))
            .send();
        let out = section("CodeBuild BatchGetBuilds", call).await?;
        // Newest first, as ListBuildsForProject ordered them.
        Ok(ids
            .iter()
            .filter_map(|id| out.builds().iter().find(|b| b.id() == Some(id.as_str())))
            .map(ProjectBuild::from_sdk)
            .collect())
    }

    /// The page of the project `name`: the project, read again, and its
    /// latest builds at once.
    pub async fn project_details(&self, name: &str) -> Result<ProjectDetail> {
        let names = [name.to_string()];
        let (projects, builds) = tokio::join!(self.projects(&names), self.builds(name));
        let project = projects?
            .into_iter()
            .find(|p| p.name == name)
            .ok_or_else(|| anyhow!("CodeBuild project not found or not accessible: {name}"))?;
        Ok(ProjectDetail { project, builds })
    }
}

#[cfg(test)]
mod tests;
