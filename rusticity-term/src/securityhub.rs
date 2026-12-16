//! Security Hub › Findings: the active findings of the Region that are new
//! or notified, on the shared spec table, then one finding with its Details
//! and its Resources, Remediation and Network tabs. Enter opens a finding;
//! one read fills the page, see `rusticity_core::securityhub::Finding`. No
//! finding or workflow is updated and nothing changes. The list and page
//! behavior is shared, see `crate::vpc::page`.
use crate::ui::settings::{self, Setting};
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::CyclicEnum,
    console::ConsoleUrl,
    elb::{
        keys,
        view::{fresh, tab_table},
    },
    spec_table::{Keys, Spec, Table, Texts},
    ui::{number, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::finder::ResourceKind;
use rusticity_core::{
    pagination::Capped,
    securityhub::{Finding, FindingNetwork, FindingResource},
    AwsConfig, SecurityHubClient,
};

/// Critical and High red, Medium yellow, as the GuardDuty severities.
pub(crate) use crate::guardduty::SEVERITIES;

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Finding> = &[
    ("Severity", |f| words::sentence(&f.severity_label)),
    ("Workflow status", |f| words::sentence(&f.workflow_status)),
    ("Record state", |f| words::sentence(&f.record_state)),
    ("Region", |f| f.region.clone()),
    ("Account ID", |f| f.account_id.clone()),
    ("Company", |f| f.company.clone()),
    ("Product", |f| f.product.clone()),
    ("Title", |f| f.title.clone()),
    ("Resource type", |f| {
        f.resources
            .first()
            .map(|r| r.resource_type.clone())
            .unwrap_or_default()
    }),
    ("Resource ID", |f| {
        f.resources
            .first()
            .map(|r| r.id.clone())
            .unwrap_or_default()
    }),
    ("Compliance status", |f| {
        words::sentence(&f.compliance_status)
    }),
    ("Updated at", |f| f.updated.clone()),
    ("ID", |f| f.id.clone()),
    ("Generator ID", |f| f.generator_id.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Severity",
    "Workflow status",
    "Record state",
    "Region",
    "Account ID",
    "Company",
    "Product",
    "Title",
    "Resource type",
    "Resource ID",
    "Compliance status",
    "Updated at",
];

/// The Resources columns.
pub(crate) const RESOURCE_COLUMNS: Spec<FindingResource> = &[
    ("Type", |r| r.resource_type.clone()),
    ("ID", |r| r.id.clone()),
    ("Partition", |r| r.partition.clone()),
    ("Region", |r| r.region.clone()),
];

/// The most severe first when sorted by severity.
fn severity_rank(f: &Finding) -> String {
    let rank = match f.severity_label.as_str() {
        "CRITICAL" => 5,
        "HIGH" => 4,
        "MEDIUM" => 3,
        "LOW" => 2,
        "INFORMATIONAL" => 1,
        _ => 0,
    };
    format!("{rank}-{:03}", f.severity_score.unwrap_or_default())
}

/// The settings rows of `section`, the fields with a value only.
fn rows(section: &'static str, fields: Vec<(&'static str, String)>) -> Vec<Setting> {
    settings::section(
        section,
        fields.into_iter().filter(|(_, v)| !v.is_empty()).collect(),
    )
}

/// The recommendation of a finding: its text and its URL.
fn remediation(f: &Finding) -> Vec<Setting> {
    rows(
        "Remediation",
        vec![
            ("Recommendation text", f.recommendation_text.clone()),
            ("Recommendation URL", f.recommendation_url.clone()),
        ],
    )
}

/// The network of a finding; none when it has none.
fn network(f: &Finding) -> Vec<Setting> {
    let Some(n): Option<&FindingNetwork> = f.network.as_ref() else {
        return Vec::new();
    };
    rows(
        "Network",
        vec![
            ("Direction", words::sentence(&n.direction)),
            ("Protocol", n.protocol.clone()),
            ("Source IPv4 address", n.source_ipv4.clone()),
            ("Source IPv6 address", n.source_ipv6.clone()),
            ("Source port", number::count(n.source_port)),
            ("Source domain", n.source_domain.clone()),
            ("Destination IPv4 address", n.destination_ipv4.clone()),
            ("Destination IPv6 address", n.destination_ipv6.clone()),
            ("Destination port", number::count(n.destination_port)),
            ("Destination domain", n.destination_domain.clone()),
        ],
    )
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Resources,
    Remediation,
    Network,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Resources, Self::Remediation, Self::Network];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Resources", "Remediation", "Network"];
}

/// The tables of an entered finding.
pub struct Tables {
    pub tab: Tab,
    pub(crate) resources: Table<FindingResource>,
    pub(crate) remediation: Table<Setting>,
    pub(crate) network: Table<Setting>,
}

/// The entered finding.
pub type View = page::View<Tables>;
/// Embedded at `app.securityhub_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Finding;
    type Detail = Finding;

    const SERVICE: Service = Service::SecurityHubFindings;
    const ROOT: &'static str = "Security Hub";
    const LIST_KEY: &'static str = "inventory:securityhub-findings";
    const READ_PREFIX: &'static str = "securityhub";
    const KIND: &'static str = "finding";
    const TITLE: &'static str = "Findings";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Findings",
        placeholder: "Search findings",
        no_items: "No active new or notified findings in this Region. Security Hub may not be turned on here.",
    };
    const LIST_READ: &'static str = "Security Hub findings read";
    const PAGE_READ: &'static str = "Security Hub finding read failed";
    const FINDER: Option<ResourceKind> = Some(ResourceKind::SecurityHubFinding);

    /// By its ID, an ARN, named by its last part.
    fn identity(row: &Finding) -> (&str, String, &str) {
        let name = row.id.rsplit('/').next().unwrap_or_default().to_string();
        (&row.id, name, &row.id)
    }

    /// The console Findings page, for the list and a finding alike.
    fn console(region: &str, _entered: Option<&Finding>) -> String {
        ConsoleUrl::regional(region, "/securityhub/home")
            .query("region", region)
            .fragment("/findings")
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.securityhub_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.securityhub_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, securityhub_state, selected)
    }

    /// Latest update first, as the console lists them.
    fn list_table() -> Table<Finding> {
        list::table(COLUMNS, SHOWN, "Updated at")
            .sorting("Severity", severity_rank)
            .sorted_by(crate::sort::SortOrder::new(
                "Updated at",
                crate::common::SortDirection::Desc,
            ))
    }

    /// A finding goes by its ID, which is an ARN for AWS products.
    fn id(row: &Finding) -> &str {
        &row.id
    }

    fn label(row: &Finding) -> String {
        row.title.clone()
    }

    /// The finding ID: an ARN for AWS products.
    fn arn(row: &Finding) -> &str {
        &row.id
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Finding>> {
        Ok(Self::read_capped(config).await?.rows)
    }

    /// At most 1000 findings: the title shows `(1000+)` when there are more.
    async fn read_capped(config: AwsConfig) -> anyhow::Result<Capped<Finding>> {
        SecurityHubClient::new(config).list_findings().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Finding,
    ) -> impl std::future::Future<Output = anyhow::Result<Finding>> + Send + 'static {
        let id = row.id.clone();
        async move { SecurityHubClient::new(config).finding_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            resources: Table::new(RESOURCE_COLUMNS),
            remediation: settings::table(),
            network: settings::table(),
        }
    }

    fn clear(&mut self) {
        self.resources.clear();
        self.remediation.clear();
        self.network.clear();
    }

    fn fill(&mut self, d: &Finding) {
        self.resources.rows.items = d.resources.clone().into();
        settings::fill(&mut self.remediation, remediation(d));
        settings::fill(&mut self.network, network(d));
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Resources => resources,
        Tab::Remediation => remediation,
        Tab::Network => network,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn list_style(text: &str) -> Style {
        SEVERITIES.style(text)
    }

    fn fields(
        source: &Finding,
        detail: Option<&Finding>,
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
            Tab::Resources => {
                let texts = Texts {
                    title: "Resources",
                    placeholder: "Filter resources",
                    no_items: "The finding names no resources.",
                };
                let table = &self.resources;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Remediation => {
                let texts = Texts {
                    title: "Remediation",
                    placeholder: "Filter remediation fields",
                    no_items: "The finding has no remediation.",
                };
                let table = &self.remediation;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Network => {
                let texts = Texts {
                    title: "Network",
                    placeholder: "Filter network fields",
                    no_items: "The finding has no network details.",
                };
                let table = &self.network;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane. The ID and title come from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &Finding,
    detail: Option<&Finding>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&Finding) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Title", value(&source.title)),
        ("ID", value(&source.id)),
        ("Description", f(|d| d.description.clone())),
        ("Severity label", f(|d| words::sentence(&d.severity_label))),
        ("Severity score", f(|d| number::count(d.severity_score))),
        ("Types", f(|d| d.types.join(", "))),
        ("Generator ID", f(|d| d.generator_id.clone())),
        ("Created at", f(|d| d.created.clone())),
        ("Updated at", f(|d| d.updated.clone())),
        ("First observed at", f(|d| d.first_observed.clone())),
        ("Last observed at", f(|d| d.last_observed.clone())),
        (
            "Workflow status",
            f(|d| words::sentence(&d.workflow_status)),
        ),
        ("Record state", f(|d| words::sentence(&d.record_state))),
        (
            "Compliance status",
            f(|d| words::sentence(&d.compliance_status)),
        ),
        (
            "Related requirements",
            f(|d| d.related_requirements.join(", ")),
        ),
        ("Product", f(|d| d.product.clone())),
        ("Company", f(|d| d.company.clone())),
        ("Region", f(|d| d.region.clone())),
        ("Account ID", f(|d| d.account_id.clone())),
    ]
}

#[cfg(test)]
mod tests;
