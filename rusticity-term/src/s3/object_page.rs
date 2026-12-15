//! The page of one object, as a background read of the object (see
//! `rusticity_core::s3::object_properties::ObjectProperties`): Enter on a
//! file opens it with its Properties, Permissions and Versions tabs, Enter
//! again shows the text preview. The read never fetches the object body.
//! Esc cancels a running read and then closes the page, Ctrl+R reads again,
//! and a result is accepted only for the object and AWS context it was
//! requested for.
use crate::{
    app::App,
    async_read::{ReadScope, ReadStatus},
    common::CyclicEnum,
    elb::DetailRead,
    keymap::Action,
    ui::{self, labeled_field, s3::section},
};
use ratatui::{prelude::*, widgets::*};
use rusticity_core::{s3::object_properties::ObjectProperties, S3Client};

/// The tabs of an object page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Properties,
    Permissions,
    Versions,
}

impl CyclicEnum for Tab {
    const ALL: &'static [Self] = &[Self::Properties, Self::Permissions, Self::Versions];
}

impl Tab {
    fn name(self) -> &'static str {
        match self {
            Tab::Properties => "Properties",
            Tab::Permissions => "Permissions",
            Tab::Versions => "Versions",
        }
    }
}

/// The open object page.
pub struct Page {
    pub key: String,
    pub tab: Tab,
    pub scroll: u16,
    read: DetailRead<ObjectProperties>,
}

fn scope(app: &App, key: &str) -> ReadScope {
    let bucket = app.s3_state.current_bucket.clone().unwrap_or_default();
    ReadScope::from_app(app, format!("s3:object:{bucket}:{key}"))
}

fn region(app: &App, bucket: &str) -> String {
    app.s3_state
        .buckets
        .items
        .iter()
        .find(|b| b.name == bucket)
        .map(|b| b.region.clone())
        .unwrap_or_default()
}

/// Open the page of the selected file.
pub(crate) fn open(app: &mut App, key: String) {
    let read = DetailRead::requested(scope(app, &key));
    app.s3_state.object_page = Some(Page {
        key,
        tab: Tab::default(),
        scroll: 0,
        read,
    });
}

/// The key of the open page.
pub(crate) fn key(app: &App) -> Option<&str> {
    app.s3_state.object_page.as_ref().map(|p| p.key.as_str())
}

/// Status of the read, while a page is open.
pub(crate) fn status(state: &ui::s3::State) -> Option<ReadStatus> {
    Some(state.object_page.as_ref()?.read.status())
}

/// What an open page does with `action`: true when it took it.
pub(crate) fn handle_action(app: &mut App, action: &Action) -> bool {
    let Some(page) = app.s3_state.object_page.as_mut() else {
        return false;
    };
    match action {
        Action::NextItem => page.scroll = page.scroll.saturating_add(1),
        Action::PrevItem => page.scroll = page.scroll.saturating_sub(1),
        Action::PageDown => page.scroll = page.scroll.saturating_add(20),
        Action::PageUp => page.scroll = page.scroll.saturating_sub(20),
        Action::NextDetailTab => {
            page.tab = page.tab.next();
            page.scroll = 0;
        }
        Action::PrevDetailTab => {
            page.tab = page.tab.prev();
            page.scroll = 0;
        }
        Action::GoBack if page.read.is_busy() => page.read.cancel(),
        Action::GoBack => app.s3_state.object_page = None,
        Action::Refresh => {
            let key = page.key.clone();
            let scope = scope(app, &key);
            if let Some(page) = app.s3_state.object_page.as_mut() {
                page.read.request(scope);
                page.scroll = 0;
            }
        }
        Action::Select => {
            let key = page.key.clone();
            crate::s3::object::request_preview(app, key);
        }
        // Keep app-wide close/quit/tab controls available.
        Action::Quit
        | Action::ConfirmQuit
        | Action::CloseService
        | Action::NextTab
        | Action::PrevTab
        | Action::OpenSpaceMenu
        | Action::ShowHelp
        | Action::CopyToClipboard => return false,
        _ => {}
    }
    true
}

/// Drive the read of the page on screen; the page closes when the bucket,
/// tab or AWS context moved under it.
pub(crate) async fn poll(app: &mut App) -> bool {
    let Some(key) = app.s3_state.object_page.as_ref().map(|p| p.key.clone()) else {
        return false;
    };
    if app.s3_state.object_tab != ui::s3::ObjectTab::Objects
        || app.s3_state.current_bucket.is_none()
    {
        app.s3_state.object_page = None;
        return true;
    }
    let bucket = app.s3_state.current_bucket.clone().unwrap_or_default();
    let scope = scope(app, &key);
    if !app
        .s3_state
        .object_page
        .as_ref()
        .is_some_and(|p| p.read.matches_scope(&scope))
    {
        // The AWS context or the bucket moved: the page is of another view.
        app.s3_state.object_page = None;
        return true;
    }
    let region = region(app, &bucket);
    let config = app.aws.config.clone();
    let page = app.s3_state.object_page.as_mut().expect("open page");
    let (moved, _) = page
        .read
        .drive(&scope, "Object read failed", move || async move {
            S3Client::new(config)
                .object_properties(&bucket, &region, &key)
                .await
                .map(Box::new)
                .map_err(|e| format!("{e:#}"))
        })
        .await;
    moved
}

/// `%20` for what a URL path cannot hold, `/` kept.
fn encode_key(key: &str) -> String {
    key.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The ACL permissions of an object grantee in the console columns.
fn acl_columns(permissions: &[&str]) -> (String, String) {
    let has = |p: &str| permissions.iter().any(|x| *x == p || *x == "FULL_CONTROL");
    let object = if has("READ") { "Read" } else { "" };
    let acl: Vec<&str> = [("READ_ACP", "Read"), ("WRITE_ACP", "Write")]
        .into_iter()
        .filter(|(p, _)| has(p))
        .map(|(_, n)| n)
        .collect();
    (object.into(), acl.join(", "))
}

fn lines(
    p: &ObjectProperties,
    tab: Tab,
    bucket: &str,
    key: &str,
    width: u16,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    match tab {
        Tab::Properties => {
            let object = crate::s3::Object {
                key: key.to_string(),
                size: 0,
                last_modified: String::new(),
                is_prefix: false,
                storage_class: String::new(),
            };
            lines.push(section_header("Object overview", width));
            lines.push(labeled_field(
                "Owner",
                p.acl.as_ref().map(|a| a.owner.clone()).unwrap_or_default(),
            ));
            lines.push(labeled_field("AWS Region", p.region.clone()));
            lines.push(labeled_field("Last modified", p.last_modified.clone()));
            lines.push(labeled_field(
                "Size",
                p.size.map(crate::common::format_bytes).unwrap_or_default(),
            ));
            lines.push(labeled_field("Type", object.kind()));
            lines.push(labeled_field("Key", crate::elb::clean(key)));
            lines.push(labeled_field("S3 URI", format!("s3://{bucket}/{key}")));
            lines.push(labeled_field(
                "Amazon Resource Name (ARN)",
                format!(
                    "arn:{}:s3:::{bucket}/{key}",
                    rusticity_core::arn::partition_for_region(&p.region)
                ),
            ));
            lines.push(labeled_field("Entity tag (Etag)", p.etag.clone()));
            lines.push(labeled_field(
                "Object URL",
                format!(
                    "https://{bucket}.s3.{}.amazonaws.com/{}",
                    p.region,
                    encode_key(key)
                ),
            ));
            if !p.version_id.is_empty() {
                lines.push(labeled_field("Version ID", p.version_id.clone()));
            }
            lines.push(Line::from(""));
            lines.push(section_header("Storage class", width));
            lines.push(labeled_field(
                "Storage class",
                ui::words::sentence(&p.storage_class),
            ));
            lines.push(Line::from(""));
            lines.push(section_header("Server-side encryption settings", width));
            lines.push(labeled_field(
                "Encryption type",
                match p.encryption.as_str() {
                    "" => "Disabled".to_string(),
                    "AES256" => "Server-side encryption with Amazon S3 managed keys (SSE-S3)".into(),
                    "aws:kms" => {
                        "Server-side encryption with AWS Key Management Service keys (SSE-KMS)".into()
                    }
                    "aws:kms:dsse" => "Dual-layer server-side encryption with AWS Key Management Service keys (DSSE-KMS)".into(),
                    other => other.to_string(),
                },
            ));
            if !p.kms_key.is_empty() {
                lines.push(labeled_field("Encryption key ARN", p.kms_key.clone()));
            }
            if let Some(on) = p.bucket_key {
                lines.push(labeled_field("Bucket Key", ui::flag::enabled(Some(on))));
            }
            lines.push(Line::from(""));
            lines.push(section_header("Additional checksums", width));
            if p.checksums.is_empty() {
                lines.push(Line::from("No additional checksums."));
            }
            for (algorithm, value) in &p.checksums {
                lines.push(labeled_field(algorithm, value.clone()));
            }
            lines.push(Line::from(""));
            section(&mut lines, "Tags", width, &p.tags, |tags| {
                if tags.is_empty() {
                    return vec![Line::from("No tags associated with this resource.")];
                }
                crate::s3::tabs::grid(
                    &["Key", "Value"],
                    tags.iter()
                        .map(|(k, v)| vec![k.clone(), v.clone()])
                        .collect(),
                )
            });
            lines.push(section_header("Metadata", width));
            if p.metadata.is_empty() {
                lines.push(Line::from("No metadata."));
            } else {
                lines.extend(crate::s3::tabs::grid(
                    &["Type", "Key", "Value"],
                    p.metadata
                        .iter()
                        .map(|m| vec![m.kind.clone(), m.key.clone(), m.value.clone()])
                        .collect(),
                ));
            }
            lines.push(Line::from(""));
            lines.push(section_header("Object Lock", width));
            lines.push(labeled_field(
                "Retention mode",
                ui::words::sentence(&p.lock_mode),
            ));
            lines.push(labeled_field("Retain until date", p.lock_until.clone()));
            lines.push(labeled_field(
                "Legal hold",
                match p.legal_hold.as_str() {
                    "ON" => "On",
                    "OFF" => "Off",
                    _ => "",
                },
            ));
            lines.push(Line::from(""));
            lines.push(section_header("Replication and lifecycle", width));
            lines.push(labeled_field(
                "Replication status",
                ui::words::sentence(&p.replication_status),
            ));
            lines.push(labeled_field("Expiration rule", p.expiration.clone()));
        }
        Tab::Permissions => {
            section(
                &mut lines,
                "Access control list (ACL)",
                width,
                &p.acl,
                |acl| {
                    let mut grantees: Vec<(&str, Vec<&str>)> = Vec::new();
                    for g in &acl.grants {
                        match grantees.iter_mut().find(|(name, _)| *name == g.grantee) {
                            Some((_, list)) => list.push(&g.permission),
                            None => grantees.push((&g.grantee, vec![&g.permission])),
                        }
                    }
                    if grantees.is_empty() {
                        return vec![Line::from("No grants.")];
                    }
                    crate::s3::tabs::grid(
                        &["Grantee", "Objects", "Object ACL"],
                        grantees
                            .iter()
                            .map(|(name, list)| {
                                let (object, acl) = acl_columns(list);
                                vec![name.to_string(), object, acl]
                            })
                            .collect(),
                    )
                },
            );
            lines.pop();
        }
        Tab::Versions => {
            section(&mut lines, "Versions", width, &p.versions, |versions| {
                if versions.is_empty() {
                    return vec![Line::from("No versions.")];
                }
                crate::s3::tabs::grid(
                    &[
                        "Version ID",
                        "Type",
                        "Last modified",
                        "Size",
                        "Storage class",
                    ],
                    versions
                        .iter()
                        .map(|v| {
                            vec![
                                if v.latest {
                                    format!("{} (Current version)", v.version_id)
                                } else {
                                    v.version_id.clone()
                                },
                                if v.delete_marker {
                                    "Delete marker".into()
                                } else {
                                    "Version".into()
                                },
                                v.last_modified.clone(),
                                v.size.map(crate::common::format_bytes).unwrap_or_default(),
                                ui::words::sentence(&v.storage_class),
                            ]
                        })
                        .collect(),
                )
            });
            lines.pop();
        }
    }
    lines
}

fn section_header(title: &str, width: u16) -> Line<'static> {
    ui::section_header(title, width)
}

/// Draw the page over the objects table; false when none is open.
pub(crate) fn render(frame: &mut Frame, app: &App, area: Rect) -> bool {
    let Some(page) = &app.s3_state.object_page else {
        return false;
    };
    let chunks = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).split(area);
    frame.render_widget(Clear, chunks[0]);
    let tabs: Vec<(&str, Tab)> = Tab::ALL.iter().map(|t| (t.name(), *t)).collect();
    ui::render_tabs(frame, chunks[0], &tabs, &page.tab);
    let title: String = page.key.chars().filter(|c| !c.is_control()).collect();
    let block = ui::rounded_block()
        .title(ui::format_title(&title))
        .border_style(ui::active_border());
    let inner = block.inner(chunks[1]);
    let bucket = app.s3_state.current_bucket.as_deref().unwrap_or_default();
    let Some(detail) = page.read.detail() else {
        frame.render_widget(block, chunks[1]);
        ui::loading::render(
            frame,
            inner,
            page.read.status(),
            "object",
            page.read.error(),
        );
        return true;
    };
    let lines = lines(detail, page.tab, bucket, &page.key, inner.width);
    let wrap = inner.width.max(1) as usize;
    let rows: usize = lines.iter().map(|l| l.width().max(1).div_ceil(wrap)).sum();
    let scroll = (page.scroll as usize).min(rows.saturating_sub(inner.height as usize));
    let paragraph = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false })
        .scroll((scroll as u16, 0));
    frame.render_widget(paragraph, chunks[1]);
    if rows > inner.height as usize {
        crate::common::render_scrollbar(
            frame,
            chunks[1].inner(Margin {
                vertical: 1,
                horizontal: 0,
            }),
            rows,
            scroll,
        );
    }
    true
}

#[cfg(test)]
mod tests;
