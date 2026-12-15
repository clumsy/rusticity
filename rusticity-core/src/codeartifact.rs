//! Read-only CodeArtifact repositories, as the console Repositories list and
//! repository page show them: ListRepositories, every page; then one
//! repository with DescribeRepository (its upstream repositories and
//! external connections), its packages (ListPackages, every page) and its
//! tags (ListTagsForResource), each extra part failing on its own. No package
//! version, asset or token is read, and nothing is ever published, copied,
//! deleted or disassociated.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};

/// The pages read before a list stops.
const PAGES: usize = 500;
/// The most packages one ListPackages call returns.
const PACKAGES_PER_PAGE: i32 = 1000;

/// One repository, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Repository {
    /// `domain/name`: a name repeats across domains.
    pub id: String,
    pub name: String,
    pub domain: String,
    pub domain_owner: String,
    pub description: String,
    pub arn: String,
    pub administrator_account: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
}

/// One external connection of a repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExternalConnection {
    /// `public:npmjs`.
    pub name: String,
    /// `npm`, `pypi`, `maven`, ...
    pub format: String,
    /// `AVAILABLE`.
    pub status: String,
}

/// One package of a repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Package {
    pub format: String,
    pub namespace: String,
    pub name: String,
    /// `ALLOW` or `BLOCK`: whether versions can be published directly.
    pub publish: String,
    /// `ALLOW` or `BLOCK`: whether versions can come from upstream
    /// repositories.
    pub upstream: String,
}

/// The domain a repository belongs to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Domain {
    /// The KMS key ARN that encrypts the domain's assets.
    pub encryption_key: String,
    /// `Active` or `Deleted`.
    pub status: String,
    pub repository_count: i32,
    pub asset_size_bytes: i64,
    pub created: String,
}

/// The page of one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryDetail {
    pub repository: Repository,
    /// Upstream repository names, in their order of search.
    pub upstreams: Vec<String>,
    pub external_connections: Vec<ExternalConnection>,
    /// The error alone when the read failed.
    pub domain: std::result::Result<Domain, String>,
    /// The error alone when the read failed.
    pub packages: std::result::Result<Vec<Package>, String>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

fn repository(domain: &str, name: &str) -> String {
    format!("{domain}/{name}")
}

pub struct CodeArtifactClient {
    config: AwsConfig,
}

impl CodeArtifactClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every repository the session can see, by domain, then name.
    pub async fn list_repositories(&self) -> Result<Vec<Repository>> {
        let client = self.config.codeartifact_client();
        let what = "CodeArtifact ListRepositories";
        let mut repositories: Vec<Repository> =
            every_page(what, PAGES, anyhow::Error::msg, |token| {
                let call = client.list_repositories().set_next_token(token).send();
                async move {
                    let page = bounded(what, call).await?;
                    let rows = page
                        .repositories()
                        .iter()
                        .map(|r| {
                            let (domain, name) = (text(r.domain_name()), text(r.name()));
                            Repository {
                                id: repository(&domain, &name),
                                name,
                                domain,
                                domain_owner: text(r.domain_owner()),
                                description: text(r.description()),
                                arn: text(r.arn()),
                                administrator_account: text(r.administrator_account()),
                                created: utc(r.created_time()),
                            }
                        })
                        .collect();
                    Ok((rows, page.next_token().map(str::to_string)))
                }
            })
            .await?;
        repositories.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(repositories)
    }

    async fn packages(&self, row: &Repository) -> std::result::Result<Vec<Package>, String> {
        let client = self.config.codeartifact_client();
        let what = "CodeArtifact ListPackages";
        let mut packages: Vec<Package> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_packages()
                .domain(&row.domain)
                .domain_owner(&row.domain_owner)
                .repository(&row.name)
                .max_results(PACKAGES_PER_PAGE)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .packages()
                    .iter()
                    .map(|p| {
                        let restrictions = p.origin_configuration().and_then(|o| o.restrictions());
                        Package {
                            format: text(p.format().map(|f| f.as_str())),
                            namespace: text(p.namespace()),
                            name: text(p.package()),
                            publish: text(restrictions.map(|r| r.publish().as_str())),
                            upstream: text(restrictions.map(|r| r.upstream().as_str())),
                        }
                    })
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        packages.sort_by(|a, b| {
            (&a.format, &a.namespace, &a.name).cmp(&(&b.format, &b.namespace, &b.name))
        });
        Ok(packages)
    }

    async fn domain(&self, row: &Repository) -> std::result::Result<Domain, String> {
        let call = self
            .config
            .codeartifact_client()
            .describe_domain()
            .domain(&row.domain)
            .domain_owner(&row.domain_owner)
            .send();
        let out = section("CodeArtifact DescribeDomain", call).await?;
        let d = out.domain();
        Ok(Domain {
            encryption_key: text(d.and_then(|d| d.encryption_key())),
            status: text(d.and_then(|d| d.status()).map(|s| s.as_str())),
            repository_count: d.map(|d| d.repository_count()).unwrap_or_default(),
            asset_size_bytes: d.map(|d| d.asset_size_bytes()).unwrap_or_default(),
            created: utc(d.and_then(|d| d.created_time())),
        })
    }

    async fn tags(&self, arn: &str) -> std::result::Result<Vec<(String, String)>, String> {
        let call = self
            .config
            .codeartifact_client()
            .list_tags_for_resource()
            .resource_arn(arn)
            .send();
        let out = section("CodeArtifact ListTagsForResource", call).await?;
        Ok(crate::tags::sorted(
            out.tags().iter().map(|t| (t.key(), t.value())),
        ))
    }

    /// The repository `row`, read fresh: DescribeRepository.
    pub async fn repository(
        &self,
        row: &Repository,
    ) -> Result<(Repository, Vec<String>, Vec<ExternalConnection>)> {
        let call = self
            .config
            .codeartifact_client()
            .describe_repository()
            .domain(&row.domain)
            .domain_owner(&row.domain_owner)
            .repository(&row.name)
            .send();
        let out = bounded("CodeArtifact DescribeRepository", call).await?;
        let found = out
            .repository()
            .filter(|r| !r.name().unwrap_or_default().is_empty())
            .ok_or_else(|| {
                anyhow!(
                    "CodeArtifact repository not found or not accessible: {}",
                    row.id
                )
            })?;
        let fresh = Repository {
            description: text(found.description()),
            arn: text(found.arn()),
            administrator_account: text(found.administrator_account()),
            created: utc(found.created_time()),
            ..row.clone()
        };
        let upstreams = found
            .upstreams()
            .iter()
            .map(|u| text(u.repository_name()))
            .collect();
        let connections = found
            .external_connections()
            .iter()
            .map(|c| ExternalConnection {
                name: text(c.external_connection_name()),
                format: text(c.package_format().map(|f| f.as_str())),
                status: text(c.status().map(|s| s.as_str())),
            })
            .collect();
        Ok((fresh, upstreams, connections))
    }

    /// The page of the repository `row`: DescribeRepository, its packages
    /// and its tags at once.
    pub async fn repository_details(&self, row: &Repository) -> Result<RepositoryDetail> {
        let (read, domain, packages, tags) = tokio::join!(
            self.repository(row),
            self.domain(row),
            self.packages(row),
            self.tags(&row.arn)
        );
        let (repository, upstreams, external_connections) = read?;
        Ok(RepositoryDetail {
            repository,
            upstreams,
            external_connections,
            domain,
            packages,
            tags,
        })
    }

    /// What the repository `domain`/`name` of `owner` encrypts with and
    /// searches, as ARNs: the KMS key of its domain and its upstream
    /// repositories (in the same domain).
    pub async fn references(&self, domain: &str, owner: &str, name: &str) -> Result<Vec<String>> {
        let row = Repository {
            id: repository(domain, name),
            name: name.into(),
            domain: domain.into(),
            domain_owner: owner.into(),
            ..Default::default()
        };
        let (_, upstreams, _) = self.repository(&row).await?;
        let call = self
            .config
            .codeartifact_client()
            .describe_domain()
            .domain(domain)
            .domain_owner(owner)
            .send();
        let out = bounded("CodeArtifact DescribeDomain", call).await?;
        let mut arns = vec![text(out.domain().and_then(|d| d.encryption_key()))];
        let partition = crate::arn::partition_for_region(&self.config.region);
        let region = &self.config.region;
        arns.extend(upstreams.iter().map(|up| {
            format!("arn:{partition}:codeartifact:{region}:{owner}:repository/{domain}/{up}")
        }));
        Ok(arns)
    }
}

#[cfg(test)]
mod tests;
