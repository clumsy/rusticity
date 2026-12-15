//! The certificate list columns, in console order, and how each reads.
use crate::{common::format_iso_timestamp, spec_table::Spec};
use rusticity_core::Certificate;

pub(crate) const COLUMNS: Spec<Certificate> = &[
    ("Certificate ID", |c| c.id.clone()),
    ("Domain name", |c| c.domain_name.clone()),
    ("Type", |c| crate::ui::words::sentence(&c.cert_type)),
    ("Status", |c| crate::ui::words::sentence(&c.status)),
    // The console shows No for a certificate that is not in use.
    ("In use", |c| {
        crate::ui::flag::yes_no(Some(c.in_use == Some(true)))
    }),
    ("Renewal eligibility", |c| {
        crate::ui::words::sentence(&c.renewal_eligibility)
    }),
    ("Key algorithm", |c| c.key_algorithm.replace('_', " ")),
    ("Additional names", additional_names),
    ("Not before", |c| timestamp(&c.not_before)),
    ("Not after", |c| timestamp(&c.not_after)),
    ("Requested at", |c| timestamp(&c.created_at)),
    ("Issued at", |c| timestamp(&c.issued_at)),
    ("Imported at", |c| timestamp(&c.imported_at)),
    ("Revoked at", |c| timestamp(&c.revoked_at)),
    ("Exported", |c| {
        crate::ui::flag::yes_no(Some(c.exported == Some(true)))
    }),
    ("Managed by", |c| crate::ui::words::sentence(&c.managed_by)),
    ("Export option", |c| {
        crate::ui::words::sentence(&c.export_option)
    }),
    ("Key usages", |c| names(&c.key_usages)),
    ("Extended key usages", |c| names(&c.extended_key_usages)),
    ("Certificate usage", |c| {
        crate::ui::words::sentence(&c.certificate_usage)
    }),
    ("Key pair origin", |c| {
        crate::ui::words::sentence(&c.key_pair_origin)
    }),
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
    ("Export option", "column.acm.certificate.export_option"),
    ("Key usages", "column.acm.certificate.key_usages"),
    (
        "Extended key usages",
        "column.acm.certificate.extended_key_usages",
    ),
    (
        "Certificate usage",
        "column.acm.certificate.certificate_usage",
    ),
    ("Key pair origin", "column.acm.certificate.key_pair_origin"),
];

/// Usage names as words, comma separated: `DIGITAL_SIGNATURE` as `Digital signature`.
pub(crate) fn names(values: &[String]) -> String {
    let words: Vec<String> = values
        .iter()
        .map(|v| crate::ui::words::sentence(v))
        .collect();
    words.join(", ")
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

/// The colors of the status labels, as `sentence` writes them.
pub(crate) const STATES: crate::ui::palette::Palette = crate::ui::palette::Palette {
    good: &["Issued"],
    busy: &["Pending validation", "Inactive"],
    bad: &["Expired", "Revoked", "Failed", "Validation timed out"],
};
