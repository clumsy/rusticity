//! CodeCommit › Repositories: the repositories of the Region on the shared
//! spec table, then one repository with its Details and its Branches, Pull
//! requests and Tags tabs. Enter opens a repository; one read fills the
//! page, its branches, open pull requests and tags failing on their own,
//! see `rusticity_core::codecommit::RepositoryDetail`. No file, commit or
//! diff is read and no repository, branch or pull request changed. The list
//! and page behavior is shared, see `crate::vpc::page`.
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
    ui::{flag, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    codecommit::{Branch, PullRequest, Repository, RepositoryDetail, Trigger},
    AwsConfig, CodeCommitClient,
};

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Repository> = &[
    ("Name", |r| r.name.clone()),
    ("Description", |r| r.description.clone()),
    ("Last modified", |r| r.last_modified.clone()),
    ("Clone URL HTTPS", |r| r.clone_url_http.clone()),
    ("Clone URL SSH", |r| r.clone_url_ssh.clone()),
    ("Default branch", |r| r.default_branch.clone()),
    ("Creation date", |r| r.created.clone()),
    ("Encryption key", |r| r.kms_key_id.clone()),
    ("Repository ID", |r| r.id.clone()),
    ("ARN", |r| r.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Name",
    "Description",
    "Last modified",
    "Clone URL HTTPS",
    "Clone URL SSH",
];

/// The Branches columns.
pub(crate) const BRANCH_COLUMNS: Spec<Branch> = &[
    ("Branch name", |b| b.name.clone()),
    ("Default branch", |b| flag::yes_no(Some(b.default))),
    ("Commit ID", |b| b.commit_id.clone()),
];

/// The author as the console names one: the last part of the ARN.
fn author(arn: &str) -> String {
    arn.rsplit('/').next().unwrap_or(arn).to_string()
}

/// The Pull requests columns.
pub(crate) const PULL_REQUEST_COLUMNS: Spec<PullRequest> = &[
    ("ID", |p| p.id.clone()),
    ("Title", |p| p.title.clone()),
    ("Status", |p| words::sentence(&p.status)),
    ("Author", |p| author(&p.author_arn)),
    ("Source", |p| strip_heads(&p.source)),
    ("Destination", |p| strip_heads(&p.destination)),
    ("Created", |p| p.created.clone()),
    ("Last activity", |p| p.last_activity.clone()),
];

/// `main` for `refs/heads/main`.
fn strip_heads(reference: &str) -> String {
    reference
        .strip_prefix("refs/heads/")
        .unwrap_or(reference)
        .to_string()
}

/// The Triggers columns, as the console Settings shows them.
pub(crate) const TRIGGER_COLUMNS: Spec<Trigger> = &[
    ("Name", |t| t.name.clone()),
    ("Destination", |t| t.destination.clone()),
    ("Events", |t| t.events.join(", ")),
    ("Branches", |t| {
        if t.branches.is_empty() {
            "All branches".into()
        } else {
            t.branches.join(", ")
        }
    }),
    ("Custom data", |t| t.custom_data.clone()),
];

/// The names of the associated approval rule templates.
pub(crate) const TEMPLATE_COLUMNS: Spec<String> = &[("Approval rule template name", |n| n.clone())];

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Branches,
    PullRequests,
    Triggers,
    ApprovalRuleTemplates,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Branches,
        Self::PullRequests,
        Self::Triggers,
        Self::ApprovalRuleTemplates,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Branches",
        "Pull requests",
        "Triggers",
        "Approval rule templates",
        "Tags",
    ];
}

/// The tables of an entered repository.
pub struct Tables {
    pub tab: Tab,
    pub(crate) branches: Table<Branch>,
    pub(crate) pull_requests: Table<PullRequest>,
    pub(crate) triggers: Table<Trigger>,
    pub(crate) templates: Table<String>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered repository.
pub type View = page::View<Tables>;
/// Embedded at `app.codecommit_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Repository;
    type Detail = RepositoryDetail;

    const SERVICE: Service = Service::CodeCommitRepositories;
    const ROOT: &'static str = "CodeCommit";
    const LIST_KEY: &'static str = "inventory:codecommit-repositories";
    const READ_PREFIX: &'static str = "codecommit";
    const KIND: &'static str = "repository";
    const TITLE: &'static str = "Repositories";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Repositories",
        placeholder: "Search repositories",
        no_items: "No repositories in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::CodeCommitRepository);
    const LIST_READ: &'static str = "CodeCommit repositories read";
    const PAGE_READ: &'static str = "CodeCommit repository read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Repository>) -> String {
        let path = match entered {
            Some(r) => format!(
                "/codesuite/codecommit/repositories/{}/browse",
                component(&r.name)
            ),
            None => "/codesuite/codecommit/repositories".into(),
        };
        ConsoleUrl::regional(region, &path)
            .query("region", region)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.codecommit_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.codecommit_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, codecommit_state, selected)
    }

    fn list_table() -> Table<Repository> {
        list::table(COLUMNS, SHOWN, "Name")
    }

    /// A repository is named by its name in every call and ARN.
    fn id(row: &Repository) -> &str {
        &row.name
    }

    fn arn(row: &Repository) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Repository>> {
        CodeCommitClient::new(config).list_repositories().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Repository,
    ) -> impl std::future::Future<Output = anyhow::Result<RepositoryDetail>> + Send + 'static {
        let name = row.name.clone();
        async move {
            CodeCommitClient::new(config)
                .repository_details(&name)
                .await
        }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            branches: Table::new(BRANCH_COLUMNS),
            pull_requests: Table::new(PULL_REQUEST_COLUMNS),
            triggers: Table::new(TRIGGER_COLUMNS),
            templates: Table::new(TEMPLATE_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.branches.clear();
        self.pull_requests.clear();
        self.triggers.clear();
        self.templates.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &RepositoryDetail) {
        self.branches.rows.items = d.branches.clone().unwrap_or_default().into();
        self.pull_requests.rows.items = page::lazy_rows(&d.pull_requests).into();
        self.triggers.rows.items = page::lazy_rows(&d.triggers).into();
        self.templates.rows.items = page::lazy_rows(&d.approval_templates).into();
        let tags = &page::lazy_rows(&d.tags);
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Branches => branches,
        Tab::PullRequests => pull_requests,
        Tab::Triggers => triggers,
        Tab::ApprovalRuleTemplates => templates,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a RepositoryDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Branches => d.branches.as_ref().err(),
            Tab::PullRequests => page::lazy_error(&d.pull_requests),
            Tab::Triggers => page::lazy_error(&d.triggers),
            Tab::ApprovalRuleTemplates => page::lazy_error(&d.approval_templates),
            Tab::Tags => page::lazy_error(&d.tags),
        };
        error.map(String::as_str)
    }

    /// Pull requests, Triggers, Approval rule templates and Tags each read the first time they are shown; Branches come with the repository.
    fn read_tab(
        config: &AwsConfig,
        row: &Repository,
        d: &RepositoryDetail,
        tab: usize,
    ) -> Option<page::TabRead<RepositoryDetail>> {
        let c = CodeCommitClient::new(config.clone());
        let id = row.name.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::PullRequests if d.pull_requests.is_none() => {
                page::tab_read(async move { c.pull_requests(&id).await }, |d, rows| {
                    d.pull_requests = Some(rows)
                })
            }
            Tab::Triggers if d.triggers.is_none() => {
                page::tab_read(async move { c.triggers(&id).await }, |d, rows| {
                    d.triggers = Some(rows)
                })
            }
            Tab::ApprovalRuleTemplates if d.approval_templates.is_none() => {
                page::tab_read(async move { c.approval_templates(&id).await }, |d, rows| {
                    d.approval_templates = Some(rows)
                })
            }
            Tab::Tags if d.tags.is_none() => {
                let arn = d.repository.arn.clone();
                page::tab_read(async move { c.tags(&arn).await }, |d, rows| {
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
            Tab::Branches => {
                let texts = Texts {
                    title: "Branches",
                    placeholder: "Filter branches",
                    no_items: "No branches in this repository.",
                };
                let table = &self.branches;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::PullRequests => {
                let texts = Texts {
                    title: "Pull requests",
                    placeholder: "Filter pull requests",
                    no_items: "No open pull requests in this repository.",
                };
                let table = &self.pull_requests;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Triggers => {
                let texts = Texts {
                    title: "Triggers",
                    placeholder: "Filter triggers",
                    no_items: "No triggers are configured for this repository.",
                };
                let table = &self.triggers;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::ApprovalRuleTemplates => {
                let texts = Texts {
                    title: "Approval rule templates",
                    placeholder: "Filter approval rule templates",
                    no_items: "No approval rule templates are associated with this repository.",
                };
                let table = &self.templates;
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
        ("Description", f(|d| d.repository.description.clone())),
        ("Default branch", f(|d| d.repository.default_branch.clone())),
        ("Repository ID", f(|d| d.repository.id.clone())),
        ("ARN", f(|d| d.repository.arn.clone())),
        ("Last modified", f(|d| d.repository.last_modified.clone())),
        ("Creation date", f(|d| d.repository.created.clone())),
        (
            "Clone URL HTTPS",
            f(|d| d.repository.clone_url_http.clone()),
        ),
        ("Clone URL SSH", f(|d| d.repository.clone_url_ssh.clone())),
        ("Encryption key", f(|d| d.repository.kms_key_id.clone())),
    ]
}

#[cfg(test)]
mod tests;
