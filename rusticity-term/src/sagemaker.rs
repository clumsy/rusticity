//! SageMaker › Endpoints: the SageMaker AI endpoints of the Region on the
//! shared spec table, then one endpoint with its Details and its Variants
//! and Tags tabs. Enter opens an endpoint; one read fills the page, its
//! configuration and tags failing on their own, see
//! `rusticity_core::sagemaker::EndpointDetail`. No model is ever invoked,
//! and nothing changes. The list and page behavior is shared, see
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
    ui::{flag, number, palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    sagemaker::{Endpoint, EndpointConfig, EndpointDetail, Variant},
    AwsConfig, SageMakerClient,
};

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Endpoint> = &[
    ("Name", |e| e.name.clone()),
    ("Status", |e| words::camel(&e.status)),
    ("Creation time", |e| e.created.clone()),
    ("Last updated", |e| e.modified.clone()),
    ("ARN", |e| e.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &["Name", "Status", "Creation time", "Last updated"];

/// The Variants columns: where traffic goes and what serves it.
pub(crate) const VARIANT_COLUMNS: Spec<Variant> = &[
    ("Variant name", |v| v.name.clone()),
    ("Model name", |v| v.model.clone()),
    ("Instance type", |v| instance_type(v)),
    ("Current instance count", |v| {
        number::count(v.current_instances)
    }),
    ("Desired instance count", |v| {
        number::count(v.desired_instances)
    }),
    ("Current weight", |v| weight(v.weight)),
    ("Desired weight", |v| weight(v.desired_weight)),
    ("Initial instance count", |v| {
        number::count(v.initial_instances)
    }),
    ("Initial weight", |v| weight(v.initial_weight)),
    ("Serverless max concurrency", |v| {
        number::count(v.max_concurrency)
    }),
    ("Elastic Inference", |v| v.accelerator.clone()),
    ("Managed instance scaling", |v| managed_scaling(v)),
    ("Container image", |v| v.image.clone()),
];

fn weight(w: Option<f32>) -> String {
    w.map(|w| format!("{w:.2}")).unwrap_or_default()
}

/// `Enabled, 1 - 4 instances`; empty for a variant without managed scaling.
fn managed_scaling(v: &Variant) -> String {
    if v.scaling_status.is_empty() {
        return String::new();
    }
    let status = words::sentence(&v.scaling_status);
    match (v.scaling_min, v.scaling_max) {
        (Some(min), Some(max)) => format!("{status}, {min} - {max} instances"),
        _ => status,
    }
}

/// In service green; changing yellow; failed red.
pub(crate) const STATES: Palette = Palette {
    good: &["In service"],
    busy: &[
        "Creating",
        "Updating",
        "System updating",
        "Rolling back",
        "Deleting",
    ],
    bad: &["Failed", "Out of service", "Update rollback failed"],
};

/// `ml.m5.large`, or `Serverless, 4096 MB` for a serverless variant.
fn instance_type(v: &Variant) -> String {
    match (&v.instance_type, v.serverless_memory) {
        (kind, _) if !kind.is_empty() => kind.clone(),
        (_, Some(_)) => format!("Serverless, {}", number::unit(v.serverless_memory, "MB")),
        _ => String::new(),
    }
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Variants,
    Shadow,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Variants, Self::Shadow, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Variants", "Shadow variants", "Tags"];
}

/// The tables of an entered endpoint.
pub struct Tables {
    pub tab: Tab,
    pub(crate) variants: Table<Variant>,
    pub(crate) shadow: Table<Variant>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered endpoint.
pub type View = page::View<Tables>;
/// Embedded at `app.sagemaker_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Endpoint;
    type Detail = EndpointDetail;

    const SERVICE: Service = Service::SageMakerEndpoints;
    const ROOT: &'static str = "SageMaker";
    const LIST_KEY: &'static str = "inventory:sagemaker-endpoints";
    const READ_PREFIX: &'static str = "sagemaker";
    const KIND: &'static str = "endpoint";
    const TITLE: &'static str = "Endpoints";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Endpoints",
        placeholder: "Search endpoints",
        no_items: "No SageMaker endpoints in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::SageMakerEndpoint);
    const LIST_READ: &'static str = "SageMaker endpoints read";
    const PAGE_READ: &'static str = "SageMaker endpoint read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Endpoint>) -> String {
        let route = match entered {
            Some(e) => format!("/endpoints/{}", component(&e.name)),
            None => "/endpoints".into(),
        };
        ConsoleUrl::regional(region, "/sagemaker/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.sagemaker_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.sagemaker_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, sagemaker_state, selected)
    }

    fn list_table() -> Table<Endpoint> {
        list::table(COLUMNS, SHOWN, "Name")
    }

    fn id(row: &Endpoint) -> &str {
        &row.name
    }

    fn arn(row: &Endpoint) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Endpoint>> {
        SageMakerClient::new(config).list_endpoints().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Endpoint,
    ) -> impl std::future::Future<Output = anyhow::Result<EndpointDetail>> + Send + 'static {
        let name = row.name.clone();
        async move { SageMakerClient::new(config).endpoint_details(&name).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            variants: Table::new(VARIANT_COLUMNS),
            shadow: Table::new(VARIANT_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.variants.clear();
        self.shadow.clear();
        self.tags.clear();
    }

    /// A failed tags read fills no rows: its error shows instead.
    fn fill(&mut self, d: &EndpointDetail) {
        self.variants.rows.items = d.variants.clone().into();
        self.shadow.rows.items = d.shadow_variants.clone().into();
        let tags = &page::lazy_rows(&d.tags);
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Variants => variants,
        Tab::Shadow => shadow,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    /// The variants stay without their configuration: its error shows above
    /// them; the tags fail on their own.
    fn section_error<'a>(&self, d: &'a EndpointDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Variants | Tab::Shadow => d.config.as_ref().err(),
            Tab::Tags => page::lazy_error(&d.tags),
        };
        error.map(String::as_str)
    }

    /// Tags read the first time they are shown; the variants come with the endpoint.
    fn read_tab(
        config: &AwsConfig,
        _row: &Endpoint,
        d: &EndpointDetail,
        tab: usize,
    ) -> Option<page::TabRead<EndpointDetail>> {
        let c = SageMakerClient::new(config.clone());
        let id = d.endpoint.arn.clone();
        Some(match Tab::ALL.get(tab)? {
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
        source: &Endpoint,
        detail: Option<&EndpointDetail>,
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
            Tab::Variants => {
                let texts = Texts {
                    title: "Variants",
                    placeholder: "Filter variants",
                    no_items: "This endpoint has no production variant.",
                };
                let table = &self.variants;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Shadow => {
                let texts = Texts {
                    title: "Shadow variants",
                    placeholder: "Filter shadow variants",
                    no_items: "This endpoint has no shadow variant.",
                };
                let table = &self.shadow;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this endpoint.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane. The name comes from the entered row; every other
/// field only from the fresh read, the configuration's when it was read.
pub(crate) fn fields(
    source: &Endpoint,
    detail: Option<&EndpointDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&EndpointDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    let c = |read: fn(&EndpointConfig) -> String| {
        fresh(status, detail, |d| {
            value(&d.config.as_ref().map(read).unwrap_or_default())
        })
    };
    vec![
        ("Name", value(&source.name)),
        ("Status", f(|d| words::camel(&d.endpoint.status))),
        ("ARN", f(|d| d.endpoint.arn.clone())),
        ("URL", f(|d| d.url.clone())),
        ("Endpoint configuration", f(|d| d.config_name.clone())),
        ("Endpoint configuration ARN", c(|c| c.arn.clone())),
        (
            "Endpoint configuration creation time",
            c(|c| c.created.clone()),
        ),
        ("Creation time", f(|d| d.endpoint.created.clone())),
        ("Last updated", f(|d| d.endpoint.modified.clone())),
        ("Failure reason", f(|d| d.failure_reason.clone())),
        ("Execution role", c(|c| c.execution_role.clone())),
        ("KMS key", c(|c| c.kms_key.clone())),
        (
            "Network isolation",
            c(|c| flag::enabled(c.network_isolation)),
        ),
        ("Subnets", c(|c| crate::ui::network::join(&c.subnets))),
        (
            "Security groups",
            c(|c| crate::ui::network::join(&c.security_groups)),
        ),
        ("Data capture", f(|d| flag::enabled(d.data_capture))),
        ("Capture destination", f(|d| d.capture_destination.clone())),
        ("Capture status", f(|d| words::sentence(&d.capture_status))),
        (
            "Capture sampling percentage",
            f(|d| {
                d.capture_sampling
                    .map(|p| format!("{p}%"))
                    .unwrap_or_default()
            }),
        ),
        ("Capture KMS key", f(|d| d.capture_kms_key.clone())),
        ("Async output", c(|c| c.async_output.clone())),
        ("Async failures", c(|c| c.async_failure.clone())),
        ("Async success topic", c(|c| c.async_success_topic.clone())),
        ("Async error topic", c(|c| c.async_error_topic.clone())),
        (
            "Max concurrent invocations per instance",
            c(|c| number::count(c.async_max_concurrent)),
        ),
    ]
}

#[cfg(test)]
mod tests;
