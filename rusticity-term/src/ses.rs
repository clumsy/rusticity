//! SES › Identities: the Amazon SES domains and email addresses of the
//! Region on the shared spec table, then one identity with its Details and
//! its DKIM records and Tags tabs. Enter opens an identity; one read fills
//! the page, see `rusticity_core::ses::IdentityDetail`. No message is ever
//! sent or read, and no sending authorization policy is shown. The list and
//! page behavior is shared, see `crate::vpc::page`.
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
    ui::{flag, palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    ses::{DnsRecord, Identity, IdentityDetail},
    AwsConfig, SesClient,
};

/// The console columns the list reads.
pub(crate) const COLUMNS: Spec<Identity> = &[
    ("Identity", |i| i.name.clone()),
    ("Identity type", |i| kind(&i.kind)),
    ("Identity status", |i| status(&i.status)),
    ("Sending", |i| flag::enabled(Some(i.sending))),
    ("ARN", |i| i.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &["Identity", "Identity type", "Identity status", "Sending"];

/// The DKIM records columns: what to publish in DNS.
pub(crate) const RECORD_COLUMNS: Spec<DnsRecord> = &[
    ("Name", |r| r.name.clone()),
    ("Type", |r| r.kind.clone()),
    ("Value", |r| r.value.clone()),
];

/// Verified green; pending yellow; failed red.
pub(crate) const STATES: Palette = Palette {
    good: &["Verified"],
    busy: &["Pending", "Not started"],
    bad: &["Failed", "Temporary failure"],
};

/// The console name of an identity type.
fn kind(raw: &str) -> String {
    match raw {
        "EMAIL_ADDRESS" => "Email address".into(),
        "DOMAIN" => "Domain".into(),
        "MANAGED_DOMAIN" => "Managed domain".into(),
        other => words::sentence(other),
    }
}

/// The console words of a verification status: `Verified` for `SUCCESS`.
fn status(raw: &str) -> String {
    match raw {
        "SUCCESS" => "Verified".into(),
        other => words::sentence(other),
    }
}

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Records,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Records, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["DKIM records", "Tags"];
}

/// The tables of an entered identity.
pub struct Tables {
    pub tab: Tab,
    pub(crate) records: Table<DnsRecord>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered identity.
pub type View = page::View<Tables>;
/// Embedded at `app.ses_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Identity;
    type Detail = IdentityDetail;

    const SERVICE: Service = Service::SesIdentities;
    const ROOT: &'static str = "SES";
    const LIST_KEY: &'static str = "inventory:ses-identities";
    const READ_PREFIX: &'static str = "ses";
    const KIND: &'static str = "identity";
    const TITLE: &'static str = "Identities";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Identities",
        placeholder: "Search identities",
        no_items: "No SES identities in this Region.",
    };
    const LIST_READ: &'static str = "SES identities read";
    const PAGE_READ: &'static str = "SES identity read failed";

    /// The console, or the page of `entered`.
    fn console(region: &str, entered: Option<&Identity>) -> String {
        let route = match entered {
            Some(i) => format!("/identities/{}", component(&i.name)),
            None => "/identities".into(),
        };
        ConsoleUrl::regional(region, "/ses/home")
            .query("region", region)
            .fragment(route)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.ses_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.ses_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, ses_state, selected)
    }

    fn list_table() -> Table<Identity> {
        list::table(COLUMNS, SHOWN, "Identity")
    }

    fn id(row: &Identity) -> &str {
        &row.name
    }

    fn arn(row: &Identity) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Identity>> {
        SesClient::new(config).list_identities().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Identity,
    ) -> impl std::future::Future<Output = anyhow::Result<IdentityDetail>> + Send + 'static {
        let name = row.name.clone();
        async move { SesClient::new(config).identity_details(&name).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            records: Table::new(RECORD_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.records.clear();
        self.tags.clear();
    }

    fn fill(&mut self, d: &IdentityDetail) {
        self.records.rows.items = d.dkim_records.clone().into();
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    fn table(&self) -> &dyn AnyTable {
        match self.tab {
            Tab::Records => &self.records,
            Tab::Tags => &self.tags,
        }
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        match self.tab {
            Tab::Records => &mut self.records,
            Tab::Tags => &mut self.tags,
        }
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        match self.tab {
            Tab::Records => crate::spec_table::input(&mut self.records, keys, action),
            Tab::Tags => crate::spec_table::input(&mut self.tags, keys, action),
        }
    }

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn tabs(&self) -> (&'static [&'static str], usize) {
        (Tab::NAMES, self.tab as usize)
    }

    /// One read fills every tab: no tab fails on its own.
    fn section_error<'a>(&self, _: &'a IdentityDetail) -> Option<&'a str> {
        None
    }

    fn list_style(text: &str) -> Style {
        STATES.style(text)
    }

    fn fields(
        source: &Identity,
        detail: Option<&IdentityDetail>,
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
            Tab::Records => {
                let texts = Texts {
                    title: "DKIM records",
                    placeholder: "Filter records",
                    no_items: "This identity has no Easy DKIM records to publish.",
                };
                let table = &self.records;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this identity.",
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
    source: &Identity,
    detail: Option<&IdentityDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&IdentityDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Identity", value(&source.name)),
        ("Identity type", f(|d| kind(&d.identity.kind))),
        ("Identity status", f(|d| self::status(&d.identity.status))),
        ("ARN", f(|d| d.identity.arn.clone())),
        (
            "Verified for sending",
            f(|d| flag::yes_no(Some(d.identity.sending))),
        ),
        ("DKIM signing", f(|d| flag::enabled(Some(d.dkim_signing)))),
        ("DKIM status", f(|d| self::status(&d.dkim_status))),
        (
            "DKIM signing key",
            f(|d| match d.dkim_origin.as_str() {
                "AWS_SES" => format!("Easy DKIM, {}", key_length(&d.dkim_key_length)),
                "" => String::new(),
                _ => "Bring your own DKIM".into(),
            }),
        ),
        ("MAIL FROM domain", f(|d| d.mail_from.clone())),
        ("MAIL FROM status", f(|d| self::status(&d.mail_from_status))),
        (
            "Behavior on MX failure",
            f(|d| words::sentence(&d.mail_from_failure)),
        ),
        (
            "Email feedback forwarding",
            f(|d| flag::enabled(Some(d.feedback_forwarding))),
        ),
        ("Configuration set", f(|d| d.configuration_set.clone())),
    ]
}

/// `RSA 2048-bit` of `RSA_2048_BIT`.
fn key_length(raw: &str) -> String {
    match raw {
        "RSA_2048_BIT" => "RSA 2048-bit".into(),
        "RSA_1024_BIT" => "RSA 1024-bit".into(),
        other => other.into(),
    }
}

#[cfg(test)]
mod tests;
