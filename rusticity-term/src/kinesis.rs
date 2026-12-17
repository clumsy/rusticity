//! Kinesis › Data streams: the data streams of the Region on the shared
//! spec table, then one stream with its Details and its Shards, Enhanced
//! fan-out and Tags tabs. Enter opens a stream; one read fills the page,
//! the shards, consumers and tags failing on their own, see
//! `rusticity_core::kinesis::StreamDetail`. No record is ever read. The
//! list and page behavior is shared, see `crate::vpc::page`.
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
    ui::words,
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    kinesis::{StreamConsumer, StreamDetail, StreamShard},
    policy::Statement,
    AwsConfig, DataStream, KinesisClient,
};

/// The console columns the list reads, then the ARN.
pub(crate) const COLUMNS: Spec<DataStream> = &[
    ("Data stream name", |s| s.name.clone()),
    ("Status", |s| words::sentence(&s.status)),
    ("Capacity mode", |s| mode(&s.mode)),
    ("Creation time", |s| s.created.clone()),
    ("ARN", |s| s.arn.clone()),
];

/// The columns shown until Preferences changes them.
const SHOWN: &[&str] = &[
    "Data stream name",
    "Status",
    "Capacity mode",
    "Creation time",
];

/// The Shards columns.
pub(crate) const SHARD_COLUMNS: Spec<StreamShard> = &[
    ("Shard ID", |s| s.id.clone()),
    ("Status", |s| shard_status(s).into()),
    ("Parent shard", |s| s.parent.clone()),
    ("Adjacent parent shard", |s| s.adjacent_parent.clone()),
    ("Starting hash key", |s| s.starting_hash_key.clone()),
    ("Ending hash key", |s| s.ending_hash_key.clone()),
    ("Starting sequence number", |s| s.starting_sequence.clone()),
    ("Ending sequence number", |s| s.ending_sequence.clone()),
];

/// The Enhanced fan-out columns.
pub(crate) const CONSUMER_COLUMNS: Spec<StreamConsumer> = &[
    ("Consumer name", |c| c.name.clone()),
    ("Status", |c| words::sentence(&c.status)),
    ("Registration time", |c| c.created.clone()),
    ("Consumer ARN", |c| c.arn.clone()),
];

/// The Data stream sharing columns shown: the statements of the
/// resource-based policy; Condition is in Preferences.
const SHARING_SHOWN: &[&str] = &["Statement ID", "Effect", "Principal", "Action", "Resource"];

/// The console name of a capacity mode.
fn mode(raw: &str) -> String {
    match raw {
        "ON_DEMAND" => "On-demand".into(),
        other => words::sentence(other),
    }
}

/// A shard with an ending sequence number is closed.
fn shard_status(shard: &StreamShard) -> &'static str {
    if shard.id.is_empty() {
        ""
    } else if shard.ending_sequence.is_empty() {
        "Open"
    } else {
        "Closed"
    }
}

/// `24` as `1 day`, `36` as `36 hours`.
fn retention(hours: i32) -> String {
    match (hours % 24, hours / 24) {
        (0, 1) => "1 day".into(),
        (0, days) if days > 1 => format!("{days} days"),
        _ => format!("{hours} hours"),
    }
}

/// Active green; changing yellow; deleting red.
pub(crate) const STATES: crate::ui::palette::Palette = crate::ui::palette::Palette {
    good: &["Active", "Open"],
    busy: &["Creating", "Updating"],
    bad: &["Deleting"],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Shards,
    Consumers,
    Sharing,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Shards, Self::Consumers, Self::Sharing, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] =
        &["Shards", "Enhanced fan-out", "Data stream sharing", "Tags"];
}

/// The tables of an entered stream.
pub struct Tables {
    pub tab: Tab,
    pub(crate) shards: Table<StreamShard>,
    pub(crate) consumers: Table<StreamConsumer>,
    pub(crate) sharing: Table<Statement>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered stream.
pub type View = page::View<Tables>;
/// Embedded at `app.kinesis_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = DataStream;
    type Detail = StreamDetail;

    const SERVICE: Service = Service::KinesisDataStreams;
    const ROOT: &'static str = "Kinesis";
    const LIST_KEY: &'static str = "inventory:kinesis-data-streams";
    const READ_PREFIX: &'static str = "kinesis";
    const KIND: &'static str = "stream";
    const TITLE: &'static str = "Data streams";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Data streams",
        placeholder: "Search data streams",
        no_items: "No data streams in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::DataStream);
    const LIST_READ: &'static str = "Kinesis data streams read";
    const PAGE_READ: &'static str = "Kinesis data stream read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&DataStream>) -> String {
        let route = match entered {
            Some(s) => format!("/streams/details/{}/monitoring", component(&s.name)),
            None => "/streams/list".into(),
        };
        ConsoleUrl::regional(region, "/kinesis/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.kinesis_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.kinesis_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, kinesis_state, selected)
    }

    fn list_table() -> Table<DataStream> {
        list::table(COLUMNS, SHOWN, "Data stream name")
    }

    fn id(row: &DataStream) -> &str {
        &row.name
    }

    fn arn(row: &DataStream) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<DataStream>> {
        KinesisClient::new(config).list_streams().await
    }

    fn read_page(
        config: AwsConfig,
        row: &DataStream,
    ) -> impl std::future::Future<Output = anyhow::Result<StreamDetail>> + Send + 'static {
        let arn = row.arn.clone();
        async move { KinesisClient::new(config).stream_details(&arn).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            shards: Table::new(SHARD_COLUMNS),
            consumers: Table::new(CONSUMER_COLUMNS),
            sharing: crate::ui::policy::table(SHARING_SHOWN),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.shards.clear();
        self.consumers.clear();
        self.sharing.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &StreamDetail) {
        self.shards.rows.items = page::lazy_rows(&d.shards).into();
        self.consumers.rows.items = page::lazy_rows(&d.consumers).into();
        self.sharing.rows.items = page::lazy_rows(&d.sharing).into();
        let tags = &page::lazy_rows(&d.tags);
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Shards => shards,
        Tab::Consumers => consumers,
        Tab::Sharing => sharing,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a StreamDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Shards => page::lazy_error(&d.shards),
            Tab::Consumers => page::lazy_error(&d.consumers),
            Tab::Sharing => page::lazy_error(&d.sharing),
            Tab::Tags => page::lazy_error(&d.tags),
        };
        error.map(String::as_str)
    }

    /// Each tab reads the first time it is shown.
    fn read_tab(
        config: &AwsConfig,
        row: &DataStream,
        d: &StreamDetail,
        tab: usize,
    ) -> Option<page::TabRead<StreamDetail>> {
        let c = KinesisClient::new(config.clone());
        let id = row.arn.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Shards if d.shards.is_none() => {
                page::tab_read(async move { c.shards(&id).await }, |d, rows| {
                    d.shards = Some(rows)
                })
            }
            Tab::Consumers if d.consumers.is_none() => {
                page::tab_read(async move { c.consumers(&id).await }, |d, rows| {
                    d.consumers = Some(rows)
                })
            }
            Tab::Sharing if d.sharing.is_none() => {
                page::tab_read(async move { c.sharing(&id).await }, |d, rows| {
                    d.sharing = Some(rows)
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
        source: &DataStream,
        detail: Option<&StreamDetail>,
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
            Tab::Shards => {
                let texts = Texts {
                    title: "Shards",
                    placeholder: "Filter shards",
                    no_items: "This data stream has no shards.",
                };
                let table = &self.shards;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Consumers => {
                let texts = Texts {
                    title: "Enhanced fan-out consumers",
                    placeholder: "Filter consumers",
                    no_items: "No consumers use enhanced fan-out on this data stream.",
                };
                let table = &self.consumers;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Sharing => {
                let texts = Texts {
                    title: "Data stream sharing",
                    placeholder: "Filter policy statements",
                    no_items: "No resource-based policy is attached to this data stream.",
                };
                let table = &self.sharing;
                crate::ui::policy::render(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this data stream.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane. The name comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &DataStream,
    detail: Option<&StreamDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&StreamDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Data stream name", value(&source.name)),
        ("ARN", f(|d| d.stream.arn.clone())),
        ("Status", f(|d| words::sentence(&d.stream.status))),
        ("Capacity mode", f(|d| mode(&d.stream.mode))),
        ("Open shards", f(|d| d.open_shards.to_string())),
        ("Data retention period", f(|d| retention(d.retention_hours))),
        (
            "Server-side encryption",
            f(|d| {
                if d.encryption == "KMS" {
                    "Enabled"
                } else {
                    "Disabled"
                }
                .into()
            }),
        ),
        ("KMS key", f(|d| d.kms_key.clone())),
        (
            "Enhanced (shard-level) metrics",
            f(|d| {
                if d.shard_metrics.is_empty() {
                    "Disabled".into()
                } else {
                    d.shard_metrics.join(", ")
                }
            }),
        ),
        (
            "Consumers with enhanced fan-out",
            f(|d| crate::ui::number::count(d.consumer_count)),
        ),
        (
            "Maximum record size",
            f(|d| {
                d.max_record_size_kib
                    .map(|n| format!("{n} KiB"))
                    .unwrap_or_default()
            }),
        ),
        ("Stream ID", f(|d| d.stream_id.clone())),
        (
            "Warm throughput",
            f(|d| match d.warm_throughput {
                Some((Some(now), Some(target))) => format!("{now} MiB/s (target {target} MiB/s)"),
                Some((Some(n), None)) | Some((None, Some(n))) => format!("{n} MiB/s"),
                _ => String::new(),
            }),
        ),
        ("Creation time", f(|d| d.stream.created.clone())),
    ]
}

#[cfg(test)]
mod tests;
