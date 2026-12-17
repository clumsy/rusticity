//! IAM › Policies: every managed policy, AWS and customer managed, on the
//! shared spec table, then one policy with its Details and its
//! Permissions, Entities attached, Tags and Policy versions tabs. Enter
//! opens a policy; one read fills the page, each tab failing on its own,
//! see `rusticity_core::iam::policies::PolicyDetail`. Nothing is ever
//! attached, detached or edited. The list and page behavior is shared, see
//! `crate::vpc::page`.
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
    ui::{flag, number},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    iam::policies::{Entity, EntityKind, ManagedPolicy, PolicyDetail, Version},
    policy::Statement,
    AwsConfig, IamClient,
};

/// The Type column: `AWS managed - job function` under `/job-function/`.
pub(crate) fn kind(p: &ManagedPolicy) -> String {
    if p.job_function() {
        "AWS managed - job function".into()
    } else if p.aws_managed() {
        "AWS managed".into()
    } else {
        "Customer managed".into()
    }
}

/// The Used as column: `Permissions policy (3), Permissions boundary (1)`,
/// `None` for a policy in no use, empty when neither count was returned.
pub(crate) fn used_as(p: &ManagedPolicy) -> String {
    if p.attachments.is_none() && p.boundaries.is_none() {
        return String::new();
    }
    let mut uses = Vec::new();
    if let Some(n) = p.attachments.filter(|n| *n > 0) {
        uses.push(format!("Permissions policy ({n})"));
    }
    if let Some(n) = p.boundaries.filter(|n| *n > 0) {
        uses.push(format!("Permissions boundary ({n})"));
    }
    if uses.is_empty() {
        "None".into()
    } else {
        uses.join(", ")
    }
}

/// The console columns the list reads. ListPolicies returns no
/// description, so the list has no Description column; the page has it.
pub(crate) const COLUMNS: Spec<ManagedPolicy> = &[
    ("Policy name", |p| p.name.clone()),
    ("Type", kind),
    ("Used as", used_as),
    ("Creation time", |p| p.created.clone()),
    ("Edited time", |p| p.updated.clone()),
    ("Attached entities", |p| number::count(p.attachments)),
    ("Path", |p| p.path.clone()),
    ("ARN", |p| p.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &["Policy name", "Type", "Used as"];

/// The Permissions columns shown: an identity policy names no principal.
const PERMISSIONS_SHOWN: &[&str] = &["Statement ID", "Effect", "Action", "Resource", "Condition"];

/// The Entities attached columns.
pub(crate) const ENTITY_COLUMNS: Spec<Entity> = &[
    ("Entity name", |e| e.name.clone()),
    ("Entity type", |e| {
        match e.kind {
            EntityKind::User => "User",
            EntityKind::Group => "Group",
            EntityKind::Role => "Role",
        }
        .into()
    }),
    ("Attached as", |e| {
        if e.boundary {
            "Permissions boundary".into()
        } else {
            "Permissions policy".into()
        }
    }),
];

/// The Policy versions columns.
pub(crate) const VERSION_COLUMNS: Spec<Version> = &[
    ("Version", |v| v.id.clone()),
    ("Default version", |v| flag::yes_no(Some(v.default))),
    ("Creation time", |v| v.created.clone()),
];

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Permissions,
    Entities,
    Tags,
    Versions,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Permissions,
        Self::Entities,
        Self::Tags,
        Self::Versions,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "Permissions",
        "Entities attached",
        "Tags",
        "Policy versions",
    ];
}

/// The tables of an entered policy.
pub struct Tables {
    pub tab: Tab,
    pub(crate) permissions: Table<Statement>,
    pub(crate) entities: Table<Entity>,
    pub(crate) tags: Table<TagRow>,
    pub(crate) versions: Table<Version>,
}

/// The entered policy.
pub type View = page::View<Tables>;
/// Embedded at `app.iam_policies_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = ManagedPolicy;
    type Detail = PolicyDetail;

    const SERVICE: Service = Service::IamPolicies;
    const ROOT: &'static str = "IAM";
    const LIST_KEY: &'static str = "inventory:iam-policies";
    const READ_PREFIX: &'static str = "iam";
    const KIND: &'static str = "policy";
    const TITLE: &'static str = "Policies";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Policies",
        placeholder: "Filter policies by property or policy name",
        no_items: "No policies in this account.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::IamPolicy);
    const LIST_READ: &'static str = "IAM policies read";
    const PAGE_READ: &'static str = "IAM policy read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&ManagedPolicy>) -> String {
        match entered {
            Some(p) => ConsoleUrl::regional(region, "/iam/home")
                .query("region", region)
                .fragment(format!(
                    "/policies/details/{}?section=permissions",
                    component(&p.arn)
                ))
                .finish(),
            None => ConsoleUrl::global(region, "/iam/home")
                .fragment("/policies")
                .finish(),
        }
    }

    fn state(app: &App) -> &State {
        &app.iam_policies_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.iam_policies_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, iam_policies_state, selected)
    }

    fn list_table() -> Table<ManagedPolicy> {
        list::table(COLUMNS, SHOWN, "Policy name")
            .sorting("Attached entities", |p| number::sort_key(p.attachments))
    }

    /// Names repeat across paths and AWS: the ARN is the one identity.
    fn id(row: &ManagedPolicy) -> &str {
        &row.arn
    }

    fn arn(row: &ManagedPolicy) -> &str {
        &row.arn
    }

    fn label(row: &ManagedPolicy) -> String {
        row.name.clone()
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<ManagedPolicy>> {
        IamClient::new(config).list_policies().await
    }

    fn read_page(
        config: AwsConfig,
        row: &ManagedPolicy,
    ) -> impl std::future::Future<Output = anyhow::Result<PolicyDetail>> + Send + 'static {
        let arn = row.arn.clone();
        async move { IamClient::new(config).policy_details(&arn).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            permissions: crate::ui::policy::table(PERMISSIONS_SHOWN),
            entities: Table::new(ENTITY_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
            versions: Table::new(VERSION_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.permissions.clear();
        self.entities.clear();
        self.tags.clear();
        self.versions.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &PolicyDetail) {
        self.permissions.rows.items = page::lazy_rows(&d.statements).into();
        self.entities.rows.items = page::lazy_rows(&d.entities).into();
        let tags = &page::lazy_rows(&d.tags);
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
        self.versions.rows.items = page::lazy_rows(&d.versions).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Permissions => permissions,
        Tab::Entities => entities,
        Tab::Tags => tags,
        Tab::Versions => versions,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a PolicyDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Permissions => page::lazy_error(&d.statements),
            Tab::Entities => page::lazy_error(&d.entities),
            Tab::Tags => page::lazy_error(&d.tags),
            Tab::Versions => page::lazy_error(&d.versions),
        };
        error.map(String::as_str)
    }

    /// Each tab reads the first time it is shown.
    fn read_tab(
        config: &AwsConfig,
        row: &ManagedPolicy,
        d: &PolicyDetail,
        tab: usize,
    ) -> Option<page::TabRead<PolicyDetail>> {
        let c = IamClient::new(config.clone());
        let id = row.arn.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Permissions if d.statements.is_none() => {
                let version = d.policy.default_version.clone();
                page::tab_read(
                    async move { c.statements(&id, &version).await },
                    |d, rows| d.statements = Some(rows),
                )
            }
            Tab::Entities if d.entities.is_none() => {
                page::tab_read(async move { c.entities(&id).await }, |d, rows| {
                    d.entities = Some(rows)
                })
            }
            Tab::Tags if d.tags.is_none() => {
                let policy = d.policy.clone();
                page::tab_read(async move { c.tags_of(&policy).await }, |d, rows| {
                    d.tags = Some(rows)
                })
            }
            Tab::Versions if d.versions.is_none() => {
                page::tab_read(async move { c.versions(&id).await }, |d, rows| {
                    d.versions = Some(rows)
                })
            }
            _ => return None,
        })
    }

    /// No list cell has a color: a type or use is no state.
    fn list_style(_text: &str) -> Style {
        Style::default()
    }

    fn fields(
        source: &ManagedPolicy,
        detail: Option<&PolicyDetail>,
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
            Tab::Permissions => {
                let texts = Texts {
                    title: "Permissions defined in this policy",
                    placeholder: "Filter policy statements",
                    no_items: "This policy has no statements.",
                };
                let table = &self.permissions;
                crate::ui::policy::render(frame, app, table, texts, status, error, section, area)
            }
            Tab::Entities => {
                let texts = Texts {
                    title: "Entities attached",
                    placeholder: "Filter entities",
                    no_items: "This policy is attached to no entity.",
                };
                let table = &self.entities;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this policy.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Versions => {
                let texts = Texts {
                    title: "Policy versions",
                    placeholder: "Filter policy versions",
                    no_items: "This policy has no versions.",
                };
                let table = &self.versions;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane. The name comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &ManagedPolicy,
    detail: Option<&PolicyDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&PolicyDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Policy name", value(&source.name)),
        ("Type", f(|d| kind(&d.policy))),
        ("ARN", f(|d| d.policy.arn.clone())),
        ("Description", f(|d| d.policy.description.clone())),
        ("Path", f(|d| d.policy.path.clone())),
        ("Creation time", f(|d| d.policy.created.clone())),
        ("Edited time", f(|d| d.policy.updated.clone())),
        ("Default version", f(|d| d.policy.default_version.clone())),
        ("Used as", f(|d| used_as(&d.policy))),
        (
            "Attached entities",
            f(|d| number::count(d.policy.attachments)),
        ),
        (
            "Permissions boundary usage",
            f(|d| number::count(d.policy.boundaries)),
        ),
    ]
}

#[cfg(test)]
mod tests;
