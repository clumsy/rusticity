//! Cognito › User pools: the user pools of the Region on the shared spec
//! table, then one pool with its Details and its App clients, Groups and
//! Tags tabs. Enter opens a pool; one read fills the page, the app clients
//! and groups failing on their own, see
//! `rusticity_core::cognito::UserPoolDetail`. No user, client secret or
//! token is ever read. The list and page behavior is shared, see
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
    keymap::Action,
    spec_table::{AnyTable, Keys, Spec, Table, Texts},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    cognito::{AppClient, PoolGroup, UserPoolDetail},
    AwsConfig, CognitoClient, UserPool,
};

/// The console columns: those it shows first, then the ARN.
pub(crate) const COLUMNS: Spec<UserPool> = &[
    ("User pool name", |p| p.name.clone()),
    ("User pool ID", |p| p.id.clone()),
    ("Created time", |p| p.created.clone()),
    ("Last updated time", |p| p.last_modified.clone()),
    ("ARN", |p| p.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "User pool name",
    "User pool ID",
    "Created time",
    "Last updated time",
];

/// The App clients columns; never a client secret.
pub(crate) const CLIENT_COLUMNS: Spec<AppClient> = &[
    ("App client name", |c| c.name.clone()),
    ("Client ID", |c| c.id.clone()),
];

/// The Groups columns.
pub(crate) const GROUP_COLUMNS: Spec<PoolGroup> = &[
    ("Group name", |g| g.name.clone()),
    ("Description", |g| g.description.clone()),
    ("Precedence", |g| {
        g.precedence.map(|p| p.to_string()).unwrap_or_default()
    }),
    ("IAM role ARN", |g| g.role_arn.clone()),
    ("Created time", |g| g.created.clone()),
    ("Last updated time", |g| g.last_modified.clone()),
];

/// `ESSENTIALS` as `Essentials`.
fn word(raw: &str) -> String {
    let lower = raw.to_lowercase();
    let mut chars = lower.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The console name of an MFA setting.
fn mfa(raw: &str) -> String {
    match raw {
        "OFF" => "No MFA".into(),
        "ON" => "Required".into(),
        "OPTIONAL" => "Optional".into(),
        _ => raw.into(),
    }
}

/// The console names of user attributes, in order.
fn attributes(raw: &[String]) -> String {
    raw.iter()
        .map(|a| match a.as_str() {
            "username" => "User name",
            "email" => "Email",
            "phone_number" => "Phone number",
            "preferred_username" => "Preferred user name",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The Region a pool ID starts with: `us-east-2` of `us-east-2_Web123`.
fn region(id: &str) -> &str {
    id.split_once('_').map_or("", |(region, _)| region)
}

/// The Cognito domain of `prefix`, in the pool's Region.
fn domain(id: &str, prefix: &str) -> String {
    let region = region(id);
    if prefix.is_empty() || region.is_empty() {
        return prefix.into();
    }
    let suffix = if region.starts_with("cn-") {
        "amazoncognito.com.cn"
    } else {
        "amazoncognito.com"
    };
    format!("https://{prefix}.auth.{region}.{suffix}")
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    AppClients,
    Groups,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::AppClients, Self::Groups, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["App clients", "Groups", "Tags"];
}

/// The tables of an entered pool.
pub struct Tables {
    pub tab: Tab,
    pub(crate) clients: Table<AppClient>,
    pub(crate) groups: Table<PoolGroup>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered pool.
pub type View = page::View<Tables>;
/// Embedded at `app.cognito_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = UserPool;
    type Detail = UserPoolDetail;

    const SERVICE: Service = Service::CognitoUserPools;
    const ROOT: &'static str = "Cognito";
    const LIST_KEY: &'static str = "inventory:cognito-user-pools";
    const READ_PREFIX: &'static str = "cognito";
    const KIND: &'static str = "pool";
    const TITLE: &'static str = "User pools";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "User pools",
        placeholder: "Search user pools",
        no_items: "No user pools in this Region.",
    };
    const LIST_READ: &'static str = "Cognito user pools read";
    const PAGE_READ: &'static str = "Cognito user pool read failed";

    /// The console, or the overview of `entered`.
    fn console(region: &str, entered: Option<&UserPool>) -> String {
        let path = match entered {
            Some(p) => format!("/cognito/v2/idp/user-pools/{}/overview", component(&p.id)),
            None => "/cognito/v2/idp/user-pools".into(),
        };
        ConsoleUrl::regional(region, &path)
            .query("region", region)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.cognito_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.cognito_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, cognito_state, selected)
    }

    fn list_table() -> Table<UserPool> {
        list::table(COLUMNS, SHOWN, "User pool name")
    }

    fn id(row: &UserPool) -> &str {
        &row.id
    }

    fn arn(row: &UserPool) -> &str {
        &row.arn
    }

    /// The pool by name, as the console names it.
    fn label(row: &UserPool) -> String {
        if row.name.is_empty() {
            row.id.clone()
        } else {
            row.name.clone()
        }
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<UserPool>> {
        CognitoClient::new(config).list_user_pools().await
    }

    fn read_page(
        config: AwsConfig,
        row: &UserPool,
    ) -> impl std::future::Future<Output = anyhow::Result<UserPoolDetail>> + Send + 'static {
        let id = row.id.clone();
        async move { CognitoClient::new(config).user_pool_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            clients: Table::new(CLIENT_COLUMNS),
            groups: Table::new(GROUP_COLUMNS)
                // 10 comes after 9.
                .sorting("Precedence", |g| {
                    format!("{:020}", g.precedence.map_or(i64::MAX, i64::from))
                }),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.clients.clear();
        self.groups.clear();
        self.tags.clear();
    }

    /// A failed clients or groups read fills no rows: its error shows
    /// instead.
    fn fill(&mut self, d: &UserPoolDetail) {
        self.clients.rows.items = d.clients.clone().unwrap_or_default().into();
        self.groups.rows.items = d.groups.clone().unwrap_or_default().into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match self.tab {
            Tab::AppClients => &self.clients,
            Tab::Groups => &self.groups,
            Tab::Tags => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match self.tab {
            Tab::AppClients => &mut self.clients,
            Tab::Groups => &mut self.groups,
            Tab::Tags => &mut self.tags,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            Tab::AppClients => crate::spec_table::input(&mut self.clients, keys, action),
            Tab::Groups => crate::spec_table::input(&mut self.groups, keys, action),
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

    fn section_error<'a>(&self, d: &'a UserPoolDetail) -> Option<&'a str> {
        match self.tab {
            Tab::AppClients => d.clients.as_ref().err().map(String::as_str),
            Tab::Groups => d.groups.as_ref().err().map(String::as_str),
            Tab::Tags => None,
        }
    }

    fn list_style(_text: &str) -> Style {
        Style::default()
    }

    fn fields(
        source: &UserPool,
        detail: Option<&UserPoolDetail>,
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
            Tab::AppClients => {
                let texts = Texts {
                    title: "App clients",
                    placeholder: "Filter app clients",
                    no_items: "This user pool has no app clients.",
                };
                let table = &self.clients;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Groups => {
                let texts = Texts {
                    title: "Groups",
                    placeholder: "Filter groups",
                    no_items: "This user pool has no groups.",
                };
                let table = &self.groups;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this user pool.",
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

/// True on an entered pool.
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

/// Tests: the ARN `y` copies, the entered pool, else the selected row.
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

/// The Details pane, in console order. The name and ID come from the
/// entered row; every other field only from the fresh read.
pub(crate) fn fields(
    source: &UserPool,
    detail: Option<&UserPoolDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&UserPoolDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("User pool name", value(&source.name)),
        ("User pool ID", value(&source.id)),
        ("ARN", f(|d| d.pool.arn.clone())),
        ("Feature plan", f(|d| word(&d.tier))),
        (
            "Estimated number of users",
            f(|d| d.estimated_users.to_string()),
        ),
        ("Sign-in identifiers", f(|d| attributes(&d.sign_in))),
        ("Verified attributes", f(|d| attributes(&d.verified))),
        ("MFA enforcement", f(|d| mfa(&d.mfa))),
        (
            "Password minimum length",
            f(|d| {
                d.min_password_length
                    .map(|n| format!("{n} characters"))
                    .unwrap_or_default()
            }),
        ),
        ("Deletion protection", f(|d| word(&d.deletion_protection))),
        ("Domain", f(|d| domain(&d.pool.id, &d.domain))),
        ("Custom domain", f(|d| d.custom_domain.clone())),
        ("Created time", f(|d| d.pool.created.clone())),
        ("Last updated time", f(|d| d.pool.last_modified.clone())),
    ]
}

#[cfg(test)]
mod tests;
