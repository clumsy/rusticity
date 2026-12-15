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
    pub desired_weight: Option<f32>,
    /// From the endpoint configuration.
    pub initial_instances: Option<i32>,
    pub initial_weight: Option<f32>,
    /// The Elastic Inference accelerator, from the endpoint configuration.
    pub accelerator: String,
    /// `ENABLED` or `DISABLED`; empty when the variant has no managed scaling.
    pub scaling_status: String,
    pub scaling_min: Option<i32>,
    pub scaling_max: Option<i32>,
}

/// What an endpoint configuration says of one variant.
#[derive(Debug, Clone, Default)]
struct Configured {
    name: String,
    model: String,
    instance_type: String,
    initial_instances: Option<i32>,
    initial_weight: Option<f32>,
    accelerator: String,
}

impl Configured {
    fn new(v: &aws_sdk_sagemaker::types::ProductionVariant) -> Self {
        Self {
            name: text(v.variant_name()),
            model: text(v.model_name()),
            instance_type: text(v.instance_type().map(|t| t.as_str())),
            initial_instances: v.initial_instance_count(),
            initial_weight: v.initial_variant_weight(),
            accelerator: text(v.accelerator_type().map(|t| t.as_str())),
        }
    }
}

/// The variant a summary of the endpoint describes, with what its
/// configuration says of it.
fn variant(
    v: &aws_sdk_sagemaker::types::ProductionVariantSummary,
    configured: &[Configured],
) -> Variant {
    let name = text(v.variant_name());
    let c = configured
        .iter()
        .find(|c| c.name == name)
        .cloned()
        .unwrap_or_default();
    let serverless = v.current_serverless_config();
    let scaling = v.managed_instance_scaling();
    Variant {
        model: c.model,
        instance_type: c.instance_type,
        current_instances: v.current_instance_count(),
        desired_instances: v.desired_instance_count(),
        weight: v.current_weight(),
        serverless_memory: serverless.and_then(|s| s.memory_size_in_mb()),
        max_concurrency: serverless.and_then(|s| s.max_concurrency()),
        image: text(v.deployed_images().first().and_then(|i| i.resolved_image())),
        desired_weight: v.desired_weight(),
        initial_instances: c.initial_instances,
        initial_weight: c.initial_weight,
        accelerator: c.accelerator,
        scaling_status: text(scaling.and_then(|m| m.status()).map(|s| s.as_str())),
        scaling_min: scaling.and_then(|m| m.min_instance_count()),
        scaling_max: scaling.and_then(|m| m.max_instance_count()),
        name,
    }
}

/// The endpoint configuration an endpoint runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EndpointConfig {
    pub name: String,
    pub arn: String,
    /// `2024-01-02 03:04:05 (UTC)`.
    pub created: String,
    pub kms_key: String,
    pub execution_role: String,
    pub network_isolation: Option<bool>,
    pub subnets: Vec<String>,
    pub security_groups: Vec<String>,
    /// Where asynchronous inference writes its results and failures.
    pub async_output: String,
    pub async_failure: String,
    /// The SNS topics asynchronous inference notifies.
    pub async_success_topic: String,
    pub async_error_topic: String,
    pub async_max_concurrent: Option<i32>,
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
    pub capture_status: String,
    /// Percent of the requests captured.
    pub capture_sampling: Option<i32>,
    pub capture_kms_key: String,
    /// The invocation URL, built from the Region and the name.
    pub url: String,
    pub variants: Vec<Variant>,
    /// The variants that get a copy of the traffic to test a new model.
    pub shadow_variants: Vec<Variant>,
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
    ) -> std::result::Result<(EndpointConfig, Vec<Configured>, Vec<Configured>), String> {
        let call = self
            .config
            .sagemaker_client()
            .describe_endpoint_config()
            .endpoint_config_name(name)
            .send();
        let out = section("SageMaker DescribeEndpointConfig", call).await?;
        let vpc = out.vpc_config();
        let output = out.async_inference_config().and_then(|a| a.output_config());
        let variants = out
            .production_variants()
            .iter()
            .map(Configured::new)
            .collect();
        let shadows = out
            .shadow_production_variants()
            .iter()
            .map(Configured::new)
            .collect();
        let notification = output.and_then(|o| o.notification_config());
        let config = EndpointConfig {
            name: text(out.endpoint_config_name()),
            arn: text(out.endpoint_config_arn()),
            created: utc(out.creation_time()),
            kms_key: text(out.kms_key_id()),
            execution_role: text(out.execution_role_arn()),
            network_isolation: out.enable_network_isolation(),
            subnets: vpc.map(|v| v.subnets().to_vec()).unwrap_or_default(),
            security_groups: vpc
                .map(|v| v.security_group_ids().to_vec())
                .unwrap_or_default(),
            async_output: text(output.and_then(|o| o.s3_output_path())),
            async_failure: text(output.and_then(|o| o.s3_failure_path())),
            async_success_topic: text(notification.and_then(|n| n.success_topic())),
            async_error_topic: text(notification.and_then(|n| n.error_topic())),
            async_max_concurrent: out
                .async_inference_config()
                .and_then(|a| a.client_config())
                .and_then(|c| c.max_concurrent_invocations_per_instance()),
        };
        Ok((config, variants, shadows))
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
        let (production, shadow) = config
            .as_ref()
            .map(|(_, v, s)| (v.clone(), s.clone()))
            .unwrap_or_default();
        let variants = out
            .production_variants()
            .iter()
            .map(|v| variant(v, &production))
            .collect();
        let shadow_variants = out
            .shadow_production_variants()
            .iter()
            .map(|v| variant(v, &shadow))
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
            capture_status: text(capture.and_then(|c| c.capture_status()).map(|s| s.as_str())),
            capture_sampling: capture.and_then(|c| c.current_sampling_percentage()),
            capture_kms_key: text(capture.and_then(|c| c.kms_key_id())),
            // shortcut: the amazonaws.com host; China Regions use amazonaws.com.cn.
            url: format!(
                "https://runtime.sagemaker.{}.amazonaws.com/endpoints/{endpoint_name}/invocations",
                self.config.region
            ),
            variants,
            shadow_variants,
            config: config.map(|(c, ..)| c),
            tags,
        })
    }
}

#[cfg(test)]
mod tests;
