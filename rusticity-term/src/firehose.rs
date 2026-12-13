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
    keymap::Action,
    spec_table::{AnyTable, Keys, Spec, Table, Texts},
    ui::{palette::Palette, words},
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
];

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
            destinations: Table::new(DESTINATION_COLUMNS).sorted_by(crate::sort::SortOrder::new(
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
        let tags = d.tags.as_deref().unwrap_or_default();
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match self.tab {
            Tab::Destinations => &self.destinations,
            Tab::Tags => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match self.tab {
            Tab::Destinations => &mut self.destinations,
            Tab::Tags => &mut self.tags,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            Tab::Destinations => crate::spec_table::input(&mut self.destinations, keys, action),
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

    fn section_error<'a>(&self, d: &'a FirehoseDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Tags => d.tags.as_ref().err().map(String::as_str),
            Tab::Destinations => None,
        }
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
        ("Server-side encryption", f(|s| encryption(&s.encryption))),
        ("KMS key", f(|s| s.kms_key.clone())),
        ("Creation time", f(|s| s.created.clone())),
        ("Last updated", f(|s| s.updated.clone())),
    ]
}

#[cfg(test)]
mod tests;
