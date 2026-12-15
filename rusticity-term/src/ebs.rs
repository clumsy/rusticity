//! EC2 › Volumes: the EBS volumes of the Region on the shared spec table,
//! then one volume with its Details and its Attachments, Status checks and
//! Tags tabs. Enter opens a volume; one read fills the page, its status
//! failing on its own, see `rusticity_core::ebs::VolumeDetail`. No snapshot
//! is taken and no data is read. The list and page behavior is shared, see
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
    ui::{flag, words},
    vpc::{list, page},
};
use ratatui::prelude::*;
use rusticity_core::{
    ebs::{VolumeAttachment, VolumeDetail},
    AwsConfig, EbsClient, Volume,
};

/// The console columns: those it shows first, then more from the volume.
pub(crate) const COLUMNS: Spec<Volume> = &[
    ("Name", |v| v.name.clone()),
    ("Volume ID", |v| v.id.clone()),
    ("Outposts ARN", |v| v.outpost_arn.clone()),
    ("Type", |v| v.volume_type.clone()),
    ("Size", |v| gib(v.size)),
    ("IOPS", |v| crate::ui::number::count(v.iops)),
    ("Throughput", |v| {
        v.throughput
            .map(|n| format!("{n} MiB/s"))
            .unwrap_or_default()
    }),
    ("Owner ID", |v| v.owner.clone()),
    ("Snapshot ID", |v| v.snapshot.clone()),
    ("Source volume ID", |v| v.source_volume.clone()),
    ("Created", |v| v.created.clone()),
    ("Availability Zone", |v| v.zone.clone()),
    ("Configuration", |v| configuration(&v.configuration)),
    ("Standby Availability Zone", |v| v.standby_zones.join(", ")),
    ("Replication data state", |v| {
        words::sentence(&v.replication)
    }),
    ("Failover readiness", |v| words::sentence(&v.failover)),
    ("TRIM On Attach", |v| words::sentence(&v.trim_on_attach)),
    ("Volume state", |v| state(&v.state)),
    ("Attached resources", |v| attached(v)),
    ("Status check", |v| words::sentence(&v.status)),
    ("Initialization state", |v| initialization(v.initialized)),
    ("Encryption", |v| encryption(v.encrypted)),
    ("KMS key ID", |v| v.kms_key.clone()),
    ("KMS key alias", |v| v.kms_alias.clone()),
    ("Fast snapshot restored", |v| flag::yes_no(v.fast_restored)),
    ("Multi-Attach enabled", |v| flag::yes_no(v.multi_attach)),
    ("Managed", |v| flag::yes_no(v.managed)),
    ("Operator", |v| v.operator.clone()),
    ("ARN", |v| v.arn.clone()),
];

/// The columns shown until Preferences changes them, as the console shows.
const SHOWN: &[&str] = &[
    "Name",
    "Volume ID",
    "Type",
    "Size",
    "IOPS",
    "Throughput",
    "Snapshot ID",
    "Created",
    "Availability Zone",
    "Volume state",
    "Attached resources",
];

/// The Attachments columns.
pub(crate) const ATTACHMENT_COLUMNS: Spec<VolumeAttachment> = &[
    ("Instance ID", |a| a.instance.clone()),
    ("Device name", |a| a.device.clone()),
    ("Attachment state", |a| words::capitalize(&a.state)),
    ("Attach time", |a| a.attached.clone()),
    ("Delete on termination", |a| {
        flag::yes_no(a.delete_on_termination)
    }),
];

/// The Status checks columns: each check by name.
pub(crate) const CHECK_COLUMNS: Spec<(String, String)> = &[
    ("Check", |c| check(&c.0)),
    ("Status", |c| words::spaced(&c.1)),
];

fn gib(n: Option<i32>) -> String {
    crate::ui::number::unit(n, "GiB")
}

/// `in-use` as `In-use`, as the console writes the states.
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

/// `multi-az-1` as `Multi-AZ`; empty for a volume in one zone.
fn configuration(raw: &str) -> String {
    match raw {
        "multi-az-1" => "Multi-AZ".into(),
        other => other.into(),
    }
}

/// How far a volume is initialized: `Completed`, `Initializing (45%)`, or
/// empty when the status read did not say.
fn initialization(progress: Option<i64>) -> String {
    match progress {
        Some(100..) => "Completed".into(),
        Some(n) => format!("Initializing ({n}%)"),
        None => String::new(),
    }
}

/// `i-0web (/dev/xvdf): attached`, for each attachment.
fn attached(volume: &Volume) -> String {
    volume
        .attachments
        .iter()
        .map(|a| format!("{} ({}): {}", a.instance, a.device, a.state))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `io-enabled` as `I/O enabled`, as the console names its checks.
fn check(raw: &str) -> String {
    match raw {
        "io-enabled" => "I/O enabled".into(),
        "io-performance" => "I/O performance".into(),
        other => words::spaced(other),
    }
}

/// Available and passed green; changing yellow; failed red.
pub(crate) const STATES: crate::ui::palette::Palette = crate::ui::palette::Palette {
    good: &[
        "Available",
        "In-use",
        "Passed",
        "Ok",
        "In sync",
        "Ready",
        "Completed",
    ],
    busy: &[
        "Creating",
        "Deleting",
        "Insufficient data",
        "Warning",
        "Catching up",
    ],
    bad: &["Error", "Failed", "Impaired", "Out of sync", "Not ready"],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Attachments,
    Checks,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Attachments, Self::Checks, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Attachments", "Status checks", "Tags"];
}

/// The tables of an entered volume.
pub struct Tables {
    pub tab: Tab,
    pub(crate) attachments: Table<VolumeAttachment>,
    pub(crate) checks: Table<(String, String)>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered volume.
pub type View = page::View<Tables>;
/// Embedded at `app.ebs_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Volume;
    type Detail = VolumeDetail;

    const SERVICE: Service = Service::Ec2Volumes;
    const ROOT: &'static str = "EC2";
    const LIST_KEY: &'static str = "inventory:ebs-volumes";
    const READ_PREFIX: &'static str = "ebs";
    const KIND: &'static str = "volume";
    const TITLE: &'static str = "Volumes";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Volumes",
        placeholder: "Search volumes",
        no_items: "No volumes in this Region.",
    };
    const LIST_READ: &'static str = "EBS volumes read";
    const PAGE_READ: &'static str = "EBS volume read failed";

    /// The EC2 console Volumes list, or the page of `entered`.
    fn console(region: &str, entered: Option<&Volume>) -> String {
        let url = ConsoleUrl::regional(region, "/ec2/home").query("region", region);
        match entered {
            Some(v) => url
                .fragment(format!("VolumeDetails:volumeId={}", component(&v.id)))
                .finish(),
            None => url.fragment("Volumes:").finish(),
        }
    }

    fn state(app: &App) -> &State {
        &app.ebs_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.ebs_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, ebs_state, selected)
    }

    fn list_table() -> Table<Volume> {
        list::table(COLUMNS, SHOWN, "Name")
            // 100 GiB comes after 8 GiB, 16000 IOPS after 3000.
            .sorting("Size", |v| crate::ui::number::sort_key(v.size))
            .sorting("IOPS", |v| crate::ui::number::sort_key(v.iops))
            .sorting("Throughput", |v| crate::ui::number::sort_key(v.throughput))
    }

    fn id(row: &Volume) -> &str {
        &row.id
    }

    fn arn(row: &Volume) -> &str {
        &row.arn
    }

    /// The volume by its name, else its ID.
    fn label(row: &Volume) -> String {
        if row.name.is_empty() {
            row.id.clone()
        } else {
            row.name.clone()
        }
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Volume>> {
        EbsClient::new(config).list_volumes().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Volume,
    ) -> impl std::future::Future<Output = anyhow::Result<VolumeDetail>> + Send + 'static {
        let id = row.id.clone();
        async move { EbsClient::new(config).volume_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            attachments: Table::new(ATTACHMENT_COLUMNS),
            checks: Table::new(CHECK_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.attachments.clear();
        self.checks.clear();
        self.tags.clear();
    }

    /// A failed status read fills no checks: its error shows instead.
    fn fill(&mut self, d: &VolumeDetail) {
        self.attachments.rows.items = d.volume.attachments.clone().into();
        let checks = d.health.as_ref().map(|h| h.checks.clone());
        self.checks.rows.items = checks.unwrap_or_default().into();
        self.tags.rows.items = crate::elb::tag_rows(&d.volume.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Attachments => attachments,
        Tab::Checks => checks,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a VolumeDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Checks => d.health.as_ref().err().map(String::as_str),
            Tab::Attachments | Tab::Tags => None,
        }
    }

    fn list_style(text: &str) -> Style {
        STATES.style(text)
    }

    fn fields(
        source: &Volume,
        detail: Option<&VolumeDetail>,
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
            Tab::Attachments => {
                let texts = Texts {
                    title: "Attachments",
                    placeholder: "Filter attachments",
                    no_items: "This volume is not attached.",
                };
                let table = &self.attachments;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Checks => {
                let texts = Texts {
                    title: "Status checks",
                    placeholder: "Filter checks",
                    no_items: "No status checks for this volume yet.",
                };
                let table = &self.checks;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this volume.",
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
    source: &Volume,
    detail: Option<&VolumeDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&VolumeDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("Volume ID", value(&source.id)),
        ("Name", value(&source.name)),
        ("ARN", f(|d| d.volume.arn.clone())),
        ("Type", f(|d| d.volume.volume_type.clone())),
        ("Size", f(|d| gib(d.volume.size))),
        ("IOPS", f(|d| crate::ui::number::count(d.volume.iops))),
        (
            "Throughput",
            f(|d| crate::ui::number::unit(d.volume.throughput, "MiB/s")),
        ),
        ("Volume state", f(|d| state(&d.volume.state))),
        (
            "Volume status",
            f(|d| {
                d.health
                    .as_ref()
                    .map(|h| words::sentence(&h.status))
                    .unwrap_or_default()
            }),
        ),
        ("Availability Zone", f(|d| d.volume.zone.clone())),
        ("Created", f(|d| d.volume.created.clone())),
        ("Encryption", f(|d| encryption(d.volume.encrypted))),
        ("KMS key ID", f(|d| d.volume.kms_key.clone())),
        ("Snapshot ID", f(|d| d.volume.snapshot.clone())),
        (
            "Multi-Attach enabled",
            f(|d| flag::yes_no(d.volume.multi_attach)),
        ),
    ]
}

#[cfg(test)]
mod tests;
