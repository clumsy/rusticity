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
use rusticity_core::ebs::VolumeHealth;
use rusticity_core::{
    ebs::{VolumeAction, VolumeAttachment, VolumeDetail, VolumeEvent},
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
    ("Associated resource", |a| a.associated_resource.clone()),
    ("Instance owning service", |a| a.owning_service.clone()),
    ("EBS card index", |a| {
        crate::ui::number::count(a.ebs_card_index)
    }),
    ("TRIM state", |a| words::sentence(&a.trim_state)),
];

/// The Events columns: the scheduled events of the volume.
pub(crate) const EVENT_COLUMNS: Spec<VolumeEvent> = &[
    ("Event type", |e| words::spaced(&e.kind)),
    ("Event ID", |e| e.id.clone()),
    ("Description", |e| e.description.clone()),
    ("Not before", |e| e.not_before.clone()),
    ("Not after", |e| e.not_after.clone()),
];

/// The Actions columns: what AWS asks of the owner.
pub(crate) const ACTION_COLUMNS: Spec<VolumeAction> = &[
    ("Code", |a| words::spaced(&a.code)),
    ("Description", |a| a.description.clone()),
    ("Event type", |a| words::spaced(&a.event_type)),
    ("Event ID", |a| a.event_id.clone()),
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
    Events,
    Actions,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[
        Self::Attachments,
        Self::Checks,
        Self::Events,
        Self::Actions,
        Self::Tags,
    ];
}

impl Tab {
    const NAMES: &'static [&'static str] =
        &["Attachments", "Status checks", "Events", "Actions", "Tags"];
}

/// The tables of an entered volume.
pub struct Tables {
    pub tab: Tab,
    pub(crate) attachments: Table<VolumeAttachment>,
    pub(crate) checks: Table<(String, String)>,
    pub(crate) events: Table<VolumeEvent>,
    pub(crate) actions: Table<VolumeAction>,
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
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::Volume);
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

    fn identity(row: &Volume) -> (&str, String, &str) {
        (&row.id, row.name.clone(), &row.arn)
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
            events: Table::new(EVENT_COLUMNS),
            actions: Table::new(ACTION_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.attachments.clear();
        self.checks.clear();
        self.events.clear();
        self.actions.clear();
        self.tags.clear();
    }

    /// A failed status read fills no checks: its error shows instead.
    fn fill(&mut self, d: &VolumeDetail) {
        self.attachments.rows.items = d.volume.attachments.clone().into();
        let checks = d.health.as_ref().map(|h| h.checks.clone());
        self.checks.rows.items = checks.unwrap_or_default().into();
        let events = d.health.as_ref().map(|h| h.events.clone());
        self.events.rows.items = events.unwrap_or_default().into();
        let actions = d.health.as_ref().map(|h| h.actions.clone());
        self.actions.rows.items = actions.unwrap_or_default().into();
        self.tags.rows.items = crate::elb::tag_rows(&d.volume.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Attachments => attachments,
        Tab::Checks => checks,
        Tab::Events => events,
        Tab::Actions => actions,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a VolumeDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Checks | Tab::Events | Tab::Actions => d.health.as_ref().err().map(String::as_str),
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
            Tab::Events => {
                let texts = Texts {
                    title: "Events",
                    placeholder: "Filter events",
                    no_items: "No scheduled events for this volume.",
                };
                let table = &self.events;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Actions => {
                let texts = Texts {
                    title: "Actions",
                    placeholder: "Filter actions",
                    no_items: "No actions are needed for this volume.",
                };
                let table = &self.actions;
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
        ("Size", f(|d| gib(d.volume.size))),
        ("Type", f(|d| d.volume.volume_type.clone())),
        (
            "Volume status",
            f(|d| health(d, |h| words::sentence(&h.status))),
        ),
        ("Volume state", f(|d| state(&d.volume.state))),
        ("IOPS", f(|d| crate::ui::number::count(d.volume.iops))),
        (
            "Throughput",
            f(|d| crate::ui::number::unit(d.volume.throughput, "MiB/s")),
        ),
        ("Encryption", f(|d| encryption(d.volume.encrypted))),
        (
            "KMS key ID",
            f(|d| {
                d.volume
                    .kms_key
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_string()
            }),
        ),
        ("KMS key alias", f(|d| d.volume.kms_alias.clone())),
        (
            "KMS key ARN",
            f(|d| {
                let key = &d.volume.kms_key;
                if key.starts_with("arn:") {
                    key.clone()
                } else {
                    String::new()
                }
            }),
        ),
        ("Snapshot ID", f(|d| d.volume.snapshot.clone())),
        ("Source volume ID", f(|d| d.volume.source_volume.clone())),
        ("Availability Zone", f(|d| d.volume.zone.clone())),
        ("Created", f(|d| d.volume.created.clone())),
        (
            "Multi-Attach enabled",
            f(|d| flag::yes_no(d.volume.multi_attach)),
        ),
        (
            "Fast snapshot restored",
            f(|d| flag::yes_no(d.volume.fast_restored)),
        ),
        ("Attached resources", f(|d| attached(&d.volume))),
        ("Outposts ARN", f(|d| d.volume.outpost_arn.clone())),
        ("Owner ID", f(|d| d.volume.owner.clone())),
        (
            "Configuration",
            f(|d| configuration(&d.volume.configuration)),
        ),
        (
            "Standby Availability Zone",
            f(|d| d.volume.standby_zones.join(", ")),
        ),
        (
            "Replication data state",
            f(|d| health(d, |h| words::sentence(&h.replication))),
        ),
        (
            "Failover readiness",
            f(|d| health(d, |h| words::sentence(&h.failover))),
        ),
        (
            "TRIM On Attach",
            f(|d| words::sentence(&d.volume.trim_on_attach)),
        ),
        ("Managed", f(|d| flag::yes_no(d.volume.managed))),
        ("Operator", f(|d| d.volume.operator.clone())),
        (
            "Initialization state",
            f(|d| health(d, |h| initialization(h.initialized))),
        ),
        (
            "Volume initialization rate",
            f(|d| crate::ui::number::unit(d.volume.initialization_rate, "MiB/s")),
        ),
    ]
}

/// A field of the volume's health, empty when its read failed.
fn health(d: &VolumeDetail, read: fn(&VolumeHealth) -> String) -> String {
    d.health.as_ref().map(read).unwrap_or_default()
}

#[cfg(test)]
mod tests;
