use crate::config::AwsConfig;
use anyhow::Result;

#[derive(Clone, Debug, Default)]
pub struct RestApi {
    pub id: String,
    pub name: String,
    pub description: String,
    pub created_date: String,
    pub api_key_source: String,
    pub endpoint_configuration: String,
    pub protocol_type: String,
    pub disable_execute_api_endpoint: bool,
    /// The API status of a REST API, as GetRestApis returns it (AVAILABLE,
    /// PENDING, UPDATING or FAILED); HTTP and WebSocket APIs carry none.
    pub status: String,
    /// The TLS policy of a REST API, as GetRestApis returns it; HTTP and
    /// WebSocket APIs carry none.
    pub security_policy: String,
    /// HTTP and WebSocket APIs: the default endpoint of the API.
    pub api_endpoint: String,
    pub endpoint_access_mode: String,
    pub ip_address_type: String,
    pub version: String,
    /// Sorted by key.
    pub tags: Vec<(String, String)>,
    pub binary_media_types: Vec<String>,
    pub minimum_compression_size: Option<i32>,
    /// HTTP and WebSocket APIs only.
    pub route_selection_expression: String,
    pub cors_allow_origins: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Route {
    pub route_id: String,
    pub route_key: String,
    pub target: String,
    pub authorization_type: String,
    pub api_key_required: bool,
    pub arn: String,
    pub authorizer_id: String,
    pub authorization_scopes: Vec<String>,
    pub operation_name: String,
    pub api_gateway_managed: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct Resource {
    pub id: String,
    pub path: String,
    pub parent_id: Option<String>,
    pub methods: Vec<String>,
    pub display_name: String,
    pub arn: String,
}

impl Resource {
    pub fn methods_display(&self) -> String {
        if self.methods.is_empty() {
            String::new()
        } else {
            self.methods.join(", ")
        }
    }
}

/// A tag map as pairs sorted by key.
fn tag_list(tags: Option<std::collections::HashMap<String, String>>) -> Vec<(String, String)> {
    let mut tags: Vec<_> = tags.unwrap_or_default().into_iter().collect();
    tags.sort();
    tags
}

/// One table of an entered API: its rows, or why they are unavailable.
pub type Section<T> = std::result::Result<Vec<T>, String>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stage {
    pub name: String,
    pub deployment_id: String,
    pub description: String,
    pub invoke_url: String,
    /// HTTP and WebSocket APIs only.
    pub auto_deploy: Option<bool>,
    /// REST APIs only.
    pub cache_cluster: Option<bool>,
    pub tracing: Option<bool>,
    pub created: String,
    pub last_updated: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Deployment {
    pub id: String,
    pub description: String,
    pub created: String,
    pub auto_deployed: Option<bool>,
    pub status: String,
    pub status_message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Authorizer {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub identity_source: String,
    pub uri: String,
    pub ttl_seconds: Option<i32>,
    /// Cognito user pool ARNs, or the issuer of a JWT authorizer.
    pub providers: String,
}

/// HTTP and WebSocket APIs only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Integration {
    pub id: String,
    pub kind: String,
    pub uri: String,
    pub method: String,
    pub payload_format: String,
    pub timeout_ms: Option<i32>,
    pub connection_type: String,
    pub description: String,
}

/// A model, without its schema.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub content_type: String,
    pub description: String,
}

/// REST APIs only, without templates and parameters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GatewayResponse {
    pub response_type: String,
    pub status_code: String,
    pub default_response: bool,
}

/// The other tables of an entered API. Each read fails on its own; a table
/// the API's protocol has none of is empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiExtras {
    pub stages: Section<Stage>,
    pub deployments: Section<Deployment>,
    pub authorizers: Section<Authorizer>,
    pub integrations: Section<Integration>,
    pub models: Section<Model>,
    pub gateway_responses: Section<GatewayResponse>,
}

/// Every table read empty.
impl Default for ApiExtras {
    fn default() -> Self {
        Self {
            stages: Ok(Vec::new()),
            deployments: Ok(Vec::new()),
            authorizers: Ok(Vec::new()),
            integrations: Ok(Vec::new()),
            models: Ok(Vec::new()),
            gateway_responses: Ok(Vec::new()),
        }
    }
}

/// Pages of one list read before it stops.
const PAGES: usize = 100;

fn utc(ts: Option<&aws_smithy_types::DateTime>) -> String {
    crate::time::utc(ts)
}

pub struct ApiGatewayClient {
    config: AwsConfig,
}

impl ApiGatewayClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    pub async fn list_rest_apis(&self) -> Result<Vec<RestApi>> {
        let mut all_apis = Vec::new();

        // List REST APIs (v1)
        let v1_client = self.config.apigateway_client();
        let mut position: Option<String> = None;

        loop {
            let mut request = v1_client.get_rest_apis();
            if let Some(pos) = position {
                request = request.position(pos);
            }

            let response = request.send().await?;

            if let Some(items) = response.items {
                for api in items {
                    let ip_type = api
                        .endpoint_configuration
                        .as_ref()
                        .and_then(|ec| ec.ip_address_type.as_ref())
                        .map(|t| t.as_str().to_string())
                        .unwrap_or_default();
                    all_apis.push(RestApi {
                        id: api.id.unwrap_or_default(),
                        name: api.name.unwrap_or_default(),
                        description: api.description.unwrap_or_default(),
                        created_date: api
                            .created_date
                            .map(|dt| {
                                dt.fmt(aws_smithy_types::date_time::Format::DateTime)
                                    .unwrap_or_default()
                            })
                            .unwrap_or_default(),
                        api_key_source: api
                            .api_key_source
                            .map(|s| format!("{:?}", s))
                            .unwrap_or_default(),
                        endpoint_configuration: api
                            .endpoint_configuration
                            .and_then(|ec| ec.types)
                            .map(|types| {
                                types
                                    .iter()
                                    .map(|t| format!("{:?}", t))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            })
                            .unwrap_or_default(),
                        protocol_type: "REST".to_string(),
                        disable_execute_api_endpoint: api.disable_execute_api_endpoint,
                        status: api
                            .api_status
                            .map(|status| status.as_str().to_string())
                            .unwrap_or_default(),
                        security_policy: api
                            .security_policy
                            .map(|policy| policy.as_str().to_string())
                            .unwrap_or_default(),
                        endpoint_access_mode: api
                            .endpoint_access_mode
                            .map(|mode| mode.as_str().to_string())
                            .unwrap_or_default(),
                        ip_address_type: ip_type,
                        version: api.version.unwrap_or_default(),
                        tags: tag_list(api.tags),
                        binary_media_types: api.binary_media_types.unwrap_or_default(),
                        minimum_compression_size: api.minimum_compression_size,
                        warnings: api.warnings.unwrap_or_default(),
                        ..Default::default()
                    });
                }
            }

            position = response.position;
            if position.is_none() {
                break;
            }
        }

        // List HTTP/WebSocket APIs (v2)
        let v2_client = self.config.apigatewayv2_client();
        let mut next_token: Option<String> = None;

        loop {
            let mut request = v2_client.get_apis();
            if let Some(token) = next_token {
                request = request.next_token(token);
            }

            let response = request.send().await?;

            if let Some(items) = response.items {
                for api in items {
                    all_apis.push(RestApi {
                        id: api.api_id.unwrap_or_default(),
                        name: api.name.unwrap_or_default(),
                        description: api.description.unwrap_or_default(),
                        created_date: api
                            .created_date
                            .map(|dt| {
                                dt.fmt(aws_smithy_types::date_time::Format::DateTime)
                                    .unwrap_or_default()
                            })
                            .unwrap_or_default(),
                        api_key_source: String::new(),
                        endpoint_configuration: api
                            .api_endpoint
                            .as_deref()
                            .map(|ep| {
                                if ep.contains("execute-api") {
                                    "REGIONAL".to_string()
                                } else {
                                    "CUSTOM".to_string()
                                }
                            })
                            .unwrap_or_default(),
                        protocol_type: api
                            .protocol_type
                            .map(|p| format!("{:?}", p))
                            .unwrap_or_default(),
                        disable_execute_api_endpoint: api
                            .disable_execute_api_endpoint
                            .unwrap_or(false),
                        status: String::new(),
                        security_policy: String::new(),
                        api_endpoint: api.api_endpoint.unwrap_or_default(),
                        ip_address_type: api
                            .ip_address_type
                            .map(|t| t.as_str().to_string())
                            .unwrap_or_default(),
                        version: api.version.unwrap_or_default(),
                        tags: tag_list(api.tags),
                        route_selection_expression: api
                            .route_selection_expression
                            .unwrap_or_default(),
                        cors_allow_origins: api
                            .cors_configuration
                            .and_then(|c| c.allow_origins)
                            .unwrap_or_default(),
                        warnings: api.warnings.unwrap_or_default(),
                        ..Default::default()
                    });
                }
            }

            next_token = response.next_token;
            if next_token.is_none() {
                break;
            }
        }

        Ok(all_apis)
    }

    /// The Stages, Deployments, Authorizers, Models and Gateway responses
    /// of a REST API, or the Stages, Deployments, Authorizers, Integrations
    /// and Models of an HTTP or WebSocket one, all at once.
    pub async fn api_extras(&self, api_id: &str, rest: bool, endpoint: &str) -> ApiExtras {
        if rest {
            let (stages, deployments, authorizers, models, gateway_responses) = tokio::join!(
                self.rest_stages(api_id),
                self.rest_deployments(api_id),
                self.rest_authorizers(api_id),
                self.rest_models(api_id),
                self.rest_gateway_responses(api_id),
            );
            ApiExtras {
                stages,
                deployments,
                authorizers,
                models,
                gateway_responses,
                ..Default::default()
            }
        } else {
            let (stages, deployments, authorizers, integrations, models) = tokio::join!(
                self.http_stages(api_id, endpoint),
                self.http_deployments(api_id),
                self.http_authorizers(api_id),
                self.http_integrations(api_id),
                self.http_models(api_id),
            );
            ApiExtras {
                stages,
                deployments,
                authorizers,
                integrations,
                models,
                ..Default::default()
            }
        }
    }

    async fn rest_stages(&self, api_id: &str) -> Section<Stage> {
        let call = self
            .config
            .apigateway_client()
            .get_stages()
            .rest_api_id(api_id)
            .send();
        let out = crate::call::section("API Gateway GetStages", call).await?;
        let mut rows: Vec<Stage> = out
            .item()
            .iter()
            .map(|s| {
                let name = s.stage_name.clone().unwrap_or_default();
                Stage {
                    invoke_url: format!(
                        "https://{api_id}.execute-api.{}.amazonaws.com/{name}",
                        self.config.region
                    ),
                    name,
                    deployment_id: s.deployment_id.clone().unwrap_or_default(),
                    description: s.description.clone().unwrap_or_default(),
                    cache_cluster: Some(s.cache_cluster_enabled),
                    tracing: Some(s.tracing_enabled),
                    created: utc(s.created_date.as_ref()),
                    last_updated: utc(s.last_updated_date.as_ref()),
                    ..Default::default()
                }
            })
            .collect();
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(rows)
    }

    async fn rest_deployments(&self, api_id: &str) -> Section<Deployment> {
        let client = self.config.apigateway_client();
        let what = "API Gateway GetDeployments";
        let mut rows: Vec<Deployment> =
            crate::pagination::every_page(what, PAGES, String::from, |position| {
                let call = client
                    .get_deployments()
                    .rest_api_id(api_id)
                    .set_position(position)
                    .send();
                async move {
                    let page = crate::call::section(what, call).await?;
                    let rows = page
                        .items()
                        .iter()
                        .map(|d| Deployment {
                            id: d.id.clone().unwrap_or_default(),
                            description: d.description.clone().unwrap_or_default(),
                            created: utc(d.created_date.as_ref()),
                            ..Default::default()
                        })
                        .collect();
                    Ok((rows, page.position().map(str::to_string)))
                }
            })
            .await?;
        rows.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.id.cmp(&b.id)));
        Ok(rows)
    }

    async fn rest_authorizers(&self, api_id: &str) -> Section<Authorizer> {
        let client = self.config.apigateway_client();
        let what = "API Gateway GetAuthorizers";
        let mut rows: Vec<Authorizer> =
            crate::pagination::every_page(what, PAGES, String::from, |position| {
                let call = client
                    .get_authorizers()
                    .rest_api_id(api_id)
                    .set_position(position)
                    .send();
                async move {
                    let page = crate::call::section(what, call).await?;
                    let rows = page
                        .items()
                        .iter()
                        .map(|a| Authorizer {
                            id: a.id.clone().unwrap_or_default(),
                            name: a.name.clone().unwrap_or_default(),
                            kind: a
                                .r#type
                                .as_ref()
                                .map(|t| t.as_str().to_string())
                                .unwrap_or_default(),
                            identity_source: a.identity_source.clone().unwrap_or_default(),
                            uri: a.authorizer_uri.clone().unwrap_or_default(),
                            ttl_seconds: a.authorizer_result_ttl_in_seconds,
                            providers: a.provider_arns.clone().unwrap_or_default().join(", "),
                        })
                        .collect();
                    Ok((rows, page.position().map(str::to_string)))
                }
            })
            .await?;
        rows.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(rows)
    }

    async fn rest_models(&self, api_id: &str) -> Section<Model> {
        let client = self.config.apigateway_client();
        let what = "API Gateway GetModels";
        let mut rows: Vec<Model> =
            crate::pagination::every_page(what, PAGES, String::from, |position| {
                let call = client
                    .get_models()
                    .rest_api_id(api_id)
                    .set_position(position)
                    .send();
                async move {
                    let page = crate::call::section(what, call).await?;
                    let rows = page
                        .items()
                        .iter()
                        .map(|m| Model {
                            id: m.id.clone().unwrap_or_default(),
                            name: m.name.clone().unwrap_or_default(),
                            content_type: m.content_type.clone().unwrap_or_default(),
                            description: m.description.clone().unwrap_or_default(),
                        })
                        .collect();
                    Ok((rows, page.position().map(str::to_string)))
                }
            })
            .await?;
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(rows)
    }

    async fn rest_gateway_responses(&self, api_id: &str) -> Section<GatewayResponse> {
        let client = self.config.apigateway_client();
        let what = "API Gateway GetGatewayResponses";
        let mut rows: Vec<GatewayResponse> =
            crate::pagination::every_page(what, PAGES, String::from, |position| {
                let call = client
                    .get_gateway_responses()
                    .rest_api_id(api_id)
                    .set_position(position)
                    .send();
                async move {
                    let page = crate::call::section(what, call).await?;
                    let rows = page
                        .items()
                        .iter()
                        .map(|r| GatewayResponse {
                            response_type: r
                                .response_type
                                .as_ref()
                                .map(|t| t.as_str().to_string())
                                .unwrap_or_default(),
                            status_code: r.status_code.clone().unwrap_or_default(),
                            default_response: r.default_response,
                        })
                        .collect();
                    Ok((rows, page.position().map(str::to_string)))
                }
            })
            .await?;
        rows.sort_by(|a, b| a.response_type.cmp(&b.response_type));
        Ok(rows)
    }

    async fn http_stages(&self, api_id: &str, endpoint: &str) -> Section<Stage> {
        let client = self.config.apigatewayv2_client();
        let what = "API Gateway GetStages";
        let mut rows: Vec<Stage> =
            crate::pagination::every_page(what, PAGES, String::from, |token| {
                let call = client
                    .get_stages()
                    .api_id(api_id)
                    .set_next_token(token)
                    .send();
                async move {
                    let page = crate::call::section(what, call).await?;
                    let rows = page
                        .items()
                        .iter()
                        .map(|s| {
                            let name = s.stage_name.clone().unwrap_or_default();
                            let base = endpoint.trim_end_matches('/');
                            Stage {
                                invoke_url: match (base.is_empty(), name.as_str()) {
                                    (true, _) => String::new(),
                                    (false, "$default") => base.to_string(),
                                    (false, _) => format!("{base}/{name}"),
                                },
                                name,
                                deployment_id: s.deployment_id.clone().unwrap_or_default(),
                                description: s.description.clone().unwrap_or_default(),
                                auto_deploy: s.auto_deploy,
                                created: utc(s.created_date.as_ref()),
                                last_updated: utc(s.last_updated_date.as_ref()),
                                ..Default::default()
                            }
                        })
                        .collect();
                    Ok((rows, page.next_token().map(str::to_string)))
                }
            })
            .await?;
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(rows)
    }

    async fn http_deployments(&self, api_id: &str) -> Section<Deployment> {
        let client = self.config.apigatewayv2_client();
        let what = "API Gateway GetDeployments";
        let mut rows: Vec<Deployment> =
            crate::pagination::every_page(what, PAGES, String::from, |token| {
                let call = client
                    .get_deployments()
                    .api_id(api_id)
                    .set_next_token(token)
                    .send();
                async move {
                    let page = crate::call::section(what, call).await?;
                    let rows = page
                        .items()
                        .iter()
                        .map(|d| Deployment {
                            id: d.deployment_id.clone().unwrap_or_default(),
                            description: d.description.clone().unwrap_or_default(),
                            created: utc(d.created_date.as_ref()),
                            auto_deployed: d.auto_deployed,
                            status: d
                                .deployment_status
                                .as_ref()
                                .map(|s| s.as_str().to_string())
                                .unwrap_or_default(),
                            status_message: d.deployment_status_message.clone().unwrap_or_default(),
                        })
                        .collect();
                    Ok((rows, page.next_token().map(str::to_string)))
                }
            })
            .await?;
        rows.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.id.cmp(&b.id)));
        Ok(rows)
    }

    async fn http_authorizers(&self, api_id: &str) -> Section<Authorizer> {
        let client = self.config.apigatewayv2_client();
        let what = "API Gateway GetAuthorizers";
        let mut rows: Vec<Authorizer> =
            crate::pagination::every_page(what, PAGES, String::from, |token| {
                let call = client
                    .get_authorizers()
                    .api_id(api_id)
                    .set_next_token(token)
                    .send();
                async move {
                    let page = crate::call::section(what, call).await?;
                    let rows = page
                        .items()
                        .iter()
                        .map(|a| Authorizer {
                            id: a.authorizer_id.clone().unwrap_or_default(),
                            name: a.name.clone().unwrap_or_default(),
                            kind: a
                                .authorizer_type
                                .as_ref()
                                .map(|t| t.as_str().to_string())
                                .unwrap_or_default(),
                            identity_source: a
                                .identity_source
                                .clone()
                                .unwrap_or_default()
                                .join(", "),
                            uri: a.authorizer_uri.clone().unwrap_or_default(),
                            ttl_seconds: a.authorizer_result_ttl_in_seconds,
                            providers: a
                                .jwt_configuration
                                .as_ref()
                                .and_then(|j| j.issuer.clone())
                                .unwrap_or_default(),
                        })
                        .collect();
                    Ok((rows, page.next_token().map(str::to_string)))
                }
            })
            .await?;
        rows.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(rows)
    }

    async fn http_integrations(&self, api_id: &str) -> Section<Integration> {
        let client = self.config.apigatewayv2_client();
        let what = "API Gateway GetIntegrations";
        let mut rows: Vec<Integration> =
            crate::pagination::every_page(what, PAGES, String::from, |token| {
                let call = client
                    .get_integrations()
                    .api_id(api_id)
                    .set_next_token(token)
                    .send();
                async move {
                    let page = crate::call::section(what, call).await?;
                    let rows = page
                        .items()
                        .iter()
                        .map(|i| Integration {
                            id: i.integration_id.clone().unwrap_or_default(),
                            kind: i
                                .integration_type
                                .as_ref()
                                .map(|t| t.as_str().to_string())
                                .unwrap_or_default(),
                            uri: i.integration_uri.clone().unwrap_or_default(),
                            method: i.integration_method.clone().unwrap_or_default(),
                            payload_format: i.payload_format_version.clone().unwrap_or_default(),
                            timeout_ms: i.timeout_in_millis,
                            connection_type: i
                                .connection_type
                                .as_ref()
                                .map(|t| t.as_str().to_string())
                                .unwrap_or_default(),
                            description: i.description.clone().unwrap_or_default(),
                        })
                        .collect();
                    Ok((rows, page.next_token().map(str::to_string)))
                }
            })
            .await?;
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(rows)
    }

    async fn http_models(&self, api_id: &str) -> Section<Model> {
        let client = self.config.apigatewayv2_client();
        let what = "API Gateway GetModels";
        let mut rows: Vec<Model> =
            crate::pagination::every_page(what, PAGES, String::from, |token| {
                let call = client
                    .get_models()
                    .api_id(api_id)
                    .set_next_token(token)
                    .send();
                async move {
                    let page = crate::call::section(what, call).await?;
                    let rows = page
                        .items()
                        .iter()
                        .map(|m| Model {
                            id: m.model_id.clone().unwrap_or_default(),
                            name: m.name.clone().unwrap_or_default(),
                            content_type: m.content_type.clone().unwrap_or_default(),
                            description: m.description.clone().unwrap_or_default(),
                        })
                        .collect();
                    Ok((rows, page.next_token().map(str::to_string)))
                }
            })
            .await?;
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(rows)
    }

    pub async fn list_routes(&self, api_id: &str) -> Result<Vec<Route>> {
        let v2_client = self.config.apigatewayv2_client();
        let mut routes = Vec::new();
        let mut next_token: Option<String> = None;

        loop {
            let mut request = v2_client.get_routes().api_id(api_id);
            if let Some(token) = next_token {
                request = request.next_token(token);
            }

            let response = request.send().await?;

            if let Some(items) = response.items {
                for route in items {
                    let route_id = route.route_id.unwrap_or_default();
                    let arn = format!(
                        "arn:aws:apigateway:{}::/apis/{}/routes/{}",
                        self.config.region, api_id, route_id
                    );
                    routes.push(Route {
                        route_id,
                        route_key: route.route_key.unwrap_or_default(),
                        target: route.target.unwrap_or_default(),
                        authorization_type: route
                            .authorization_type
                            .map(|t| format!("{:?}", t))
                            .unwrap_or_else(|| "NONE".to_string()),
                        api_key_required: route.api_key_required.unwrap_or(false),
                        arn,
                        authorizer_id: route.authorizer_id.unwrap_or_default(),
                        authorization_scopes: route.authorization_scopes.unwrap_or_default(),
                        operation_name: route.operation_name.unwrap_or_default(),
                        api_gateway_managed: route.api_gateway_managed,
                    });
                }
            }

            next_token = response.next_token;
            if next_token.is_none() {
                break;
            }
        }

        Ok(routes)
    }

    pub async fn list_resources(&self, api_id: &str) -> Result<Vec<Resource>> {
        let v1_client = self.config.apigateway_client();
        let region = &self.config.region;
        let mut resources = Vec::new();
        let mut position: Option<String> = None;

        loop {
            let mut request = v1_client.get_resources().rest_api_id(api_id);
            if let Some(pos) = position {
                request = request.position(pos);
            }

            let response = request.send().await?;

            if let Some(items) = response.items {
                for resource in items {
                    let methods = resource
                        .resource_methods
                        .map(|m| m.keys().map(|k| k.to_string()).collect())
                        .unwrap_or_default();

                    let path = resource.path.unwrap_or_default();
                    let display = if path == "/" {
                        "/".to_string()
                    } else {
                        path.rsplit('/')
                            .next()
                            .map(|s| format!("/{}", s))
                            .unwrap_or(path.clone())
                    };

                    let arn = format!(
                        "arn:aws:apigateway:{}::/restapis/{}/resources/{}",
                        region,
                        api_id,
                        resource.id.as_ref().unwrap_or(&String::new())
                    );

                    resources.push(Resource {
                        id: resource.id.unwrap_or_default(),
                        path,
                        parent_id: resource.parent_id,
                        methods,
                        display_name: display,
                        arn,
                    });
                }
            }

            position = response.position;
            if position.is_none() {
                break;
            }
        }

        Ok(resources)
    }
}

#[cfg(test)]
mod tests;
