//! RDS › Snapshots: the DB snapshots and DB cluster snapshots the account
//! owns in the Region on the shared spec table, then one snapshot with its
//! Details and its Tags. Enter opens a snapshot; one read fills the page,
//! see `rusticity_core::rds::snapshots::RdsSnapshotClient::snapshot`.
//! Nothing is restored, copied, shared or deleted. The list and page
//! behavior is shared, see `crate::vpc::page`.
use crate::{
    app::{App, Service},
    async_read::ReadStatus,
    console::{component, ConsoleUrl},
    elb::{
        keys,
        view::{fresh, tab_table},
        TagRow, TAG_COLUMNS,
    },
    spec_table::{Keys, Spec, Table, Texts},
    ui::{flag, number, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::finder::ResourceKind;
use rusticity_core::rds::snapshots::{RdsSnapshot, RdsSnapshotClient};
use rusticity_core::AwsConfig;

/// The console columns, in its order, then those only Preferences adds.
pub(crate) const COLUMNS: Spec<RdsSnapshot> = &[
    ("Snapshot name", |s| s.id.clone()),
    ("DB instance or cluster", |s| s.source.clone()),
    ("Snapshot creation time", |s| s.created.clone()),
    ("Engine", |s| s.engine.clone()),
    ("Engine version", |s| s.engine_version.clone()),
    ("Status", |s| words::capitalize(&s.status)),
    ("Progress", |s| progress(s.progress)),
    ("Snapshot type", |s| words::capitalize(&s.kind)),
    ("Allocated storage", |s| number::unit(s.storage_gib, "GiB")),
    ("Encrypted", |s| flag::yes_no(s.encrypted)),
    ("Availability Zone", |s| s.zone.clone()),
    ("KMS key ID", |s| key_id(&s.kms_key)),
    ("KMS key ARN", |s| key_arn(&s.kms_key)),
    ("ARN", |s| s.arn.clone()),
];

/// The columns shown until Preferences changes them.
const SHOWN: &[&str] = &[
    "Snapshot name",
    "DB instance or cluster",
    "Snapshot creation time",
    "Engine",
    "Engine version",
    "Status",
    "Progress",
    "Snapshot type",
    "Allocated storage",
    "Encrypted",
    "Availability Zone",
];

const TABS: &[&str] = &["Tags"];

/// `100%`, or empty when not returned.
fn progress(percent: Option<i32>) -> String {
    number::unit(percent, "%").replace(' ', "")
}

/// The key ID of a KMS key given as an ARN or as an ID.
fn key_id(key: &str) -> String {
    key.rsplit('/').next().unwrap_or_default().to_string()
}

/// The key ARN, when the read gave one.
fn key_arn(key: &str) -> String {
    if key.starts_with("arn:") {
        key.to_string()
    } else {
        String::new()
    }
}

/// Available green; being made, copied or deleted yellow; failed red.
pub(crate) const STATES: crate::ui::palette::Palette = crate::ui::palette::Palette {
    good: &["Available"],
    busy: &["Creating", "Copying", "Deleting"],
    bad: &[
        "Failed",
        "Incompatible-restore",
        "Incompatible-option-group",
    ],
};

/// The tables of an entered snapshot.
pub struct Tables {
    pub(crate) tags: Table<TagRow>,
}

/// The entered snapshot.
pub type View = page::View<Tables>;
/// Embedded at `app.rds_snapshots_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = RdsSnapshot;
    type Detail = RdsSnapshot;

    const SERVICE: Service = Service::RdsSnapshots;
    const ROOT: &'static str = "RDS";
    const LIST_KEY: &'static str = "inventory:rds-snapshots";
    const READ_PREFIX: &'static str = "rds";
    const KIND: &'static str = "snapshot";
    const TITLE: &'static str = "Snapshots";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Snapshots",
        placeholder: "Search snapshots",
        no_items: "No snapshots owned by this account in this Region.",
    };
    const LIST_READ: &'static str = "RDS snapshots read";
    const PAGE_READ: &'static str = "RDS snapshot read failed";
    const FINDER: Option<ResourceKind> = Some(ResourceKind::RdsSnapshot);

    /// The RDS console Snapshots list, or the page of `entered`.
    // shortcut: the page link of a DB cluster snapshot is built like the one
    // of a DB snapshot, with its engine; check it against the console.
    fn console(region: &str, entered: Option<&RdsSnapshot>) -> String {
        let url = ConsoleUrl::regional(region, "/rds/home").query("region", region);
        match entered {
            Some(s) => url
                .fragment(format!(
                    "db-snapshot:engine={};id={}",
                    component(&s.engine),
                    component(&s.id)
                ))
                .finish(),
            None => url.fragment("snapshots-list:").finish(),
        }
    }

    fn state(app: &App) -> &State {
        &app.rds_snapshots_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.rds_snapshots_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, rds_snapshots_state, selected)
    }

    fn list_table() -> Table<RdsSnapshot> {
        list::table(COLUMNS, SHOWN, "Snapshot name")
            // 100 GiB comes after 8 GiB.
            .sorting("Allocated storage", |s| number::sort_key(s.storage_gib))
            .sorting("Progress", |s| number::sort_key(s.progress))
    }

    fn id(row: &RdsSnapshot) -> &str {
        &row.id
    }

    fn arn(row: &RdsSnapshot) -> &str {
        &row.arn
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<RdsSnapshot>> {
        RdsSnapshotClient::new(config).list_snapshots().await
    }

    fn read_page(
        config: AwsConfig,
        row: &RdsSnapshot,
    ) -> impl std::future::Future<Output = anyhow::Result<RdsSnapshot>> + Send + 'static {
        let (id, cluster) = (row.id.clone(), row.cluster);
        async move { RdsSnapshotClient::new(config).snapshot(&id, cluster).await }
    }

    fn new() -> Self {
        Self {
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.tags.clear();
    }

    fn fill(&mut self, d: &RdsSnapshot) {
        self.tags.rows.items = crate::elb::tag_rows(&d.tags).into();
    }

    crate::vpc::page::tab_tables!(TABS => tags);

    fn move_tab(&mut self, _forward: bool) {}

    fn list_style(text: &str) -> Style {
        STATES.style(text)
    }

    fn fields(
        source: &RdsSnapshot,
        detail: Option<&RdsSnapshot>,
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
                no_items: "No tags are associated with this snapshot.",
            },
            status,
            error,
            section,
            area,
        )
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane. The identifier comes from the entered row; every other
/// field only from the fresh read.
pub(crate) fn fields(
    source: &RdsSnapshot,
    detail: Option<&RdsSnapshot>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&RdsSnapshot) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Snapshot name", value(&source.id)),
        ("ARN", f(|d| d.arn.clone())),
        ("DB instance or cluster", f(|d| d.source.clone())),
        ("Snapshot type", f(|d| words::capitalize(&d.kind))),
        ("Status", f(|d| words::capitalize(&d.status))),
        ("Progress", f(|d| progress(d.progress))),
        ("Snapshot creation time", f(|d| d.created.clone())),
        ("Original creation time", f(|d| d.original_created.clone())),
        ("Engine", f(|d| d.engine.clone())),
        ("Engine version", f(|d| d.engine_version.clone())),
        ("License model", f(|d| d.license.clone())),
        (
            "Allocated storage",
            f(|d| number::unit(d.storage_gib, "GiB")),
        ),
        ("Port", f(|d| number::count(d.port))),
        ("VPC", f(|d| d.vpc.clone())),
        ("Availability Zone", f(|d| d.zone.clone())),
        ("Option group", f(|d| d.option_group.clone())),
        ("Encrypted", f(|d| flag::yes_no(d.encrypted))),
        ("KMS key ID", f(|d| key_id(&d.kms_key))),
        ("KMS key ARN", f(|d| key_arn(&d.kms_key))),
        ("IAM DB authentication", f(|d| flag::enabled(d.iam_auth))),
    ]
}

#[cfg(test)]
mod tests;
