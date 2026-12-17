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
    spec_table::{Keys, Spec, Table, Texts},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    cognito::{
        AppClient, IdentityProvider, MfaMethod, PoolGroup, PoolSettings, ResourceServer,
        UserPoolDetail,
    },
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
    ("Precedence", |g| crate::ui::number::count(g.precedence)),
    ("IAM role ARN", |g| g.role_arn.clone()),
    ("Created time", |g| g.created.clone()),
    ("Last updated time", |g| g.last_modified.clone()),
];

/// The Identity providers columns; no client secret or provider detail.
pub(crate) const PROVIDER_COLUMNS: Spec<IdentityProvider> = &[
    ("Provider name", |p| p.name.clone()),
    ("Provider type", |p| p.provider_type.clone()),
    ("Created time", |p| p.created.clone()),
    ("Last updated time", |p| p.last_modified.clone()),
];

/// The Resource servers columns.
pub(crate) const RESOURCE_SERVER_COLUMNS: Spec<ResourceServer> = &[
    ("Resource server name", |r| r.name.clone()),
    ("Resource server identifier", |r| r.identifier.clone()),
    ("Custom scopes", |r| r.scopes.join(", ")),
];

/// The MFA methods columns.
pub(crate) const MFA_COLUMNS: Spec<MfaMethod> = &[
    ("MFA method", |m| m.name.to_string()),
    ("Status", |m| crate::ui::flag::enabled(Some(m.enabled))),
];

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

/// The token signing key URL of the pool, in its Region.
fn signing_key_url(id: &str) -> String {
    let region = region(id);
    if region.is_empty() {
        return String::new();
    }
    let suffix = if region.starts_with("cn-") { ".cn" } else { "" };
    format!("https://cognito-idp.{region}.amazonaws.com{suffix}/{id}/.well-known/jwks.json")
}

/// Names of API codes (`verified_email`, `PreSignUp`), joined.
fn names(raw: &[String]) -> String {
    raw.iter()
        .map(|a| crate::ui::words::sentence(&a.replace('_', " ")))
        .collect::<Vec<_>>()
        .join(", ")
}

/// What the pool does with remembered devices.
fn devices(d: &PoolSettings) -> String {
    match (d.device_challenge_on_new, d.device_only_on_prompt) {
        (None, _) => "No".into(),
        (_, Some(true)) => "User opt-in".into(),
        _ => "Always".into(),
    }
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    AppClients,
    Groups,
    IdentityProviders,
    ResourceServers,
    Mfa,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::AppClients,
        Self::Groups,
        Self::IdentityProviders,
        Self::ResourceServers,
        Self::Mfa,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &[
        "App clients",
        "Groups",
        "Identity providers",
        "Resource servers",
        "MFA",
        "Tags",
    ];
}

/// The tables of an entered pool.
pub struct Tables {
    pub tab: Tab,
    pub(crate) clients: Table<AppClient>,
    pub(crate) groups: Table<PoolGroup>,
    pub(crate) providers: Table<IdentityProvider>,
    pub(crate) resource_servers: Table<ResourceServer>,
    pub(crate) mfa: Table<MfaMethod>,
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
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::UserPool);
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

    fn identity(row: &UserPool) -> (&str, String, &str) {
        (&row.id, row.name.clone(), &row.arn)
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
                .sorting("Precedence", |g| crate::ui::number::sort_key(g.precedence)),
            providers: Table::new(PROVIDER_COLUMNS),
            resource_servers: Table::new(RESOURCE_SERVER_COLUMNS),
            mfa: Table::new(MFA_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.clients.clear();
        self.groups.clear();
        self.providers.clear();
        self.resource_servers.clear();
        self.mfa.clear();
        self.tags.clear();
    }

    /// A failed clients or groups read fills no rows: its error shows
    /// instead.
    fn fill(&mut self, d: &UserPoolDetail) {
        self.clients.rows.items = page::lazy_rows(&d.clients).into();
        self.groups.rows.items = page::lazy_rows(&d.groups).into();
        self.providers.rows.items = page::lazy_rows(&d.identity_providers).into();
        self.resource_servers.rows.items = page::lazy_rows(&d.resource_servers).into();
        self.mfa.rows.items = page::lazy_rows(&d.mfa_methods).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::AppClients => clients,
        Tab::Groups => groups,
        Tab::IdentityProviders => providers,
        Tab::ResourceServers => resource_servers,
        Tab::Mfa => mfa,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a UserPoolDetail) -> Option<&'a str> {
        match self.tab {
            Tab::AppClients => page::lazy_error(&d.clients).map(String::as_str),
            Tab::Groups => page::lazy_error(&d.groups).map(String::as_str),
            Tab::IdentityProviders => page::lazy_error(&d.identity_providers).map(String::as_str),
            Tab::ResourceServers => page::lazy_error(&d.resource_servers).map(String::as_str),
            Tab::Mfa => page::lazy_error(&d.mfa_methods).map(String::as_str),
            Tab::Tags => None,
        }
    }

    /// Each tab reads the first time it is shown; Tags come with the pool.
    fn read_tab(
        config: &AwsConfig,
        row: &UserPool,
        d: &UserPoolDetail,
        tab: usize,
    ) -> Option<page::TabRead<UserPoolDetail>> {
        let c = CognitoClient::new(config.clone());
        let id = row.id.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::AppClients if d.clients.is_none() => {
                page::tab_read(async move { c.clients(&id).await }, |d, rows| {
                    d.clients = Some(rows)
                })
            }
            Tab::Groups if d.groups.is_none() => {
                page::tab_read(async move { c.groups(&id).await }, |d, rows| {
                    d.groups = Some(rows)
                })
            }
            Tab::IdentityProviders if d.identity_providers.is_none() => {
                page::tab_read(async move { c.identity_providers(&id).await }, |d, rows| {
                    d.identity_providers = Some(rows)
                })
            }
            Tab::ResourceServers if d.resource_servers.is_none() => {
                page::tab_read(async move { c.resource_servers(&id).await }, |d, rows| {
                    d.resource_servers = Some(rows)
                })
            }
            Tab::Mfa if d.mfa_methods.is_none() => {
                page::tab_read(async move { c.mfa_methods(&id).await }, |d, rows| {
                    d.mfa_methods = Some(rows)
                })
            }
            _ => return None,
        })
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
            Tab::IdentityProviders => {
                let texts = Texts {
                    title: "Identity providers",
                    placeholder: "Filter identity providers",
                    no_items: "This user pool has no identity providers.",
                };
                let table = &self.providers;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::ResourceServers => {
                let texts = Texts {
                    title: "Resource servers",
                    placeholder: "Filter resource servers",
                    no_items: "This user pool has no resource servers.",
                };
                let table = &self.resource_servers;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Mfa => {
                let texts = Texts {
                    title: "MFA",
                    placeholder: "Filter MFA methods",
                    no_items: "No MFA methods are available.",
                };
                let table = &self.mfa;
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

crate::vpc::page::surface!(Tables, scope, handle_action);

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
        ("Feature plan", f(|d| crate::ui::words::sentence(&d.tier))),
        (
            "Estimated number of users",
            f(|d| d.estimated_users.to_string()),
        ),
        ("Token signing key URL", f(|d| signing_key_url(&d.pool.id))),
        ("Sign-in identifiers", f(|d| attributes(&d.sign_in))),
        (
            "Case sensitivity of user names",
            f(|d| match d.settings.case_sensitive {
                Some(true) => "Case sensitive".into(),
                Some(false) => "Case insensitive".into(),
                None => String::new(),
            }),
        ),
        (
            "Required attributes",
            f(|d| d.settings.required_attributes.join(", ")),
        ),
        (
            "Custom attributes",
            f(|d| d.settings.custom_attributes.join(", ")),
        ),
        (
            "Allow users to sign themselves up",
            f(|d| crate::ui::flag::enabled(d.settings.self_sign_up)),
        ),
        ("Verified attributes", f(|d| attributes(&d.verified))),
        (
            "Attribute change verification",
            f(|d| attributes(&d.settings.verify_before_update)),
        ),
        ("MFA enforcement", f(|d| mfa(&d.mfa))),
        (
            "Password minimum length",
            f(|d| {
                d.min_password_length
                    .map(|n| format!("{n} characters"))
                    .unwrap_or_default()
            }),
        ),
        (
            "Password requires",
            f(|d| {
                let s = &d.settings;
                [
                    (s.require_numbers, "Numbers"),
                    (s.require_symbols, "Special characters"),
                    (s.require_uppercase, "Uppercase letters"),
                    (s.require_lowercase, "Lowercase letters"),
                ]
                .iter()
                .filter(|(on, _)| *on == Some(true))
                .map(|(_, n)| *n)
                .collect::<Vec<_>>()
                .join(", ")
            }),
        ),
        (
            "Temporary password validity",
            f(|d| {
                let days = d.settings.temporary_password_days;
                days.map(|n| format!("{n} days")).unwrap_or_default()
            }),
        ),
        (
            "Password history",
            f(|d| crate::ui::number::count(d.settings.password_history)),
        ),
        ("Device tracking", f(|d| devices(&d.settings))),
        ("Account recovery", f(|d| names(&d.settings.recovery))),
        (
            "Email provider",
            f(|d| match d.settings.email_account.as_str() {
                "COGNITO_DEFAULT" => "Send email with Cognito".into(),
                "DEVELOPER" => "Send email with Amazon SES".into(),
                other => other.into(),
            }),
        ),
        ("FROM email address", f(|d| d.settings.email_from.clone())),
        (
            "REPLY-TO email address",
            f(|d| d.settings.email_reply_to.clone()),
        ),
        (
            "SES identity ARN",
            f(|d| d.settings.email_source_arn.clone()),
        ),
        ("SMS role ARN", f(|d| d.settings.sms_role_arn.clone())),
        ("SMS external ID", f(|d| d.settings.sms_external_id.clone())),
        (
            "Threat protection",
            f(|d| crate::ui::words::sentence(&d.settings.threat_protection)),
        ),
        (
            "Lambda triggers",
            f(|d| {
                let t = &d.settings.lambda_triggers;
                let one = |(n, arn): &(&str, String)| {
                    let function = arn.rsplit(':').next().unwrap_or(arn);
                    format!("{}: {function}", crate::ui::words::camel(n))
                };
                t.iter().map(one).collect::<Vec<_>>().join(", ")
            }),
        ),
        (
            "Deletion protection",
            f(|d| crate::ui::words::sentence(&d.deletion_protection)),
        ),
        ("Domain", f(|d| domain(&d.pool.id, &d.domain))),
        ("Custom domain", f(|d| d.custom_domain.clone())),
        ("Created time", f(|d| d.pool.created.clone())),
        ("Last updated time", f(|d| d.pool.last_modified.clone())),
    ]
}

#[cfg(test)]
mod tests;
