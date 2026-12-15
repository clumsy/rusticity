//! Amazon Bedrock foundation models as the console model catalog shows
//! them. The list is one ListFoundationModels call (it has no pages); one
//! model reads GetFoundationModel, GetFoundationModelAvailability and the
//! public offer of ListFoundationModelAgreementOffers in parallel. Every call
//! is read-only.
use crate::config::AwsConfig;
use anyhow::{anyhow, Result};
use aws_sdk_bedrock::types::{FoundationModelDetails, FoundationModelSummary, OfferType};
use std::time::Duration;

/// Bound on each of the reads.
const TIMEOUT: Duration = Duration::from_secs(30);

/// One foundation model. Enum values keep the API names (`TEXT`,
/// `ON_DEMAND`, `ACTIVE`); empty strings are fields the API did not return.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundationModel {
    pub model_id: String,
    pub model_name: String,
    pub provider: String,
    pub input_modalities: Vec<String>,
    pub output_modalities: Vec<String>,
    /// The model can stream its response.
    pub streaming: Option<bool>,
    pub customizations: Vec<String>,
    pub inference_types: Vec<String>,
    /// `ACTIVE` or `LEGACY`.
    pub lifecycle: String,
    /// When the model became available, became legacy, may still be used
    /// with extended access, then reaches its end of life.
    pub start_of_life_time: String,
    pub legacy_time: String,
    pub public_extended_access_time: String,
    pub end_of_life_time: String,
    pub arn: String,
}

/// Whether this account can call the model in this Region.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelAccess {
    /// `AUTHORIZED` or `NOT_AUTHORIZED`.
    pub authorization: String,
    /// `AVAILABLE` or `NOT_AVAILABLE`.
    pub entitlement: String,
    pub region: String,
    /// `AVAILABLE`, `PENDING`, `NOT_AVAILABLE` or `ERROR`, with why it
    /// failed.
    pub agreement: String,
    pub agreement_error: String,
}

/// One rate of the public offer of a model, as the API returns it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelPrice {
    pub dimension: String,
    pub description: String,
    pub price: String,
    pub unit: String,
}

/// The page of one model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundationModelDetail {
    pub model: FoundationModel,
    /// Or why its availability could not be read.
    pub access: Result<ModelAccess, String>,
    /// The rate card of every public offer, or why the offers could not be
    /// read.
    pub pricing: Result<Vec<ModelPrice>, String>,
}

pub struct BedrockClient {
    config: AwsConfig,
}

fn names<T: AsRef<str>>(values: &[T]) -> Vec<String> {
    values.iter().map(|v| v.as_ref().to_string()).collect()
}

/// The fields a list summary and a model page share.
macro_rules! model_from {
    ($m:expr) => {{
        let m = $m;
        let lifecycle = m.model_lifecycle();
        FoundationModel {
            model_id: m.model_id().to_string(),
            model_name: m.model_name().unwrap_or_default().to_string(),
            provider: m.provider_name().unwrap_or_default().to_string(),
            input_modalities: names(m.input_modalities()),
            output_modalities: names(m.output_modalities()),
            streaming: m.response_streaming_supported(),
            customizations: names(m.customizations_supported()),
            inference_types: names(m.inference_types_supported()),
            lifecycle: lifecycle
                .map(|l| l.status().as_str().to_string())
                .unwrap_or_default(),
            start_of_life_time: crate::time::utc(lifecycle.and_then(|l| l.start_of_life_time())),
            legacy_time: crate::time::utc(lifecycle.and_then(|l| l.legacy_time())),
            public_extended_access_time: crate::time::utc(
                lifecycle.and_then(|l| l.public_extended_access_time()),
            ),
            end_of_life_time: crate::time::utc(lifecycle.and_then(|l| l.end_of_life_time())),
            arn: m.model_arn().to_string(),
        }
    }};
}

impl FoundationModel {
    fn from_summary(m: &FoundationModelSummary) -> Self {
        model_from!(m)
    }

    fn from_details(m: &FoundationModelDetails) -> Self {
        model_from!(m)
    }
}

impl BedrockClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every foundation model offered in the Region, sorted by model ID.
    pub async fn list_foundation_models(&self) -> Result<Vec<FoundationModel>> {
        let out = self
            .config
            .bedrock_client()
            .list_foundation_models()
            .send()
            .await?;
        let mut rows: Vec<FoundationModel> = out
            .model_summaries()
            .iter()
            .map(FoundationModel::from_summary)
            .collect();
        rows.sort_by(|a, b| a.model_id.cmp(&b.model_id));
        Ok(rows)
    }

    /// One model with its access and pricing. A model that is not offered
    /// here is an error; the availability or the offers failing only marks
    /// what they fill.
    pub async fn foundation_model_details(&self, model_id: &str) -> Result<FoundationModelDetail> {
        let client = self.config.bedrock_client();
        let model = client
            .get_foundation_model()
            .model_identifier(model_id)
            .send();
        let access = client
            .get_foundation_model_availability()
            .model_id(model_id)
            .send();
        let offers = client
            .list_foundation_model_agreement_offers()
            .model_id(model_id)
            .offer_type(OfferType::Public)
            .send();
        let (model, access, offers) = tokio::join!(
            tokio::time::timeout(TIMEOUT, model),
            tokio::time::timeout(TIMEOUT, access),
            tokio::time::timeout(TIMEOUT, offers),
        );
        let model =
            model.map_err(|_| anyhow!("Model read timed out after {}s", TIMEOUT.as_secs()))??;
        let model = model
            .model_details()
            .map(FoundationModel::from_details)
            .ok_or_else(|| anyhow!("Model {model_id} was not found in this Region"))?;
        let access = match access {
            Ok(Ok(a)) => Ok(ModelAccess {
                authorization: a.authorization_status().as_str().to_string(),
                entitlement: a.entitlement_availability().as_str().to_string(),
                region: a.region_availability().as_str().to_string(),
                agreement: a
                    .agreement_availability()
                    .map(|g| g.status().as_str().to_string())
                    .unwrap_or_default(),
                agreement_error: a
                    .agreement_availability()
                    .and_then(|g| g.error_message())
                    .unwrap_or_default()
                    .to_string(),
            }),
            Ok(Err(error)) => Err(format!("{:#}", anyhow::Error::from(error))),
            Err(_) => Err(format!(
                "Model access read timed out after {}s",
                TIMEOUT.as_secs()
            )),
        };
        let pricing = match offers {
            Ok(Ok(out)) => Ok(out
                .offers()
                .iter()
                .filter_map(|o| o.term_details())
                .filter_map(|t| t.usage_based_pricing_term())
                .flat_map(|p| p.rate_card())
                .map(|r| ModelPrice {
                    dimension: r.dimension().unwrap_or_default().to_string(),
                    description: r.description().unwrap_or_default().to_string(),
                    price: r.price().unwrap_or_default().to_string(),
                    unit: r.unit().unwrap_or_default().to_string(),
                })
                .collect()),
            Ok(Err(error)) => Err(format!("{:#}", anyhow::Error::from(error))),
            Err(_) => Err(format!(
                "Model offers read timed out after {}s",
                TIMEOUT.as_secs()
            )),
        };
        Ok(FoundationModelDetail {
            model,
            access,
            pricing,
        })
    }
}

#[cfg(test)]
mod tests;
