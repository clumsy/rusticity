//! CodeConnections › Connections: the connections of the Region on the
//! shared spec table, then one connection with its Details and Tags. Enter
//! opens a connection; one read fills the page, its tags failing on their
//! own, see `rusticity_core::codeconnections::ConnectionDetail`. No
//! connection is ever created, authorized or deleted. A connection goes by
//! its ARN: its name is not unique. The list and page behavior is shared,
//! see `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::CyclicEnum,
    console::ConsoleUrl,
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    spec_table::{Keys, Spec, Table, Texts},
    ui::{palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    codeconnections::{Connection, ConnectionDetail},
    AwsConfig, CodeConnectionsClient,
};

/// The provider as the console names it.
fn provider(api: &str) -> String {
    match api {
        "GitHubEnterpriseServer" => "GitHub Enterprise Server".into(),
        "GitLabSelfManaged" => "GitLab self-managed".into(),
        other => other.to_string(),
    }
}

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Connection> = &[
    ("Name", |c| c.name.clone()),
    ("Provider", |c| provider(&c.provider)),
    ("Status", |c| words::sentence(&c.status)),
    ("ARN", |c| c.arn.clone()),
    ("Owner account ID", |c| c.owner_account.clone()),
    ("Host ARN", |c| c.host_arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &["Name", "Provider", "Status", "ARN"];

/// Available green; pending yellow; error red.
pub(crate) const STATES: Palette = Palette {
    good: &["Available"],
    busy: &["Pending"],
    bad: &["Error"],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Tags"];
}

/// The tables of an entered connection.
pub struct Tables {
    pub tab: Tab,
    pub(crate) tags: Table<TagRow>,
}

/// The entered connection.
pub type View = page::View<Tables>;
/// Embedded at `app.codeconnections_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Connection;
    type Detail = ConnectionDetail;

    const SERVICE: Service = Service::CodeConnectionsConnections;
    const ROOT: &'static str = "CodeConnections";
    const LIST_KEY: &'static str = "inventory:codeconnections-connections";
    const READ_PREFIX: &'static str = "codeconnections";
    const KIND: &'static str = "connection";
    const TITLE: &'static str = "Connections";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Connections",
        placeholder: "Search connections",
        no_items: "No connections in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::CodeConnection);
    const LIST_READ: &'static str = "CodeConnections connections read";
    const PAGE_READ: &'static str = "CodeConnections connection read failed";

    /// The console list: the console has no address of its own for one
    /// connection.
    fn console(region: &str, _entered: Option<&Connection>) -> String {
        ConsoleUrl::regional(region, "/codesuite/settings/connections")
            .query("region", region)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.codeconnections_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.codeconnections_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, codeconnections_state, selected)
    }

    fn list_table() -> Table<Connection> {
        list::table(COLUMNS, SHOWN, "Name")
    }

    fn identity(row: &Connection) -> (&str, String, &str) {
        (&row.arn, row.name.clone(), &row.arn)
    }

    /// The ARN: connection names repeat.
    fn id(row: &Connection) -> &str {
        &row.arn
    }

    fn arn(row: &Connection) -> &str {
        &row.arn
    }

    /// The console names a connection by its name.
    fn label(row: &Connection) -> String {
        row.name.clone()
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Connection>> {
        CodeConnectionsClient::new(config).list_connections().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Connection,
    ) -> impl std::future::Future<Output = anyhow::Result<ConnectionDetail>> + Send + 'static {
        let arn = row.arn.clone();
        async move {
            CodeConnectionsClient::new(config)
                .connection_details(&arn)
                .await
        }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &ConnectionDetail) {
        let tags = d.tags.as_deref().unwrap_or_default();
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a ConnectionDetail) -> Option<&'a str> {
        d.tags.as_ref().err().map(String::as_str)
    }

    fn list_style(text: &str) -> Style {
        STATES.style(text)
    }

    fn fields(
        source: &Connection,
        detail: Option<&ConnectionDetail>,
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
        let texts = Texts {
            title: "Tags",
            placeholder: "Filter tags",
            no_items: "No tags are associated with this connection.",
        };
        tab_table(frame, app, &self.tags, texts, status, error, section, area)
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane. The name comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &Connection,
    detail: Option<&ConnectionDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&ConnectionDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Connection name", value(&source.name)),
        ("Provider", f(|d| provider(&d.connection.provider))),
        ("Status", f(|d| words::sentence(&d.connection.status))),
        ("ARN", f(|d| d.connection.arn.clone())),
        (
            "Owner account ID",
            f(|d| d.connection.owner_account.clone()),
        ),
        ("Host ARN", f(|d| d.connection.host_arn.clone())),
        (
            "Host name",
            f(|d| match &d.host {
                Ok(host) => host.as_ref().map(|h| h.name.clone()).unwrap_or_default(),
                Err(_) => "unavailable".into(),
            }),
        ),
        (
            "Host status",
            f(|d| match &d.host {
                Ok(host) => host
                    .as_ref()
                    .map(|h| words::sentence(&h.status))
                    .unwrap_or_default(),
                Err(_) => "unavailable".into(),
            }),
        ),
        (
            "Provider endpoint",
            f(|d| match &d.host {
                Ok(host) => host
                    .as_ref()
                    .map(|h| h.endpoint.clone())
                    .unwrap_or_default(),
                Err(_) => "unavailable".into(),
            }),
        ),
    ]
}

#[cfg(test)]
mod tests;
