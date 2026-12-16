//! CloudWatch › Dashboards: every dashboard on the shared spec table, then
//! one dashboard with its Details and its Widgets and Source tabs. Enter
//! opens a dashboard; one read of its body fills the page, see
//! `rusticity_core::cw::dashboards::DashboardDetail`. A dashboard is global,
//! so its ARN has no Region. Nothing is ever put, changed or deleted. The
//! list and page behavior is shared, see `crate::vpc::page`.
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
    ui::number,
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::finder::ResourceKind;
use rusticity_core::{
    cw::dashboards::{Dashboard, DashboardDetail, DashboardsClient, Widget},
    AwsConfig,
};

/// The console columns the list reads; the ARN is in Preferences only.
pub(crate) const COLUMNS: Spec<Dashboard> = &[
    ("Name", |d| d.name.clone()),
    ("Last updated", |d| d.last_modified.clone()),
    ("Size", |d| number::unit(d.size, "bytes")),
    ("ARN", |d| d.arn.clone()),
];

/// The columns shown until Preferences changes them.
const SHOWN: &[&str] = &["Name", "Last updated", "Size"];

/// The Widgets tab columns: what each widget of the body is and shows.
pub(crate) const WIDGET_COLUMNS: Spec<Widget> = &[
    ("Type", |w| w.kind.clone()),
    ("Title", |w| w.title.clone()),
    ("Region", |w| w.region.clone()),
    ("Shows", |w| w.shows()),
];

/// The Source tab: the body, one numbered line per row.
pub(crate) const SOURCE_COLUMNS: Spec<(usize, String)> = &[("Source", |line| line.1.clone())];

/// The body as the shared document view shows it, one numbered line each:
/// the Source tab scrolls by moving through these rows.
fn source_lines(body: &str) -> Vec<(usize, String)> {
    crate::ui::document::text(body)
        .lines()
        .map(String::from)
        .enumerate()
        .collect()
}

/// Tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Widgets,
    Source,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Widgets, Self::Source];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Widgets", "Source"];
}

/// The tables of an entered dashboard.
pub struct Tables {
    pub tab: Tab,
    pub(crate) widgets: Table<Widget>,
    /// Lines in document order, by line number; the selected one is the
    /// first on screen.
    pub(crate) source: Table<(usize, String)>,
    /// The body as shown.
    source_document: Vec<Line<'static>>,
}

/// The entered dashboard.
pub type View = page::View<Tables>;
/// Embedded at `app.cw_dashboards_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Dashboard;
    type Detail = DashboardDetail;

    const SERVICE: Service = Service::CloudWatchDashboards;
    const ROOT: &'static str = "CloudWatch";
    const LIST_KEY: &'static str = "inventory:cloudwatch-dashboards";
    const READ_PREFIX: &'static str = "cloudwatch";
    const KIND: &'static str = "dashboard";
    const TITLE: &'static str = "Dashboards";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Dashboards",
        placeholder: "Filter dashboards",
        no_items: "No dashboards in this account.",
    };
    const LIST_READ: &'static str = "CloudWatch dashboards read";
    const PAGE_READ: &'static str = "CloudWatch dashboard read failed";
    const FINDER: Option<ResourceKind> = Some(ResourceKind::CloudWatchDashboard);

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Dashboard>) -> String {
        let url = ConsoleUrl::regional(region, "/cloudwatch/home").query("region", region);
        match entered {
            Some(d) => url
                .fragment(format!("dashboards/dashboard/{}", component(&d.name)))
                .finish(),
            None => url.fragment("dashboards:").finish(),
        }
    }

    fn state(app: &App) -> &State {
        &app.cw_dashboards_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.cw_dashboards_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, cw_dashboards_state, selected)
    }

    fn list_table() -> Table<Dashboard> {
        list::table(COLUMNS, SHOWN, "Name").sorting("Size", |d| number::sort_key(d.size))
    }

    /// The name is the one identity of a dashboard, and what its ARN ends in.
    fn id(row: &Dashboard) -> &str {
        &row.name
    }

    fn arn(row: &Dashboard) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Dashboard>> {
        DashboardsClient::new(config).list_dashboards().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Dashboard,
    ) -> impl std::future::Future<Output = anyhow::Result<DashboardDetail>> + Send + 'static {
        let row = row.clone();
        async move { DashboardsClient::new(config).dashboard_details(&row).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            widgets: Table::new(WIDGET_COLUMNS),
            source: Table::new(SOURCE_COLUMNS).sorting("Source", |l| format!("{:08}", l.0)),
            source_document: Vec::new(),
        }
    }

    fn clear(&mut self) {
        self.widgets.clear();
        self.source.clear();
        self.source_document.clear();
    }

    /// A body that is not JSON fills no widgets: its error shows instead.
    fn fill(&mut self, d: &DashboardDetail) {
        self.widgets.rows.items = d.widgets.clone().unwrap_or_default().into();
        self.source.rows.items = source_lines(&d.body).into();
        self.source_document = crate::ui::document::lines(&d.body);
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Widgets => widgets,
        Tab::Source => source,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a DashboardDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Widgets => d.widgets.as_ref().err().map(String::as_str),
            Tab::Source => None,
        }
    }

    /// No list cell has a color: a time or size is no state.
    fn list_style(_text: &str) -> Style {
        Style::default()
    }

    fn fields(
        source: &Dashboard,
        detail: Option<&DashboardDetail>,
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
            Tab::Widgets => {
                let texts = Texts {
                    title: "Widgets",
                    placeholder: "Filter widgets",
                    no_items: "This dashboard has no widgets.",
                };
                tab_table(
                    frame,
                    app,
                    &self.widgets,
                    texts,
                    status,
                    error,
                    section,
                    area,
                )
            }
            Tab::Source if status.is_ready() && !self.source_document.is_empty() => {
                crate::ui::document::render(
                    frame,
                    area,
                    "Source",
                    &self.source_document,
                    self.source.rows.selected,
                )
            }
            Tab::Source => {
                let texts = Texts {
                    title: "Source",
                    placeholder: "Filter source",
                    no_items: "This dashboard has no body.",
                };
                tab_table(
                    frame,
                    app,
                    &self.source,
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

/// The Details pane. The name comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &Dashboard,
    detail: Option<&DashboardDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&DashboardDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Name", value(&source.name)),
        ("ARN", f(|d| d.dashboard.arn.clone())),
        ("Last updated", f(|d| d.dashboard.last_modified.clone())),
        (
            "Widgets",
            f(|d| number::count(d.widgets.as_ref().ok().map(Vec::len))),
        ),
        ("Default Region", f(|d| d.default_region.clone())),
        ("Period override", f(|d| d.period_override.clone())),
    ]
}

#[cfg(test)]
mod tests;
