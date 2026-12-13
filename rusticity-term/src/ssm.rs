//! Systems Manager › Parameter Store: the parameters of the Region on the
//! shared spec table, then one parameter with its Overview and its Tags.
//! Enter opens a parameter; one read fills the page, the tags failing on
//! their own, see `rusticity_core::ssm::SsmParameterDetail`. Metadata only:
//! no value is ever read, so the console Value and History (which holds
//! every value) are not shown. The list and page behavior is shared, see
//! `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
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
    ssm::{SsmParameter, SsmParameterDetail},
    AwsConfig, SsmClient,
};

/// The console columns: the four it shows first, then those its preferences
/// add.
pub(crate) const COLUMNS: Spec<SsmParameter> = &[
    ("Name", |p| p.name.clone()),
    ("Tier", |p| p.tier.clone()),
    ("Type", |p| p.parameter_type.clone()),
    ("Last modified", |p| p.last_modified.clone()),
    ("Description", |p| p.description.clone()),
    ("Version", |p| version(p.version)),
    ("Last modified user", |p| p.last_modified_user.clone()),
    ("Data type", |p| p.data_type.clone()),
    ("KMS key ID", |p| p.key_id.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &["Name", "Tier", "Type", "Last modified"];

/// The one table of an entered parameter, below its Overview: no ribbon.
const TABS: &[&str] = &["Tags"];

/// Every parameter has version 1 or later; 0 is a version not read.
fn version(version: i64) -> String {
    if version > 0 {
        version.to_string()
    } else {
        String::new()
    }
}

/// `Expiration (Pending), NoChangeNotification (Finished)`.
fn policies(policies: &[(String, String)]) -> String {
    policies
        .iter()
        .map(|(kind, status)| match status.as_str() {
            "" => kind.clone(),
            status => format!("{kind} ({status})"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The table of an entered parameter.
pub struct Tables {
    pub(crate) tags: Table<TagRow>,
}

/// The entered parameter.
pub type View = page::View<Tables>;
/// Embedded at `app.ssm_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = SsmParameter;
    type Detail = SsmParameterDetail;

    const SERVICE: Service = Service::SsmParameters;
    const ROOT: &'static str = "Systems Manager";
    const LIST_KEY: &'static str = "inventory:ssm-parameters";
    const READ_PREFIX: &'static str = "ssm";
    const KIND: &'static str = "parameter";
    const TITLE: &'static str = "Parameter Store";
    const SUMMARY: &'static str = "Overview";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "My parameters",
        placeholder: "Filter parameters",
        no_items: "No parameters in this Region.",
    };
    const LIST_READ: &'static str = "SSM parameters read";
    const PAGE_READ: &'static str = "SSM parameter read failed";

    /// The console My parameters page, or the page of `entered`, whose
    /// name the console reads encoded twice in its path.
    fn console(region: &str, entered: Option<&SsmParameter>) -> String {
        let path = match entered {
            Some(parameter) => format!(
                "/systems-manager/parameters/{}/description",
                component(&component(&parameter.name))
            ),
            None => "/systems-manager/parameters".into(),
        };
        let url = ConsoleUrl::regional(region, &path).query("region", region);
        match entered {
            Some(_) => url.query("tab", "Table").finish(),
            None => url.finish(),
        }
    }

    fn state(app: &App) -> &State {
        &app.ssm_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.ssm_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, ssm_state, selected)
    }

    fn list_table() -> Table<SsmParameter> {
        list::table(COLUMNS, SHOWN, "Name")
            // Version 10 comes after version 9.
            .sorting("Version", |p| crate::ui::number::sort_key(Some(p.version)))
    }

    fn id(row: &SsmParameter) -> &str {
        &row.name
    }

    fn arn(row: &SsmParameter) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<SsmParameter>> {
        SsmClient::new(config).list_parameters().await
    }

    fn read_page(
        config: AwsConfig,
        row: &SsmParameter,
    ) -> impl std::future::Future<Output = anyhow::Result<SsmParameterDetail>> + Send + 'static
    {
        let name = row.name.clone();
        async move { SsmClient::new(config).parameter_details(&name).await }
    }

    fn new() -> Self {
        Self {
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.tags.clear();
    }

    /// A failed tags read fills no rows: its error shows instead.
    fn fill(&mut self, d: &SsmParameterDetail) {
        self.tags.rows.items = crate::elb::tag_rows(d.tags.as_deref().unwrap_or_default()).into();
    }

    fn table(&self) -> &dyn AnyTable {
        &self.tags
    }

    fn table_mut(&mut self) -> &mut dyn AnyTable {
        &mut self.tags
    }

    fn input(&mut self, keys: Keys<'_>, action: &Action) -> bool {
        crate::spec_table::input(&mut self.tags, keys, action)
    }

    fn move_tab(&mut self, _forward: bool) {}

    fn tabs(&self) -> (&'static [&'static str], usize) {
        (TABS, 0)
    }

    fn section_error<'a>(&self, d: &'a SsmParameterDetail) -> Option<&'a str> {
        d.tags.as_ref().err().map(String::as_str)
    }

    fn fields(
        source: &SsmParameter,
        detail: Option<&SsmParameterDetail>,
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
        tab_table(
            frame,
            app,
            &self.tags,
            Texts {
                title: "Tags",
                placeholder: "Filter tags",
                no_items: "No tags are associated with this parameter.",
            },
            status,
            error,
            section,
            area,
        )
    }
}

pub fn active(app: &App) -> bool {
    page::active::<Tables>(app)
}

/// True on an entered parameter.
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

/// Tests: the ARN `y` copies, the entered parameter, else the selected row.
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

/// The Overview pane. The name comes from the entered row; every other
/// field only from the fresh read. The value is never read, so it is not
/// shown.
pub(crate) fn fields(
    source: &SsmParameter,
    detail: Option<&SsmParameterDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&SsmParameter) -> String| fresh(status, detail, |d| read(&d.parameter));
    vec![
        ("Name", value(&source.name)),
        ("Description", f(|p| value(&p.description))),
        ("Tier", f(|p| value(&p.tier))),
        ("Type", f(|p| value(&p.parameter_type))),
        ("Data type", f(|p| value(&p.data_type))),
        ("KMS key ID", f(|p| value(&p.key_id))),
        ("Version", f(|p| value(&version(p.version)))),
        ("Last modified", f(|p| value(&p.last_modified))),
        ("Last modified user", f(|p| value(&p.last_modified_user))),
        ("ARN", f(|p| value(&p.arn))),
        ("Allowed pattern", f(|p| value(&p.allowed_pattern))),
        ("Policies", f(|p| value(&policies(&p.policies)))),
    ]
}

#[cfg(test)]
mod tests;
