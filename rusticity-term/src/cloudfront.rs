//! CloudFront › Distributions: the distributions of the account on the
//! shared spec table, then one distribution with its Details and its console
//! tabs: Origins, Behaviors, Error pages and Tags. Enter opens a
//! distribution, and on Origins the bucket of an S3 or website origin; one
//! read fills the page, the tags failing on their own, see
//! `rusticity_core::cloudfront::DistributionDetail`. No origin custom header
//! is ever shown. CloudFront is global: every Region lists the same
//! distributions, and the console links and CLI commands name no Region.
//! The list and page behavior is shared, see `crate::vpc::page`.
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
    finder::navigation::{openable, service},
    keymap::Action,
    spec_table::{AnyTable, Keys, Spec, Table, Texts},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    cloudfront::{Behavior, DistributionDetail, ErrorPage, Origin},
    finder::Resource,
    AwsConfig, CloudFrontClient, Distribution,
};

/// The console columns: those it shows first, then more from the summary.
pub(crate) const COLUMNS: Spec<Distribution> = &[
    ("ID", |d| d.id.clone()),
    ("Description", |d| d.comment.clone()),
    ("Domain name", |d| d.domain_name.clone()),
    ("Alternate domain names", |d| d.aliases.join(", ")),
    ("Origins", |d| d.origins.join(", ")),
    ("Status", status),
    ("Last modified", last_modified),
    ("ARN", |d| d.arn.clone()),
    ("Price class", |d| price_class(&d.price_class)),
    ("HTTP version", |d| http_version(&d.http_version)),
    ("IPv6", |d| on_off(d.ipv6, &d.id)),
    ("Custom SSL certificate", |d| d.certificate.clone()),
    ("Web ACL", |d| d.web_acl.clone()),
    ("Staging", |d| {
        crate::ui::flag::yes_no((!d.id.is_empty()).then_some(d.staging))
    }),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "ID",
    "Description",
    "Domain name",
    "Alternate domain names",
    "Origins",
    "Status",
    "Last modified",
];

/// The Origins columns, in console order.
pub(crate) const ORIGIN_COLUMNS: Spec<Origin> = &[
    ("Origin name", |o| o.name.clone()),
    ("Origin domain", |o| o.domain_name.clone()),
    ("Origin path", |o| o.path.clone()),
    ("Origin type", |o| o.kind.clone()),
    ("Origin access", |o| o.access_control.clone()),
    ("Origin Shield region", |o| o.shield_region.clone()),
    ("Protocol", |o| protocol(&o.protocol)),
    ("Opens in", |o| {
        let view = origin_target(o, "aws").map(|r| service(r.kind).name().to_string());
        view.unwrap_or_default()
    }),
];

/// The bucket an S3 or website origin opens in, in `partition`.
fn origin_target(origin: &Origin, partition: &str) -> Option<Resource> {
    let bucket = origin.bucket()?;
    openable(&format!("arn:{partition}:s3:::{bucket}"))
}

/// The Behaviors columns, in console order. The policies by ID: their names
/// need reads of their own.
pub(crate) const BEHAVIOR_COLUMNS: Spec<Behavior> = &[
    ("Precedence", |b| b.precedence.to_string()),
    ("Path pattern", |b| {
        if b.path_pattern.is_empty() {
            "Default (*)".into()
        } else {
            b.path_pattern.clone()
        }
    }),
    ("Origin or origin group", |b| b.origin.clone()),
    ("Viewer protocol policy", |b| {
        viewer_protocol(&b.viewer_protocol)
    }),
    ("Cache policy ID", |b| b.cache_policy.clone()),
    ("Origin request policy ID", |b| {
        b.origin_request_policy.clone()
    }),
    ("Response headers policy ID", |b| {
        b.response_headers_policy.clone()
    }),
];

/// The Error pages columns, in console order.
pub(crate) const ERROR_COLUMNS: Spec<ErrorPage> = &[
    ("HTTP error code", |e| e.error_code.to_string()),
    ("Response page path", |e| e.response_page_path.clone()),
    ("HTTP response code", |e| e.response_code.clone()),
    ("Error caching minimum TTL (seconds)", |e| {
        crate::ui::number::count(e.min_ttl)
    }),
];

/// Whether it takes requests; nothing for a row not read.
fn status(d: &Distribution) -> String {
    on_off(d.enabled, &d.id)
}

/// `Enabled` or `Disabled`; empty for a row that was not read.
fn on_off(on: bool, id: &str) -> String {
    crate::ui::flag::enabled((!id.is_empty()).then_some(on))
}

/// Deploying while a change goes out to the edge, as the console shows it.
fn last_modified(d: &Distribution) -> String {
    if d.status == "InProgress" {
        "Deploying".into()
    } else {
        d.last_modified.clone()
    }
}

/// The console names of the price classes.
fn price_class(raw: &str) -> String {
    match raw {
        "PriceClass_All" => "Use all edge locations (best performance)".into(),
        "PriceClass_200" => "Use North America, Europe, Asia, Middle East, and Africa".into(),
        "PriceClass_100" => "Use only North America and Europe".into(),
        _ => raw.into(),
    }
}

fn http_version(raw: &str) -> String {
    match raw {
        "http1.1" => "HTTP/1.1".into(),
        "http2" => "HTTP/2".into(),
        "http3" => "HTTP/3".into(),
        "http2and3" => "HTTP/2 and HTTP/3".into(),
        _ => raw.into(),
    }
}

/// The console names of the viewer protocol policies.
fn viewer_protocol(raw: &str) -> String {
    match raw {
        "allow-all" => "HTTP and HTTPS".into(),
        "https-only" => "HTTPS only".into(),
        "redirect-to-https" => "Redirect HTTP to HTTPS".into(),
        _ => raw.into(),
    }
}

/// The console names of the origin protocol policies.
fn protocol(raw: &str) -> String {
    match raw {
        "http-only" => "HTTP only".into(),
        "https-only" => "HTTPS only".into(),
        "match-viewer" => "Match viewer".into(),
        _ => raw.into(),
    }
}

/// Enabled green; Disabled and Deploying yellow.
fn style(text: &str) -> Style {
    match text {
        "Enabled" => Style::default().fg(Color::Green),
        "Disabled" | "Deploying" => Style::default().fg(Color::Yellow),
        _ => Style::default(),
    }
}

/// Console tabs, in console order, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Origins,
    Behaviors,
    ErrorPages,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Origins, Self::Behaviors, Self::ErrorPages, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Origins", "Behaviors", "Error pages", "Tags"];
}

/// The tables of an entered distribution.
pub struct Tables {
    pub tab: Tab,
    pub(crate) origins: Table<Origin>,
    pub(crate) behaviors: Table<Behavior>,
    pub(crate) error_pages: Table<ErrorPage>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered distribution.
pub type View = page::View<Tables>;
/// Embedded at `app.cloudfront_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Distribution;
    type Detail = DistributionDetail;

    const SERVICE: Service = Service::CloudFrontDistributions;
    const ROOT: &'static str = "CloudFront";
    const LIST_KEY: &'static str = "inventory:cloudfront-distributions";
    const READ_PREFIX: &'static str = "cloudfront";
    const KIND: &'static str = "distribution";
    const TITLE: &'static str = "Distributions";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Distributions",
        placeholder: "Search all distributions",
        no_items: "No distributions in this account.",
    };
    const LIST_READ: &'static str = "CloudFront distributions read";
    const PAGE_READ: &'static str = "CloudFront distribution read failed";

    /// The console Distributions page, or the page of `entered`. Global: no
    /// Region in either.
    fn console(region: &str, entered: Option<&Distribution>) -> String {
        let url = ConsoleUrl::global(region, "/cloudfront/v4/home");
        match entered {
            Some(d) => url
                .fragment(format!("/distributions/{}", component(&d.id)))
                .finish(),
            None => url.fragment("/distributions").finish(),
        }
    }

    fn state(app: &App) -> &State {
        &app.cloudfront_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.cloudfront_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, cloudfront_state, selected)
    }

    fn list_table() -> Table<Distribution> {
        list::table(COLUMNS, SHOWN, "ID")
    }

    fn id(row: &Distribution) -> &str {
        &row.id
    }

    fn arn(row: &Distribution) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Distribution>> {
        CloudFrontClient::new(config).list_distributions().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Distribution,
    ) -> impl std::future::Future<Output = anyhow::Result<DistributionDetail>> + Send + 'static
    {
        let (id, arn) = (row.id.clone(), row.arn.clone());
        async move {
            CloudFrontClient::new(config)
                .distribution_details(&id, &arn)
                .await
        }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            origins: Table::new(ORIGIN_COLUMNS),
            // Precedence 10 comes after 9.
            behaviors: Table::new(BEHAVIOR_COLUMNS).sorting("Precedence", |b| {
                crate::ui::number::sort_key(Some(b.precedence as i64))
            }),
            error_pages: Table::new(ERROR_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.origins.clear();
        self.behaviors.clear();
        self.error_pages.clear();
        self.tags.clear();
    }

    /// A failed tags read fills no rows: its error shows instead.
    fn fill(&mut self, d: &DistributionDetail) {
        self.origins.rows.items = d.origins.clone().into();
        self.behaviors.rows.items = d.behaviors.clone().into();
        self.error_pages.rows.items = d.error_pages.clone().into();
        self.tags.rows.items = crate::elb::tag_rows(d.tags.as_deref().unwrap_or_default()).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match self.tab {
            Tab::Origins => &self.origins,
            Tab::Behaviors => &self.behaviors,
            Tab::ErrorPages => &self.error_pages,
            Tab::Tags => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match self.tab {
            Tab::Origins => &mut self.origins,
            Tab::Behaviors => &mut self.behaviors,
            Tab::ErrorPages => &mut self.error_pages,
            Tab::Tags => &mut self.tags,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            Tab::Origins => crate::spec_table::input(&mut self.origins, keys, action),
            Tab::Behaviors => crate::spec_table::input(&mut self.behaviors, keys, action),
            Tab::ErrorPages => crate::spec_table::input(&mut self.error_pages, keys, action),
            Tab::Tags => crate::spec_table::input(&mut self.tags, keys, action),
        }
    }

    fn move_tab(&mut self, forward: bool) {
        self.tab = if forward {
            self.tab.next()
        } else {
            self.tab.prev()
        };
    }

    fn tabs(&self) -> (&'static [&'static str], usize) {
        (Tab::NAMES, self.tab as usize)
    }

    fn section_error<'a>(&self, d: &'a DistributionDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Tags => d.tags.as_ref().err().map(String::as_str),
            _ => None,
        }
    }

    fn list_style(text: &str) -> Style {
        style(text)
    }

    fn fields(
        source: &Distribution,
        detail: Option<&DistributionDetail>,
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
        let texts = |title, placeholder, no_items| Texts {
            title,
            placeholder,
            no_items,
        };
        match self.tab {
            Tab::Origins => tab_table(
                frame,
                app,
                &self.origins,
                texts(
                    "Origins",
                    "Filter origins",
                    "This distribution has no origins.",
                ),
                status,
                error,
                section,
                area,
            ),
            Tab::Behaviors => tab_table(
                frame,
                app,
                &self.behaviors,
                texts(
                    "Behaviors",
                    "Filter behaviors",
                    "This distribution has no behaviors.",
                ),
                status,
                error,
                section,
                area,
            ),
            Tab::ErrorPages => tab_table(
                frame,
                app,
                &self.error_pages,
                texts(
                    "Error pages",
                    "Filter error pages",
                    "No custom error responses.",
                ),
                status,
                error,
                section,
                area,
            ),
            Tab::Tags => tab_table(
                frame,
                app,
                &self.tags,
                texts(
                    "Tags",
                    "Filter tags",
                    "No tags are associated with this distribution.",
                ),
                status,
                error,
                section,
                area,
            ),
        }
    }
}

pub fn active(app: &App) -> bool {
    page::active::<Tables>(app)
}

/// True on an entered distribution.
pub(crate) fn detail_active(app: &App) -> bool {
    page::detail_active::<Tables>(app)
}

#[cfg(test)]
pub(crate) fn scope(app: &App) -> crate::async_read::ReadScope {
    page::scope::<Tables>(app)
}

/// Input-handler safe: clears the rows at once and queues the read.
pub fn request(app: &mut App) {
    page::request::<Tables>(app)
}

/// Tests: the rows in the table count as a fresh list read.
#[cfg(test)]
pub(crate) fn mark_loaded(app: &mut App) {
    page::mark_loaded::<Tables>(app)
}

/// The ARN `y` copies: the entered distribution, else the selected row.
#[cfg(test)]
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    page::selected_arn::<Tables>(app)
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if opens_on(app, action) {
        return open_origin(app);
    }
    page::handle_action::<Tables>(app, action)
}

/// The key opens the bucket of the highlighted origin, through the event
/// loop, as a finder result opens.
pub fn opens(app: &App, action: Option<Action>) -> bool {
    action.is_some_and(|action| opens_on(app, &action))
}

/// Enter on the Origins tab.
fn opens_on(app: &App, action: &Action) -> bool {
    active(app)
        && app.mode == crate::keymap::Mode::Normal
        && *action == Action::Select
        && app
            .cloudfront_state
            .view
            .as_ref()
            .is_some_and(|view| view.tab == Tab::Origins)
}

/// Hand the bucket of the highlighted origin to the event loop, in the
/// partition of the distribution. Any other origin expands instead.
fn open_origin(app: &mut App) -> bool {
    let Some(view) = app.cloudfront_state.view.as_mut() else {
        return false;
    };
    let partition = view.source.arn.split(':').nth(1).unwrap_or("aws");
    let partition = if partition.is_empty() {
        "aws"
    } else {
        partition
    };
    let rows = view.origins.filtered();
    let selected = view.origins.rows.selected;
    let Some(found) = rows.get(selected).map(|o| origin_target(o, partition)) else {
        return true;
    };
    let pending = &mut app.resource_finder.pending_open;
    crate::finder::navigation::open_row(pending, &mut view.origins.rows, found);
    true
}

/// Drive the read of the level on screen; called for the owning tab only.
pub async fn poll(app: &mut App) -> bool {
    page::poll::<Tables>(app).await
}

pub fn breadcrumb(app: &App) -> Vec<String> {
    page::breadcrumb::<Tables>(app)
}

/// The console page of the level on screen.
pub fn console_url(app: &App) -> String {
    page::console_url::<Tables>(app)
}

/// The table on screen, for preferences and sort.
pub(crate) fn table(app: &App) -> &dyn AnyTable {
    page::table::<Tables>(app)
}

pub(crate) fn table_mut(app: &mut App) -> &mut dyn AnyTable {
    page::table_mut::<Tables>(app)
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    page::render::<Tables>(frame, app, area)
}

/// The Details pane, in console order. The ID comes from the entered row;
/// every other field only from the fresh read.
pub(crate) fn fields(
    source: &Distribution,
    detail: Option<&DistributionDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&DistributionDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("ID", value(&source.id)),
        (
            "Distribution domain name",
            f(|d| d.distribution.domain_name.clone()),
        ),
        ("ARN", f(|d| d.distribution.arn.clone())),
        ("Status", f(|d| self::status(&d.distribution))),
        ("Last modified", f(|d| last_modified(&d.distribution))),
        ("Description", f(|d| d.distribution.comment.clone())),
        (
            "Price class",
            f(|d| price_class(&d.distribution.price_class)),
        ),
        (
            "HTTP version",
            f(|d| http_version(&d.distribution.http_version)),
        ),
        (
            "Alternate domain names",
            f(|d| d.distribution.aliases.join(", ")),
        ),
        (
            "Custom SSL certificate",
            f(|d| d.distribution.certificate.clone()),
        ),
        ("Security policy", f(|d| d.security_policy.clone())),
        (
            "Standard logging",
            f(|d| {
                if d.logging.is_empty() {
                    "Off".into()
                } else {
                    d.logging.clone()
                }
            }),
        ),
        (
            "IPv6",
            f(|d| on_off(d.distribution.ipv6, &d.distribution.id)),
        ),
        ("Default root object", f(|d| d.default_root_object.clone())),
        ("Web ACL", f(|d| d.distribution.web_acl.clone())),
        (
            "Staging",
            f(|d| crate::ui::flag::yes_no(Some(d.distribution.staging))),
        ),
    ]
}

#[cfg(test)]
mod tests;
