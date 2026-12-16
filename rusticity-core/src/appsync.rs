//! Read-only AWS AppSync GraphQL and merged APIs, as the console APIs list
//! and API page show them: ListGraphqlApis, every page; then one API with
//! GetGraphqlApi, its data sources (ListDataSources) and its functions
//! (ListFunctions), each failing on its own. No API key, schema, resolver
//! or template is read, and nothing is ever created, changed or deleted.
use crate::call::{bounded, section};
use crate::config::AwsConfig;
use crate::pagination::every_page;
use crate::text::text;
use anyhow::{anyhow, Result};
use aws_sdk_appsync::types::{
    AuthenticationType, DataSource as SdkDataSource, GraphqlApi, LambdaAuthorizerConfig,
};

/// The pages read before a list stops.
const PAGES: usize = 100;

/// One API, as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Api {
    pub name: String,
    pub id: String,
    pub arn: String,
    /// `GRAPHQL` or `MERGED`.
    pub api_type: String,
    /// `API_KEY`, `AWS_IAM`, `AMAZON_COGNITO_USER_POOLS`, `OPENID_CONNECT`
    /// or `AWS_LAMBDA`.
    pub authentication: String,
    /// `GLOBAL` or `PRIVATE`.
    pub visibility: String,
}

/// One data source of an API.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataSource {
    pub name: String,
    /// `AWS_LAMBDA`, `AMAZON_DYNAMODB`, `AMAZON_OPENSEARCH_SERVICE`,
    /// `AMAZON_ELASTICSEARCH`, `RELATIONAL_DATABASE`, `HTTP`,
    /// `AMAZON_EVENTBRIDGE` or `NONE`.
    pub source_type: String,
    /// What the source points at: a function ARN, a table name, a domain
    /// endpoint, a cluster identifier, an endpoint URL or a bus ARN.
    pub resource: String,
    /// The ARN of what the source points at when the API names one or it
    /// follows from the name; empty otherwise.
    pub resource_arn: String,
    pub service_role: String,
    pub description: String,
}

/// One function of an API.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Function {
    pub name: String,
    pub data_source: String,
    /// `APPSYNC_JS 1.0.0`; empty for a mapping template function.
    pub runtime: String,
}

/// The page of one API.
#[derive(Debug, Clone, PartialEq)]
pub struct ApiDetail {
    pub api: Api,
    /// `https://….appsync-api.us-east-1.amazonaws.com/graphql`.
    pub graphql_endpoint: String,
    /// `wss://….appsync-realtime-api.us-east-1.amazonaws.com/graphql`.
    pub realtime_endpoint: String,
    /// The extra authentication types, in the order returned.
    pub additional_authentication: Vec<String>,
    /// `NONE`, `ERROR`, `ALL`, `INFO`, `DEBUG`; empty when not returned.
    pub log_level: String,
    pub log_role: String,
    pub exclude_verbose_content: Option<bool>,
    pub xray: Option<bool>,
    pub web_acl: String,
    pub owner: String,
    pub owner_contact: String,
    /// `ENABLED` or `DISABLED`; empty when not returned.
    pub introspection: String,
    /// Zero is not set.
    pub query_depth_limit: Option<i32>,
    pub resolver_count_limit: Option<i32>,
    /// The role a merged API runs with.
    pub merged_api_role: String,
    /// The Cognito user pools of every authentication mode, as ARNs.
    pub user_pools: Vec<String>,
    /// The Lambda authorizer ARNs of every authentication mode.
    pub authorizers: Vec<String>,
    /// Sorted by key; from GetGraphqlApi itself.
    pub tags: Vec<(String, String)>,
    /// By name; the error alone when the read failed.
    pub data_sources: std::result::Result<Vec<DataSource>, String>,
    /// By name; the error alone when the read failed.
    pub functions: std::result::Result<Vec<Function>, String>,
}

/// `authentication` of an API, or of one of its additional providers.
fn auth(t: Option<&AuthenticationType>) -> String {
    text(t.map(|t| t.as_str()))
}

fn api(a: &GraphqlApi) -> Api {
    Api {
        name: text(a.name()),
        id: text(a.api_id()),
        arn: text(a.arn()),
        api_type: text(a.api_type().map(|t| t.as_str())),
        authentication: auth(a.authentication_type()),
        visibility: text(a.visibility().map(|v| v.as_str())),
    }
}

/// `Some(n)` for a limit set; the SDK reads one not returned as zero.
fn limit(n: i32) -> Option<i32> {
    (n != 0).then_some(n)
}

fn authorizer(c: Option<&LambdaAuthorizerConfig>) -> Option<String> {
    c.map(|c| c.authorizer_uri().to_string())
        .filter(|u| u.starts_with("arn:"))
}

/// The page fields GetGraphqlApi returns; the tab reads stay empty.
fn detail(a: &GraphqlApi, config: &AwsConfig) -> ApiDetail {
    let uri = |key: &str| text(a.uris().and_then(|u| u.get(key)).map(String::as_str));
    let mut user_pools = Vec::new();
    let mut authorizers: Vec<String> = authorizer(a.lambda_authorizer_config())
        .into_iter()
        .collect();
    let pool = |id: &str, region: &str| {
        let region = if region.is_empty() {
            &config.region
        } else {
            region
        };
        match id {
            "" => String::new(),
            id => crate::arn::format(config, "cognito-idp", region, &format!("userpool/{id}")),
        }
    };
    if let Some(p) = a.user_pool_config() {
        user_pools.push(pool(p.user_pool_id(), p.aws_region()));
    }
    for extra in a.additional_authentication_providers() {
        if let Some(p) = extra.user_pool_config() {
            user_pools.push(pool(p.user_pool_id(), p.aws_region()));
        }
        authorizers.extend(authorizer(extra.lambda_authorizer_config()));
    }
    user_pools.retain(|p| !p.is_empty());
    let log = a.log_config();
    ApiDetail {
        api: api(a),
        graphql_endpoint: uri("GRAPHQL"),
        realtime_endpoint: uri("REALTIME"),
        additional_authentication: a
            .additional_authentication_providers()
            .iter()
            .map(|p| auth(p.authentication_type()))
            .collect(),
        log_level: text(log.map(|l| l.field_log_level().as_str())),
        log_role: text(log.map(|l| l.cloud_watch_logs_role_arn())),
        exclude_verbose_content: log.map(|l| l.exclude_verbose_content()),
        xray: Some(a.xray_enabled()),
        web_acl: text(a.waf_web_acl_arn()),
        owner: text(a.owner()),
        owner_contact: text(a.owner_contact()),
        introspection: text(a.introspection_config().map(|i| i.as_str())),
        query_depth_limit: limit(a.query_depth_limit()),
        resolver_count_limit: limit(a.resolver_count_limit()),
        merged_api_role: text(a.merged_api_execution_role_arn()),
        user_pools,
        authorizers,
        tags: crate::tags::sorted(a.tags().into_iter().flatten()),
        data_sources: Ok(Vec::new()),
        functions: Ok(Vec::new()),
    }
}

/// What a data source points at, and the ARN of it when it has one.
fn target(config: &AwsConfig, d: &SdkDataSource) -> (String, String) {
    if let Some(c) = d.lambda_config() {
        let arn = c.lambda_function_arn().to_string();
        return (arn.clone(), arn);
    }
    if let Some(c) = d.dynamodb_config() {
        let name = c.table_name();
        let region = match c.aws_region() {
            "" => &config.region,
            region => region,
        };
        let arn = if name.is_empty() || config.account_id.is_empty() {
            String::new()
        } else {
            crate::arn::format(config, "dynamodb", region, &format!("table/{name}"))
        };
        return (name.to_string(), arn);
    }
    if let Some(c) = d.open_search_service_config() {
        return (c.endpoint().to_string(), String::new());
    }
    if let Some(c) = d.elasticsearch_config() {
        return (c.endpoint().to_string(), String::new());
    }
    if let Some(c) = d
        .relational_database_config()
        .and_then(|r| r.rds_http_endpoint_config())
    {
        let id = text(c.db_cluster_identifier());
        let region = match c.aws_region() {
            Some(r) if !r.is_empty() => r,
            _ => &config.region,
        };
        let arn = if id.is_empty() || config.account_id.is_empty() {
            String::new()
        } else {
            crate::arn::format(config, "rds", region, &format!("cluster:{id}"))
        };
        return (id, arn);
    }
    if let Some(c) = d.http_config() {
        return (text(c.endpoint()), String::new());
    }
    if let Some(c) = d.event_bridge_config() {
        let arn = c.event_bus_arn().to_string();
        return (arn.clone(), arn);
    }
    (String::new(), String::new())
}

pub struct AppSyncClient {
    config: AwsConfig,
}

impl AppSyncClient {
    pub fn new(config: AwsConfig) -> Self {
        Self { config }
    }

    /// Every API of the Region, by name.
    pub async fn list_apis(&self) -> Result<Vec<Api>> {
        let client = self.config.appsync_client();
        let what = "AppSync ListGraphqlApis";
        let mut apis: Vec<Api> = every_page(what, PAGES, anyhow::Error::msg, |token| {
            let call = client.list_graphql_apis().set_next_token(token).send();
            async move {
                let page = bounded(what, call).await?;
                let rows = page.graphql_apis().iter().map(api).collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        apis.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(apis)
    }

    /// The API `id` alone, with no tab read.
    async fn api(&self, id: &str) -> Result<ApiDetail> {
        let call = self
            .config
            .appsync_client()
            .get_graphql_api()
            .api_id(id)
            .send();
        let out = bounded("AppSync GetGraphqlApi", call).await?;
        out.graphql_api()
            .filter(|a| !a.api_id().unwrap_or_default().is_empty())
            .map(|a| detail(a, &self.config))
            .ok_or_else(|| anyhow!("AppSync API not found or not accessible: {id}"))
    }

    /// What the API `id` runs with and calls: its data sources' resources
    /// and roles, its web ACL, log role, merged API role, Cognito user
    /// pools and Lambda authorizers, as ARNs only.
    pub async fn references(&self, id: &str) -> Result<(ApiDetail, Vec<String>)> {
        let d = self.api(id).await?;
        let sources = self.data_sources(id).await.map_err(|e| anyhow!(e))?;
        let mut arns = vec![
            d.web_acl.clone(),
            d.log_role.clone(),
            d.merged_api_role.clone(),
        ];
        arns.extend(d.user_pools.iter().cloned());
        arns.extend(d.authorizers.iter().cloned());
        for s in sources {
            arns.push(s.resource_arn);
            arns.push(s.service_role);
        }
        arns.retain(|a| !a.is_empty());
        Ok((d, arns))
    }

    /// The page of the API `id`: the API, then its data sources and
    /// functions at once.
    pub async fn api_details(&self, id: &str) -> Result<ApiDetail> {
        let mut d = self.api(id).await?;
        let (sources, functions) = tokio::join!(self.data_sources(id), self.functions(id));
        d.data_sources = sources;
        d.functions = functions;
        Ok(d)
    }

    async fn data_sources(&self, id: &str) -> std::result::Result<Vec<DataSource>, String> {
        let client = self.config.appsync_client();
        let what = "AppSync ListDataSources";
        let mut rows: Vec<DataSource> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_data_sources()
                .api_id(id)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .data_sources()
                    .iter()
                    .map(|d| {
                        let (resource, resource_arn) = target(&self.config, d);
                        DataSource {
                            name: text(d.name()),
                            source_type: text(d.r#type().map(|t| t.as_str())),
                            resource,
                            resource_arn,
                            service_role: text(d.service_role_arn()),
                            description: text(d.description()),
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

    async fn functions(&self, id: &str) -> std::result::Result<Vec<Function>, String> {
        let client = self.config.appsync_client();
        let what = "AppSync ListFunctions";
        let mut rows: Vec<Function> = every_page(what, PAGES, String::from, |token| {
            let call = client
                .list_functions()
                .api_id(id)
                .set_next_token(token)
                .send();
            async move {
                let page = section(what, call).await?;
                let rows = page
                    .functions()
                    .iter()
                    .map(|f| Function {
                        name: text(f.name()),
                        data_source: text(f.data_source_name()),
                        runtime: f
                            .runtime()
                            .map(|r| format!("{} {}", r.name().as_str(), r.runtime_version()))
                            .unwrap_or_default(),
                    })
                    .collect();
                Ok((rows, page.next_token().map(str::to_string)))
            }
        })
        .await?;
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(rows)
    }
}

#[cfg(test)]
mod tests;
