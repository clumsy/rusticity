//! CodeArtifact › Repositories: the repositories of the Region on the shared
//! spec table, then one repository with its Details (upstream repositories
//! and external connections) and its Packages and Tags tabs. Enter opens a
//! repository; one read fills the page, its packages and tags failing on
//! their own, see `rusticity_core::codeartifact::RepositoryDetail`. No
//! package version or asset is read and nothing published, copied or
//! deleted. A repository goes by `domain/name`: a name repeats across
//! domains. The list and page behavior is shared, see `crate::vpc::page`.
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
    codeartifact::{ExternalConnection, Package, Repository, RepositoryDetail},
    AwsConfig, CodeArtifactClient,
};

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Repository> = &[
    ("Name", |r| r.name.clone()),
    ("Domain", |r| r.domain.clone()),
    ("Domain owner", |r| r.domain_owner.clone()),
    ("Description", |r| r.description.clone()),
    ("Administrator account", |r| r.administrator_account.clone()),
    ("Created", |r| r.created.clone()),
    ("ARN", |r| r.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &["Name", "Domain", "Domain owner", "Description"];

/// The Packages columns.
pub(crate) const PACKAGE_COLUMNS: Spec<Package> = &[
    ("Package name", |p| p.name.clone()),
    ("Format", |p| p.format.clone()),
    ("Namespace", |p| p.namespace.clone()),
    ("Allow publish", |p| words::sentence(&p.publish)),
    ("Allow upstream", |p| words::sentence(&p.upstream)),
];

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Packages,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Packages, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Packages", "Tags"];
}

/// The tables of an entered repository.
pub struct Tables {
    pub tab: Tab,
    pub(crate) packages: Table<Package>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered repository.
pub type View = page::View<Tables>;
/// Embedded at `app.codeartifact_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Repository;
    type Detail = RepositoryDetail;

    const SERVICE: Service = Service::CodeArtifactRepositories;
    const ROOT: &'static str = "CodeArtifact";
    const LIST_KEY: &'static str = "inventory:codeartifact-repositories";
    const READ_PREFIX: &'static str = "codeartifact";
    const KIND: &'static str = "repository";
    const TITLE: &'static str = "Repositories";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Repositories",
        placeholder: "Search repositories",
        no_items: "No repositories in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::CodeArtifactRepository);
    const LIST_READ: &'static str = "CodeArtifact repositories read";
    const PAGE_READ: &'static str = "CodeArtifact repository read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Repository>) -> String {
        let path = match entered {
            Some(r) => format!(
                "/codesuite/codeartifact/d/{}/{}/r/{}",
                component(&r.domain_owner),
                component(&r.domain),
                component(&r.name)
            ),
            None => "/codesuite/codeartifact/repositories".into(),
        };
        ConsoleUrl::regional(region, &path)
            .query("region", region)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.codeartifact_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.codeartifact_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, codeartifact_state, selected)
    }

    fn list_table() -> Table<Repository> {
        list::table(COLUMNS, SHOWN, "Name")
    }

    fn identity(row: &Repository) -> (&str, String, &str) {
        (&row.id, row.id.clone(), &row.arn)
    }

    /// `domain/name`, as a repository opened from its ARN goes by.
    fn id(row: &Repository) -> &str {
        &row.id
    }

    fn arn(row: &Repository) -> &str {
        &row.arn
    }

    /// The console names a repository by its name.
    fn label(row: &Repository) -> String {
        row.name.clone()
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Repository>> {
        CodeArtifactClient::new(config).list_repositories().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Repository,
    ) -> impl std::future::Future<Output = anyhow::Result<RepositoryDetail>> + Send + 'static {
        let row = row.clone();
        async move {
            CodeArtifactClient::new(config)
                .repository_details(&row)
                .await
        }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            packages: Table::new(PACKAGE_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.packages.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &RepositoryDetail) {
        self.packages.rows.items = d.packages.clone().unwrap_or_default().into();
        let tags = &page::lazy_rows(&d.tags);
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Packages => packages,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a RepositoryDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Packages => d.packages.as_ref().err(),
            Tab::Tags => page::lazy_error(&d.tags),
        };
        error.map(String::as_str)
    }

    /// Tags read the first time they are shown; Packages come with the repository.
    fn read_tab(
        config: &AwsConfig,
        row: &Repository,
        d: &RepositoryDetail,
        tab: usize,
    ) -> Option<page::TabRead<RepositoryDetail>> {
        let c = CodeArtifactClient::new(config.clone());
        let id = row.arn.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Tags if d.tags.is_none() => {
                page::tab_read(async move { c.tags(&id).await }, |d, rows| {
                    d.tags = Some(rows)
                })
            }
            _ => return None,
        })
    }

    fn fields(
        source: &Repository,
        detail: Option<&RepositoryDetail>,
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
            Tab::Packages => {
                let texts = Texts {
                    title: "Packages",
                    placeholder: "Filter packages",
                    no_items: "No packages in this repository.",
                };
                let table = &self.packages;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this repository.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// `public:npmjs (npm, Available)`.
fn connection(c: &ExternalConnection) -> String {
    format!("{} ({}, {})", c.name, c.format, words::sentence(&c.status))
}

/// The Details pane. The name comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &Repository,
    detail: Option<&RepositoryDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&RepositoryDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Repository name", value(&source.name)),
        ("Domain", value(&source.domain)),
        ("Domain owner", value(&source.domain_owner)),
        ("Description", f(|d| d.repository.description.clone())),
        ("ARN", f(|d| d.repository.arn.clone())),
        (
            "Administrator account",
            f(|d| d.repository.administrator_account.clone()),
        ),
        ("Created", f(|d| d.repository.created.clone())),
        (
            "Domain encryption key",
            f(|d| match &d.domain {
                Ok(domain) => domain.encryption_key.clone(),
                Err(_) => "unavailable".into(),
            }),
        ),
        (
            "Domain status",
            f(|d| match &d.domain {
                Ok(domain) => words::sentence(&domain.status),
                Err(_) => "unavailable".into(),
            }),
        ),
        (
            "Repositories in domain",
            f(|d| match &d.domain {
                Ok(domain) => crate::ui::number::count(Some(domain.repository_count)),
                Err(_) => "unavailable".into(),
            }),
        ),
        (
            "Domain size",
            f(|d| match &d.domain {
                Ok(domain) => crate::ui::number::unit(Some(domain.asset_size_bytes), "bytes"),
                Err(_) => "unavailable".into(),
            }),
        ),
        ("Upstream repositories", f(|d| d.upstreams.join(", "))),
        (
            "External connections",
            f(|d| {
                let connections: Vec<String> =
                    d.external_connections.iter().map(connection).collect();
                connections.join(", ")
            }),
        ),
    ]
}

#[cfg(test)]
mod tests;
