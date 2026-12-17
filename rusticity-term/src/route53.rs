//! Route 53 › Hosted zones: the hosted zones of the account on the shared
//! spec table, then one zone with its Hosted zone details and its console
//! tabs: Records and Hosted zone tags. Enter opens a zone; one read fills the
//! page, each tab table failing on its own, see
//! `rusticity_core::route53::HostedZoneDetail`. Its Details carry the DNSSEC
//! status and query logging of a public zone, each failing on its own;
//! Change History entries need reads of their own, so they are not shown.
//! Route 53 is global: every Region lists the same zones, and the
//! console links and CLI commands name no Region. The list and page
//! behavior is shared, see `crate::vpc::page`.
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
    route53::{HostedZone, HostedZoneDetail, Record, Routing},
    AwsConfig, Route53Client,
};

/// The console columns, in console order.
pub(crate) const COLUMNS: Spec<HostedZone> = &[
    ("Hosted zone name", |z| zone_name(&z.name)),
    ("Type", |z| {
        if z.private { "Private" } else { "Public" }.into()
    }),
    ("Created by", |z| {
        if z.linked_service.is_empty() {
            "Route 53".into()
        } else {
            z.linked_service.clone()
        }
    }),
    ("Record count", |z| crate::ui::number::count(z.record_count)),
    ("Description", |z| z.comment.clone()),
    ("Hosted zone ID", |z| z.id.clone()),
    ("Tier", |z| named(&z.tier)),
];

/// The Records columns, in console order.
pub(crate) const RECORD_COLUMNS: Spec<Record> = &[
    ("Record name", |r| zone_name(&r.name)),
    ("Type", |r| r.kind.clone()),
    ("Routing policy", routing_policy),
    ("Differentiator", differentiator),
    ("Alias", |r| {
        crate::ui::flag::yes_no(Some(r.alias.is_some()))
    }),
    ("Value/Route traffic to", route_traffic_to),
    ("TTL (seconds)", |r| crate::ui::number::count(r.ttl)),
    ("Health check", |r| r.health_check.clone()),
    ("Evaluate target health", |r| {
        crate::ui::flag::yes_no(r.alias.as_ref().map(|a| a.evaluate_target_health))
    }),
    ("Record ID", |r| r.id.clone()),
];

/// The console shows these two only once chosen in its preferences.
const RECORD_HIDDEN: &[&str] = &["Routing policy", "Differentiator"];

/// A name as the console shows it: without its trailing dot, and with the
/// `\ddd` octal escapes the API uses for characters such as `*` decoded.
pub(crate) fn zone_name(raw: &str) -> String {
    let name = raw.strip_suffix('.').unwrap_or(raw);
    let bytes = name.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped = bytes
            .get(i + 1..i + 4)
            .filter(|_| bytes[i] == b'\\')
            .filter(|digits| digits.iter().all(|d| (b'0'..=b'7').contains(d)))
            .and_then(|digits| {
                let code = digits.iter().fold(0u32, |n, d| n * 8 + u32::from(d - b'0'));
                u8::try_from(code).ok()
            });
        match escaped {
            Some(byte) => {
                out.push(byte);
                i += 4;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The order the API lists records in: by name with its labels reversed,
/// label by label, so a zone apex comes before the names under it.
fn dns_order(record: &Record) -> String {
    let name = zone_name(&record.name);
    name.rsplit('.').collect::<Vec<_>>().join("\u{1}")
}

/// A value as the console shows it: without its trailing dot.
fn shown_value(value: &str) -> &str {
    value.strip_suffix('.').unwrap_or(value)
}

fn route_traffic_to(r: &Record) -> String {
    match &r.alias {
        Some(alias) => shown_value(&alias.dns_name).to_string(),
        None => r
            .values
            .iter()
            .map(|v| shown_value(v))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn routing_policy(r: &Record) -> String {
    match r.routing {
        Routing::Simple => "Simple",
        Routing::Weighted(_) => "Weighted",
        Routing::Latency(_) => "Latency",
        Routing::Failover(_) => "Failover",
        Routing::Geolocation { .. } => "Geolocation",
        Routing::Geoproximity(_) => "Geoproximity",
        Routing::MultivalueAnswer => "Multivalue answer",
        Routing::IpBased(_) => "IP-based",
    }
    .into()
}

/// What tells a record apart from the others of its name and type: the
/// weight, the Region, the failover role or the location.
fn differentiator(r: &Record) -> String {
    match &r.routing {
        Routing::Simple | Routing::MultivalueAnswer => String::new(),
        Routing::Weighted(weight) => weight.to_string(),
        Routing::Latency(place) | Routing::Geoproximity(place) | Routing::IpBased(place) => {
            place.clone()
        }
        Routing::Failover(role) => named(role),
        Routing::Geolocation {
            continent,
            country,
            subdivision,
        } => match (country.as_str(), subdivision.as_str()) {
            ("*", _) => "Default".into(),
            ("", _) => continent.clone(),
            (country, "") => country.into(),
            (country, subdivision) => format!("{country}-{subdivision}"),
        },
    }
}

/// `STANDARD` -> `Standard`.
fn named(raw: &str) -> String {
    crate::ui::words::sentence(raw)
}

/// Console tabs, in console order, below the fixed Hosted zone details.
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
    const NAMES: &'static [&'static str] = &["Records", "Hosted zone tags"];
}

/// The tables of an entered zone.
pub struct Tables {
    pub tab: Tab,
    pub(crate) records: Table<Record>,
    pub(crate) tags: Table<TagRow>,
}

/// The entered zone.
pub type View = page::View<Tables>;
/// Embedded at `app.route53_state`.
pub type State = page::State<Tables>;

impl page::Page for Tables {
    type Row = HostedZone;
    type Detail = HostedZoneDetail;

    const SERVICE: Service = Service::Route53HostedZones;
    const ROOT: &'static str = "Route 53";
    const LIST_KEY: &'static str = "inventory:route53-hosted-zones";
    const READ_PREFIX: &'static str = "route53";
    const KIND: &'static str = "hostedzone";
    const TITLE: &'static str = "Hosted zones";
    const SUMMARY: &'static str = "Hosted zone details";
    const LIST_TEXTS: Texts<'static> = Texts {
        title: "Hosted zones",
        placeholder: "Filter hosted zones",
        no_items: "No hosted zones in this account.",
    };
    const LIST_READ: &'static str = "Route 53 hosted zones read";
    const PAGE_READ: &'static str = "Route 53 hosted zone read failed";

    /// The console Hosted zones page, or the records of `entered`. Route 53
    /// is global: no Region in the host or the query.
    fn console(region: &str, entered: Option<&HostedZone>) -> String {
        let url = ConsoleUrl::global(region, "/route53/v2/hostedzones");
        match entered {
            Some(zone) => url
                .fragment(format!("ListRecordSets/{}", component(&zone.id)))
                .finish(),
            None => url.finish(),
        }
    }

    fn state(app: &App) -> &State {
        &app.route53_state
    }

    fn state_mut(app: &mut App) -> &mut State {
        &mut app.route53_state
    }

    fn split(app: &mut App, selected: Option<String>) -> (&mut State, Keys<'_>) {
        keys!(app, route53_state, selected)
    }

    fn list_table() -> Table<HostedZone> {
        let all: Vec<&'static str> = COLUMNS.iter().map(|(id, ..)| *id).collect();
        list::table(COLUMNS, &all, "Hosted zone name")
    }

    fn id(row: &HostedZone) -> &str {
        &row.id
    }

    fn arn(row: &HostedZone) -> &str {
        &row.arn
    }

    /// Zones may share a name: the ID opens one, the name labels it.
    fn label(row: &HostedZone) -> String {
        if row.name.is_empty() {
            row.id.clone()
        } else {
            zone_name(&row.name)
        }
    }

    async fn read_list(config: AwsConfig) -> anyhow::Result<Vec<HostedZone>> {
        Route53Client::new(config).list_hosted_zones().await
    }

    fn read_page(
        config: AwsConfig,
        row: &HostedZone,
    ) -> impl std::future::Future<Output = anyhow::Result<HostedZoneDetail>> + Send + 'static {
        let id = row.id.clone();
        async move { Route53Client::new(config).hosted_zone_details(&id).await }
    }

    fn new() -> Self {
        let visible: Vec<&'static str> = RECORD_COLUMNS
            .iter()
            .map(|(id, ..)| *id)
            .filter(|id| !RECORD_HIDDEN.contains(id))
            .collect();
        Self {
            tab: Tab::default(),
            records: Table::new(RECORD_COLUMNS)
                .showing(&visible)
                .sorting("Record name", dns_order),
            tags: Table::new(TAG_COLUMNS),
        }
    }

    fn clear(&mut self) {
        self.records.clear();
        self.tags.clear();
    }

    /// A failed tab read fills no rows: its error shows instead.
    fn fill(&mut self, d: &HostedZoneDetail) {
        self.records.rows.items = page::lazy_rows(&d.records).into();
        self.tags.rows.items = crate::elb::tag_rows(&page::lazy_rows(&d.tags)).into();
    }

    crate::vpc::page::tab_tables!(Tab::NAMES, tab {
        Tab::Records => records,
        Tab::Tags => tags,
    });

    fn move_tab(&mut self, forward: bool) {
        self.tab = self.tab.step(forward);
    }

    fn section_error<'a>(&self, d: &'a HostedZoneDetail) -> Option<&'a str> {
        match self.tab {
            Tab::Records => page::lazy_error(&d.records),
            Tab::Tags => page::lazy_error(&d.tags),
        }
        .map(String::as_str)
    }

    /// Records and Tags each read the first time they are shown.
    fn read_tab(
        config: &AwsConfig,
        row: &HostedZone,
        d: &HostedZoneDetail,
        tab: usize,
    ) -> Option<page::TabRead<HostedZoneDetail>> {
        let c = Route53Client::new(config.clone());
        let id = row.id.clone();
        Some(match Tab::ALL.get(tab)? {
            Tab::Records if d.records.is_none() => {
                page::tab_read(async move { c.records(&id).await }, |d, rows| {
                    d.records = Some(rows)
                })
            }
            Tab::Tags if d.tags.is_none() => {
                page::tab_read(async move { c.tags(&id).await }, |d, rows| {
                    d.tags = Some(rows)
                })
            }
            _ => return None,
        })
    }

    fn fields(
        source: &HostedZone,
        detail: Option<&HostedZoneDetail>,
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
            Tab::Records => tab_table(
                frame,
                app,
                &self.records,
                Texts {
                    title: "Records",
                    placeholder: "Filter records",
                    no_items: "No records in this hosted zone.",
                },
                status,
                error,
                section,
                area,
            ),
            Tab::Tags => tab_table(
                frame,
                app,
                &self.tags,
                Texts {
                    title: "Tags",
                    placeholder: "Filter tags",
                    no_items: "No tags are associated with this hosted zone.",
                },
                status,
                error,
                section,
                area,
            ),
        }
    }
}

/// The Hosted zone details pane, in console order. The name and ID come
/// from the entered row; every other field only from the fresh read. Name
/// servers are for a public zone, Public DNS fallback for a private one.
pub(crate) fn fields(
    source: &HostedZone,
    detail: Option<&HostedZoneDetail>,
    status: ReadStatus,
) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let f = |read: fn(&HostedZoneDetail) -> String| fresh(status, detail, |d| value(&read(d)));
    let z = |read: fn(&HostedZone) -> String| fresh(status, detail, |d| value(&read(&d.zone)));
    let mut fields = vec![
        ("Hosted zone name", value(&zone_name(&source.name))),
        ("Hosted zone ID", value(&source.id)),
        ("Description", z(|z| z.comment.clone())),
        (
            "Type",
            z(|z| {
                if z.private {
                    "Private hosted zone"
                } else {
                    "Public hosted zone"
                }
                .into()
            }),
        ),
    ];
    if !source.private {
        fields.push(("Name servers", f(|d| d.name_servers.join(", "))));
    }
    fields.push(("Delegation set ID", f(|d| d.delegation_set_id.clone())));
    if source.private {
        fields.push(("Associated VPCs", f(|d| d.vpcs.join(", "))));
    }
    fields.push(("Caller reference", z(|z| z.caller_reference.clone())));
    fields.extend([
        (
            "Record count",
            z(|z| crate::ui::number::count(z.record_count)),
        ),
        ("Tier", z(|z| named(&z.tier))),
        ("Change history", z(|z| named(&z.change_history))),
    ]);
    if source.private {
        fields.push(("Public DNS fallback", z(|z| named(&z.public_dns_fallback))));
    } else {
        fields.push((
            "DNSSEC signing",
            f(|d| match &d.dnssec {
                Ok(status) => named(status),
                Err(_) => "unavailable".into(),
            }),
        ));
        fields.push((
            "Query logging",
            f(|d| match &d.query_logs {
                Ok(groups) => groups.join(", "),
                Err(_) => "unavailable".into(),
            }),
        ));
    }
    fields
}

crate::vpc::page::surface!(Tables, scope, handle_action);

#[cfg(test)]
mod tests;
