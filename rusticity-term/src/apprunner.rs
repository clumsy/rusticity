//! App Runner › Services: the AWS App Runner services of the Region on the
//! shared spec table, then one service with its Details and its Operations,
//! Custom domains and Tags tabs. Enter opens a service; one read fills the
//! page, its operations, custom domains and tags failing on their own, see
//! `rusticity_core::apprunner::ServiceDetail`. A service goes by its ARN, as
//! one opened from its ARN does. Environment variables and secrets show by
//! name only. Nothing is deployed, paused or changed. The list and page
//! behavior is shared, see `crate::vpc::page`.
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
    ui::{duration, flag, number, palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::finder::ResourceKind;
use rusticity_core::{
    apprunner::{AppService, CustomDomain, Operation, ServiceDetail},
    AppRunnerClient, AwsConfig,
};

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<AppService> = &[
    ("Service name", |s| s.name.clone()),
    ("Status", |s| words::sentence(&s.status)),
    ("Default domain", |s| s.domain.clone()),
    ("Created", |s| s.created.clone()),
    ("Updated", |s| s.updated.clone()),
    ("ARN", |s| s.arn.clone()),
    ("Service ID", |s| s.id.clone()),
];

/// The columns shown until Preferences changes them.
const SHOWN: &[&str] = &[
    "Service name",
    "Status",
    "Default domain",
    "Created",
    "Updated",
];

/// The Operations columns.
pub(crate) const OPERATION_COLUMNS: Spec<Operation> = &[
    ("Operation type", |o| words::sentence(&o.operation_type)),
    ("Status", |o| words::sentence(&o.status)),
    ("Started", |o| o.started.clone()),
    ("Ended", |o| o.ended.clone()),
    ("Operation ID", |o| o.id.clone()),
];

/// The Custom domains columns: the names of the certificate validation
/// records, never their values.
pub(crate) const DOMAIN_COLUMNS: Spec<CustomDomain> = &[
    ("Domain", |d| d.domain.clone()),
    ("Status", |d| words::sentence(&d.status)),
    ("Certificate validation records", |d| {
        d.validation_records.join(", ")
    }),
];

/// Running and succeeded green; changing yellow; failed and going away red.
pub(crate) const STATES: Palette = Palette {
    good: &["Running", "Active", "Succeeded", "Rollback succeeded"],
    busy: &[
        "Operation in progress",
        "In progress",
        "Pending",
        "Creating",
        "Rollback in progress",
        "Pending certificate dns validation",
        "Binding certificate",
        "Paused",
    ],
    bad: &[
        "Create failed",
        "Delete failed",
        "Deleted",
        "Deleting",
        "Failed",
        "Rollback failed",
    ],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Operations,
    CustomDomains,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Operations, Self::CustomDomains, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Operations", "Custom domains", "Tags"];
}

/// The tables of an entered service.
pub struct Tables {
    pub tab: Tab,
    pub(crate) operations: Table<Operation>,
    pub(crate) domains: Table<CustomDomain>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered service.
pub type View = page::View<Tables>;
/// Embedded at `app.apprunner_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = AppService;
    type Detail = ServiceDetail;

    const SERVICE: Service = Service::AppRunnerServices;
    const ROOT: &'static str = "App Runner";
    const LIST_KEY: &'static str = "inventory:apprunner-services";
    const READ_PREFIX: &'static str = "apprunner";
    const KIND: &'static str = "service";
    const TITLE: &'static str = "Services";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Services",
        placeholder: "Search services",
        no_items: "No App Runner services in this Region.",
    };
    const LIST_READ: &'static str = "App Runner services read";
    const PAGE_READ: &'static str = "App Runner service read failed";
    const FINDER: Option<ResourceKind> = Some(ResourceKind::AppRunnerService);

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&AppService>) -> String {
        let route = match entered {
            Some(s) => format!("/services/dashboard?service_arn={}", component(&s.arn)),
            None => "/services".into(),
        };
        ConsoleUrl::regional(region, "/apprunner/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.apprunner_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.apprunner_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, apprunner_state, selected)
    }

    fn list_table() -> Table<AppService> {
        list::table(COLUMNS, SHOWN, "Service name")
    }

    /// The ARN, as every call and a service opened from its ARN name it:
    /// two services may share a name across their lifetimes.
    fn id(row: &AppService) -> &str {
        &row.arn
    }

    /// The console names a service by its name.
    fn label(row: &AppService) -> String {
        row.name.clone()
    }

    fn arn(row: &AppService) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<AppService>> {
        AppRunnerClient::new(config).list_services().await
    }

    fn read_page(
        config: AwsConfig,
        row: &AppService,
    ) -> impl std::future::Future<Output = anyhow::Result<ServiceDetail>> + Send + 'static {
        let arn = row.arn.clone();
        async move { AppRunnerClient::new(config).service_details(&arn).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            operations: Table::new(OPERATION_COLUMNS),
            domains: Table::new(DOMAIN_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.operations.clear();
        self.domains.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &ServiceDetail) {
        self.operations.rows.items = page::lazy_rows(&d.operations).into();
        self.domains.rows.items = page::lazy_rows(&d.domains).into();
        let tags = page::lazy_rows(&d.tags);
        self.tags.rows.items = crate::elb::tag_rows(&tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Operations => operations,
        Tab::CustomDomains => domains,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a ServiceDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Operations => page::lazy_error(&d.operations),
            Tab::CustomDomains => page::lazy_error(&d.domains),
            Tab::Tags => page::lazy_error(&d.tags),
        };
        error.map(String::as_str)
    }

    /// Each tab reads the first time it is shown.
    fn read_tab(
        config: &AwsConfig,
        row: &AppService,
        d: &ServiceDetail,
        tab: usize,
    ) -> Option<page::TabRead<ServiceDetail>> {
        let c = AppRunnerClient::new(config.clone());
        let id = row.arn.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Operations if d.operations.is_none() => {
                page::tab_read(async move { c.operations(&id).await }, |d, rows| {
                    d.operations = Some(rows)
                })
            }
            Tab::CustomDomains if d.domains.is_none() => {
                page::tab_read(async move { c.custom_domains(&id).await }, |d, rows| {
                    d.domains = Some(rows)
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
        source: &AppService,
        detail: Option<&ServiceDetail>,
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
            Tab::Operations => {
                let texts = Texts {
                    title: "Operations",
                    placeholder: "Filter operations",
                    no_items: "No operations on this service.",
                };
                let table = &self.operations;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::CustomDomains => {
                let texts = Texts {
                    title: "Custom domains",
                    placeholder: "Filter custom domains",
                    no_items: "This service has no custom domains.",
                };
                let table = &self.domains;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this service.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// `Source code repository` or `Container registry`, as the console names
/// where the service runs from.
fn source(kind: &str) -> String {
    match kind {
        "Code" => "Source code repository".into(),
        "Image" => "Container registry".into(),
        _ => String::new(),
    }
}

/// The image repository type as the console names it.
fn image_repository(kind: &str) -> String {
    match kind {
        "ECR" => "Amazon ECR".into(),
        "ECR_PUBLIC" => "Amazon ECR Public".into(),
        other => words::sentence(other),
    }
}

/// `1 vCPU` for the API's `1024` (or `1 vCPU` as it stands).
fn cpu(raw: &str) -> String {
    match raw.parse::<f64>() {
        Ok(units) => format!("{} vCPU", units / 1024.0),
        Err(_) => raw.to_string(),
    }
}

/// `2 GB` for the API's `2048` (or `2 GB` as it stands).
fn memory(raw: &str) -> String {
    match raw.parse::<f64>() {
        Ok(mib) => format!("{} GB", mib / 1024.0),
        Err(_) => raw.to_string(),
    }
}

/// The deployment trigger as the console names it.
fn deployments(on: Option<bool>) -> String {
    match on {
        Some(true) => "Automatic".into(),
        Some(false) => "Manual".into(),
        None => String::new(),
    }
}

/// `Custom VPC` when the service sends traffic through a VPC connector,
/// else `Public access`.
fn egress(kind: &str) -> String {
    match kind {
        "VPC" => "Custom VPC".into(),
        "DEFAULT" => "Public access".into(),
        other => words::sentence(other),
    }
}

/// `Public endpoint` or `Private endpoint`, as the console names the
/// incoming traffic.
fn ingress(public: Option<bool>) -> String {
    match public {
        Some(true) => "Public endpoint".into(),
        Some(false) => "Private endpoint".into(),
        None => String::new(),
    }
}

/// The Details pane. The name comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source_row: &AppService,
    detail: Option<&ServiceDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&ServiceDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Service name", value(&source_row.name)),
        ("Status", f(|d| words::sentence(&d.service.status))),
        ("Default domain", f(|d| d.service.domain.clone())),
        ("Service ARN", f(|d| d.service.arn.clone())),
        ("Service ID", f(|d| d.service.id.clone())),
        ("Created", f(|d| d.service.created.clone())),
        ("Updated", f(|d| d.service.updated.clone())),
        ("Source", f(|d| source(d.source_type))),
        ("Repository", f(|d| d.repository.clone())),
        ("Branch", f(|d| d.branch.clone())),
        ("Source directory", f(|d| d.source_directory.clone())),
        (
            "Image repository type",
            f(|d| image_repository(&d.image_repository_type)),
        ),
        ("Runtime", f(|d| words::sentence(&d.runtime))),
        ("Build command", f(|d| d.build_command.clone())),
        ("Start command", f(|d| d.start_command.clone())),
        ("Port", f(|d| d.port.clone())),
        ("Deployment trigger", f(|d| deployments(d.auto_deployments))),
        ("Virtual CPU", f(|d| cpu(&d.cpu))),
        ("Memory", f(|d| memory(&d.memory))),
        ("Instance role", f(|d| d.instance_role.clone())),
        (
            "Environment variables",
            f(|d| d.environment_variables.join(", ")),
        ),
        ("Secrets", f(|d| d.environment_secrets.join(", "))),
        ("Health check protocol", f(|d| d.health_protocol.clone())),
        ("Health check path", f(|d| d.health_path.clone())),
        (
            "Health check interval",
            f(|d| duration::seconds(d.health_interval.map(i64::from))),
        ),
        (
            "Health check timeout",
            f(|d| duration::seconds(d.health_timeout.map(i64::from))),
        ),
        (
            "Healthy threshold",
            f(|d| number::count(d.healthy_threshold)),
        ),
        (
            "Unhealthy threshold",
            f(|d| number::count(d.unhealthy_threshold)),
        ),
        (
            "Auto scaling configuration",
            f(|d| d.auto_scaling_name.clone()),
        ),
        (
            "Auto scaling configuration revision",
            f(|d| number::count(d.auto_scaling_revision)),
        ),
        (
            "Auto scaling configuration ARN",
            f(|d| d.auto_scaling_arn.clone()),
        ),
        (
            "Incoming network traffic",
            f(|d| ingress(d.publicly_accessible)),
        ),
        ("Outgoing network traffic", f(|d| egress(&d.egress_type))),
        ("VPC connector", f(|d| d.vpc_connector.clone())),
        (
            "IP address type",
            f(|d| match d.ip_address_type.as_str() {
                "IPV4" => "IPv4".into(),
                "DUAL_STACK" => "Dual-stack".into(),
                other => words::sentence(other),
            }),
        ),
        ("Tracing", f(|d| flag::enabled(d.observability))),
        (
            "Observability configuration",
            f(|d| d.observability_arn.clone()),
        ),
        ("Encryption key", f(|d| d.kms_key.clone())),
        ("Connection", f(|d| d.connection_arn.clone())),
        ("Access role", f(|d| d.access_role.clone())),
    ]
}

#[cfg(test)]
mod tests;
