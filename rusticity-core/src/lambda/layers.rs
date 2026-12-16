//! Read-only Lambda layers, as the console Layers list and layer page show
//! them: ListLayers, every page; then one layer with ListLayerVersions, and
//! for its newest version GetLayerVersion and GetLayerVersionPolicy, each
//! part failing on its own. The download location GetLayerVersion returns is
//! never kept. Nothing is ever published, deleted or shared.
use super::LambdaClient;
use crate::call::{bounded, section};
use crate::pagination::every_page;
use crate::policy::Statement;
use crate::text::text;
use crate::time::utc_text;
use anyhow::{anyhow, Result};
use aws_sdk_lambda::types::{Architecture, LayerVersionsListItem, Runtime};

/// The pages read before a list stops.
const PAGES: usize = 500;
/// The most layer versions a page holds.
const VERSIONS_PAGE: i32 = 50;

/// One layer, as the list shows it: its newest version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layer {
    pub name: String,
    /// The layer ARN, without a version.
    pub arn: String,
    /// None when no version was returned.
    pub latest_version: Option<i64>,
    pub version_arn: String,
    pub runtimes: Vec<String>,
    pub architectures: Vec<String>,
    pub description: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
}

/// One version of a layer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayerVersion {
    pub version: i64,
    pub arn: String,
    pub created: String,
    pub runtimes: Vec<String>,
    pub architectures: Vec<String>,
    pub description: String,
    pub license: String,
}

/// What GetLayerVersion adds for the newest version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionContent {
    pub code_size: Option<i64>,
    pub code_sha256: String,
    pub signing_profile_version_arn: String,
    pub signing_job_arn: String,
}

/// The page of one layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerDetail {
    /// The layer, from its newest version.
    pub layer: Layer,
    pub license: String,
    /// Newest first.
    pub versions: Vec<LayerVersion>,
    pub content: std::result::Result<VersionContent, String>,
    /// The statements of the newest version's policy; none when it has no
    /// policy.
    pub policy: std::result::Result<Vec<Statement>, String>,
}

fn runtimes(items: &[Runtime]) -> Vec<String> {
    items.iter().map(|r| r.as_str().to_string()).collect()
}

fn architectures(items: &[Architecture]) -> Vec<String> {
    items.iter().map(|a| a.as_str().to_string()).collect()
}

fn version(v: &LayerVersionsListItem) -> LayerVersion {
    LayerVersion {
        version: v.version(),
        arn: text(v.layer_version_arn()),
        created: utc_text(v.created_date().unwrap_or_default()),
        runtimes: runtimes(v.compatible_runtimes()),
        architectures: architectures(v.compatible_architectures()),
        description: text(v.description()),
        license: text(v.license_info()),
    }
}

/// A layer from its newest version.
fn layer(name: &str, arn: &str, latest: Option<&LayerVersion>) -> Layer {
    Layer {
        name: name.to_string(),
        arn: arn.to_string(),
        latest_version: latest.map(|v| v.version),
        version_arn: latest.map(|v| v.arn.clone()).unwrap_or_default(),
        runtimes: latest.map(|v| v.runtimes.clone()).unwrap_or_default(),
        architectures: latest.map(|v| v.architectures.clone()).unwrap_or_default(),
        description: latest.map(|v| v.description.clone()).unwrap_or_default(),
        created: latest.map(|v| v.created.clone()).unwrap_or_default(),
    }
}

/// `arn:aws:lambda:us-east-1:123456789012:layer:name:3` as the layer ARN
/// without its version.
fn layer_arn(version_arn: &str) -> String {
    let parts: Vec<&str> = version_arn.split(':').collect();
    if parts.len() == 8 {
        parts[..7].join(":")
    } else {
        version_arn.to_string()
    }
}

fn absent(error: &str) -> bool {
    error.contains("ResourceNotFoundException")
}

impl LambdaClient {
    /// Every layer of the account in the Region, by name.
    pub async fn list_layers(&self) -> Result<Vec<Layer>> {
        let client = self.config.lambda_client();
        let what = "Lambda ListLayers";
        let mut rows: Vec<Layer> = every_page(what, PAGES, anyhow::Error::msg, |marker| {
            let call = client.list_layers().set_marker(marker).send();
            async move {
                let page = bounded(what, call).await?;
                let next = page.next_marker().map(str::to_string);
                let rows = page
                    .layers()
                    .iter()
                    .map(|l| {
                        let latest = l.latest_matching_version().map(version);
                        layer(
                            l.layer_name().unwrap_or_default(),
                            l.layer_arn().unwrap_or_default(),
                            latest.as_ref(),
                        )
                    })
                    .collect();
                Ok((rows, next))
            }
        })
        .await?;
        rows.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.arn.cmp(&b.arn)));
        Ok(rows)
    }

    /// Every version of the layer `name` (a name or an ARN), newest first.
    async fn layer_versions(&self, name: &str) -> Result<Vec<LayerVersion>> {
        let client = self.config.lambda_client();
        let what = "Lambda ListLayerVersions";
        let mut rows: Vec<LayerVersion> = every_page(what, PAGES, anyhow::Error::msg, |marker| {
            let call = client
                .list_layer_versions()
                .layer_name(name)
                .max_items(VERSIONS_PAGE)
                .set_marker(marker)
                .send();
            async move {
                let page = bounded(what, call).await?;
                let next = page.next_marker().map(str::to_string);
                Ok((page.layer_versions().iter().map(version).collect(), next))
            }
        })
        .await?;
        rows.sort_by_key(|v| std::cmp::Reverse(v.version));
        Ok(rows)
    }

    async fn content(
        &self,
        name: &str,
        version: i64,
    ) -> std::result::Result<VersionContent, String> {
        let call = self
            .config
            .lambda_client()
            .get_layer_version()
            .layer_name(name)
            .version_number(version)
            .send();
        let out = section("Lambda GetLayerVersion", call).await?;
        let content = out.content();
        Ok(VersionContent {
            code_size: content.map(|c| c.code_size()),
            code_sha256: text(content.and_then(|c| c.code_sha256())),
            signing_profile_version_arn: text(
                content.and_then(|c| c.signing_profile_version_arn()),
            ),
            signing_job_arn: text(content.and_then(|c| c.signing_job_arn())),
        })
    }

    /// The statements of the policy of the layer version; none for a
    /// version without a policy.
    async fn policy(
        &self,
        name: &str,
        version: i64,
    ) -> std::result::Result<Vec<Statement>, String> {
        let call = self
            .config
            .lambda_client()
            .get_layer_version_policy()
            .layer_name(name)
            .version_number(version)
            .send();
        match section("Lambda GetLayerVersionPolicy", call).await {
            Ok(out) => crate::policy::statements(out.policy().unwrap_or_default()),
            Err(error) if absent(&error) => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    /// The page of the layer `name` (a name or a layer ARN): its versions,
    /// then the content and policy of the newest at once.
    pub async fn layer_details(&self, name: &str) -> Result<LayerDetail> {
        let versions = self.layer_versions(name).await?;
        let Some(newest) = versions.first() else {
            return Err(anyhow!("Lambda layer not found or not accessible: {name}"));
        };
        let number = newest.version;
        let (content, policy) = tokio::join!(self.content(name, number), self.policy(name, number));
        let arn = layer_arn(&newest.arn);
        let short = arn.rsplit(':').next().unwrap_or(name);
        Ok(LayerDetail {
            layer: layer(short, &arn, Some(newest)),
            license: newest.license.clone(),
            versions,
            content,
            policy,
        })
    }
}

#[cfg(test)]
mod tests;
