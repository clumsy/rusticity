//! Lambda › Layers: every layer of the account on the shared spec table,
//! then one layer with its Details (from its newest version) and its
//! Versions and Permissions tabs. Enter opens a layer; one read fills the
//! page, the content and the policy of the newest version each failing on
//! their own, see `rusticity_core::lambda::layers::LayerDetail`. Nothing is
//! ever published, deleted or shared. The list and page behavior is shared,
//! see `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    common::{format_bytes, CyclicEnum},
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
use rusticity_core::finder::ResourceKind;
use rusticity_core::{
    lambda::layers::{Layer, LayerDetail, LayerVersion},
    policy::Statement,
    AwsConfig, LambdaClient,
};

/// `3`, empty when no version was returned.
fn latest(l: &Layer) -> String {
    number::count(l.latest_version)
}

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Layer> = &[
    ("Name", |l| l.name.clone()),
    ("Latest version", latest),
    ("Compatible runtimes", |l| l.runtimes.join(", ")),
    ("Compatible architectures", |l| l.architectures.join(", ")),
    ("Description", |l| l.description.clone()),
    ("Created", |l| l.created.clone()),
    ("ARN", |l| l.arn.clone()),
];

/// The columns shown until Preferences changes them.
const SHOWN: &[&str] = &[
    "Name",
    "Latest version",
    "Compatible runtimes",
    "Compatible architectures",
    "Description",
    "Created",
];

/// The Permissions columns shown: a layer policy names principals.
const PERMISSIONS_SHOWN: &[&str] = &[
    "Statement ID",
    "Effect",
    "Principal",
    "Action",
    "Resource",
    "Condition",
];

/// The Versions columns.
pub(crate) const VERSION_COLUMNS: Spec<LayerVersion> = &[
    ("Version", |v| v.version.to_string()),
    ("Created", |v| v.created.clone()),
    ("Compatible runtimes", |v| v.runtimes.join(", ")),
    ("Compatible architectures", |v| v.architectures.join(", ")),
    ("Description", |v| v.description.clone()),
    ("Version ARN", |v| v.arn.clone()),
];

const VERSIONS_SHOWN: &[&str] = &[
    "Version",
    "Created",
    "Compatible runtimes",
    "Compatible architectures",
    "Description",
];

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Versions,
    Permissions,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Versions, Self::Permissions];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Versions", "Permissions"];
}

/// The tables of an entered layer.
pub struct Tables {
    pub tab: Tab,
    pub(crate) versions: Table<LayerVersion>,
    pub(crate) permissions: Table<Statement>,
}

/// The entered layer.
pub type View = page::View<Tables>;
/// Embedded at `app.lambda_layers_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Layer;
    type Detail = LayerDetail;

    const SERVICE: Service = Service::LambdaLayers;
    const ROOT: &'static str = "Lambda";
    const LIST_KEY: &'static str = "inventory:lambda-layers";
    const READ_PREFIX: &'static str = "lambda";
    const KIND: &'static str = "layer";
    const TITLE: &'static str = "Layers";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Layers",
        placeholder: "Filter layers by property or layer name",
        no_items: "No layers in this Region.",
    };
    const LIST_READ: &'static str = "Lambda layers read";
    const PAGE_READ: &'static str = "Lambda layer read failed";
    const FINDER: Option<ResourceKind> = Some(ResourceKind::LambdaLayer);

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Layer>) -> String {
        let url = ConsoleUrl::regional(region, "/lambda/home").query("region", region);
        match entered {
            Some(l) => match l.latest_version {
                Some(v) => url.fragment(format!("/layers/{}/versions/{v}", l.name)),
                None => url.fragment(format!("/layers/{}", l.name)),
            },
            None => url.fragment("/layers"),
        }
        .finish()
    }

    fn state(app: &App) -> &State {
        &app.lambda_layers_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.lambda_layers_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, lambda_layers_state, selected)
    }

    fn list_table() -> Table<Layer> {
        list::table(COLUMNS, SHOWN, "Name")
            .sorting("Latest version", |l| number::sort_key(l.latest_version))
    }

    /// A layer is its name in the Region.
    fn id(row: &Layer) -> &str {
        &row.name
    }

    fn arn(row: &Layer) -> &str {
        &row.arn
    }

    fn label(row: &Layer) -> String {
        row.name.clone()
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Layer>> {
        LambdaClient::new(config).list_layers().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Layer,
    ) -> impl std::future::Future<Output = anyhow::Result<LayerDetail>> + Send + 'static {
        let arn = row.arn.clone();
        async move { LambdaClient::new(config).layer_details(&arn).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            versions: Table::new(VERSION_COLUMNS).showing(VERSIONS_SHOWN),
            permissions: crate::ui::policy::table(PERMISSIONS_SHOWN),
        }
    }

    fn clear(&mut self) {
        self.versions.clear();
        self.permissions.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &LayerDetail) {
        self.versions.rows.items = d.versions.clone().into();
        self.permissions.rows.items = page::lazy_rows(&d.policy).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Versions => versions,
        Tab::Permissions => permissions,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a LayerDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Versions => None,
            Tab::Permissions => page::lazy_error(&d.policy).map(String::as_str),
        }
    }

    /// Permissions read the first time they are shown; Versions come with the layer.
    fn read_tab(
        config: &AwsConfig,
        row: &Layer,
        d: &LayerDetail,
        tab: usize,
    ) -> Option<page::TabRead<LayerDetail>> {
        let c = LambdaClient::new(config.clone());
        let id = row.arn.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Permissions if d.policy.is_none() => {
                let number = d.versions.first()?.version;
                page::tab_read(async move { c.policy(&id, number).await }, |d, rows| {
                    d.policy = Some(rows)
                })
            }
            _ => return None,
        })
    }

    /// No list cell has a color: a runtime or architecture is no state.
    fn list_style(_text: &str) -> Style {
        Style::default()
    }

    fn fields(
        source: &Layer,
        detail: Option<&LayerDetail>,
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
            Tab::Versions => {
                let texts = Texts {
                    title: "Versions",
                    placeholder: "Filter layer versions",
                    no_items: "This layer has no versions.",
                };
                let table = &self.versions;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Permissions => {
                let texts = Texts {
                    title: "Permissions",
                    placeholder: "Filter policy statements",
                    no_items: "The newest version of this layer has no permissions policy.",
                };
                let table = &self.permissions;
                crate::ui::policy::render(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane, from the newest version. The name comes from the
/// entered row; every other field only from the fresh read. A failed
/// GetLayerVersion leaves the fields it fills `unavailable`.
pub(crate) fn fields(
    source: &Layer,
    detail: Option<&LayerDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&LayerDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    let content = |read: fn(&rusticity_core::lambda::layers::VersionContent) -> String| {
        fresh(status, detail, |d| match &d.content {
            Ok(c) => value(&read(c)),
            Err(_) => "unavailable".into(),
        })
    };
    vec![
        ("Layer name", value(&source.name)),
        ("Latest version", f(|d| latest(&d.layer))),
        ("Version ARN", f(|d| d.layer.version_arn.clone())),
        ("Description", f(|d| d.layer.description.clone())),
        ("License", f(|d| d.license.clone())),
        ("Compatible runtimes", f(|d| d.layer.runtimes.join(", "))),
        (
            "Compatible architectures",
            f(|d| d.layer.architectures.join(", ")),
        ),
        ("Created", f(|d| d.layer.created.clone())),
        (
            "Code size",
            content(|c| c.code_size.map(format_bytes).unwrap_or_default()),
        ),
        ("SHA-256", content(|c| c.code_sha256.clone())),
        (
            "Signing profile version ARN",
            content(|c| c.signing_profile_version_arn.clone()),
        ),
        ("Signing job ARN", content(|c| c.signing_job_arn.clone())),
    ]
}

#[cfg(test)]
mod tests;
