//! EC2 › Snapshots: the EBS snapshots the account owns in the Region on
//! the shared spec table, then one snapshot with its Details and its
//! Permissions and Tags tabs. Enter opens a snapshot; one read fills the
//! page, who may create a volume from it failing on its own, see
//! `rusticity_core::snapshots::SnapshotDetail`. Nothing is copied, shared
//! or deleted. The list and page behavior is shared, see `crate::vpc::page`.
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
use rusticity_core::ami::Permission;
use rusticity_core::snapshots::{Snapshot, SnapshotDetail};
use rusticity_core::{AwsConfig, SnapshotClient};

/// The console columns, in its order.
pub(crate) const COLUMNS: Spec<Snapshot> = &[
    ("Name", |s| s.name.clone()),
    ("Snapshot ID", |s| s.id.clone()),
    ("Full snapshot size", |s| size(s.full_size)),
    ("Volume size", |s| {
        crate::ui::number::unit(s.volume_size, "GiB")
    }),
    ("Description", |s| s.description.clone()),
    ("Storage tier", |s| words::capitalize(&s.tier)),
    ("Snapshot status", |s| state(&s.state)),
    ("Started", |s| s.started.clone()),
    ("Progress", |s| s.progress.clone()),
    ("Encryption", |s| encryption(s.encrypted)),
    ("KMS key ID", |s| s.kms_key.clone()),
    ("Owner", |s| s.owner.clone()),
    ("Volume ID", |s| s.volume.clone()),
    ("Outposts ARN", |s| s.outpost_arn.clone()),
    ("Restore expiry time", |s| s.restore_expiry.clone()),
    ("ARN", |s| s.arn.clone()),
];

/// The columns shown until Preferences changes them. The Outposts ARN and
/// the restore expiry time are in the console's column picker only.
const SHOWN: &[&str] = &[
    "Name",
    "Snapshot ID",
    "Full snapshot size",
    "Volume size",
    "Description",
    "Storage tier",
    "Snapshot status",
    "Started",
    "Progress",
    "Encryption",
    "KMS key ID",
    "Owner",
    "Volume ID",
];

/// The Permissions columns: who may create a volume from the snapshot.
pub(crate) const PERMISSION_COLUMNS: Spec<Permission> =
    &[("Type", |p| p.kind.clone()), ("Value", |p| p.value.clone())];

/// `5.00 GiB` from bytes, as the console writes the full size; empty when
/// not returned.
fn size(bytes: Option<i64>) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    match bytes {
        Some(b) if b as f64 >= GIB => format!("{:.2} GiB", b as f64 / GIB),
        Some(b) => format!("{:.2} MiB", b as f64 / MIB),
        None => String::new(),
    }
}

/// `completed` as `Completed`, as the console writes the states.
fn state(raw: &str) -> String {
    words::capitalize(raw)
}

fn encryption(encrypted: Option<bool>) -> String {
    match encrypted {
        Some(true) => "Encrypted".into(),
        Some(false) => "Not encrypted".into(),
        None => String::new(),
    }
}

/// Completed green; pending and recovering yellow; error red.
pub(crate) const STATES: crate::ui::palette::Palette = crate::ui::palette::Palette {
    good: &["Completed", "Recoverable"],
    busy: &["Pending", "Recovering"],
    bad: &["Error"],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Permissions,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Permissions, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Permissions", "Tags"];
}

/// The tables of an entered snapshot.
pub struct Tables {
    pub tab: Tab,
    pub(crate) permissions: Table<Permission>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered snapshot.
pub type View = page::View<Tables>;
/// Embedded at `app.snapshots_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Snapshot;
    type Detail = SnapshotDetail;

    const SERVICE: Service = Service::Ec2Snapshots;
    const ROOT: &'static str = "EC2";
    const LIST_KEY: &'static str = "inventory:ec2-snapshots";
    const READ_PREFIX: &'static str = "snapshot";
    const KIND: &'static str = "snapshot";
    const TITLE: &'static str = "Snapshots";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Snapshots",
        placeholder: "Search snapshots",
        no_items: "No snapshots owned by this account in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::Snapshot);
    const LIST_READ: &'static str = "EC2 snapshots read";
    const PAGE_READ: &'static str = "EC2 snapshot read failed";

    /// The EC2 console Snapshots list, or the page of `entered`.
    fn console(region: &str, entered: Option<&Snapshot>) -> String {
        let url = ConsoleUrl::regional(region, "/ec2/home").query("region", region);
        match entered {
            Some(s) => url
                .fragment(format!("SnapshotDetails:snapshotId={}", component(&s.id)))
                .finish(),
            None => url.fragment("Snapshots:visibility=owned-by-me").finish(),
        }
    }

    fn state(app: &App) -> &State {
        &app.snapshots_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.snapshots_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, snapshots_state, selected)
    }

    fn list_table() -> Table<Snapshot> {
        list::table(COLUMNS, SHOWN, "Name")
            // 100 GiB comes after 8 GiB.
            .sorting("Full snapshot size", |s| {
                crate::ui::number::sort_key(s.full_size)
            })
            .sorting("Volume size", |s| {
                crate::ui::number::sort_key(s.volume_size)
            })
    }

    fn identity(row: &Snapshot) -> (&str, String, &str) {
        (&row.id, row.name.clone(), &row.arn)
    }

    fn id(row: &Snapshot) -> &str {
        &row.id
    }

    fn arn(row: &Snapshot) -> &str {
        &row.arn
    }

    /// The snapshot by its name tag, else its ID.
    fn label(row: &Snapshot) -> String {
        if row.name.is_empty() {
            row.id.clone()
        } else {
            row.name.clone()
        }
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Snapshot>> {
        SnapshotClient::new(config).list_snapshots().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Snapshot,
    ) -> impl std::future::Future<Output = anyhow::Result<SnapshotDetail>> + Send + 'static {
        let id = row.id.clone();
        async move { SnapshotClient::new(config).snapshot_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            permissions: Table::new(PERMISSION_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.permissions.clear();
        self.tags.clear();
    }

    /// A failed permissions read fills no rows: its error shows instead.
    fn fill(&mut self, d: &SnapshotDetail) {
        self.permissions.rows.items = page::lazy_rows(&d.permissions).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.snapshot.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Permissions => permissions,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a SnapshotDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Permissions => page::lazy_error(&d.permissions).map(String::as_str),
            Tab::Tags => None,
        }
    }

    /// Permissions read the first time they are shown; Tags come with the snapshot.
    fn read_tab(
        config: &AwsConfig,
        row: &Snapshot,
        d: &SnapshotDetail,
        tab: usize,
    ) -> Option<page::TabRead<SnapshotDetail>> {
        let c = SnapshotClient::new(config.clone());
        let id = row.id.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Permissions if d.permissions.is_none() => {
                page::tab_read(async move { c.permissions(&id).await }, |d, rows| {
                    d.permissions = Some(rows)
                })
            }
            _ => return None,
        })
    }

    fn list_style(text: &str) -> Style {
        STATES.style(text)
    }

    fn fields(
        source: &Snapshot,
        detail: Option<&SnapshotDetail>,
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
                    title: "Permissions",
                    placeholder: "Filter permissions",
                    no_items: "This snapshot is not shared.",
                };
                let table = &self.permissions;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this snapshot.",
                };
                let table = &self.tags;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
        }
    }
}

crate::vpc::page::surface!(Tables, scope, handle_action);

/// The Details pane. The ID and name come from the entered row; every
/// other field only from the fresh read.
pub(crate) fn fields(
    source: &Snapshot,
    detail: Option<&SnapshotDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&SnapshotDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Snapshot ID", value(&source.id)),
        ("Name", value(&source.name)),
        ("ARN", f(|d| d.snapshot.arn.clone())),
        ("Owner", f(|d| d.snapshot.owner.clone())),
        ("Owner alias", f(|d| d.snapshot.owner_alias.clone())),
        ("Snapshot status", f(|d| state(&d.snapshot.state))),
        ("Status message", f(|d| d.snapshot.state_message.clone())),
        ("Progress", f(|d| d.snapshot.progress.clone())),
        ("Started", f(|d| d.snapshot.started.clone())),
        ("Completion time", f(|d| d.snapshot.completed.clone())),
        (
            "Volume size",
            f(|d| crate::ui::number::unit(d.snapshot.volume_size, "GiB")),
        ),
        ("Full snapshot size", f(|d| size(d.snapshot.full_size))),
        ("Description", f(|d| d.snapshot.description.clone())),
        ("Volume ID", f(|d| d.snapshot.volume.clone())),
        ("Encryption", f(|d| encryption(d.snapshot.encrypted))),
        (
            "KMS key ID",
            f(|d| {
                d.snapshot
                    .kms_key
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_string()
            }),
        ),
        (
            "KMS key ARN",
            f(|d| {
                let key = &d.snapshot.kms_key;
                if key.starts_with("arn:") {
                    key.clone()
                } else {
                    String::new()
                }
            }),
        ),
        (
            "Data encryption key ID",
            f(|d| d.snapshot.data_encryption_key.clone()),
        ),
        (
            "Encryption type",
            f(|d| words::sentence(&d.snapshot.sse_type)),
        ),
        ("Storage tier", f(|d| words::capitalize(&d.snapshot.tier))),
        (
            "Restore expiry time",
            f(|d| d.snapshot.restore_expiry.clone()),
        ),
        (
            "Transfer type",
            f(|d| words::sentence(&d.snapshot.transfer_type)),
        ),
        ("Availability Zone", f(|d| d.snapshot.zone.clone())),
        ("Outposts ARN", f(|d| d.snapshot.outpost_arn.clone())),
    ]
}

#[cfg(test)]
mod tests;
