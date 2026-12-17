//! Organizations › AWS accounts: the member accounts of the organization
//! on the shared spec table, then one account with its Details and its
//! Policies and Tags tabs. Enter opens an account; one read fills the page,
//! where it sits, its policies and its tags failing on their own, see
//! `rusticity_core::organizations::AccountDetail`. Organizations answers in
//! one Region of each partition, whichever Region the session is in. No
//! account is ever moved, closed or invited and no policy attached. The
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
    ui::{flag, palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    organizations::{Account, AccountDetail, AttachedPolicy},
    AwsConfig, OrganizationsClient,
};

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Account> = &[
    ("Account name", |a| a.name.clone()),
    ("Account ID", |a| a.id.clone()),
    ("Email", |a| a.email.clone()),
    ("Status", |a| words::sentence(&a.state)),
    ("Joined method", |a| words::sentence(&a.joined_method)),
    ("Joined date", |a| a.joined.clone()),
    ("ARN", |a| a.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Account name",
    "Account ID",
    "Email",
    "Status",
    "Joined method",
    "Joined date",
];

/// The Policies columns.
pub(crate) const POLICY_COLUMNS: Spec<AttachedPolicy> = &[
    ("Name", |p| p.name.clone()),
    ("Type", |p| words::sentence(&p.kind)),
    ("AWS managed", |p| flag::yes_no(Some(p.aws_managed))),
    ("Policy ID", |p| p.id.clone()),
    ("ARN", |p| p.arn.clone()),
    ("Description", |p| p.description.clone()),
];

/// Active green; pending yellow; suspended and closed red.
pub(crate) const STATES: Palette = Palette {
    good: &["Active"],
    busy: &["Pending activation", "Pending closure"],
    bad: &["Suspended", "Closed"],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Policies,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Policies, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Policies", "Tags"];
}

/// The tables of an entered account.
pub struct Tables {
    pub tab: Tab,
    pub(crate) policies: Table<AttachedPolicy>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered account.
pub type View = page::View<Tables>;
/// Embedded at `app.organizations_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Account;
    type Detail = AccountDetail;

    const SERVICE: Service = Service::OrganizationsAccounts;
    const ROOT: &'static str = "Organizations";
    const LIST_KEY: &'static str = "inventory:organizations-accounts";
    const READ_PREFIX: &'static str = "organizations";
    const KIND: &'static str = "account";
    const TITLE: &'static str = "AWS accounts";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "AWS accounts",
        placeholder: "Search accounts",
        no_items: "No accounts in this organization.",
    };
    const LIST_READ: &'static str = "Organizations accounts read";
    const PAGE_READ: &'static str = "Organizations account read failed";

    /// The global console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Account>) -> String {
        let path = match entered {
            Some(a) => format!("/organizations/v2/home/accounts/{}", component(&a.id)),
            None => "/organizations/v2/home/accounts".into(),
        };
        ConsoleUrl::global(region, &path).finish()
    }

    fn state(app: &App) -> &State {
        &app.organizations_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.organizations_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, organizations_state, selected)
    }

    fn list_table() -> Table<Account> {
        list::table(COLUMNS, SHOWN, "Account name")
    }

    fn id(row: &Account) -> &str {
        &row.id
    }

    fn arn(row: &Account) -> &str {
        &row.arn
    }

    /// The console names an account by its name.
    fn label(row: &Account) -> String {
        row.name.clone()
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Account>> {
        OrganizationsClient::new(config).list_accounts().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Account,
    ) -> impl std::future::Future<Output = anyhow::Result<AccountDetail>> + Send + 'static {
        let id = row.id.clone();
        async move { OrganizationsClient::new(config).account_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            policies: Table::new(POLICY_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.policies.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &AccountDetail) {
        self.policies.rows.items = page::lazy_rows(&d.policies).into();
        let tags = &page::lazy_rows(&d.tags);
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Policies => policies,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a AccountDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Policies => page::lazy_error(&d.policies),
            Tab::Tags => page::lazy_error(&d.tags),
        };
        error.map(String::as_str)
    }

    /// Policies and Tags each read the first time they are shown.
    fn read_tab(
        config: &AwsConfig,
        row: &Account,
        d: &AccountDetail,
        tab: usize,
    ) -> Option<page::TabRead<AccountDetail>> {
        let c = OrganizationsClient::new(config.clone());
        let id = row.id.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Policies if d.policies.is_none() => {
                page::tab_read(async move { c.policies(&id).await }, |d, rows| {
                    d.policies = Some(rows)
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
        source: &Account,
        detail: Option<&AccountDetail>,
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
            Tab::Policies => {
                let texts = Texts {
                    title: "Policies",
                    placeholder: "Filter policies",
                    no_items: "No policies are attached to this account directly.",
                };
                let table = &self.policies;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this account.",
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
    source: &Account,
    detail: Option<&AccountDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&AccountDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Account name", value(&source.name)),
        ("Account ID", f(|d| d.account.id.clone())),
        ("Status", f(|d| words::sentence(&d.account.state))),
        ("Email", f(|d| d.account.email.clone())),
        ("ARN", f(|d| d.account.arn.clone())),
        (
            "Joined method",
            f(|d| words::sentence(&d.account.joined_method)),
        ),
        ("Joined date", f(|d| d.account.joined.clone())),
        (
            "Parent",
            f(|d| match &d.parent {
                Ok((name, id)) if !id.is_empty() => format!("{name} ({id})"),
                Ok(_) => String::new(),
                Err(_) => "unavailable".into(),
            }),
        ),
        (
            "Delegated administrator for",
            f(|d| match &d.delegated {
                Ok(services) => services.join(", "),
                Err(_) => "unavailable".into(),
            }),
        ),
    ]
}

#[cfg(test)]
mod tests;
