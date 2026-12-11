//! ACM › Certificates: the read-only certificate list on the shared spec
//! table, then one certificate with its Details and its console tabs:
//! Domains, Associated resources and Tags. Enter opens a certificate, and on
//! Associated resources the resource in its own view; one
//! read fills the page, the tags failing on their own, see
//! `rusticity_core::acm::CertificateDetail`. No certificate body, chain or
//! private key is ever read. The list and page behavior is shared, see
//! `crate::vpc::page`.
pub mod columns;

use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::{format_iso_timestamp, CyclicEnum},
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    keymap::Action,
    spec_table::{AnyTable, Keys, Spec, Table, Texts},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    acm::{CertificateDetail, DomainValidation},
    finder::{Resource, ResourceKind},
    AcmClient, AwsConfig, Certificate,
};
use std::collections::HashMap;

pub fn init(i18n: &mut HashMap<String, String>) {
    for (name, key) in columns::LABELS {
        i18n.entry(key.to_string())
            .or_insert_with(|| name.to_string());
    }
}

/// The Domains columns, in console order; the validation method is shown
/// once chosen in Preferences.
pub(crate) const DOMAIN_COLUMNS: Spec<DomainValidation> = &[
    ("Domain", |d| d.domain.clone()),
    ("Status", |d| columns::label(&d.status)),
    ("Renewal status", |d| columns::label(&d.renewal_status)),
    ("Type", |d| d.record_type.clone()),
    ("CNAME name", |d| d.record_name.clone()),
    ("CNAME value", |d| d.record_value.clone()),
    ("Validation method", |d| d.method.clone()),
];

const DOMAINS_SHOWN: &[&str] = &[
    "Domain",
    "Status",
    "Renewal status",
    "Type",
    "CNAME name",
    "CNAME value",
];

/// The resources that use the certificate, by ARN, and the view Enter
/// opens each in.
pub(crate) const RESOURCE_COLUMNS: Spec<String> = &[
    ("Service", |arn| {
        arn.split(':').nth(2).unwrap_or_default().to_string()
    }),
    ("ARN", |arn| arn.clone()),
    ("Opens in", |arn| {
        target(arn)
            .map(|r| {
                crate::finder::navigation::service(r.kind)
                    .name()
                    .to_string()
            })
            .unwrap_or_default()
    }),
];

/// The resource an Associated resources ARN opens, when it has a view.
fn target(arn: &str) -> Option<Resource> {
    Resource::from_arn(arn).filter(|r| r.kind != ResourceKind::Reference)
}

/// Console tabs, in console order, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Domains,
    Resources,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Domains, Self::Resources, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Domains", "Associated resources", "Tags"];
}

/// The tables of an entered certificate.
pub struct Tables {
    pub tab: Tab,
    pub(crate) domains: Table<DomainValidation>,
    pub(crate) resources: Table<String>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered certificate.
pub type View = page::View<Tables>;
/// Embedded at `app.acm_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Certificate;
    type Detail = CertificateDetail;

    const SERVICE: Service = Service::AcmCertificates;
    const ROOT: &'static str = "ACM";
    const LIST_KEY: &'static str = "inventory:acm";
    const READ_PREFIX: &'static str = "acm";
    const KIND: &'static str = "certificate";
    const TITLE: &'static str = "Certificates";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Certificates",
        placeholder: "Search by domain, certificate ID, status, type, or date",
        no_items: "No certificates in this Region.",
    };
    const LIST_READ: &'static str = "ACM certificates read";
    const PAGE_READ: &'static str = "ACM certificate read failed";

    /// The console certificate list, or the page of `entered`.
    fn console(region: &str, entered: Option<&Certificate>) -> String {
        let url = ConsoleUrl::regional(region, "/acm/home").query("region", region);
        match entered {
            Some(certificate) => url
                .fragment(format!("/certificates/{}", component(&certificate.id)))
                .finish(),
            None => url.fragment("/certificates/list").finish(),
        }
    }

    fn state(app: &App) -> &State {
        &app.acm_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.acm_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, acm_state, selected)
    }

    fn list_table() -> Table<Certificate> {
        list::table(columns::COLUMNS, columns::VISIBLE, "Domain name")
            .searching(|c| c.arn.clone())
            .labeled(columns::LABELS)
    }

    fn id(row: &Certificate) -> &str {
        &row.id
    }

    fn arn(row: &Certificate) -> &str {
        &row.arn
    }

    /// The domain the console names a certificate by, else its ID.
    fn label(row: &Certificate) -> String {
        if row.domain_name.is_empty() {
            row.id.clone()
        } else {
            row.domain_name.clone()
        }
    }

    /// Rows come in domain order, then by ARN, so equal cells keep that
    /// order.
    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Certificate>> {
        AcmClient::new(config)
            .list_certificates()
            .await
            .map(ordered)
    }

    fn read_page(
        config: AwsConfig,
        row: &Certificate,
    ) -> impl std::future::Future<Output = anyhow::Result<CertificateDetail>> + Send + 'static {
        let arn = row.arn.clone();
        async move { AcmClient::new(config).certificate_details(&arn).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            domains: Table::new(DOMAIN_COLUMNS).showing(DOMAINS_SHOWN),
            resources: Table::new(RESOURCE_COLUMNS).sorted_by(crate::sort::SortOrder::new(
                "ARN",
                crate::common::SortDirection::Asc,
            )),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.domains.clear();
        self.resources.clear();
        self.tags.clear();
    }

    /// A failed tags read fills no rows: its error shows instead.
    fn fill(&mut self, d: &CertificateDetail) {
        self.domains.rows.items = d.domains.clone().into();
        self.resources.rows.items = d.in_use_by.clone().into();
        self.tags.rows.items = crate::elb::tag_rows(d.tags.as_deref().unwrap_or_default()).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match self.tab {
            Tab::Domains => &self.domains,
            Tab::Resources => &self.resources,
            Tab::Tags => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match self.tab {
            Tab::Domains => &mut self.domains,
            Tab::Resources => &mut self.resources,
            Tab::Tags => &mut self.tags,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            Tab::Domains => crate::spec_table::input(&mut self.domains, keys, action),
            Tab::Resources => crate::spec_table::input(&mut self.resources, keys, action),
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

    fn section_error<'a>(&self, d: &'a CertificateDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Tags => d.tags.as_ref().err().map(String::as_str),
            _ => None,
        }
    }

    /// Certificate statuses in their console colors.
    fn list_style(text: &str) -> Style {
        columns::style(text)
    }

    fn fields(
        source: &Certificate,
        detail: Option<&CertificateDetail>,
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
            Tab::Domains => tab_table(
                frame,
                app,
                &self.domains,
                texts(
                    "Domains",
                    "Filter domains",
                    "This certificate names no domains.",
                ),
                status,
                error,
                section,
                area,
            ),
            Tab::Resources => tab_table(
                frame,
                app,
                &self.resources,
                texts(
                    "Associated resources",
                    "Filter resources",
                    "No resources use this certificate.",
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
                    "No tags are associated with this certificate.",
                ),
                status,
                error,
                section,
                area,
            ),
        }
    }
}

/// By domain, then ARN: the order equal cells keep under any sort.
fn ordered(mut rows: Vec<Certificate>) -> Vec<Certificate> {
    rows.sort_by(|a, b| {
        a.domain_name
            .cmp(&b.domain_name)
            .then_with(|| a.arn.cmp(&b.arn))
    });
    rows
}

pub fn active(app: &App) -> bool {
    page::active::<Tables>(app)
}

/// True on an entered certificate.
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

/// Tests: the ARN `y` copies, the entered certificate, else the selected row.
#[cfg(test)]
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    page::selected_arn::<Tables>(app)
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    if opens_on(app, action) {
        return open_resource(app);
    }
    page::handle_action::<Tables>(app, action)
}

/// The key opens the highlighted associated resource, through the event
/// loop, as a finder result opens.
pub fn opens(app: &App, action: Option<Action>) -> bool {
    action.is_some_and(|action| opens_on(app, &action))
}

/// Enter on the Associated resources tab.
fn opens_on(app: &App, action: &Action) -> bool {
    active(app)
        && app.mode == crate::keymap::Mode::Normal
        && *action == Action::Select
        && app
            .acm_state
            .view
            .as_ref()
            .is_some_and(|view| view.tab == Tab::Resources)
}

/// Hand the highlighted resource to the event loop, which opens it in its
/// view in a new tab. One with no view expands instead; its row says so.
fn open_resource(app: &mut App) -> bool {
    let Some(view) = app.acm_state.view.as_mut() else {
        return false;
    };
    let rows = view.resources.filtered();
    let Some(found) = rows
        .get(view.resources.rows.selected)
        .map(|arn| target(arn))
    else {
        return true;
    };
    match found {
        Some(resource) => app.resource_finder.pending_open = Some(resource),
        None => view.resources.rows.toggle_expand(),
    }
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

fn time(value: &str) -> String {
    if value.is_empty() {
        String::new()
    } else {
        format_iso_timestamp(value)
    }
}

/// The Details pane, in console order. The ID comes from the entered row;
/// every other field only from the fresh read.
pub(crate) fn fields(
    source: &Certificate,
    detail: Option<&CertificateDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&CertificateDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Identifier", value(&source.id)),
        ("ARN", f(|d| d.certificate.arn.clone())),
        ("Type", f(|d| columns::label(&d.certificate.cert_type))),
        ("Status", f(|d| columns::label(&d.certificate.status))),
        ("Failure reason", f(|d| columns::label(&d.failure_reason))),
        ("Domain name", f(|d| d.certificate.domain_name.clone())),
        (
            "Number of additional names",
            f(|d| {
                let c = &d.certificate;
                let others = c.additional_names.iter().filter(|n| **n != c.domain_name);
                others.count().to_string()
            }),
        ),
        (
            "In use",
            f(|d| if d.in_use_by.is_empty() { "No" } else { "Yes" }.into()),
        ),
        (
            "Renewal eligibility",
            f(|d| columns::label(&d.certificate.renewal_eligibility)),
        ),
        ("Renewal status", f(|d| columns::label(&d.renewal_status))),
        (
            "Key algorithm",
            f(|d| d.certificate.key_algorithm.replace('_', " ")),
        ),
        ("Signature algorithm", f(|d| d.signature_algorithm.clone())),
        ("Serial number", f(|d| d.serial.clone())),
        ("Issuer", f(|d| d.issuer.clone())),
        ("Requested at", f(|d| time(&d.certificate.created_at))),
        ("Issued at", f(|d| time(&d.certificate.issued_at))),
        ("Imported at", f(|d| time(&d.certificate.imported_at))),
        ("Not before", f(|d| time(&d.certificate.not_before))),
        ("Not after", f(|d| time(&d.certificate.not_after))),
        (
            "Managed by",
            f(|d| columns::label(&d.certificate.managed_by)),
        ),
    ]
}

#[cfg(test)]
mod tests;
