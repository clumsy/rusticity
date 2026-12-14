//! Read-only Amazon SageMaker AI endpoints, as the console Endpoints list
//! and endpoint page show them: ListEndpoints, every page; then
//! DescribeEndpoint for one, with its endpoint configuration
//! (DescribeEndpointConfig) and its tags (ListTags), each failing on its
//! own. No model is ever invoked, and nothing changes. HyperPod clusters
//! are read by the same client, see [`hyperpod`].
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use crate::time::utc;
use anyhow::{anyhow, Result};

pub mod hyperpod;

/// The most endpoints one ListEndpoints call returns.
const PAGE_SIZE: i32 = 100;
/// The pages read before a list stops.
const PAGES: usize = 100;

/// One endpoint, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Endpoint {
    pub name: String,
    pub arn: String,
    /// `InService`, `Creating`, `Updating`, `SystemUpdating`, `RollingBack`,
    /// `OutOfService`, `Deleting`, `Failed` or `UpdateRollbackFailed`.
    pub status: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub modified: String,
}

/// One production variant: where its traffic goes and what serves it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Variant {
    pub name: String,
    /// From the endpoint configuration; empty when it could not be read.
    pub model: String,
    /// `ml.m5.large`; empty for a serverless variant.
    pub instance_type: String,
    pub current_instances: Option<i32>,
    pub desired_instances: Option<i32>,
    pub weight: Option<f32>,
    /// MB of a serverless variant.
    pub serverless_memory: Option<i32>,
    pub max_concurrency: Option<i32>,
    /// The image its first container runs, as resolved.
    pub image: String,
}

/// The endpoint configuration an endpoint runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EndpointConfig {
    pub name: String,
    pub arn: String,
    pub kms_key: String,
    pub execution_role: String,
    pub network_isolation: Option<bool>,
    pub subnets: Vec<String>,
    pub security_groups: Vec<String>,
    /// Where asynchronous inference writes its results and failures.
    pub async_output: String,
    pub async_failure: String,
}

/// The page of one endpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct EndpointDetail {
    pub endpoint: Endpoint,
    pub config_name: String,
    pub failure_reason: String,
    pub data_capture: Option<bool>,
    /// The S3 location requests and responses are captured to.
    pub capture_destination: String,
    pub variants: Vec<Variant>,
    /// The error alone when the read failed.
    pub config: std::result::Result<EndpointConfig, String>,
    /// Sorted by key; the error alone when the read failed.
    pub tags: std::result::Result<Vec<(String, String)>, String>,
}

pub struct SageMakerClient {
    config: AwsConfig,
}

impl SageMakerClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every endpoint of the Region, by name.
    pub async fn list_endpoints(&self) -> Result<Vec<Endpoint>> {
        let client = self.config.sagemaker_client();
        let what = "SageMaker ListEndpoints";
        let mut endpoints: Vec<Endpoint> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client
                .list_endpoints()
                .max_results(PAGE_SIZE)
                .set_next_token(token)
                .send();
            async move {
                let page = bounded(what, call).await?;
                let rows = page
                    .endpoints()
                    .iter()
                    .map(|e| Endpoint {
                        name: text(e.endpoint_name()),
                        arn: text(e.endpoint_arn()),
                        status: text(e.endpoint_status().map(|s| s.as_str())),
                        created: utc(e.creation_time()),
                        modified: utc(e.last_modified_time()),
                    })
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        endpoints.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(endpoints)
    }

    /// The endpoint configuration `name`.
    async fn endpoint_config(
        &self,
        name: &str,
    ) -> std::result::Result<(EndpointConfig, Vec<(String, String, String)>), String> {
        let call = self
            .config
            .sagemaker_client()
            .describe_endpoint_config()
            .endpoint_config_name(name)
            .send();
        let out = section("SageMaker DescribeEndpointConfig", call).await?;
        let vpc = out.vpc_config();
        let output = out.async_inference_config().and_then(|a| a.output_config());
        // Each variant's model and instance type, by variant name.
        let variants = out
            .production_variants()
            .iter()
            .map(|v| {
                (
                    text(v.variant_name()),
                    text(v.model_name()),
                    text(v.instance_type().map(|t| t.as_str())),
                )
            })
            .collect();
        let config = EndpointConfig {
            name: text(out.endpoint_config_name()),
            arn: text(out.endpoint_config_arn()),
            kms_key: text(out.kms_key_id()),
            execution_role: text(out.execution_role_arn()),
            network_isolation: out.enable_network_isolation(),
            subnets: vpc.map(|v| v.subnets().to_vec()).unwrap_or_default(),
            security_groups: vpc
                .map(|v| v.security_group_ids().to_vec())
                .unwrap_or_default(),
            async_output: text(output.and_then(|o| o.s3_output_path())),
            async_failure: text(output.and_then(|o| o.s3_failure_path())),
        };
        Ok((config, variants))
    }

    /// The tags of the SageMaker resource `arn`, every page.
    pub(crate) async fn tags(
        &self,
        arn: &str,
    ) -> std::result::Result<Vec<(String, String)>, String> {
        let client = self.config.sagemaker_client();
        let what = "SageMaker ListTags";
        let tags: Vec<(String, String)> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_tags()
                .resource_arn(arn)
                .max_results(100)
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

    /// The endpoint `name`, read fresh, with what its configuration says of
    /// each variant.
    pub async fn endpoint_details(&self, name: &str) -> Result<EndpointDetail> {
        let call = self
            .config
            .sagemaker_client()
            .describe_endpoint()
            .endpoint_name(name)
            .send();
        let out = bounded("SageMaker DescribeEndpoint", call).await?;
        // The SDK fills in a response the API left out: one with no name is
        // none.
        let endpoint_name = out
            .endpoint_name()
            .filter(|n| !n.is_empty())
            .ok_or_else(|| anyhow!("SageMaker endpoint not found or not accessible: {name}"))?;
        let arn = text(out.endpoint_arn());
        let config_name = text(out.endpoint_config_name());
        let (config, tags) = tokio::join!(self.endpoint_config(&config_name), self.tags(&arn));
        let configured = config.as_ref().map(|(_, v)| v.clone()).unwrap_or_default();
        let variants = out
            .production_variants()
            .iter()
            .map(|v| {
                let name = text(v.variant_name());
                let (model, instance_type) = configured
                    .iter()
                    .find(|(variant, ..)| *variant == name)
                    .map(|(_, model, kind)| (model.clone(), kind.clone()))
                    .unwrap_or_default();
                let serverless = v.current_serverless_config();
                Variant {
                    model,
                    instance_type,
                    current_instances: v.current_instance_count(),
                    desired_instances: v.desired_instance_count(),
                    weight: v.current_weight(),
                    serverless_memory: serverless.and_then(|s| s.memory_size_in_mb()),
                    max_concurrency: serverless.and_then(|s| s.max_concurrency()),
                    image: text(v.deployed_images().first().and_then(|i| i.resolved_image())),
                    name,
                }
            })
            .collect();
        let capture = out.data_capture_config();
        Ok(EndpointDetail {
            endpoint: Endpoint {
                name: endpoint_name.to_string(),
                arn,
                status: text(out.endpoint_status().map(|s| s.as_str())),
                created: utc(out.creation_time()),
                modified: utc(out.last_modified_time()),
            },
            config_name,
            failure_reason: text(out.failure_reason()),
            data_capture: capture.and_then(|c| c.enable_capture()),
            capture_destination: text(capture.and_then(|c| c.destination_s3_uri())),
            variants,
            config: config.map(|(c, _)| c),
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
