//! Systems Manager › Managed nodes: the Fleet Manager managed nodes of the
//! Region on the shared spec table, then one node with its Details and its
//! Associations, Patch, Run Command and Tags tabs. Enter opens a node; one
//! read fills the page, each tab failing on its own, see
//! `rusticity_core::ssm::nodes::ManagedNodeDetail`. No command is sent, no
//! session started and nothing changed. The list and page behavior is
//! shared, see `crate::vpc::page`.
use crate::ui::settings::{self, Setting};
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
    ui::{number, palette::Palette, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    ssm::nodes::{ManagedNode, ManagedNodeDetail, NodeAssociation, NodeCommand, PatchState},
    AwsConfig, SsmClient,
};

/// The console columns: those it shows first, then those its preferences
/// add.
pub(crate) const COLUMNS: Spec<ManagedNode> = &[
    ("Node ID", |n| n.id.clone()),
    ("Node name", |n| n.name.clone()),
    ("Ping status", |n| words::camel(&n.ping_status)),
    ("Platform type", |n| n.platform_type.clone()),
    ("Platform name", |n| n.platform_name.clone()),
    ("Platform version", |n| n.platform_version.clone()),
    ("SSM Agent version", agent),
    ("IP address", |n| n.ip_address.clone()),
    ("Association status", |n| n.association_status.clone()),
    ("Last ping", |n| n.last_ping.clone()),
    ("Source type", |n| n.source_type.clone()),
    ("Resource type", |n| n.resource_type.clone()),
    ("Registration date", |n| n.registration_date.clone()),
    ("IAM role", |n| n.iam_role.clone()),
    ("Activation ID", |n| n.activation_id.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Node ID",
    "Node name",
    "Ping status",
    "Platform type",
    "Platform name",
    "Platform version",
    "SSM Agent version",
    "IP address",
    "Association status",
    "Last ping",
    "Source type",
];

/// `3.3.40.0 (latest)`, `3.2.0.0 (not latest)`, or the version alone when
/// the API did not say.
fn agent(n: &ManagedNode) -> String {
    match (n.agent_version.as_str(), n.latest_agent) {
        ("", _) => String::new(),
        (version, Some(true)) => format!("{version} (latest)"),
        (version, Some(false)) => format!("{version} (not latest)"),
        (version, None) => version.to_string(),
    }
}

/// Online green, connection lost yellow, inactive red.
pub(crate) const STATES: Palette = Palette {
    good: &["Online"],
    busy: &["Connection lost"],
    bad: &["Inactive"],
};

/// The Associations columns.
pub(crate) const ASSOCIATION_COLUMNS: Spec<NodeAssociation> = &[
    ("Association name", |a| a.name.clone()),
    ("Association ID", |a| a.id.clone()),
    ("Document name", |a| a.document.clone()),
    ("Document version", |a| a.document_version.clone()),
    ("Status", |a| a.status.clone()),
    ("Last execution date", |a| a.last_execution.clone()),
    ("Detailed status", |a| a.detailed_status.clone()),
    ("Execution summary", |a| a.summary.clone()),
    ("Error code", |a| a.error_code.clone()),
];

/// The patch state as Field/Value rows; none when the node reported none.
fn patch_rows(patch: Option<&PatchState>) -> Vec<Setting> {
    let Some(p) = patch else {
        return Vec::new();
    };
    let count = |n: i32| number::count(Some(n));
    [
        ("Patch group", p.patch_group.clone()),
        ("Patch baseline", p.baseline_id.clone()),
        ("Installed", count(p.installed)),
        ("Installed other", count(p.installed_other)),
        (
            "Installed pending reboot",
            number::count(p.installed_pending_reboot),
        ),
        ("Installed rejected", number::count(p.installed_rejected)),
        ("Missing", count(p.missing)),
        ("Failed", count(p.failed)),
        ("Not applicable", count(p.not_applicable)),
        (
            "Critical noncompliant",
            number::count(p.critical_non_compliant),
        ),
        (
            "Security noncompliant",
            number::count(p.security_non_compliant),
        ),
        ("Other noncompliant", number::count(p.other_non_compliant)),
        ("Operation", p.operation.clone()),
        ("Operation start time", p.operation_start.clone()),
        ("Operation end time", p.operation_end.clone()),
        ("Reboot option", words::camel(&p.reboot_option)),
    ]
    .into_iter()
    .flat_map(|(field, value)| settings::section("Patch", vec![(field, value)]))
    .collect()
}

/// The Run Command columns: the latest invocations, newest first.
pub(crate) const COMMAND_COLUMNS: Spec<NodeCommand> = &[
    ("Command ID", |c| c.command_id.clone()),
    ("Document name", |c| c.document.clone()),
    ("Status", |c| words::camel(&c.status)),
    ("Requested date and time", |c| c.requested.clone()),
    ("Comment", |c| c.comment.clone()),
];

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Associations,
    Patch,
    RunCommand,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Associations,
        Self::Patch,
        Self::RunCommand,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Associations", "Patch", "Run Command", "Tags"];
}

/// The tables of an entered node.
pub struct Tables {
    pub tab: Tab,
    pub(crate) associations: Table<NodeAssociation>,
    pub(crate) patch: Table<Setting>,
    pub(crate) commands: Table<NodeCommand>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered node.
pub type View = page::View<Tables>;
/// Embedded at `app.ssm_nodes_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = ManagedNode;
    type Detail = ManagedNodeDetail;

    const SERVICE: Service = Service::SsmManagedNodes;
    const ROOT: &'static str = "Systems Manager";
    const LIST_KEY: &'static str = "inventory:ssm-managed-nodes";
    const READ_PREFIX: &'static str = "ssm-nodes";
    const KIND: &'static str = "node";
    const TITLE: &'static str = "Managed nodes";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Managed nodes",
        placeholder: "Filter managed nodes",
        no_items: "No managed nodes in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::ManagedNode);
    const LIST_READ: &'static str = "SSM managed nodes read";
    const PAGE_READ: &'static str = "SSM managed node read failed";

    /// The Fleet Manager list, or the page of `entered`.
    fn console(region: &str, entered: Option<&ManagedNode>) -> String {
        let path = match entered {
            Some(n) => format!(
                "/systems-manager/fleet-manager/managed-nodes/{}/general",
                component(&n.id)
            ),
            None => "/systems-manager/fleet-manager/managed-nodes".into(),
        };
        ConsoleUrl::regional(region, &path)
            .query("region", region)
            .finish()
    }

    fn state(app: &App) -> &State {
        &app.ssm_nodes_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.ssm_nodes_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, ssm_nodes_state, selected)
    }

    fn list_table() -> Table<ManagedNode> {
        list::table(COLUMNS, SHOWN, "Node ID")
    }

    fn identity(row: &ManagedNode) -> (&str, String, &str) {
        // An EC2 node has no Systems Manager ARN: it goes by its instance ID
        // alone.
        let arn = if row.is_managed_instance() {
            &row.arn[..]
        } else {
            ""
        };
        (&row.id, row.id.clone(), arn)
    }

    /// A node goes by its `i-…` or `mi-…` ID in every call.
    fn id(row: &ManagedNode) -> &str {
        &row.id
    }

    fn arn(row: &ManagedNode) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<ManagedNode>> {
        SsmClient::new(config).list_managed_nodes().await
    }

    fn read_page(
        config: AwsConfig,
        row: &ManagedNode,
    ) -> impl std::future::Future<Output = anyhow::Result<ManagedNodeDetail>> + Send + 'static {
        let id = row.id.clone();
        async move { SsmClient::new(config).managed_node_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            associations: Table::new(ASSOCIATION_COLUMNS),
            patch: settings::table(),
            commands: Table::new(COMMAND_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.associations.clear();
        self.patch.clear();
        self.commands.clear();
        self.tags.clear();
    }

    /// A failed section fills no rows: its error shows instead.
    fn fill(&mut self, d: &ManagedNodeDetail) {
        self.associations.rows.items = page::lazy_rows(&d.associations).into();
        let patch = d
            .patch
            .as_ref()
            .and_then(|p| p.as_ref().ok())
            .and_then(Option::as_ref);
        settings::fill(&mut self.patch, patch_rows(patch));
        self.commands.show_capped(&d.commands);
        let tags = d.tags.as_deref().unwrap_or_default();
        self.tags.rows.items = crate::elb::tag_rows(tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Associations => associations,
        Tab::Patch => patch,
        Tab::RunCommand => commands,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a ManagedNodeDetail) -> Option<&'a str> {
        let error = match self.tab {
            Tab::Associations => page::lazy_error(&d.associations),
            Tab::Patch => page::lazy_error(&d.patch),
            Tab::RunCommand => page::lazy_error(&d.commands),
            Tab::Tags => d.tags.as_ref().err(),
        };
        error.map(String::as_str)
    }

    /// Associations, Patch and Run Command each read the first time they are shown; Tags come with the node, as they name it.
    fn read_tab(
        config: &AwsConfig,
        row: &ManagedNode,
        d: &ManagedNodeDetail,
        tab: usize,
    ) -> Option<page::TabRead<ManagedNodeDetail>> {
        let c = SsmClient::new(config.clone());
        let id = row.id.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Associations if d.associations.is_none() => {
                page::tab_read(async move { c.associations(&id).await }, |d, rows| {
                    d.associations = Some(rows)
                })
            }
            Tab::Patch if d.patch.is_none() => {
                page::tab_read(async move { c.patch_state(&id).await }, |d, rows| {
                    d.patch = Some(rows)
                })
            }
            Tab::RunCommand if d.commands.is_none() => {
                page::tab_read(async move { c.commands(&id).await }, |d, rows| {
                    d.commands = Some(rows)
                })
            }
            _ => return None,
        })
    }

    fn list_style(text: &str) -> Style {
        STATES.style(text)
    }

    fn fields(
        source: &ManagedNode,
        detail: Option<&ManagedNodeDetail>,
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
            Tab::Associations => {
                let texts = Texts {
                    title: "Associations",
                    placeholder: "Filter associations",
                    no_items: "No associations are applied to this node.",
                };
                let table = &self.associations;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Patch => {
                let texts = Texts {
                    title: "Patch",
                    placeholder: "Filter patch fields",
                    no_items: "This node has not reported a patch state.",
                };
                let table = &self.patch;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::RunCommand => {
                let texts = Texts {
                    title: "Run Command",
                    placeholder: "Filter commands",
                    no_items: "No commands have run on this node.",
                };
                let table = &self.commands;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this node.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane. The ID comes from the entered row; every other field
/// only from the fresh read.
pub(crate) fn fields(
    source: &ManagedNode,
    detail: Option<&ManagedNodeDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&ManagedNode) -> String| fresh(status, detail, |d| value(&read(&d.node)));
    vec![
        ("Node ID", value(&source.id)),
        ("Node name", f(|n| n.name.clone())),
        ("Ping status", f(|n| words::camel(&n.ping_status))),
        ("Last ping", f(|n| n.last_ping.clone())),
        ("Platform type", f(|n| n.platform_type.clone())),
        ("Platform name", f(|n| n.platform_name.clone())),
        ("Platform version", f(|n| n.platform_version.clone())),
        ("SSM Agent version", f(agent)),
        ("IP address", f(|n| n.ip_address.clone())),
        ("Computer name", f(|n| n.computer_name.clone())),
        ("Resource type", f(|n| n.resource_type.clone())),
        ("Source type", f(|n| n.source_type.clone())),
        ("Source ID", f(|n| n.source_id.clone())),
        ("Association status", f(|n| n.association_status.clone())),
        (
            "Last association execution",
            f(|n| n.last_association.clone()),
        ),
        (
            "Last successful association execution",
            f(|n| n.last_successful_association.clone()),
        ),
        ("IAM role", f(|n| n.iam_role.clone())),
        ("Activation ID", f(|n| n.activation_id.clone())),
        ("Registration date", f(|n| n.registration_date.clone())),
    ]
}

#[cfg(test)]
mod tests;
