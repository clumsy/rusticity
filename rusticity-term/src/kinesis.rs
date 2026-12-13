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
    keymap::Action,
    spec_table::{AnyTable, Keys, Spec, Table, Texts},
    ui::words,
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    kinesis::{StreamConsumer, StreamDetail, StreamShard},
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
fn style(text: &str) -> Style {
    let color = match text {
        "Active" | "Open" => Some(Color::Green),
        "Creating" | "Updating" => Some(Color::Yellow),
        "Deleting" => Some(Color::Red),
        _ => None,
    };
    color.map_or_else(Style::default, |c| Style::default().fg(c))
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Shards,
    Consumers,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Shards, Self::Consumers, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Shards", "Enhanced fan-out", "Tags"];
}

/// The tables of an entered stream.
pub struct Tables {
    pub tab: Tab,
    pub(crate) shards: Table<StreamShard>,
    pub(crate) consumers: Table<StreamConsumer>,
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
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.shards.clear();
        self.consumers.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &StreamDetail) {
        self.shards.rows.items = d.shards.clone().unwrap_or_default().into();
        self.consumers.rows.items = d.consumers.clone().unwrap_or_default().into();
        let tags = d.tags.as_deref().unwrap_or_default();
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match self.tab {
            Tab::Shards => &self.shards,
            Tab::Consumers => &self.consumers,
            Tab::Tags => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match self.tab {
            Tab::Shards => &mut self.shards,
            Tab::Consumers => &mut self.consumers,
            Tab::Tags => &mut self.tags,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            Tab::Shards => crate::spec_table::input(&mut self.shards, keys, action),
            Tab::Consumers => crate::spec_table::input(&mut self.consumers, keys, action),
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

    fn section_error<'a>(&self, d: &'a StreamDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Shards => d.shards.as_ref().err(),
            Tab::Consumers => d.consumers.as_ref().err(),
            Tab::Tags => d.tags.as_ref().err(),
        };
        error.map(String::as_str)
    }

    fn list_style(text: &str) -> Style {
        style(text)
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

pub fn active(app: &App) -> bool {
    page::active::<Tables>(app)
}

/// True on an entered stream.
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

/// Tests: the ARN `y` copies, the entered stream, else the selected row.
#[cfg(test)]
pub(crate) fn selected_arn(app: &App) -> Option<String> {
    page::selected_arn::<Tables>(app)
}

pub fn handle_action(app: &mut App, action: &Action) -> bool {
    page::handle_action::<Tables>(app, action)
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
            f(|d| d.consumer_count.map(|n| n.to_string()).unwrap_or_default()),
        ),
        (
            "Maximum record size",
            f(|d| {
                d.max_record_size_kib
                    .map(|n| format!("{n} KiB"))
                    .unwrap_or_default()
            }),
        ),
        ("Creation time", f(|d| d.stream.created.clone())),
    ]
}

#[cfg(test)]
mod tests;
