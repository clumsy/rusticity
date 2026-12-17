//! EC2 › AMIs: the AMIs the account owns in the Region on the shared spec
//! table, then one AMI with its Details and its Storage, Permissions and
//! Tags tabs. Enter opens an AMI; one read fills the page, the accounts it
//! is shared with failing on their own, see
//! `rusticity_core::ami::ImageDetail`. Nothing is copied, shared,
//! deregistered or deleted. The list and page behavior is shared, see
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
use rusticity_core::ami::{Image, ImageDetail, ImageDevice, Permission};
use rusticity_core::{AmiClient, AwsConfig};

/// The console columns, in its order.
pub(crate) const COLUMNS: Spec<Image> = &[
    ("Name", |i| i.name.clone()),
    ("AMI name", |i| i.image_name.clone()),
    ("AMI ID", |i| i.id.clone()),
    ("Source", |i| i.source.clone()),
    ("Owner", |i| i.owner.clone()),
    ("Visibility", |i| visibility(i.public)),
    ("Status", |i| state(&i.state)),
    ("Creation date", |i| i.created.clone()),
    ("Platform", |i| platform(i)),
    ("Root device type", |i| i.root_device_type.clone()),
    ("Block devices", |i| devices(i)),
    ("Virtualization", |i| i.virtualization.clone()),
    ("Deprecation time", |i| i.deprecation.clone()),
    ("Boot mode", |i| i.boot_mode.clone()),
    ("ARN", |i| i.arn.clone()),
];

/// The columns shown until Preferences changes them. The console lists the
/// block devices and the deprecation time in its column picker only.
const SHOWN: &[&str] = &[
    "Name",
    "AMI name",
    "AMI ID",
    "Source",
    "Owner",
    "Visibility",
    "Status",
    "Creation date",
    "Platform",
    "Root device type",
    "Virtualization",
    "Boot mode",
];

/// The Storage columns: one block device mapping each.
pub(crate) const DEVICE_COLUMNS: Spec<ImageDevice> = &[
    ("Device name", |d| d.device.clone()),
    ("Snapshot", |d| {
        if d.snapshot.is_empty() {
            d.virtual_name.clone()
        } else {
            d.snapshot.clone()
        }
    }),
    ("Size", |d| crate::ui::number::unit(d.size, "GiB")),
    ("Volume type", |d| d.volume_type.clone()),
    ("IOPS", |d| crate::ui::number::count(d.iops)),
    ("Throughput", |d| {
        crate::ui::number::unit(d.throughput, "MiB/s")
    }),
    ("Encrypted", |d| flag::yes_no(d.encrypted)),
    ("Delete on termination", |d| {
        flag::yes_no(d.delete_on_termination)
    }),
];

/// The Permissions columns: who the AMI is shared with.
pub(crate) const PERMISSION_COLUMNS: Spec<Permission> =
    &[("Type", |p| p.kind.clone()), ("Value", |p| p.value.clone())];

/// `Public` or `Private`, empty when not returned.
fn visibility(public: Option<bool>) -> String {
    match public {
        Some(true) => "Public".into(),
        Some(false) => "Private".into(),
        None => String::new(),
    }
}

/// `available` as `Available`, as the console writes the states.
fn state(raw: &str) -> String {
    words::capitalize(raw)
}

/// `Linux/UNIX`; a Windows AMI without details by its platform.
fn platform(image: &Image) -> String {
    if image.platform_details.is_empty() {
        words::capitalize(&image.platform)
    } else {
        image.platform_details.clone()
    }
}

/// `/dev/xvda=snap-0root:8:true:gp3`, for each mapping, as the console
/// writes them; `/dev/sdb=ephemeral0` for an instance store volume.
fn devices(image: &Image) -> String {
    image
        .devices
        .iter()
        .map(|d| {
            if d.snapshot.is_empty() {
                return format!("{}={}", d.device, d.virtual_name);
            }
            let size = d.size.map(|n| n.to_string()).unwrap_or_default();
            let delete = d
                .delete_on_termination
                .map(|b| b.to_string())
                .unwrap_or_default();
            format!(
                "{}={}:{size}:{delete}:{}",
                d.device, d.snapshot, d.volume_type
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Available green; pending yellow; failed red.
pub(crate) const STATES: crate::ui::palette::Palette = crate::ui::palette::Palette {
    good: &["Available"],
    busy: &["Pending", "Transient"],
    bad: &["Failed", "Error", "Invalid"],
};

/// Console tabs, below the fixed Details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Storage,
    Permissions,
    Tags,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Storage, Self::Permissions, Self::Tags];
}

impl Tab {
    const NAMES: &'static [&'static str] = &["Storage", "Permissions", "Tags"];
}

/// The tables of an entered AMI.
pub struct Tables {
    pub tab: Tab,
    pub(crate) storage: Table<ImageDevice>,
    pub(crate) permissions: Table<Permission>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered AMI.
pub type View = page::View<Tables>;
/// Embedded at `app.ami_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = Image;
    type Detail = ImageDetail;

    const SERVICE: Service = Service::Ec2Images;
    const ROOT: &'static str = "EC2";
    const LIST_KEY: &'static str = "inventory:ec2-images";
    const READ_PREFIX: &'static str = "ami";
    const KIND: &'static str = "AMI";
    const TITLE: &'static str = "AMIs";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "AMIs",
        placeholder: "Search AMIs",
        no_items: "No AMIs owned by this account in this Region.",
    };
    const FINDER: Option<rusticity_core::finder::ResourceKind> =
        Some(rusticity_core::finder::ResourceKind::Image);
    const LIST_READ: &'static str = "EC2 AMIs read";
    const PAGE_READ: &'static str = "EC2 AMI read failed";

    /// The EC2 console AMIs list, or the page of `entered`.
    fn console(region: &str, entered: Option<&Image>) -> String {
        let url = ConsoleUrl::regional(region, "/ec2/home").query("region", region);
        match entered {
            Some(i) => url
                .fragment(format!("ImageDetails:imageId={}", component(&i.id)))
                .finish(),
            None => url.fragment("Images:visibility=owned-by-me").finish(),
        }
    }

    fn state(app: &App) -> &State {
        &app.ami_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.ami_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, ami_state, selected)
    }

    fn list_table() -> Table<Image> {
        list::table(COLUMNS, SHOWN, "Name")
    }

    fn identity(row: &Image) -> (&str, String, &str) {
        (&row.id, row.name.clone(), &row.arn)
    }

    fn id(row: &Image) -> &str {
        &row.id
    }

    fn arn(row: &Image) -> &str {
        &row.arn
    }

    /// The AMI by its name tag, else its AMI name, else its ID.
    fn label(row: &Image) -> String {
        [&row.name, &row.image_name, &row.id]
            .into_iter()
            .find(|s| !s.is_empty())
            .cloned()
            .unwrap_or_default()
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<Image>> {
        AmiClient::new(config).list_images().await
    }

    fn read_page(
        config: AwsConfig,
        row: &Image,
    ) -> impl std::future::Future<Output = anyhow::Result<ImageDetail>> + Send + 'static {
        let id = row.id.clone();
        async move { AmiClient::new(config).image_details(&id).await }
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            storage: Table::new(DEVICE_COLUMNS),
            permissions: Table::new(PERMISSION_COLUMNS),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.storage.clear();
        self.permissions.clear();
        self.tags.clear();
    }

    /// A failed permissions read fills no rows: its error shows instead.
    fn fill(&mut self, d: &ImageDetail) {
        self.storage.rows.items = d.image.devices.clone().into();
        self.permissions.rows.items = page::lazy_rows(&d.permissions).into();
        self.tags.rows.items = crate::elb::tag_rows(&d.image.tags).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Storage => storage,
        Tab::Permissions => permissions,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a ImageDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Permissions => page::lazy_error(&d.permissions).map(String::as_str),
            Tab::Storage | Tab::Tags => None,
        }
    }

    /// Permissions read the first time they are shown; Storage and Tags come with the AMI.
    fn read_tab(
        config: &AwsConfig,
        row: &Image,
        d: &ImageDetail,
        tab: usize,
    ) -> Option<page::TabRead<ImageDetail>> {
        let c = AmiClient::new(config.clone());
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
        source: &Image,
        detail: Option<&ImageDetail>,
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
            Tab::Storage => {
                let texts = Texts {
                    title: "Storage",
                    placeholder: "Filter block devices",
                    no_items: "This AMI has no block device mappings.",
                };
                let table = &self.storage;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Permissions => {
                let texts = Texts {
                    title: "Permissions",
                    placeholder: "Filter permissions",
                    no_items: "This AMI is not shared.",
                };
                let table = &self.permissions;
                tab_table(frame, app, table, texts, status, error, section, area)
            }
            Tab::Tags => {
                let texts = Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this AMI.",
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
    source: &Image,
    detail: Option<&ImageDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&ImageDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    vec![
        ("AMI ID", value(&source.id)),
        ("Name", value(&source.name)),
        ("ARN", f(|d| d.image.arn.clone())),
        ("AMI name", f(|d| d.image.image_name.clone())),
        ("Image type", f(|d| words::capitalize(&d.image.image_type))),
        ("Platform details", f(|d| d.image.platform_details.clone())),
        ("Root device type", f(|d| d.image.root_device_type.clone())),
        ("Owner account ID", f(|d| d.image.owner.clone())),
        ("Architecture", f(|d| d.image.architecture.clone())),
        ("Usage operation", f(|d| d.image.usage_operation.clone())),
        ("Root device name", f(|d| d.image.root_device_name.clone())),
        ("Status", f(|d| state(&d.image.state))),
        ("State reason", f(|d| d.image.state_reason.clone())),
        ("Source", f(|d| d.image.source.clone())),
        ("Visibility", f(|d| visibility(d.image.public))),
        ("Virtualization type", f(|d| d.image.virtualization.clone())),
        ("Hypervisor", f(|d| d.image.hypervisor.clone())),
        ("Boot mode", f(|d| d.image.boot_mode.clone())),
        ("Description", f(|d| d.image.description.clone())),
        ("Kernel ID", f(|d| d.image.kernel.clone())),
        ("RAM disk ID", f(|d| d.image.ramdisk.clone())),
        ("Creation date", f(|d| d.image.created.clone())),
        ("Deprecation time", f(|d| d.image.deprecation.clone())),
        ("Last launched time", f(|d| d.image.last_launched.clone())),
        (
            "Enhanced networking",
            f(|d| flag::enabled(d.image.ena_support)),
        ),
        ("SR-IOV net support", f(|d| d.image.sriov.clone())),
        ("TPM support", f(|d| d.image.tpm_support.clone())),
        ("IMDS support", f(|d| d.image.imds_support.clone())),
        ("Product codes", f(|d| d.image.product_codes.join(", "))),
        (
            "Deregistration protection",
            f(|d| words::capitalize(&d.image.deregistration_protection)),
        ),
        ("Source AMI ID", f(|d| d.image.source_image.clone())),
        (
            "Source AMI Region",
            f(|d| d.image.source_image_region.clone()),
        ),
        ("Source instance ID", f(|d| d.image.source_instance.clone())),
        (
            "Free tier eligible",
            f(|d| flag::yes_no(d.image.free_tier_eligible)),
        ),
    ]
}

#[cfg(test)]
mod tests;
