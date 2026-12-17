//! Firehose › Streams: the Amazon Data Firehose streams of the Region on
//! the shared spec table, then one stream with its Details and its
//! Destinations and Tags tabs. Enter opens a stream; one read fills the
//! page, its tags failing on their own, see
//! `rusticity_core::firehose::FirehoseDetail`. No record is ever read, and
//! no token or endpoint key is shown. The list and page behavior is shared,
//! see `crate::vpc::page`.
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
    ui::{flag, palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    firehose::{Destination, FirehoseDetail},
    AwsConfig, FirehoseClient, FirehoseStream,
};

/// The console columns the list reads, then more from the stream.
pub(crate) const COLUMNS: Spec<FirehoseStream> = &[
    ("Firehose stream name", |s| s.name.clone()),
    ("Status", |s| words::sentence(&s.status)),
    ("Source", |s| source(&s.stream_type)),
    ("Destination", |s| destinations(s)),
    ("Creation time", |s| s.created.clone()),
    ("Last updated", |s| s.updated.clone()),
    ("Encryption", |s| encryption(&s.encryption)),
    ("ARN", |s| s.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Firehose stream name",
    "Status",
    "Source",
    "Destination",
    "Creation time",
];

/// The Destinations columns.
pub(crate) const DESTINATION_COLUMNS: Spec<Destination> = &[
    ("Destination", |d| d.kind.clone()),
    ("Target", |d| d.target.clone()),
    ("IAM role", |d| d.role_arn.clone()),
    ("Destination ID", |d| d.id.clone()),
    ("S3 bucket prefix", |d| d.prefix.clone()),
    ("S3 bucket error output prefix", |d| {
        d.error_output_prefix.clone()
    }),
    ("Buffer size", |d| unit(d.buffer_size_mib, "MiB")),
    ("Buffer interval", |d| {
        unit(d.buffer_interval_seconds, "seconds")
    }),
    ("Compression for data records", |d| {
        compression(&d.compression)
    }),
    ("File extension format", |d| d.file_extension.clone()),
    ("Encryption for data records", |d| d.s3_encryption.clone()),
    ("Dynamic partitioning", |d| {
        flag::enabled(d.dynamic_partitioning)
    }),
    ("Data transformation", |d| flag::enabled(d.transformation)),
    ("Lambda function", |d| d.lambda_function.clone()),
    ("Record format conversion", |d| {
        flag::enabled(d.record_format_conversion)
    }),
    ("Source record backup", |d| words::sentence(&d.backup_mode)),
    ("Retry duration", |d| unit(d.retry_seconds, "seconds")),
    ("Index", |d| d.index_name.clone()),
    ("Index rotation", |d| words::sentence(&d.index_rotation)),
    ("Destination error logging", |d| {
        flag::enabled(d.error_logging)
    }),
];

/// The Destinations columns shown until Preferences changes them.
const DESTINATION_SHOWN: &[&str] = &["Destination", "Target", "IAM role", "Destination ID"];

fn unit(n: Option<i32>, unit: &str) -> String {
    crate::ui::number::unit(n, unit)
}

/// `GZIP` as `GZIP`, `UNCOMPRESSED` as `Disabled`, the console's word.
fn compression(raw: &str) -> String {
    match raw {
        "UNCOMPRESSED" => "Disabled".into(),
        other => other.into(),
    }
}

/// Active green; changing yellow; failed red.
pub(crate) const STATES: Palette = Palette {
    good: &["Active"],
    busy: &["Creating", "Deleting", "Suspended"],
    bad: &["Creating failed", "Deleting failed"],
};

/// The console name of a source.
fn source(stream_type: &str) -> String {
    match stream_type {
        "DirectPut" => "Direct PUT".into(),
        "KinesisStreamAsSource" => "Amazon Kinesis Data Streams".into(),
        "MSKAsSource" => "Amazon MSK".into(),
        "DatabaseAsSource" => "Database".into(),
        other => other.into(),
    }
}

/// Each destination's kind, once each.
fn destinations(stream: &FirehoseStream) -> String {
    let mut kinds: Vec<&str> = Vec::new();
    for destination in &stream.destinations {
        if !kinds.contains(&destination.kind.as_str()) {
            kinds.push(&destination.kind);
        }
    }
    kinds.join(", ")
}

/// `Enabled` when `setting` is on for any destination, `Disabled` when it
/// is off for all that return it, empty when none does.
fn any_destination(stream: &FirehoseStream, setting: fn(&Destination) -> Option<bool>) -> String {
    let flags: Vec<bool> = stream.destinations.iter().filter_map(setting).collect();
    if flags.is_empty() {
        String::new()
    } else {
        flag::enabled(Some(flags.contains(&true)))
    }
}

/// The console words of a key type, `Disabled` when off.
fn encryption(key_type: &str) -> String {
    match key_type {
        "" => "Disabled".into(),
        "AWS_OWNED_CMK" => "AWS owned key".into(),
        "CUSTOMER_MANAGED_CMK" => "Customer managed key".into(),
        other => words::sentence(other),
    }
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Destinations,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Destinations, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Destinations", "Tags"];
}

/// The tables of an entered stream.
pub struct Tables {
    pub tab: Tab,
    pub(crate) destinations: Table<Destination>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered stream.
pub type View = page::View<Tables>;
/// Embedded at `app.firehose_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = FirehoseStream;
    type Detail = FirehoseDetail;

    const SERVICE: Service = Service::FirehoseStreams;
    const ROOT: &'static str = "Firehose";
    const LIST_KEY: &'static str = "inventory:firehose-streams";
    const READ_PREFIX: &'static str = "firehose";
    const KIND: &'static str = "stream";
    const TITLE: &'static str = "Streams";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Firehose streams",
        placeholder: "Search Firehose streams",
        no_items: "No Firehose streams in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::DeliveryStream);
    const LIST_READ: &'static str = "Firehose streams read";
    const PAGE_READ: &'static str = "Firehose stream read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&FirehoseStream>) -> String {
        let route = match entered {
            Some(s) => format!("/details/{}/monitoring", component(&s.name)),
            None => "/streams".into(),
        };
        ConsoleUrl::regional(region, "/firehose/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.firehose_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.firehose_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, firehose_state, selected)
    }

    fn list_table() -> Table<FirehoseStream> {
        list::table(COLUMNS, SHOWN, "Firehose stream name")
    }

    fn id(row: &FirehoseStream) -> &str {
        &row.name
    }

    fn arn(row: &FirehoseStream) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<FirehoseStream>> {
        FirehoseClient::new(config).list_streams().await
    }

    fn read_page(
        config: AwsConfig,
        row: &FirehoseStream,
    ) -> impl std::future::Future<Output = anyhow::Result<FirehoseDetail>> + Send + 'static {
        let name = row.name.clone();
        async move { FirehoseClient::new(config).stream_details(&name).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            // In the order the stream lists them.
            destinations: Table::new(DESTINATION_COLUMNS)
                .showing(DESTINATION_SHOWN)
                .sorted_by(crate::sort::SortOrder::new(
                    "Destination ID",
                    crate::common::SortDirection::Asc,
                )),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.destinations.clear();
        self.tags.clear();
    }

    /// A failed tags read fills no rows: its error shows instead.
    fn fill(&mut self, d: &FirehoseDetail) {
        self.destinations.rows.items = d.stream.destinations.clone().into();
        let tags = &page::lazy_rows(&d.tags);
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Destinations => destinations,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a FirehoseDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Tags => page::lazy_error(&d.tags).map(String::as_str),
            Tab::Destinations => None,
        }
    }

    /// Tags read the first time they are shown; Destinations come with the stream.
    fn read_tab(
        config: &AwsConfig,
        row: &FirehoseStream,
        d: &FirehoseDetail,
        tab: usize,
    ) -> Option<page::TabRead<FirehoseDetail>> {
        let c = FirehoseClient::new(config.clone());
        let id = row.name.clone();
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
        source: &FirehoseStream,
        detail: Option<&FirehoseDetail>,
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
            Tab::Destinations => {
                let texts = Texts {
                    title: "Destinations",
                    placeholder: "Filter destinations",
                    no_items: "This stream has no destination.",
                };
                let table = &self.destinations;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this stream.",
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
    source: &FirehoseStream,
    detail: Option<&FirehoseDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f =
        |read: fn(&FirehoseStream) -> String| fresh(status, detail, |d| value(&read(&d.stream)));
    vec![
        ("Firehose stream name", value(&source.name)),
        ("ARN", f(|s| s.arn.clone())),
        ("Status", f(|s| words::sentence(&s.status))),
        ("Failure", f(|s| s.failure.clone())),
        ("Source", f(|s| self::source(&s.stream_type))),
        ("Source stream", f(|s| s.source.clone())),
        ("Destination", f(destinations)),
        (
            "Data transformation",
            f(|s| any_destination(s, |d| d.transformation)),
        ),
        (
            "Record format conversion",
            f(|s| any_destination(s, |d| d.record_format_conversion)),
        ),
        ("Server-side encryption", f(|s| encryption(&s.encryption))),
        ("KMS key", f(|s| s.kms_key.clone())),
        ("Creation time", f(|s| s.created.clone())),
        ("Last updated", f(|s| s.updated.clone())),
    ]
}

#[cfg(test)]
mod tests;
