//! The certificate list columns, in console order, and how each reads.
use crate::{common::format_iso_timestamp, spec_table::Spec};
use ratatui::prelude::*;
use rusticity_core::Certificate;

pub(crate) const COLUMNS: Spec<Certificate> = &[
    ("Certificate ID", |c| c.id.clone()),
    ("Domain name", |c| c.domain_name.clone()),
    ("Type", |c| label(&c.cert_type)),
    ("Status", |c| label(&c.status)),
    // The console shows No for a certificate that is not in use.
    ("In use", |c| yes_no(c.in_use).into()),
    ("Renewal eligibility", |c| label(&c.renewal_eligibility)),
    ("Key algorithm", |c| c.key_algorithm.replace('_', " ")),
    ("Additional names", additional_names),
    ("Not before", |c| timestamp(&c.not_before)),
    ("Not after", |c| timestamp(&c.not_after)),
    ("Requested at", |c| timestamp(&c.created_at)),
    ("Issued at", |c| timestamp(&c.issued_at)),
    ("Imported at", |c| timestamp(&c.imported_at)),
    ("Revoked at", |c| timestamp(&c.revoked_at)),
    ("Exported", |c| yes_no(c.exported).into()),
    ("Managed by", |c| label(&c.managed_by)),
];

/// The columns a new tab shows; the rest are in preferences.
pub(crate) const VISIBLE: &[&str] = &[
    "Certificate ID",
    "Domain name",
    "Type",
    "Status",
    "In use",
    "Renewal eligibility",
    "Key algorithm",
];

/// The config keys of the column names, under `[columns.acm.certificate]`.
pub(crate) const LABELS: &[(&str, &str)] = &[
    ("Certificate ID", "column.acm.certificate.id"),
    ("Domain name", "column.acm.certificate.domain"),
    ("Type", "column.acm.certificate.type"),
    ("Status", "column.acm.certificate.status"),
    ("In use", "column.acm.certificate.in_use"),
    (
        "Renewal eligibility",
        "column.acm.certificate.renewal_eligibility",
    ),
    ("Key algorithm", "column.acm.certificate.key_algorithm"),
    (
        "Additional names",
        "column.acm.certificate.additional_names",
    ),
    ("Not before", "column.acm.certificate.not_before"),
    ("Not after", "column.acm.certificate.not_after"),
    ("Requested at", "column.acm.certificate.requested_at"),
    ("Issued at", "column.acm.certificate.issued_at"),
    ("Imported at", "column.acm.certificate.imported_at"),
    ("Revoked at", "column.acm.certificate.revoked_at"),
    ("Exported", "column.acm.certificate.exported"),
    ("Managed by", "column.acm.certificate.managed_by"),
];

/// `PENDING_VALIDATION` → `Pending validation`, `AMAZON_ISSUED` → `Amazon issued`.
pub(crate) fn label(wire: &str) -> String {
    let lower = wire.replace('_', " ").to_lowercase();
    let mut chars = lower.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn yes_no(flag: Option<bool>) -> &'static str {
    if flag == Some(true) {
        "Yes"
    } else {
        "No"
    }
}

fn timestamp(value: &str) -> String {
    if value.is_empty() {
        String::new()
    } else {
        format_iso_timestamp(value)
    }
}

/// Names other than the primary domain; `…` when AWS truncated the list.
fn additional_names(cert: &Certificate) -> String {
    let mut names: Vec<&str> = cert
        .additional_names
        .iter()
        .map(String::as_str)
        .filter(|name| *name != cert.domain_name)
        .collect();
    if cert.more_names {
        names.push("…");
    }
    names.join(", ")
}

/// The color of a status label, as `label` writes it; other cells keep
/// the default.
pub(crate) fn style(text: &str) -> Style {
    let color = match text {
        "Issued" => Color::Green,
        "Pending validation" | "Inactive" => Color::Yellow,
        "Expired" | "Revoked" | "Failed" | "Validation timed out" => Color::Red,
        _ => return Style::default(),
    };
    Style::default().fg(color)
}
