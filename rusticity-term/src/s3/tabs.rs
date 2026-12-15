//! The Permissions, Management and Metadata tabs of an entered bucket, from
//! the one read of the bucket (see `rusticity_core::s3::BucketProperties`).
use crate::ui::{labeled_field, s3::section};
use ratatui::prelude::*;
use rusticity_core::s3::BucketProperties;

/// `Enabled` or `Disabled`.
pub(crate) fn enabled(on: bool) -> String {
    crate::ui::flag::enabled(Some(on))
}

/// `Entire bucket`, or the prefix a configuration covers.
pub(crate) fn scope(prefix: &str) -> String {
    if prefix.is_empty() {
        "Entire bucket".into()
    } else {
        format!("Prefix: {prefix}")
    }
}

/// The website endpoint of a bucket. The few older Regions write it with a
/// dash before the Region, the others with a dot.
pub(crate) fn website_endpoint(bucket: &str, region: &str) -> String {
    // shortcut: the amazonaws.com host; China Regions use amazonaws.com.cn.
    const DASH: &[&str] = &[
        "us-east-1",
        "us-west-1",
        "us-west-2",
        "ap-southeast-1",
        "ap-southeast-2",
        "ap-northeast-1",
        "eu-west-1",
        "sa-east-1",
        "us-gov-west-1",
    ];
    let separator = if DASH.contains(&region) { '-' } else { '.' };
    format!("http://{bucket}.s3-website{separator}{region}.amazonaws.com")
}

/// A table as aligned text: bold headers, `-` for an empty cell.
pub(crate) fn grid(headers: &[&str], rows: Vec<Vec<String>>) -> Vec<Line<'static>> {
    let rows: Vec<Vec<String>> = rows
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|cell| {
                    if cell.is_empty() {
                        "-".into()
                    } else {
                        crate::elb::clean(&cell)
                    }
                })
                .collect()
        })
        .collect();
    let widths: Vec<usize> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| {
            rows.iter()
                .map(|r| r[i].chars().count())
                .max()
                .unwrap_or(0)
                .max(h.chars().count())
        })
        .collect();
    let row = |cells: Vec<&str>| {
        cells
            .iter()
            .zip(&widths)
            .map(|(cell, width)| format!("{cell:width$}"))
            .collect::<Vec<_>>()
            .join("  ")
            .trim_end()
            .to_string()
    };
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let mut lines = vec![Line::from(Span::styled(row(headers.to_vec()), bold))];
    lines.extend(
        rows.iter()
            .map(|r| Line::from(row(r.iter().map(String::as_str).collect()))),
    );
    lines
}

fn on_off(on: bool) -> String {
    if on { "On" } else { "Off" }.into()
}

/// `List, Write` of the permissions of an ACL grantee, `-` for none.
fn acl_columns(permissions: &[&str]) -> (String, String) {
    let has = |p: &str| permissions.iter().any(|x| *x == p || *x == "FULL_CONTROL");
    let join = |names: [(&str, &str); 2]| {
        let list: Vec<&str> = names
            .iter()
            .filter(|(p, _)| has(p))
            .map(|(_, n)| *n)
            .collect();
        list.join(", ")
    };
    (
        join([("READ", "List"), ("WRITE", "Write")]),
        join([("READ_ACP", "Read"), ("WRITE_ACP", "Write")]),
    )
}

pub(crate) fn permissions_lines(p: &BucketProperties, width: u16) -> Vec<Line<'static>> {
    let perms = &p.permissions;
    let mut lines = Vec::new();
    section(
        &mut lines,
        "Block public access (bucket settings)",
        width,
        &perms.public_access,
        |access| {
            match access {
            None => vec![labeled_field("Block all public access", "Off")],
            Some(a) => vec![
                labeled_field(
                    "Block all public access",
                    on_off(
                        a.block_public_acls
                            && a.ignore_public_acls
                            && a.block_public_policy
                            && a.restrict_public_buckets,
                    ),
                ),
                labeled_field(
                    "Block public access to buckets and objects granted through new access control lists (ACLs)",
                    on_off(a.block_public_acls),
                ),
                labeled_field(
                    "Block public access to buckets and objects granted through any access control lists (ACLs)",
                    on_off(a.ignore_public_acls),
                ),
                labeled_field(
                    "Block public access to buckets and objects granted through new public bucket or access point policies",
                    on_off(a.block_public_policy),
                ),
                labeled_field(
                    "Block public and cross-account access to buckets and objects through any public bucket or access point policies",
                    on_off(a.restrict_public_buckets),
                ),
            ],
        }
        },
    );
    section(
        &mut lines,
        "Bucket policy",
        width,
        &perms.policy,
        |policy| match policy {
            None => vec![Line::from("No policy to display.")],
            Some(text) => {
                let pretty = serde_json::from_str::<serde_json::Value>(text)
                    .and_then(|json| serde_json::to_string_pretty(&json))
                    .unwrap_or_else(|_| text.clone());
                pretty
                    .lines()
                    .map(|line| Line::from(crate::elb::clean(line)))
                    .collect()
            }
        },
    );
    section(
        &mut lines,
        "Bucket policy status",
        width,
        &perms.policy_status,
        |status| {
            vec![labeled_field(
                "Policy status",
                match status {
                    Some(true) => "Public",
                    Some(false) => "Not public",
                    None => "No bucket policy",
                },
            )]
        },
    );
    section(
        &mut lines,
        "Object Ownership",
        width,
        &perms.ownership,
        |ownership| {
            let text = match ownership.as_deref() {
                Some("BucketOwnerEnforced") => "Bucket owner enforced",
                Some("BucketOwnerPreferred") => "Bucket owner preferred",
                Some("ObjectWriter") => "Object writer",
                Some(other) => other,
                None => "-",
            };
            vec![labeled_field("Object Ownership", text)]
        },
    );
    section(
        &mut lines,
        "Access control list (ACL)",
        width,
        &perms.acl,
        |grants| {
            let mut grantees: Vec<(&str, Vec<&str>)> = Vec::new();
            for g in grants {
                match grantees.iter_mut().find(|(name, _)| *name == g.grantee) {
                    Some((_, list)) => list.push(&g.permission),
                    None => grantees.push((&g.grantee, vec![&g.permission])),
                }
            }
            if grantees.is_empty() {
                return vec![Line::from("No grants.")];
            }
            grid(
                &["Grantee", "Objects", "Bucket ACL"],
                grantees
                    .iter()
                    .map(|(name, list)| {
                        let (objects, acl) = acl_columns(list);
                        vec![name.to_string(), objects, acl]
                    })
                    .collect(),
            )
        },
    );
    section(
        &mut lines,
        "Cross-origin resource sharing (CORS)",
        width,
        &perms.cors,
        |rules| {
            if rules.is_empty() {
                return vec![Line::from("No CORS configuration.")];
            }
            let mut rows = Vec::new();
            for (i, rule) in rules.iter().enumerate() {
                rows.push(labeled_field(&format!("Rule {}", i + 1), String::new()));
                rows.push(labeled_field("Allowed origins", rule.origins.join(", ")));
                rows.push(labeled_field("Allowed methods", rule.methods.join(", ")));
                rows.push(labeled_field("Allowed headers", rule.headers.join(", ")));
                rows.push(labeled_field(
                    "Expose headers",
                    rule.expose_headers.join(", "),
                ));
                rows.push(labeled_field(
                    "Max age (seconds)",
                    crate::ui::number::count(rule.max_age),
                ));
            }
            rows
        },
    );
    lines.pop();
    lines
}

pub(crate) fn metrics_lines(p: &BucketProperties, width: u16) -> Vec<Line<'static>> {
    let m = &p.metrics;
    let mut lines = vec![Line::from(
        "Total bucket size and object counts come from Amazon CloudWatch and are not shown.",
    )];
    lines.push(Line::from(""));
    section(
        &mut lines,
        "Storage Class Analysis",
        width,
        &m.analytics,
        |configs| {
            if configs.is_empty() {
                return vec![Line::from("No Storage Class Analysis configurations.")];
            }
            grid(
                &["Name", "Filters", "Export"],
                configs
                    .iter()
                    .map(|c| vec![c.name.clone(), c.scope.clone(), c.export.clone()])
                    .collect(),
            )
        },
    );
    section(
        &mut lines,
        "Request metrics filters",
        width,
        &m.request_metrics,
        |configs| {
            if configs.is_empty() {
                return vec![Line::from("No request metrics filters.")];
            }
            grid(
                &["Filter name", "Scope"],
                configs
                    .iter()
                    .map(|c| vec![c.name.clone(), c.scope.clone()])
                    .collect(),
            )
        },
    );
    lines.pop();
    lines
}

pub(crate) fn management_lines(p: &BucketProperties, width: u16) -> Vec<Line<'static>> {
    let m = &p.management;
    let mut lines = Vec::new();
    section(
        &mut lines,
        "Lifecycle rules",
        width,
        &m.lifecycle,
        |rules| {
            if rules.is_empty() {
                return vec![Line::from("No lifecycle rules.")];
            }
            grid(
                &[
                    "Lifecycle rule name",
                    "Status",
                    "Scope",
                    "Current version actions",
                    "Noncurrent versions actions",
                    "Expired object delete markers",
                    "Incomplete multipart uploads",
                ],
                rules
                    .iter()
                    .map(|r| {
                        vec![
                            r.name.clone(),
                            enabled(r.enabled),
                            r.scope.clone(),
                            r.current.join("; "),
                            r.noncurrent.join("; "),
                            if r.expired_delete_markers {
                                "Delete".into()
                            } else {
                                String::new()
                            },
                            r.abort_multipart_days
                                .map(|d| format!("Delete after {d} days"))
                                .unwrap_or_default(),
                        ]
                    })
                    .collect(),
            )
        },
    );
    section(
        &mut lines,
        "Replication rules",
        width,
        &m.replication,
        |rules| {
            if rules.is_empty() {
                return vec![Line::from("No replication rules.")];
            }
            grid(
                &[
                    "Replication rule name",
                    "Status",
                    "Destination bucket",
                    "Priority",
                    "Scope",
                    "Storage class",
                    "Replica owner",
                    "Replication Time Control",
                    "KMS-encrypted objects",
                    "Replica modification sync",
                ],
                rules
                    .iter()
                    .map(|r| {
                        vec![
                            r.name.clone(),
                            enabled(r.enabled),
                            r.destination.clone(),
                            crate::ui::number::count(r.priority),
                            r.scope.clone(),
                            crate::ui::words::sentence(&r.storage_class),
                            match r.replica_owner.as_str() {
                                "Destination" => "Destination bucket owner".into(),
                                _ => String::new(),
                            },
                            r.time_control.clone(),
                            r.kms_objects.clone(),
                            r.replica_modification_sync.clone(),
                        ]
                    })
                    .collect(),
            )
        },
    );
    section(
        &mut lines,
        "Inventory configurations",
        width,
        &m.inventory,
        |configs| {
            if configs.is_empty() {
                return vec![Line::from("No inventory configurations.")];
            }
            grid(
                &[
                    "Name",
                    "Status",
                    "Scope",
                    "Destination",
                    "Frequency",
                    "Format",
                ],
                configs
                    .iter()
                    .map(|c| {
                        vec![
                            c.name.clone(),
                            enabled(c.enabled),
                            scope(&c.prefix),
                            c.destination.clone(),
                            c.frequency.clone(),
                            c.format.clone(),
                        ]
                    })
                    .collect(),
            )
        },
    );
    lines.pop();
    lines
}

pub(crate) fn metadata_lines(p: &BucketProperties, width: u16) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    section(
        &mut lines,
        "Metadata configuration",
        width,
        &p.metadata,
        |metadata| match metadata {
            None => vec![Line::from("This bucket has no metadata configuration.")],
            Some(m) => {
                let mut rows = vec![labeled_field(
                    "Destination table bucket",
                    m.table_bucket.clone(),
                )];
                rows.push(Line::from(""));
                rows.extend(grid(
                    &[
                        "Table",
                        "Status",
                        "Table name",
                        "Table ARN",
                        "Records expire",
                    ],
                    m.tables
                        .iter()
                        .map(|t| {
                            vec![
                                t.kind.clone(),
                                crate::ui::words::sentence(&t.status),
                                t.name.clone(),
                                t.arn.clone(),
                                t.expires_after_days
                                    .map(|d| format!("After {d} days"))
                                    .unwrap_or_default(),
                            ]
                        })
                        .collect(),
                ));
                rows
            }
        },
    );
    lines.pop();
    lines
}
