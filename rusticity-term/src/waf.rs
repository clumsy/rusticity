//! WAF › Web ACLs: the web ACLs of the Region and of CloudFront on the
//! shared spec table, then one web ACL with its Details and its Rules,
//! Associated resources and Tags tabs. Enter opens a web ACL; one read
//! fills the page, its resources and tags failing on their own, see
//! `rusticity_core::waf::WebAclDetail`. Nothing is ever associated or
//! changed. The list and page behavior is shared, see `crate::vpc::page`.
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
    ui::{
        flag, number,
        palette::Palette,
        settings::{section, Setting},
    },
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    finder::Resource,
    waf::{FirewallManagerGroup, WafLogging, WafRule, WebAclDetail, CLOUDFRONT},
    AwsConfig, WafClient, WebAcl,
};

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<WebAcl> = &[
    ("Name", |a| a.name.clone()),
    ("Scope", |a| scope_name(&a.scope).into()),
    ("Description", |a| a.description.clone()),
    ("ID", |a| a.id.clone()),
    ("ARN", |a| a.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &["Name", "Scope", "Description", "ID"];

/// The Rules columns, by priority.
pub(crate) const RULE_COLUMNS: Spec<WafRule> = &[
    ("Priority", |r| r.priority.to_string()),
    ("Name", |r| r.name.clone()),
    ("Action", |r| r.action.clone()),
    ("Type", |r| r.kind.clone()),
    ("Custom response", |r| r.custom_response.clone()),
];

/// The Firewall Manager rule groups columns.
pub(crate) const FIREWALL_MANAGER_COLUMNS: Spec<FirewallManagerGroup> = &[
    ("Name", |g| g.name.clone()),
    ("Position", |g| g.position.clone()),
    ("Priority", |g| g.priority.to_string()),
    ("Action", |g| g.action.clone()),
    ("Type", |g| g.kind.clone()),
];

/// The Custom response bodies columns, by key.
pub(crate) const BODY_COLUMNS: Spec<(String, String)> =
    &[("Name", |b| b.0.clone()), ("Content type", |b| b.1.clone())];

/// The Logging and metrics rows: nothing when the web ACL does not log.
fn logging_rows(logging: &WafLogging) -> Vec<Setting> {
    let mut fields: Vec<_> = logging
        .destinations
        .iter()
        .map(|d| ("Logging destination", d.clone()))
        .collect();
    if !logging.destinations.is_empty() {
        fields.push((
            "Redacted fields",
            match logging.redacted_fields.join(", ") {
                none if none.is_empty() => "-".into(),
                some => some,
            },
        ));
        if !logging.filtering.is_empty() {
            fields.push(("Filtered logging", logging.filtering.clone()));
        }
    }
    section("Logging and metrics", fields)
}

/// The Associated resources columns: what each ARN names.
pub(crate) const RESOURCE_COLUMNS: Spec<String> = &[
    ("Name", |arn| resource(arn).1),
    ("Resource type", |arn| resource(arn).0),
    ("ARN", |arn| arn.clone()),
];

/// Block red; Allow green; Count yellow.
pub(crate) const STATES: Palette = Palette {
    good: &["Allow"],
    busy: &["Count", "Override to count"],
    bad: &["Block"],
};

/// The console name of a scope.
fn scope_name(raw: &str) -> &'static str {
    if raw == CLOUDFRONT {
        "CloudFront (global)"
    } else {
        "Regional"
    }
}

/// The kind and name of a protected resource, from its ARN.
fn resource(arn: &str) -> (String, String) {
    match Resource::from_arn(arn) {
        Some(r) => (r.kind.label().to_string(), r.name),
        None => (String::new(), arn.to_string()),
    }
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Rules,
    Resources,
    FirewallManager,
    Bodies,
    Logging,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Rules,
        Self::Resources,
        Self::FirewallManager,
        Self::Bodies,
        Self::Logging,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Rules",
        "Associated resources",
        "Firewall Manager rule groups",
        "Custom response bodies",
        "Logging and metrics",
        "Tags",
    ];
}

/// The tables of an entered web ACL.
pub struct Tables {
    pub tab: Tab,
    pub(crate) rules: Table<WafRule>,
    pub(crate) resources: Table<String>,
    pub(crate) firewall_manager: Table<FirewallManagerGroup>,
    pub(crate) bodies: Table<(String, String)>,
    pub(crate) logging: Table<Setting>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered web ACL.
pub type View = page::View<Tables>;
/// Embedded at `app.waf_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = WebAcl;
    type Detail = WebAclDetail;

    const SERVICE: Service = Service::WafWebAcls;
    const ROOT: &'static str = "WAF";
    const LIST_KEY: &'static str = "inventory:waf-web-acls";
    const READ_PREFIX: &'static str = "waf";
    const KIND: &'static str = "web-acl";
    const TITLE: &'static str = "Web ACLs";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Web ACLs",
        placeholder: "Search web ACLs",
        no_items: "No web ACLs in this Region or for CloudFront.",
    };
    const LIST_READ: &'static str = "WAF web ACLs read";
    const PAGE_READ: &'static str = "WAF web ACL read failed";

    /// The console, or the page of `entered` in its scope.
    fn console(region: &str, entered: Option<&WebAcl>) -> String {
        let url = ConsoleUrl::global(region, "/wafv2/homev2/web-acls");
        match entered {
            Some(a) => {
                let (path_region, scope) = if a.scope == CLOUDFRONT {
                    ("global", "CLOUDFRONT")
                } else {
                    (region, "REGIONAL")
                };
                let path = format!(
                    "/wafv2/homev2/web-acl/{}/{}/overview",
                    component(&a.name),
                    component(&a.id)
                );
                ConsoleUrl::global(region, &path)
                    .query("region", path_region)
                    .query("scope", scope)
                    .finish()
            }
            None => url.query("region", region).finish(),
        }
    }

    fn state(app: &App) -> &State {
        &app.waf_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.waf_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, waf_state, selected)
    }

    fn list_table() -> Table<WebAcl> {
        list::table(COLUMNS, SHOWN, "Name")
    }

    /// The ID: a name may be used once per scope.
    fn id(row: &WebAcl) -> &str {
        &row.id
    }

    fn arn(row: &WebAcl) -> &str {
        &row.arn
    }

    fn label(row: &WebAcl) -> String {
        row.name.clone()
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<WebAcl>> {
        WafClient::new(config).list_web_acls().await
    }

    fn read_page(
        config: AwsConfig,
        row: &WebAcl,
    ) -> impl std::future::Future<Output = anyhow::Result<WebAclDetail>> + Send + 'static {
        let acl = row.clone();
        async move { WafClient::new(config).web_acl_details(&acl).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            // In priority order, as WAF evaluates them.
            rules: Table::new(RULE_COLUMNS)
                .sorting("Priority", |r| number::sort_key(Some(r.priority))),
            resources: Table::new(RESOURCE_COLUMNS),
            firewall_manager: Table::new(FIREWALL_MANAGER_COLUMNS),
            bodies: Table::new(BODY_COLUMNS),
            logging: crate::ui::settings::table(),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.rules.clear();
        self.resources.clear();
        self.firewall_manager.clear();
        self.bodies.clear();
        self.logging.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &WebAclDetail) {
        self.rules.rows.items = d.rules.clone().into();
        self.resources.rows.items = page::lazy_rows(&d.resources).into();
        self.firewall_manager.rows.items = d.firewall_manager_groups.clone().into();
        self.bodies.rows.items = d.custom_response_bodies.clone().into();
        let logging = d.logging.as_ref().and_then(|l| l.as_ref().ok());
        let logging = logging.map(logging_rows).unwrap_or_default();
        crate::ui::settings::fill(&mut self.logging, logging);
        let tags = &page::lazy_rows(&d.tags);
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Rules => rules,
        Tab::Resources => resources,
        Tab::FirewallManager => firewall_manager,
        Tab::Bodies => bodies,
        Tab::Logging => logging,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a WebAclDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Resources => page::lazy_error(&d.resources),
            Tab::Tags => page::lazy_error(&d.tags),
            Tab::Logging => page::lazy_error(&d.logging),
            Tab::Rules | Tab::FirewallManager | Tab::Bodies => None,
        };
        error.map(String::as_str)
    }

    /// Resources, Logging and Tags each read the first time they are shown; the other tabs come with the web ACL.
    fn read_tab(
        config: &AwsConfig,
        row: &WebAcl,
        d: &WebAclDetail,
        tab: usize,
    ) -> Option<page::TabRead<WebAclDetail>> {
        let c = WafClient::new(config.clone());
        let id = row.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Resources if d.resources.is_none() => {
                page::tab_read(async move { c.resources(&id).await }, |d, rows| {
                    d.resources = Some(rows)
                })
            }
            Tab::Logging if d.logging.is_none() => {
                page::tab_read(async move { c.logging_config(&id).await }, |d, rows| {
                    d.logging = Some(rows)
                })
            }
            Tab::Tags if d.tags.is_none() => {
                page::tab_read(async move { c.tags(&id).await }, |d, rows| {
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
        source: &WebAcl,
        detail: Option<&WebAclDetail>,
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
            Tab::Rules => {
                let texts = Texts {
                    title: "Rules",
                    placeholder: "Filter rules",
                    no_items: "This web ACL has no rules: its default action applies.",
                };
                let table = &self.rules;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Resources => {
                let texts = Texts {
                    title: "Associated resources",
                    placeholder: "Filter resources",
                    no_items: "This web ACL protects no resource.",
                };
                let table = &self.resources;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::FirewallManager => {
                let texts = Texts {
                    title: "Firewall Manager rule groups",
                    placeholder: "Filter rule groups",
                    no_items: "Firewall Manager adds no rule groups to this web ACL.",
                };
                let table = &self.firewall_manager;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Bodies => {
                let texts = Texts {
                    title: "Custom response bodies",
                    placeholder: "Filter custom response bodies",
                    no_items: "This web ACL has no custom response bodies.",
                };
                let table = &self.bodies;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Logging => {
                let texts = Texts {
                    title: "Logging and metrics",
                    placeholder: "Filter settings",
                    no_items: "Logging is not enabled for this web ACL.",
                };
                let table = &self.logging;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this web ACL.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane. The name, ID and scope come from the entered row;
/// every other field only from the fresh read.
pub(crate) fn fields(
    source: &WebAcl,
    detail: Option<&WebAclDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&WebAclDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Name", value(&source.name)),
        ("ID", value(&source.id)),
        ("Scope", scope_name(&source.scope).into()),
        ("ARN", f(|d| d.acl.arn.clone())),
        ("Description", f(|d| d.acl.description.clone())),
        ("Default action", f(|d| d.default_action.clone())),
        ("Rules", f(|d| d.rules.len().to_string())),
        ("Capacity (WCUs)", f(|d| d.capacity.to_string())),
        ("CloudWatch metric", f(|d| d.metric.clone())),
        (
            "CloudWatch metrics",
            f(|d| flag::enabled(d.metrics_enabled)),
        ),
        ("Sampled requests", f(|d| flag::enabled(d.sampled_requests))),
        ("Token domains", f(|d| d.token_domains.join(", "))),
        (
            "CAPTCHA immunity time",
            f(|d| crate::ui::duration::seconds(d.captcha_immunity)),
        ),
        (
            "Challenge immunity time",
            f(|d| crate::ui::duration::seconds(d.challenge_immunity)),
        ),
        (
            "Managed by Firewall Manager",
            f(|d| flag::yes_no(Some(d.firewall_manager))),
        ),
    ]
}

#[cfg(test)]
mod tests;
