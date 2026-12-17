//! AppSync › APIs: the AWS AppSync GraphQL and merged APIs of the Region on
//! the shared spec table, then one API with its Details and its Data
//! sources, Functions and Tags tabs. Enter opens an API; one read fills the
//! page, its data sources and functions failing on their own, see
//! `rusticity_core::appsync::ApiDetail`. An API goes by its ID, as one
//! opened from its ARN does. No API key, schema or resolver is read and
//! nothing is changed. The list and page behavior is shared, see
//! `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::CyclicEnum,
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    spec_table::{Keys, Spec, Table, Texts},
    ui::{flag, number, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::finder::ResourceKind;
use rusticity_core::{
    appsync::{Api, ApiDetail, DataSource, Function},
    AppSyncClient, AwsConfig,
};

/// How the console names an API type.
fn api_type(raw: &str) -> String {
    match raw {
        "GRAPHQL" => "GraphQL".into(),
        "MERGED" => "Merged".into(),
        other => words::sentence(other),
    }
}

/// How the console names an authentication type.
fn authentication(raw: &str) -> String {
    match raw {
        "API_KEY" => "API key".into(),
        "AWS_IAM" => "AWS Identity and Access Management (IAM)".into(),
        "AMAZON_COGNITO_USER_POOLS" => "Amazon Cognito user pool".into(),
        "OPENID_CONNECT" => "OpenID Connect".into(),
        "AWS_LAMBDA" => "AWS Lambda".into(),
        other => words::sentence(other),
    }
}

/// How the console names a data source type.
fn source_type(raw: &str) -> String {
    match raw {
        "AWS_LAMBDA" => "AWS Lambda function".into(),
        "AMAZON_DYNAMODB" => "Amazon DynamoDB table".into(),
        "AMAZON_OPENSEARCH_SERVICE" => "Amazon OpenSearch Service domain".into(),
        "AMAZON_ELASTICSEARCH" => "Amazon Elasticsearch Service domain".into(),
        "RELATIONAL_DATABASE" => "Relational database".into(),
        "HTTP" => "HTTP endpoint".into(),
        "AMAZON_EVENTBRIDGE" => "Amazon EventBridge bus".into(),
        "NONE" => "None".into(),
        other => words::sentence(other),
    }
}

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Api> = &[
    ("Name", |a| a.name.clone()),
    ("API ID", |a| a.id.clone()),
    ("API type", |a| api_type(&a.api_type)),
    ("Authentication type", |a| authentication(&a.authentication)),
    ("Visibility", |a| words::sentence(&a.visibility)),
    ("ARN", |a| a.arn.clone()),
];

/// The columns shown until Preferences changes them.
const SHOWN: &[&str] = &[
    "Name",
    "API ID",
    "API type",
    "Authentication type",
    "Visibility",
];

/// The Data sources columns.
pub(crate) const DATA_SOURCE_COLUMNS: Spec<DataSource> = &[
    ("Name", |d| d.name.clone()),
    ("Type", |d| source_type(&d.source_type)),
    ("Resource", |d| d.resource.clone()),
    ("Service role", |d| d.service_role.clone()),
];

/// The Functions columns.
pub(crate) const FUNCTION_COLUMNS: Spec<Function> = &[
    ("Name", |f| f.name.clone()),
    ("Data source", |f| f.data_source.clone()),
    ("Runtime", |f| f.runtime.clone()),
];

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    DataSources,
    Functions,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::DataSources, Self::Functions, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Data sources", "Functions", "Tags"];
}

/// The tables of an entered API.
pub struct Tables {
    pub tab: Tab,
    pub(crate) data_sources: Table<DataSource>,
    pub(crate) functions: Table<Function>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered API.
pub type View = page::View<Tables>;
/// Embedded at `app.appsync_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Api;
    type Detail = ApiDetail;

    const SERVICE: Service = Service::AppSyncApis;
    const ROOT: &'static str = "AppSync";
    const LIST_KEY: &'static str = "inventory:appsync-apis";
    const READ_PREFIX: &'static str = "appsync";
    const KIND: &'static str = "api";
    const TITLE: &'static str = "APIs";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "APIs",
        placeholder: "Search APIs",
        no_items: "No AppSync APIs in this Region.",
    };
    const LIST_READ: &'static str = "AppSync APIs read";
    const PAGE_READ: &'static str = "AppSync API read failed";
    const FINDER: Option<ResourceKind> = Some(ResourceKind::AppSyncApi);

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Api>) -> String {
        let route = match entered {
            Some(a) => format!("/{}/v1/home", component(&a.id)),
            None => "/apis".into(),
        };
        ConsoleUrl::regional(region, "/appsync/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.appsync_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.appsync_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, appsync_state, selected)
    }

    fn list_table() -> Table<Api> {
        list::table(COLUMNS, SHOWN, "Name")
    }

    /// The API ID, as every call and an API opened from its ARN name it.
    fn id(row: &Api) -> &str {
        &row.id
    }

    fn label(row: &Api) -> String {
        row.name.clone()
    }

    fn arn(row: &Api) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Api>> {
        AppSyncClient::new(config).list_apis().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Api,
    ) -> impl std::future::Future<Output = anyhow::Result<ApiDetail>> + Send + 'static {
        let id = row.id.clone();
        async move { AppSyncClient::new(config).api_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            data_sources: Table::new(DATA_SOURCE_COLUMNS),
            functions: Table::new(FUNCTION_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.data_sources.clear();
        self.functions.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &ApiDetail) {
        self.data_sources.rows.items = page::lazy_rows(&d.data_sources).into();
        self.functions.rows.items = page::lazy_rows(&d.functions).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::DataSources => data_sources,
        Tab::Functions => functions,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a ApiDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::DataSources => page::lazy_error(&d.data_sources),
            Tab::Functions => page::lazy_error(&d.functions),
            Tab::Tags => None,
        };
        error.map(String::as_str)
    }

    /// Data sources and Functions each read the first time they are shown; Tags come with the API.
    fn read_tab(
        config: &AwsConfig,
        row: &Api,
        d: &ApiDetail,
        tab: usize,
    ) -> Option<page::TabRead<ApiDetail>> {
        let c = AppSyncClient::new(config.clone());
        let id = row.id.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::DataSources if d.data_sources.is_none() => {
                page::tab_read(async move { c.data_sources(&id).await }, |d, rows| {
                    d.data_sources = Some(rows)
                })
            }
            Tab::Functions if d.functions.is_none() => {
                page::tab_read(async move { c.functions(&id).await }, |d, rows| {
                    d.functions = Some(rows)
                })
            }
            _ => return None,
        })
    }

    fn fields(
        source: &Api,
        detail: Option<&ApiDetail>,
        status: ReadStatus,
    ) -> Vec<(&'static str, String)> {
        fields(source, detail, status)
    }

    fn render(
        &self,
        frame: &mut Frame,
        app: &App,
        status: ReadStatus,
        error: Option<&str>,
        section: Option<&str>,
        area: Rect,
    ) {
        match self.tab {
            Tab::DataSources => {
                let texts = Texts {
                    title: "Data sources",
                    placeholder: "Filter data sources",
                    no_items: "This API has no data sources.",
                };
                let table = &self.data_sources;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Functions => {
                let texts = Texts {
                    title: "Functions",
                    placeholder: "Filter functions",
                    no_items: "This API has no functions.",
                };
                let table = &self.functions;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this API.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane. The name comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &Api,
    detail: Option<&ApiDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&ApiDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("API name", value(&source.name)),
        ("API ID", f(|d| d.api.id.clone())),
        ("ARN", f(|d| d.api.arn.clone())),
        ("API type", f(|d| api_type(&d.api.api_type))),
        ("Visibility", f(|d| words::sentence(&d.api.visibility))),
        ("GraphQL endpoint", f(|d| d.graphql_endpoint.clone())),
        ("Real-time endpoint", f(|d| d.realtime_endpoint.clone())),
        (
            "Default authentication mode",
            f(|d| authentication(&d.api.authentication)),
        ),
        (
            "Additional authentication modes",
            f(|d| {
                let modes: Vec<String> = d
                    .additional_authentication
                    .iter()
                    .map(|m| authentication(m))
                    .collect();
                modes.join(", ")
            }),
        ),
        ("Log level", f(|d| words::sentence(&d.log_level))),
        ("CloudWatch Logs role", f(|d| d.log_role.clone())),
        (
            "Include verbose content",
            f(|d| flag::yes_no(d.exclude_verbose_content.map(|x| !x))),
        ),
        ("X-Ray tracing", f(|d| flag::enabled(d.xray))),
        ("Web ACL", f(|d| d.web_acl.clone())),
        ("Owner", f(|d| d.owner.clone())),
        ("Owner contact", f(|d| d.owner_contact.clone())),
        ("Introspection", f(|d| words::sentence(&d.introspection))),
        (
            "Query depth limit",
            f(|d| number::count(d.query_depth_limit)),
        ),
        (
            "Resolver count limit",
            f(|d| number::count(d.resolver_count_limit)),
        ),
        (
            "Merged API execution role",
            f(|d| d.merged_api_role.clone()),
        ),
    ]
}

#[cfg(test)]
mod tests;
