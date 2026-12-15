//! Read-only CodeCommit repositories, as the console Repositories list and
//! repository page show them: ListRepositories, every page, then
//! BatchGetRepositories in batches of 25 for the columns; then one
//! repository with GetRepository, its branches (ListBranches, then
//! GetBranch for the commit ID), its open pull requests (ListPullRequests,
//! then GetPullRequest) and its tags (ListTagsForResource), each failing on
//! its own. File contents, commits and diffs are never read, and nothing is
//! ever created, merged or deleted.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};
use aws_sdk_codecommit::types::{PullRequestStatusEnum, RepositoryMetadata};
use futures::StreamExt;

/// The pages read before a list stops.
const PAGES: usize = 500;
/// The most repositories BatchGetRepositories takes.
const BATCH: usize = 25;
/// The most branches whose commit ID is read, and the most open pull
/// requests listed. shortcut: more branches show without a commit ID and
/// the newest page of pull requests only; upgrade by paging them.
const DETAILS: usize = 50;
const PULL_REQUESTS: i32 = 25;
/// Reads in flight at once.
const CONCURRENCY: usize = 8;

/// One repository, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Repository {
    pub name: String,
    pub id: String,
    pub arn: String,
    pub description: String,
    pub default_branch: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub last_modified: String,
    pub created: String,
    pub clone_url_http: String,
    pub clone_url_ssh: String,
    pub kms_key_id: String,
}

/// One branch of a repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    /// Empty past the first [`DETAILS`] branches.
    pub commit_id: String,
    pub default: bool,
}

/// One open pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PullRequest {
    pub id: String,
    pub title: String,
    /// `OPEN` or `CLOSED`.
    pub status: String,
    pub author_arn: String,
    pub created: String,
    pub last_activity: String,
    pub source: String,
    pub destination: String,
}

/// One trigger of a repository: where it sends which events.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trigger {
    pub name: String,
    /// The SNS topic or Lambda function ARN.
    pub destination: String,
    pub custom_data: String,
    /// Empty means every branch.
    pub branches: Vec<String>,
    /// `all`, `updateReference`, `createReference` or `deleteReference`.
    pub events: Vec<String>,
}

/// The page of one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryDetail {
    pub repository: Repository,
    /// The error alone when the read failed.
    pub branches: std::result::Result<Vec<Branch>, String>,
    pub pull_requests: std::result::Result<Vec<PullRequest>, String>,
    /// The error alone when the read failed.
    pub triggers: std::result::Result<Vec<Trigger>, String>,
    /// Names of the approval rule templates associated with it; the error
    /// alone when the read failed.
    pub approval_templates: std::result::Result<Vec<String>, String>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

fn repository(r: &RepositoryMetadata) -> Repository {
    Repository {
        name: text(r.repository_name()),
        id: text(r.repository_id()),
        arn: text(r.arn()),
        description: text(r.repository_description()),
        default_branch: text(r.default_branch()),
        last_modified: utc(r.last_modified_date()),
        created: utc(r.creation_date()),
        clone_url_http: text(r.clone_url_http()),
        clone_url_ssh: text(r.clone_url_ssh()),
        kms_key_id: text(r.kms_key_id()),
    }
}

pub struct CodeCommitClient {
    config: AwsConfig,
}

impl CodeCommitClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every repository, by name.
    pub async fn list_repositories(&self) -> Result<Vec<Repository>> {
        let client = self.config.codecommit_client();
        let what = "CodeCommit ListRepositories";
        let names: Vec<String> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client.list_repositories().set_next_token(token).send();
            async move {
                let page = bounded(what, call).await?;
                let rows = page
                    .repositories()
                    .iter()
                    .filter_map(|r| r.repository_name().map(str::to_string))
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        let mut repositories = Vec::with_capacity(names.len());
        for batch in names.chunks(BATCH) {
            let call = client
                .batch_get_repositories()
                .set_repository_names(Some(batch.to_vec()))
                .send();
            let out = bounded("CodeCommit BatchGetRepositories", call).await?;
            repositories.extend(out.repositories().iter().map(repository));
        }
        repositories.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(repositories)
    }

    /// The repository `name`, read fresh.
    pub async fn repository(&self, name: &str) -> Result<Repository> {
        let call = self
            .config
            .codecommit_client()
            .get_repository()
            .repository_name(name)
            .send();
        let out = bounded("CodeCommit GetRepository", call).await?;
        out.repository_metadata()
            .filter(|r| !r.repository_name().unwrap_or_default().is_empty())
            .map(repository)
            .ok_or_else(|| anyhow!("CodeCommit repository not found or not accessible: {name}"))
    }

    async fn branches(
        &self,
        name: &str,
        default: &str,
    ) -> std::result::Result<Vec<Branch>, String> {
        let client = self.config.codecommit_client();
        let what = "CodeCommit ListBranches";
        let mut names: Vec<String> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_branches()
                .repository_name(name)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                Ok((
                    page.branches().to_vec(),
                    page.next_token().map(str::to_string),
                ))
            }
        })
        .await?;
        names.sort();
        let commits: Vec<std::result::Result<String, String>> =
            futures::stream::iter(names.iter().take(DETAILS).cloned().collect::<Vec<_>>())
                .map(|branch| {
                    let call = client
                        .get_branch()
                        .repository_name(name)
                        .branch_name(&branch)
                        .send();
                    async move {
                        let out = section("CodeCommit GetBranch", call).await?;
                        Ok(text(out.branch().and_then(|b| b.commit_id())))
                    }
                })
                .buffered(CONCURRENCY)
                .collect()
                .await;
        let mut commits = commits.into_iter();
        names
            .into_iter()
            .map(|branch| {
                let commit_id = commits.next().transpose()?.unwrap_or_default();
                Ok(Branch {
                    default: branch == default,
                    name: branch,
                    commit_id,
                })
            })
            .collect()
    }

    async fn pull_requests(&self, name: &str) -> std::result::Result<Vec<PullRequest>, String> {
        let client = self.config.codecommit_client();
        let call = client
            .list_pull_requests()
            .repository_name(name)
            .pull_request_status(PullRequestStatusEnum::Open)
            .max_results(PULL_REQUESTS)
            .send();
        let ids = section("CodeCommit ListPullRequests", call).await?;
        let rows: Vec<std::result::Result<PullRequest, String>> =
            futures::stream::iter(ids.pull_request_ids().to_vec())
                .map(|id| {
                    let call = client.get_pull_request().pull_request_id(&id).send();
                    async move {
                        let out = section("CodeCommit GetPullRequest", call).await?;
                        let pr = out
                            .pull_request()
                            .ok_or("CodeCommit GetPullRequest: empty")?;
                        let target = pr.pull_request_targets().first();
                        Ok(PullRequest {
                            id: text(pr.pull_request_id()),
                            title: text(pr.title()),
                            status: text(pr.pull_request_status().map(|s| s.as_str())),
                            author_arn: text(pr.author_arn()),
                            created: utc(pr.creation_date()),
                            last_activity: utc(pr.last_activity_date()),
                            source: text(target.and_then(|t| t.source_reference())),
                            destination: text(target.and_then(|t| t.destination_reference())),
                        })
                    }
                })
                .buffered(CONCURRENCY)
                .collect()
                .await;
        let mut rows = rows
            .into_iter()
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows.sort_by(|a, b| b.id.len().cmp(&a.id.len()).then_with(|| b.id.cmp(&a.id)));
        Ok(rows)
    }

    async fn triggers(&self, name: &str) -> std::result::Result<Vec<Trigger>, String> {
        let call = self
            .config
            .codecommit_client()
            .get_repository_triggers()
            .repository_name(name)
            .send();
        let out = section("CodeCommit GetRepositoryTriggers", call).await?;
        Ok(out
            .triggers()
            .iter()
            .map(|t| Trigger {
                name: t.name().to_string(),
                destination: t.destination_arn().to_string(),
                custom_data: text(t.custom_data()),
                branches: t.branches().to_vec(),
                events: t.events().iter().map(|e| e.as_str().to_string()).collect(),
            })
            .collect())
    }

    async fn approval_templates(&self, name: &str) -> std::result::Result<Vec<String>, String> {
        let client = self.config.codecommit_client();
        let what = "CodeCommit ListAssociatedApprovalRuleTemplatesForRepository";
        let mut names: Vec<String> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_associated_approval_rule_templates_for_repository()
                .repository_name(name)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                Ok((
                    page.approval_rule_template_names().to_vec(),
                    page.next_token().map(str::to_string),
                ))
            }
        })
        .await?;
        names.sort();
        Ok(names)
    }

    async fn tags(&self, arn: &str) -> std::result::Result<Vec<(String, String)>, String> {
        let client = self.config.codecommit_client();
        let what = "CodeCommit ListTagsForResource";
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
                    .map(|t| t.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                    .unwrap_or_default();
                Ok((tags, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        Ok(crate::tags::sorted(tags.iter().map(|(k, v)| (k, v))))
    }

    /// What the repository `name` encrypts with and notifies: its KMS key
    /// and the destinations of its triggers, as ARNs.
    pub async fn references(&self, name: &str) -> Result<Vec<String>> {
        let repository = self.repository(name).await?;
        let call = self
            .config
            .codecommit_client()
            .get_repository_triggers()
            .repository_name(name)
            .send();
        let out = bounded("CodeCommit GetRepositoryTriggers", call).await?;
        let mut arns = vec![repository.kms_key_id];
        arns.extend(
            out.triggers()
                .iter()
                .map(|t| t.destination_arn().to_string()),
        );
        // An alias or key ID of the AWS managed key is no ARN.
        arns.retain(|a| a.starts_with("arn:"));
        Ok(arns)
    }

    /// The page of the repository `name`: the repository, its branches,
    /// its open pull requests and its tags at once.
    pub async fn repository_details(&self, name: &str) -> Result<RepositoryDetail> {
        let repository = self.repository(name).await?;
        let (branches, pull_requests, triggers, approval_templates, tags) = tokio::join!(
            self.branches(name, &repository.default_branch),
            self.pull_requests(name),
            self.triggers(name),
            self.approval_templates(name),
            self.tags(&repository.arn)
        );
        Ok(RepositoryDetail {
            repository,
            branches,
            pull_requests,
            triggers,
            approval_templates,
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
