//! Resource Explorer › Resources: the console Resource search page, with a
//! view of the Region (its default view unless one is chosen). Read-only.
//!
//! The query string is passed as typed; Resource Explorer parses keywords and
//! filters (`service:`, `region:`, `tag:` and the rest). Search returns at
//! most 1,000 resources; `complete` says whether the view holds more. A query
//! of filters only (or none) is listed with ListResources instead, which
//! pages past 1,000, up to `LIST_LIMIT`.
use crate::config::AwsConfig;
use anyhow::Result;
use aws_sdk_resourceexplorer2::types::{Resource as SdkResource, SearchFilter};
use aws_smithy_types::Document;

/// The most resources one Search returns.
pub const RESULT_LIMIT: usize = 1000;
const PAGE_SIZE: i32 = 1000;
/// The most resources a filter-only query lists.
pub const LIST_LIMIT: usize = 10_000;
/// ListResources returns no next page when asked for 1,000 at a time.
const LIST_PAGE_SIZE: i32 = 500;

/// The filter prefixes of the query syntax; a query of these only can be
/// listed with ListResources.
const FILTER_PREFIXES: &[&str] = &[
    "accountid",
    "application",
    "id",
    "region",
    "resourcetype",
    "resourcetype.supports",
    "service",
    "tag",
    "tag.key",
    "tag.value",
];

/// One resource found, as the console results list it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExplorerResource {
    pub arn: String,
    /// The resource ID from the ARN, such as `i-0123456789abcdef0`.
    pub identifier: String,
    /// Such as `ec2`.
    pub service: String,
    /// Such as `ec2:instance`.
    pub resource_type: String,
    /// A Region code, or `global`.
    pub region: String,
    pub owner_account: String,
    /// The name of the application in the `awsApplication` tag.
    pub application: String,
    /// `None` when the view does not include tags; sorted by key.
    pub tags: Option<Vec<(String, String)>>,
    pub last_reported_at: String,
}

/// One view of the Region.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExplorerView {
    pub arn: String,
    /// Such as `all-resources`, from the ARN.
    pub name: String,
    /// The default view of the Region.
    pub default: bool,
}

/// The results of one search.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResourceSearch {
    pub resources: Vec<ExplorerResource>,
    /// False when the view holds more matches than were returned.
    pub complete: bool,
    /// The view that answered, when the service names it.
    pub view_arn: String,
    /// ListResources answered: the query has filters only.
    pub listed: bool,
    /// Every view of the Region, sorted by name.
    pub views: Vec<ExplorerView>,
    /// Why the views could not be listed; the results still show.
    pub views_error: Option<String>,
}

/// `all-resources` from `arn:aws:resource-explorer-2:r:a:view/all-resources/1a2b`.
pub fn view_name(arn: &str) -> String {
    arn.split_once(":view/")
        .and_then(|(_, rest)| rest.split('/').next())
        .filter(|name| !name.is_empty())
        .unwrap_or(arn)
        .to_string()
}

/// The words of a query, keeping a double-quoted phrase as one word.
fn words(query: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in query.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                word.push(c);
            }
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// True when every word is a filter such as `service:ec2` or `-tag:none`,
/// with no free-text keyword; an empty query lists the whole view.
pub fn filter_only(query: &str) -> bool {
    words(query).iter().all(|word| {
        let word = word.strip_prefix('-').unwrap_or(word);
        word.split_once(':').is_some_and(|(prefix, value)| {
            !value.is_empty() && FILTER_PREFIXES.contains(&prefix.to_ascii_lowercase().as_str())
        })
    })
}

/// `i-0abc` from `arn:aws:ec2:r:a:instance/i-0abc`, `orders` from
/// `arn:aws:lambda:r:a:function:orders`, the name of an S3 bucket.
pub fn identifier_from_arn(arn: &str) -> String {
    let resource = arn
        .splitn(6, ':')
        .nth(5)
        .unwrap_or_default()
        .trim_start_matches('/');
    match resource.find(['/', ':']) {
        Some(at) => resource[at + 1..].to_string(),
        None => resource.to_string(),
    }
}

/// `MyApp` from `arn:aws:resource-groups:r:a:group/MyApp/0abc`; any other
/// value as it is.
fn application_name(value: &str) -> String {
    value
        .split_once(":group/")
        .and_then(|(_, rest)| rest.split('/').next())
        .filter(|name| !name.is_empty())
        .unwrap_or(value)
        .to_string()
}

fn text(document: &Document) -> Option<&str> {
    match document {
        Document::String(s) => Some(s),
        _ => None,
    }
}

/// The `tags` property: a list of `{"Key": .., "Value": ..}`.
fn tags_from(data: &Document) -> Vec<(String, String)> {
    let Document::Array(items) = data else {
        return Vec::new();
    };
    let mut tags: Vec<(String, String)> = items
        .iter()
        .filter_map(|item| {
            let Document::Object(map) = item else {
                return None;
            };
            let key = map.get("Key").and_then(text)?;
            let value = map.get("Value").and_then(text).unwrap_or_default();
            Some((key.to_string(), value.to_string()))
        })
        .collect();
    tags.sort();
    tags
}

impl ExplorerResource {
    fn from_sdk(resource: &SdkResource) -> Option<Self> {
        let arn = resource.arn().filter(|arn| !arn.is_empty())?;
        let tags = resource
            .properties()
            .iter()
            .find(|p| p.name() == Some("tags"))
            .map(|p| p.data().map(tags_from).unwrap_or_default());
        let application = tags
            .iter()
            .flatten()
            .find(|(key, _)| key == "awsApplication")
            .map(|(_, value)| application_name(value))
            .unwrap_or_default();
        Some(Self {
            arn: arn.to_string(),
            identifier: identifier_from_arn(arn),
            service: resource.service().unwrap_or_default().into(),
            resource_type: resource.resource_type().unwrap_or_default().into(),
            region: resource.region().unwrap_or_default().into(),
            owner_account: resource.owning_account_id().unwrap_or_default().into(),
            application,
            tags,
            last_reported_at: resource
                .last_reported_at()
                .and_then(|t| t.fmt(aws_smithy_types::date_time::Format::DateTime).ok())
                .unwrap_or_default(),
        })
    }
}

/// Find the resources of `query` in `view` (None: the default view of the
/// Region), and list the views of the Region. A filter-only query is listed
/// with ListResources, past 1,000 resources; ListResources rejecting the
/// filters falls back to Search. A failed views read leaves the results.
pub async fn search(config: &AwsConfig, query: &str, view: Option<&str>) -> Result<ResourceSearch> {
    let resources = async {
        if filter_only(query) {
            match list(config, query, view).await {
                Err(error) if is_validation(&error) => run_search(config, query, view).await,
                result => result,
            }
        } else {
            run_search(config, query, view).await
        }
    };
    let (found, views) = tokio::join!(resources, views(config));
    let mut found = found?;
    match views {
        Ok(views) => found.views = views,
        Err(error) => found.views_error = Some(format!("{error:#}")),
    }
    Ok(found)
}

fn is_validation(error: &anyhow::Error) -> bool {
    use aws_sdk_resourceexplorer2::{
        error::SdkError, operation::list_resources::ListResourcesError,
    };
    error
        .downcast_ref::<SdkError<ListResourcesError>>()
        .and_then(|e| e.as_service_error())
        .is_some_and(|e| e.is_validation_exception())
}

/// Every view of the Region, the default one marked, sorted by name.
async fn views(config: &AwsConfig) -> Result<Vec<ExplorerView>> {
    let client = config.resource_explorer_client();
    let arns = async {
        let mut arns = Vec::new();
        let mut pages = client.list_views().into_paginator().send();
        while let Some(page) = pages.next().await {
            arns.extend(page?.views().iter().cloned());
        }
        anyhow::Ok(arns)
    };
    let (arns, default) = tokio::join!(arns, client.get_default_view().send());
    // No default view, or no permission to read it: no view is marked.
    let default = default.ok().and_then(|d| d.view_arn().map(str::to_owned));
    let mut views: Vec<ExplorerView> = arns?
        .into_iter()
        .map(|arn| ExplorerView {
            name: view_name(&arn),
            default: default.as_deref() == Some(arn.as_str()),
            arn,
        })
        .collect();
    views.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.arn.cmp(&b.arn)));
    Ok(views)
}

/// ListResources with `query` as its filters, across pages, up to the limit.
async fn list(config: &AwsConfig, query: &str, view: Option<&str>) -> Result<ResourceSearch> {
    let client = config.resource_explorer_client();
    let filters = (!query.trim().is_empty())
        .then(|| SearchFilter::builder().filter_string(query).build())
        .transpose()?;
    let mut found = ResourceSearch {
        complete: true,
        listed: true,
        ..Default::default()
    };
    let mut token: Option<String> = None;
    loop {
        let page = client
            .list_resources()
            .set_filters(filters.clone())
            .set_view_arn(view.map(str::to_owned))
            .max_results(LIST_PAGE_SIZE)
            .set_next_token(token.clone())
            .send()
            .await?;
        if let Some(view) = page.view_arn() {
            found.view_arn = view.to_string();
        }
        found.resources.extend(
            page.resources()
                .iter()
                .filter_map(ExplorerResource::from_sdk),
        );
        let next = page
            .next_token()
            .filter(|t| !t.is_empty())
            .map(str::to_owned);
        match next {
            None => break,
            Some(next) if found.resources.len() >= LIST_LIMIT || token.as_ref() == Some(&next) => {
                found.complete = false;
                break;
            }
            Some(next) => token = Some(next),
        }
    }
    if found.resources.len() > LIST_LIMIT {
        found.resources.truncate(LIST_LIMIT);
        found.complete = false;
    }
    Ok(found)
}

/// Search `view` with `query`, up to 1,000 resources.
async fn run_search(config: &AwsConfig, query: &str, view: Option<&str>) -> Result<ResourceSearch> {
    let client = config.resource_explorer_client();
    let mut found = ResourceSearch {
        complete: true,
        ..Default::default()
    };
    let mut token: Option<String> = None;
    loop {
        let page = client
            .search()
            .query_string(query)
            .set_view_arn(view.map(str::to_owned))
            .max_results(PAGE_SIZE)
            .set_next_token(token.clone())
            .send()
            .await?;
        if let Some(view) = page.view_arn() {
            found.view_arn = view.to_string();
        }
        if page.count().is_some_and(|c| c.complete() == Some(false)) {
            found.complete = false;
        }
        found.resources.extend(
            page.resources()
                .iter()
                .filter_map(ExplorerResource::from_sdk),
        );
        let next = page
            .next_token()
            .filter(|t| !t.is_empty())
            .map(str::to_owned);
        match next {
            None => break,
            Some(next)
                if found.resources.len() >= RESULT_LIMIT || token.as_ref() == Some(&next) =>
            {
                found.complete = false;
                break;
            }
            Some(next) => token = Some(next),
        }
    }
    if found.resources.len() > RESULT_LIMIT {
        found.resources.truncate(RESULT_LIMIT);
        found.complete = false;
    }
    Ok(found)
}

#[cfg(test)]
mod tests;
