//! GuardDuty › Findings: the findings of the Region not archived, on the
//! shared spec table, then one finding with its Details and its Resource and
//! Action tabs. Enter opens a finding; one read fills the page, its
//! resource and action failing on their own, see
//! `rusticity_core::guardduty::FindingDetail`. No finding is archived or
//! marked and nothing changes. The list and page behavior is shared, see
//! `crate::vpc::page`.
use crate::ui::settings::{self, Setting};
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::CyclicEnum,
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{fresh, tab_table},
    },
    spec_table::{Keys, Spec, Table, Texts},
    ui::{flag, number, palette::Palette},
    vpc::page,
};
use ratatui::prelude::*;
use rusticity_core::{
    guardduty::{Finding, FindingDetail},
    pagination::Capped,
    AwsConfig, GuardDutyClient,
};

/// `Critical` for 9.0 and up, `High` from 7.0, `Medium` from 4.0, else
/// `Low`; empty when the API returned no severity.
pub(crate) fn severity(value: Option<f64>) -> &'static str {
    match value {
        None => "",
        Some(v) if v >= 9.0 => "Critical",
        Some(v) if v >= 7.0 => "High",
        Some(v) if v >= 4.0 => "Medium",
        Some(_) => "Low",
    }
}

/// Critical and High red, Medium yellow, Low the default color.
pub(crate) const SEVERITIES: Palette = Palette {
    good: &[],
    busy: &["Medium"],
    bad: &["Critical", "High"],
};

/// `Instance: i-0abc`; the type alone when it has no ID here.
fn resource(f: &Finding) -> String {
    match (f.resource_type.as_str(), f.resource_id.as_str()) {
        ("", _) => String::new(),
        (kind, "") => kind.to_string(),
        (kind, id) => format!("{kind}: {id}"),
    }
}

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Finding> = &[
    ("Finding type", |f| f.finding_type.clone()),
    ("Severity", |f| severity(f.severity).to_string()),
    ("Resource", resource),
    ("Account ID", |f| f.account_id.clone()),
    ("Last seen", |f| f.last_seen.clone()),
    ("Count", |f| number::count(f.count)),
    ("Created", |f| f.created.clone()),
    ("Title", |f| f.title.clone()),
    ("Finding ID", |f| f.id.clone()),
    ("ARN", |f| f.arn.clone()),
];

/// The columns shown until Preferences changes them.
const SHOWN: &[&str] = &[
    "Finding type",
    "Severity",
    "Resource",
    "Account ID",
    "Last seen",
    "Count",
    "Created",
];

/// The fields of the resource or the action of a finding, as settings rows
/// of `section`.
fn attributes(
    section: &'static str,
    rows: &std::result::Result<Vec<(String, String)>, String>,
) -> Vec<Setting> {
    let rows = rows.as_deref().unwrap_or_default();
    rows.iter()
        .map(|(field, value)| Setting {
            section,
            field: field.clone(),
            value: value.clone(),
        })
        .collect()
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Resource,
    Action,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Resource, Self::Action];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Resource", "Action"];
}

/// The tables of an entered finding.
pub struct Tables {
    pub tab: Tab,
    pub(crate) resource: Table<Setting>,
    pub(crate) action: Table<Setting>,
}

/// The entered finding.
pub type View = page::View<Tables>;
/// Embedded at `app.guardduty_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Finding;
    type Detail = FindingDetail;

    const SERVICE: Service = Service::GuardDutyFindings;
    const ROOT: &'static str = "GuardDuty";
    const LIST_KEY: &'static str = "inventory:guardduty-findings";
    const READ_PREFIX: &'static str = "guardduty";
    const KIND: &'static str = "finding";
    const TITLE: &'static str = "Findings";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Findings",
        placeholder: "Search findings",
        no_items: "No findings in this Region. If GuardDuty is not turned on here, there are none.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::GuardDutyFinding);
    const LIST_READ: &'static str = "GuardDuty findings read";
    const PAGE_READ: &'static str = "GuardDuty finding read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Finding>) -> String {
        let fragment = match entered {
            Some(f) => format!("/findings?search=id%3D{}", component(&f.id)),
            None => "/findings".into(),
        };
        ConsoleUrl::regional(region, "/guardduty/home")
            .query("region", region)
            .fragment(fragment)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.guardduty_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.guardduty_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, guardduty_state, selected)
    }

    /// Latest activity first, as the console lists them.
    fn list_table() -> Table<Finding> {
        Table::new(COLUMNS)
            .showing(SHOWN)
            .sorting("Severity", |f| {
                f.severity.map_or(String::new(), |s| format!("{s:07.3}"))
            })
            .sorting("Count", |f| number::sort_key(f.count))
            .sorted_by(crate::sort::SortOrder::new(
                "Last seen",
                crate::common::SortDirection::Desc,
            ))
    }

    /// A finding is opened by its ARN, which holds its detector and ID.
    fn id(row: &Finding) -> &str {
        &row.arn
    }

    fn arn(row: &Finding) -> &str {
        &row.arn
    }

    /// The finding ID, as the console names it.
    fn label(row: &Finding) -> String {
        row.id.clone()
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Finding>> {
        Ok(Self::read_capped(config).await?.rows)
    }

    /// At most 500 findings: the title shows `(500+)` when there are more.
    async fn read_capped(config: AwsConfig) -> anyhow::Result<Capped<Finding>> {
        GuardDutyClient::new(config).list_findings().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Finding,
    ) -> impl std::future::Future<Output = anyhow::Result<FindingDetail>> + Send + 'static {
        let (detector, id) = (row.detector_id.clone(), row.id.clone());
        async move {
            GuardDutyClient::new(config)
                .finding_details(&detector, &id)
                .await
        }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            resource: settings::table(),
            action: settings::table(),
        }
    }

    fn clear(&mut self) {
        self.resource.clear();
        self.action.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &FindingDetail) {
        settings::fill(&mut self.resource, attributes("Resource", &d.resource));
        settings::fill(&mut self.action, attributes("Action", &d.action));
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Resource => resource,
        Tab::Action => action,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a FindingDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Resource => d.resource.as_ref().err(),
            Tab::Action => d.action.as_ref().err(),
        };
        error.map(String::as_str)
    }

    fn list_style(text: &str) -> Style {
        SEVERITIES.style(text)
    }

    fn fields(
        source: &Finding,
        detail: Option<&FindingDetail>,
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
            Tab::Resource => {
                let texts = Texts {
                    title: "Resource",
                    placeholder: "Filter resource fields",
                    no_items: "The finding names no resource.",
                };
                tab_table(
                    frame,
                    app,
                    &self.resource,
                    texts,
                    status,
                    error,
                    section,
                    area,
                )
            }
            Tab::Action => {
                let texts = Texts {
                    title: "Action",
                    placeholder: "Filter action fields",
                    no_items: "The finding names no action.",
                };
                tab_table(
                    frame,
                    app,
                    &self.action,
                    texts,
                    status,
                    error,
                    section,
                    area,
                )
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane. The finding ID comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &Finding,
    detail: Option<&FindingDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&FindingDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Finding ID", value(&source.id)),
        ("Title", f(|d| d.finding.title.clone())),
        ("Description", f(|d| d.finding.description.clone())),
        ("Severity", f(|d| severity(d.finding.severity).to_string())),
        ("Severity number", f(|d| number::count(d.finding.severity))),
        ("Finding type", f(|d| d.finding.finding_type.clone())),
        ("Account ID", f(|d| d.finding.account_id.clone())),
        ("Region", f(|d| d.finding.region.clone())),
        ("Created", f(|d| d.finding.created.clone())),
        ("Updated", f(|d| d.finding.updated.clone())),
        ("First seen", f(|d| d.finding.first_seen.clone())),
        ("Last seen", f(|d| d.finding.last_seen.clone())),
        ("Count", f(|d| number::count(d.finding.count))),
        ("Archived", f(|d| flag::yes_no(d.finding.archived))),
        ("ARN", f(|d| d.finding.arn.clone())),
    ]
}

#[cfg(test)]
mod tests;
