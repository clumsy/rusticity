//! CloudWatch › Metrics: every metric of the Region on the shared spec
//! table, by namespace, name and dimensions; then one metric with its
//! Details and its Graph and Datapoints tabs. Enter opens a metric; one
//! read of its statistics over the last three hours fills the page, see
//! `rusticity_core::cw::metrics::MetricDetail`. A metric has no ARN, so it
//! is no finder, bookmark or related-resource target. Nothing is ever put,
//! changed or deleted. The list and page behavior is shared, see
//! `crate::vpc::page`.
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
    ui::number,
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    cw::metrics::{Metric, MetricDetail, MetricsClient, Point, PERIOD, WINDOW},
    pagination::Capped,
    AwsConfig,
};

/// The console columns of the All metrics browser.
pub(crate) const COLUMNS: Spec<Metric> = &[
    ("Namespace", |m| m.namespace.clone()),
    ("Metric name", |m| m.name.clone()),
    ("Dimensions", |m| m.dimension_text()),
];

/// The columns shown until Preferences changes them.
const SHOWN: &[&str] = &["Namespace", "Metric name", "Dimensions"];

/// A statistic as a cell: up to two decimals, empty when not returned.
fn stat(value: Option<f64>) -> String {
    value.map_or_else(String::new, |v| {
        let text = format!("{v:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    })
}

/// The Datapoints tab columns: every statistic of one period.
pub(crate) const POINT_COLUMNS: Spec<Point> = &[
    ("Time", |p| {
        crate::common::format_unix_timestamp(&p.time.to_string())
    }),
    ("Average", |p| stat(p.average)),
    ("Minimum", |p| stat(p.minimum)),
    ("Maximum", |p| stat(p.maximum)),
    ("Sum", |p| stat(p.sum)),
    ("Sample count", |p| stat(p.samples)),
    ("Unit", |p| p.unit.clone()),
];

/// One statistic of a datapoint.
type Read = fn(&Point) -> Option<f64>;

/// The statistics the Graph tab charts, in its order.
const STATISTICS: &[(&str, Read)] = &[
    ("Average", |p| p.average),
    ("Minimum", |p| p.minimum),
    ("Maximum", |p| p.maximum),
    ("Sum", |p| p.sum),
    ("Sample count", |p| p.samples),
];

/// The Graph tab: one row per chart; the selected one is the first on
/// screen.
pub(crate) const CHART_COLUMNS: Spec<(usize, String)> = &[("Chart", |c| c.1.clone())];

/// Tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Graph,
    Datapoints,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Graph, Self::Datapoints];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Graph", "Datapoints"];
}

/// The tables of an entered metric.
pub struct Tables {
    pub tab: Tab,
    /// One row per statistic charted.
    pub(crate) charts: Table<(usize, String)>,
    pub(crate) points: Table<Point>,
    /// The points read, oldest first, for the charts.
    series: Vec<Point>,
}

/// The entered metric.
pub type View = page::View<Tables>;
/// Embedded at `app.cw_metrics_state`.
pub type State = page::State<Tables>;

/// `text` as the console writes a string in a metrics graph link: `'` then
/// the text, each character outside `[A-Za-z0-9_.-]` as `*` and its hex
/// code (`/` is `*2f`).
fn link_text(text: &str) -> String {
    let mut out = String::from("'");
    for c in text.chars() {
        match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '.' | '-' => out.push(c),
            '$' => out.push('!'),
            c if (c as u32) < 0x100 => out.push_str(&format!("*{:02x}", c as u32)),
            c => out.push_str(&format!("**{:04x}", c as u32)),
        }
    }
    out
}

impl page::Page for Tables {
    type Row = Metric;
    type Detail = MetricDetail;

    const SERVICE: Service = Service::CloudWatchMetrics;
    const ROOT: &'static str = "CloudWatch";
    const LIST_KEY: &'static str = "inventory:cloudwatch-metrics";
    const READ_PREFIX: &'static str = "cloudwatch";
    const KIND: &'static str = "metric";
    const TITLE: &'static str = "Metrics";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Metrics",
        placeholder: "Filter metrics",
        no_items: "No metrics in this Region.",
    };
    const LIST_READ: &'static str = "CloudWatch metrics read";
    const PAGE_READ: &'static str = "CloudWatch metric read failed";

    /// The All metrics browser, or a graph of `entered`.
    // shortcut: the graph link is built the way the console writes one;
    // check it against the console when it changes.
    fn console(region: &str, entered: Option<&Metric>) -> String {
        let url = ConsoleUrl::regional(region, "/cloudwatch/home").query("region", region);
        let Some(m) = entered else {
            return url.fragment("metricsV2:").finish();
        };
        let mut metric = format!("~{}~{}", link_text(&m.namespace), link_text(&m.name));
        for (key, value) in &m.dimensions {
            metric.push_str(&format!("~{}~{}", link_text(key), link_text(value)));
        }
        url.fragment(format!(
            "metricsV2:graph=~(metrics~(~({metric}))~region~{}~stat~'Average~period~{PERIOD})",
            link_text(region)
        ))
        .finish()
    }

    fn state(app: &App) -> &State {
        &app.cw_metrics_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.cw_metrics_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, cw_metrics_state, selected)
    }

    fn list_table() -> Table<Metric> {
        list::table(COLUMNS, SHOWN, "Namespace")
    }

    /// Namespace, name and dimensions: what tells two metrics apart.
    fn id(row: &Metric) -> &str {
        &row.id
    }

    fn label(row: &Metric) -> String {
        row.name.clone()
    }

    /// A metric has no ARN.
    fn arn(_row: &Metric) -> &str {
        ""
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Metric>> {
        Ok(Self::read_capped(config).await?.rows)
    }

    /// At most 10,000 metrics: the title shows `(10000+)` when there are
    /// more.
    async fn read_capped(config: AwsConfig) -> anyhow::Result<Capped<Metric>> {
        MetricsClient::new(config).list_metrics().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Metric,
    ) -> impl std::future::Future<Output = anyhow::Result<MetricDetail>> + Send + 'static {
        let row = row.clone();
        async move {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs() as i64;
            MetricsClient::new(config).metric_details(&row, now).await
        }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            charts: Table::new(CHART_COLUMNS),
            points: Table::new(POINT_COLUMNS).sorted_by(crate::sort::SortOrder::new(
                "Time",
                crate::common::SortDirection::Desc,
            )),
            series: Vec::new(),
        }
    }

    fn clear(&mut self) {
        self.charts.clear();
        self.points.clear();
        self.series.clear();
    }

    /// A failed statistics read fills neither tab: its error shows instead.
    fn fill(&mut self, d: &MetricDetail) {
        let points = d.points.clone().unwrap_or_default();
        self.charts.rows.items = STATISTICS
            .iter()
            .enumerate()
            .map(|(i, (name, _))| (i, name.to_string()))
            .collect::<Vec<_>>()
            .into();
        self.points.rows.items = points.clone().into();
        self.series = points;
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Graph => charts,
        Tab::Datapoints => points,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    /// The Graph tab's rows are its charts: no count.
    fn counted(&self) -> bool {
        self.tab != Tab::Graph
    }

    fn section_error<'a>(&self, d: &'a MetricDetail) -> Option<&'a str> {
        d.points.as_ref().err().map(String::as_str)
    }

    /// No list cell has a color: a metric is no state.
    fn list_style(_text: &str) -> Style {
        Style::default()
    }

    fn fields(
        source: &Metric,
        detail: Option<&MetricDetail>,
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
            Tab::Graph if status.is_ready() && section.is_none() => {
                let data: Vec<Vec<(i64, f64)>> = STATISTICS
                    .iter()
                    .map(|(_, read)| {
                        self.series
                            .iter()
                            .filter_map(|p| read(p).map(|v| (p.time, v)))
                            .collect()
                    })
                    .collect();
                let unit = self
                    .series
                    .iter()
                    .map(|p| p.unit.as_str())
                    .find(|u| !u.is_empty());
                let charts: Vec<_> = STATISTICS
                    .iter()
                    .zip(&data)
                    .map(|((name, _), data)| crate::ui::monitoring::MetricChart {
                        title: name,
                        data,
                        y_axis_label: unit.unwrap_or_default(),
                        x_axis_label: None,
                        ..Default::default()
                    })
                    .collect();
                crate::ui::monitoring::render_monitoring_tab(
                    frame,
                    area,
                    &charts,
                    &[],
                    &[],
                    &[],
                    self.charts.rows.selected,
                );
            }
            Tab::Graph => {
                let texts = Texts {
                    title: "Graph",
                    placeholder: "Filter charts",
                    no_items: "No datapoints in the last 3 hours.",
                };
                tab_table(
                    frame,
                    app,
                    &self.charts,
                    texts,
                    status,
                    error,
                    section,
                    area,
                )
            }
            Tab::Datapoints => {
                let texts = Texts {
                    title: "Datapoints",
                    placeholder: "Filter datapoints",
                    no_items: "No datapoints in the last 3 hours.",
                };
                tab_table(
                    frame,
                    app,
                    &self.points,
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

/// The Details pane. The namespace, name and dimensions come from the
/// entered row; the unit and datapoints only from the fresh read.
pub(crate) fn fields(
    source: &Metric,
    detail: Option<&MetricDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&MetricDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Namespace", value(&source.namespace)),
        ("Metric name", value(&source.name)),
        ("Dimensions", value(&source.dimension_text())),
        (
            "Unit",
            f(|d| {
                let points = d.points.as_ref().ok();
                points
                    .and_then(|p| p.iter().map(|p| p.unit.clone()).find(|u| !u.is_empty()))
                    .unwrap_or_default()
            }),
        ),
        (
            "Datapoints",
            f(|d| number::count(d.points.as_ref().ok().map(Vec::len))),
        ),
        (
            "Period",
            value(&crate::ui::duration::seconds(Some(PERIOD as i64))),
        ),
        (
            "Time range",
            value(&format!("Last {} hours", WINDOW / 3600)),
        ),
    ]
}

#[cfg(test)]
mod tests;
