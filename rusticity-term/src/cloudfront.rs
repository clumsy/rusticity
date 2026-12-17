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
    spec_table::{Keys, Spec, Table, Texts},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    cloudfront::{Behavior, DistributionDetail, ErrorPage, Invalidation, Origin, OriginGroup},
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
    ("Security policy", |d| d.security_policy.clone()),
    ("Connection mode", |d| {
        crate::ui::words::sentence(&d.connection_mode)
    }),
    ("Anycast IP list", |d| d.anycast_ip_list_id.clone()),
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
    ("Origin access control name", |o| {
        o.access_control_name.clone()
    }),
    ("Origin Shield region", |o| o.shield_region.clone()),
    ("Protocol", |o| protocol(&o.protocol)),
    ("HTTP port", |o| crate::ui::number::count(o.http_port)),
    ("HTTPS port", |o| crate::ui::number::count(o.https_port)),
    ("Origin SSL protocols", |o| o.ssl_protocols.join(", ")),
    ("Origin response timeout (seconds)", |o| {
        crate::ui::number::count(o.read_timeout)
    }),
    ("Origin keep-alive timeout (seconds)", |o| {
        crate::ui::number::count(o.keepalive_timeout)
    }),
    ("Connection attempts", |o| {
        crate::ui::number::count(o.connection_attempts)
    }),
    ("Connection timeout (seconds)", |o| {
        crate::ui::number::count(o.connection_timeout)
    }),
    ("Response completion timeout (seconds)", |o| {
        crate::ui::number::count(o.response_completion_timeout)
    }),
    ("VPC origin ID", |o| o.vpc_origin_id.clone()),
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

/// The Behaviors columns, in console order. A policy shows its name from the
/// account's policy lists, and its ID too.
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
    ("Cache policy name", |b| b.cache_policy_name.clone()),
    ("Cache policy ID", |b| b.cache_policy.clone()),
    ("Origin request policy name", |b| {
        b.origin_request_policy_name.clone()
    }),
    ("Origin request policy ID", |b| {
        b.origin_request_policy.clone()
    }),
    ("Response headers policy name", |b| {
        b.response_headers_policy_name.clone()
    }),
    ("Response headers policy ID", |b| {
        b.response_headers_policy.clone()
    }),
    ("Allowed HTTP methods", |b| b.allowed_methods.join(", ")),
    ("Compress objects automatically", |b| {
        crate::ui::flag::yes_no(b.compress)
    }),
    ("Smooth streaming", |b| {
        crate::ui::flag::yes_no(b.smooth_streaming)
    }),
    ("Function associations", |b| {
        b.function_associations.join(", ")
    }),
    ("Lambda@Edge associations", |b| {
        b.lambda_associations.join(", ")
    }),
    ("Trusted key groups", |b| b.trusted_key_groups.join(", ")),
    ("Field-level encryption ID", |b| {
        b.field_level_encryption_id.clone()
    }),
    ("Real-time log configuration", |b| {
        b.realtime_log_config.clone()
    }),
    ("gRPC", |b| crate::ui::flag::enabled(b.grpc)),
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

/// The Origin groups columns.
pub(crate) const ORIGIN_GROUP_COLUMNS: Spec<OriginGroup> = &[
    ("Group name", |g| g.name.clone()),
    ("Origins", |g| g.members.join(", ")),
    ("Failover status codes", |g| {
        g.failover_codes
            .iter()
            .map(i32::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }),
    ("Selection criteria", |g| {
        crate::ui::words::sentence(&g.selection_criteria)
    }),
];

/// The Invalidations columns, in console order. The object paths need a
/// read per invalidation and are not shown.
pub(crate) const INVALIDATION_COLUMNS: Spec<Invalidation> = &[
    ("ID", |i| i.id.clone()),
    ("Status", |i| crate::ui::words::camel(&i.status)),
    ("Date created", |i| i.created.clone()),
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
const STATES: crate::ui::palette::Palette = crate::ui::palette::Palette {
    good: &["Enabled"],
    busy: &["Disabled", "Deploying"],
    bad: &[],
};

/// Console tabs, in console order, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Origins,
    OriginGroups,
    Behaviors,
    ErrorPages,
    Invalidations,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Origins,
        Self::OriginGroups,
        Self::Behaviors,
        Self::ErrorPages,
        Self::Invalidations,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Origins",
        "Origin groups",
        "Behaviors",
        "Error pages",
        "Invalidations",
        "Tags",
    ];
}

/// The tables of an entered distribution.
pub struct Tables {
    pub tab: Tab,
    pub(crate) origins: Table<Origin>,
    pub(crate) origin_groups: Table<OriginGroup>,
    pub(crate) behaviors: Table<Behavior>,
    pub(crate) error_pages: Table<ErrorPage>,
    pub(crate) invalidations: Table<Invalidation>,
    pub(crate) tags: Table<TagRow>,
    /// Why the policy names are missing from the Origins and Behaviors.
    names_error: Option<String>,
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
        let id = row.id.clone();
        async move {
            CloudFrontClient::new(config)
                .distribution_details(&id)
                .await
        }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            origins: Table::new(ORIGIN_COLUMNS),
            origin_groups: Table::new(ORIGIN_GROUP_COLUMNS),
            // Precedence 10 comes after 9.
            behaviors: Table::new(BEHAVIOR_COLUMNS).sorting("Precedence", |b| {
                crate::ui::number::sort_key(Some(b.precedence as i64))
            }),
            error_pages: Table::new(ERROR_COLUMNS),
            invalidations: Table::new(INVALIDATION_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
            names_error: None,
        }
    }

    fn clear(&mut self) {
        self.origins.clear();
        self.origin_groups.clear();
        self.behaviors.clear();
        self.error_pages.clear();
        self.invalidations.clear();
        self.tags.clear();
        self.names_error = None;
    }

    /// A failed tags read fills no rows: its error shows instead.
    fn fill(&mut self, d: &DistributionDetail) {
        self.origins.rows.items = d.origins.clone().into();
        self.origin_groups.rows.items = d.origin_groups.clone().into();
        self.behaviors.rows.items = d.behaviors.clone().into();
        self.error_pages.rows.items = d.error_pages.clone().into();
        self.invalidations.rows.items = page::lazy_rows(&d.invalidations).into();
        self.tags.rows.items = crate::elb::tag_rows(&page::lazy_rows(&d.tags)).into();
        self.names_error = d.policy_names_error.clone();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Origins => origins,
        Tab::OriginGroups => origin_groups,
        Tab::Behaviors => behaviors,
        Tab::ErrorPages => error_pages,
        Tab::Invalidations => invalidations,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a DistributionDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Tags => page::lazy_error(&d.tags).map(String::as_str),
            Tab::Invalidations => page::lazy_error(&d.invalidations).map(String::as_str),
            _ => None,
        }
    }

    /// Invalidations and Tags each read the first time they are shown; the other tabs come with the distribution.
    fn read_tab(
        config: &AwsConfig,
        row: &Distribution,
        d: &DistributionDetail,
        tab: usize,
    ) -> Option<page::TabRead<DistributionDetail>> {
        let c = CloudFrontClient::new(config.clone());
        let id = row.id.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Invalidations if d.invalidations.is_none() => {
                page::tab_read(async move { c.invalidations(&id).await }, |d, rows| {
                    d.invalidations = Some(rows)
                })
            }
            Tab::Tags if d.tags.is_none() => {
                let arn = row.arn.clone();
                page::tab_read(async move { c.tags(&arn).await }, |d, rows| {
                    d.tags = Some(rows)
                })
            }
            _ => return None,
        })
    }

    fn list_style(text: &str) -> Style {
        STATES.style(text)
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
        // A failed names read leaves the table and adds a dim line below it.
        let area = match (&self.names_error, self.tab) {
            (Some(error), Tab::Origins | Tab::Behaviors)
                if status.is_ready() && area.height > 1 =>
            {
                let rows =
                    Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).split(area);
                frame.render_widget(
                    ratatui::widgets::Paragraph::new(format!("Policy names unavailable: {error}"))
                        .style(Style::default().add_modifier(Modifier::DIM)),
                    rows[1],
                );
                rows[0]
            }
            _ => area,
        };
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
            Tab::OriginGroups => tab_table(
                frame,
                app,
                &self.origin_groups,
                texts(
                    "Origin groups",
                    "Filter origin groups",
                    "This distribution has no origin groups.",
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
            Tab::Invalidations => tab_table(
                frame,
                app,
                &self.invalidations,
                texts(
                    "Invalidations",
                    "Filter invalidations",
                    "This distribution has no invalidations.",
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

crate::vpc::page::surface!(Tables, scope);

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
        ("SSL support method", f(|d| d.ssl_support_method.clone())),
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
            "Include cookies (logging)",
            f(|d| crate::ui::flag::yes_no(d.include_cookies)),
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
        (
            "Continuous deployment policy ID",
            f(|d| d.continuous_deployment_policy_id.clone()),
        ),
        ("Geographic restrictions", f(geo_restriction)),
        (
            "Anycast IP list",
            f(|d| d.distribution.anycast_ip_list_id.clone()),
        ),
        (
            "Connection mode",
            f(|d| crate::ui::words::sentence(&d.distribution.connection_mode)),
        ),
        (
            "In-progress invalidations",
            f(|d| crate::ui::number::count(Some(d.in_progress_invalidations))),
        ),
        ("Trusted key groups", f(|d| d.trusted_key_groups.join(", "))),
        ("Trusted signers", f(|d| d.trusted_signers.join(", "))),
    ]
}

/// `None`, or `Allow list: US, CA` / `Block list: RU`, as the console words it.
fn geo_restriction(d: &DistributionDetail) -> String {
    let label = match d.geo_restriction.as_str() {
        "" => return String::new(),
        "none" => return "None".into(),
        "whitelist" => "Allow list",
        "blacklist" => "Block list",
        other => other,
    };
    format!("{label}: {}", d.geo_countries.join(", "))
}

#[cfg(test)]
mod tests;
