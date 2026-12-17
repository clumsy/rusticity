//! App-level tests for the ACM list on the shared spec table: registration,
//! tab-owned loading, fresh-only refresh and failure, cancellation, columns,
//! custom column names, filter, console, CLI, preferences and background
//! tabs; then the certificate page: Details from the fresh read only, the
//! Domains, Associated resources and Tags tabs, a failed tags or page read,
//! Esc, console, CLI, bookmarks, Event history, Config and an ARN open. No
//! test makes an AWS request.
use super::*;
use crate::{
    app::{App, Service, Tab},
    async_read::ReadStatus,
    keymap::{handle_key, Action, Mode},
    tab_runtime::{self, status_for, TabId},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, buffer::Buffer, layout::Rect, Terminal};
use rusticity_core::finder::{Resource, ResourceKind};
use rusticity_core::Certificate;

fn cert(id: &str, domain: &str) -> Certificate {
    Certificate {
        arn: format!("arn:aws:acm:us-east-1:123456789012:certificate/{id}"),
        id: id.into(),
        domain_name: domain.into(),
        additional_names: vec![domain.into(), format!("www.{domain}")],
        cert_type: "AMAZON_ISSUED".into(),
        status: "ISSUED".into(),
        in_use: Some(true),
        renewal_eligibility: "ELIGIBLE".into(),
        key_algorithm: "RSA_2048".into(),
        not_after: "2027-01-02T03:04:05Z".into(),
        ..Default::default()
    }
}

/// As ListCertificates returns them: not in domain order, two for one domain.
fn rows() -> Vec<Certificate> {
    vec![
        cert("cert-b", "beta.example"),
        cert("cert-a2", "alpha.example"),
        cert("cert-a1", "alpha.example"),
        Certificate {
            status: "PENDING_VALIDATION".into(),
            in_use: None,
            ..cert("cert-p", "pending.example")
        },
    ]
}

/// An ACM tab bound in the tab runtime, with its first read queued.
fn app() -> (App, TabId) {
    let mut app = App::new_without_client("beta".into(), Some("us-east-1".into()));
    app.aws.config.account_id = "123456789012".into();
    let id = TabId::new();
    app.tabs.push(Tab {
        id,
        service: Service::AcmCertificates,
        title: "ACM › Certificates".into(),
        breadcrumb: "ACM › Certificates".into(),
    });
    app.current_tab = 0;
    app.current_service = Service::AcmCertificates;
    app.service_selected = true;
    app.mode = Mode::Normal;
    tab_runtime::sync_active(&mut app);
    (app, id)
}

/// Run the queued read with `result`, as the poll does.
async fn finish(app: &mut App, result: anyhow::Result<Vec<Certificate>>) {
    let scope = scope(app);
    assert!(
        app.acm_state
            .drive(&scope, "ACM certificates read", async move { result })
            .await
    );
    tokio::task::yield_now().await;
    assert!(
        app.acm_state
            .drive(&scope, "ACM certificates read", std::future::pending())
            .await
    );
}

/// As the poll leaves them.
async fn loaded() -> (App, TabId) {
    let (mut app, id) = app();
    finish(&mut app, Ok(ordered(rows()))).await;
    (app, id)
}

fn press(app: &mut App, key: KeyCode, mods: KeyModifiers) {
    if let Some(action) = handle_key(KeyEvent::new(key, mods), app.mode) {
        app.handle_action(action);
    }
}

fn screen(app: &App) -> String {
    let mut t = Terminal::new(TestBackend::new(200, 30)).unwrap();
    t.draw(|f| crate::ui::render(f, app)).unwrap();
    t.backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

fn ids(app: &App) -> Vec<String> {
    app.acm_state
        .list
        .filtered()
        .iter()
        .map(|c| c.id.clone())
        .collect()
}

/// The cell `column` shows for `cert`.
fn cell(column: &str, cert: &Certificate) -> String {
    let (_, read) = columns::COLUMNS
        .iter()
        .find(|(id, _)| *id == column)
        .unwrap();
    crate::spec_table::value(&read(cert))
}

#[test]
fn service_is_registered_once_and_sorted_first_in_the_picker() {
    let app = App::new_without_client("beta".into(), Some("us-east-1".into()));
    assert_eq!(Service::AcmCertificates.name(), "ACM › Certificates");
    assert_eq!(app.service_picker.services[0], "ACM › Certificates");
    assert_eq!(
        app.service_picker
            .services
            .iter()
            .filter(|s| **s == "ACM › Certificates")
            .count(),
        1
    );
}

#[test]
fn opening_from_the_picker_creates_a_tab_that_queues_a_read() {
    let mut app = App::new_without_client("beta".into(), Some("us-east-1".into()));
    app.mode = Mode::ServicePicker;
    app.service_picker.filter = "ACM".into();
    app.handle_action(Action::Select);
    assert_eq!(app.current_service, Service::AcmCertificates);
    tab_runtime::sync_active(&mut app);
    let id = app.tabs[app.current_tab].id;
    assert!(matches!(status_for(&app, id), ReadStatus::Loading { .. }));
    assert_eq!(app.breadcrumbs(), "ACM > Certificates");
}

#[tokio::test]
async fn loading_keeps_filter_and_headers_and_shows_spinner_in_the_tab() {
    let (app, _) = app();
    let text = screen(&app);
    assert!(text.contains("Search by domain"));
    assert!(text.contains("Domain name") && text.contains("Loading…"));
    assert!(text.contains("Loading certificates"), "status bar message");
    assert!(!text.contains("Certificates (0)"));
}

#[tokio::test]
async fn success_shows_fresh_rows_by_domain_then_arn_with_console_labels() {
    let (app, id) = loaded().await;
    assert!(status_for(&app, id).is_ready());
    assert_eq!(ids(&app), ["cert-a1", "cert-a2", "cert-b", "cert-p"]);
    let text = screen(&app);
    assert!(text.contains("Certificates (4)") && text.contains("ACM › Certificates ✓"));
    assert!(text.contains("Amazon issued") && text.contains("Issued"));
    assert!(text.contains("Pending validation") && text.contains("Eligible"));
    assert!(text.contains("RSA 2048"));
    // Sorted by Domain name, ascending, as the header shows.
    assert!(text.contains("Domain name ↑"));
}

#[tokio::test]
async fn equal_cells_keep_domain_then_arn_order_under_another_sort() {
    let (mut app, _) = loaded().await;
    // Every row but one is Issued: by Status, ties stay by domain, then ARN.
    app.acm_state.list.toggle_sort("Status");
    assert_eq!(ids(&app), ["cert-a1", "cert-a2", "cert-b", "cert-p"]);
    app.acm_state.list.toggle_sort("Status");
    assert_eq!(ids(&app), ["cert-p", "cert-a1", "cert-a2", "cert-b"]);
}

#[test]
fn columns_render_console_labels_and_never_invent_values() {
    let mut labels = std::collections::HashMap::new();
    init(&mut labels);
    assert_eq!(columns::LABELS.len(), columns::COLUMNS.len());
    for ((name, _), (label_name, key)) in columns::COLUMNS.iter().zip(columns::LABELS) {
        assert_eq!(name, label_name, "labels in column order");
        assert!(key.starts_with("column.acm.certificate."));
        assert_eq!(labels[*key], *name);
    }
    assert_eq!(
        State::default().list.visible,
        [
            "Certificate ID",
            "Domain name",
            "Type",
            "Status",
            "In use",
            "Renewal eligibility",
            "Key algorithm"
        ]
    );
    let empty = Certificate::default();
    for (name, _) in columns::COLUMNS {
        let text = cell(name, &empty);
        match *name {
            // The console shows No rather than a blank for these flags.
            "In use" | "Exported" => assert_eq!(text, "No"),
            _ => assert_eq!(text, "-", "{name}"),
        }
    }
    let c = cert("id-1", "example.com");
    assert_eq!(cell("In use", &c), "Yes");
    assert_eq!(cell("Additional names", &c), "www.example.com");
    let truncated = Certificate {
        more_names: true,
        ..c.clone()
    };
    assert_eq!(cell("Additional names", &truncated), "www.example.com, …");
    assert_eq!(cell("Not after", &c), "2027-01-02 03:04:05 (UTC)");
    let usage = Certificate {
        export_option: "ENABLED".into(),
        key_usages: vec!["DIGITAL_SIGNATURE".into(), "KEY_ENCIPHERMENT".into()],
        key_pair_origin: "AWS_MANAGED".into(),
        ..c.clone()
    };
    assert_eq!(cell("Export option", &usage), "Enabled");
    assert_eq!(
        cell("Key usages", &usage),
        "Digital signature, Key encipherment"
    );
    assert_eq!(cell("Key pair origin", &usage), "Aws managed");
    use ratatui::style::Color;
    assert_eq!(
        columns::STATES.style(&cell("Status", &c)).fg,
        Some(Color::Green)
    );
    assert_eq!(
        columns::STATES.style("Pending validation").fg,
        Some(Color::Yellow)
    );
    assert_eq!(columns::STATES.style("Expired").fg, Some(Color::Red));
    assert_eq!(columns::STATES.style("alpha.example").fg, None);
    let hostile = Certificate {
        domain_name: "bad\x1b[31m.example".into(),
        ..Default::default()
    };
    assert!(!cell("Domain name", &hostile).contains('\x1b'));
}

/// Custom names from the config: see `tests/column_labels.rs`, which owns
/// the process-wide labels.
#[tokio::test]
async fn an_expanded_row_lists_every_column_with_its_name() {
    let (mut app, _) = loaded().await;
    press(&mut app, KeyCode::Right, KeyModifiers::NONE);
    let text = screen(&app);
    assert!(text.contains("Domain name: alpha.example"), "{text}");
    assert!(text.contains("Managed by: -"), "hidden columns too");
}

#[tokio::test]
async fn filter_matches_the_displayed_text_and_the_arn() {
    let (mut app, _) = loaded().await;
    app.acm_state.list.rows.filter = "pending validation".into();
    assert_eq!(ids(&app), ["cert-p"]);
    app.acm_state.list.rows.filter = "cert-b".into();
    assert_eq!(ids(&app), ["cert-b"]);
    app.acm_state.list.rows.filter = "www.beta".into();
    assert_eq!(ids(&app), ["cert-b"]);
    // Not a column, but the filter finds it as before.
    app.acm_state.list.rows.filter = "certificate/cert-a2".into();
    assert_eq!(ids(&app), ["cert-a2"]);
}

#[tokio::test]
async fn empty_success_says_so_only_after_the_read() {
    let (mut app, id) = app();
    assert!(!screen(&app).contains("No certificates in this Region."));
    finish(&mut app, Ok(vec![])).await;
    assert!(status_for(&app, id).is_ready());
    assert!(screen(&app).contains("No certificates in this Region."));
}

#[tokio::test]
async fn refresh_clears_rows_before_the_next_draw_and_failure_never_restores_them() {
    let (mut app, id) = loaded().await;
    press(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
    assert!(app.acm_state.list.rows.items.is_empty());
    assert!(matches!(status_for(&app, id), ReadStatus::Loading { .. }));
    let text = screen(&app);
    assert!(!text.contains("alpha.example") && text.contains("Loading…"));

    finish(
        &mut app,
        Err(anyhow::anyhow!(
            "AccessDeniedException: acm:ListCertificates"
        )),
    )
    .await;
    assert_eq!(status_for(&app, id), ReadStatus::Failed);
    let text = screen(&app);
    assert!(text.contains("AccessDeniedException") && !text.contains("alpha.example"));
    assert!(text.contains("ACM › Certificates !"));
}

#[tokio::test]
async fn esc_cancels_the_read_without_showing_older_rows() {
    let (mut app, id) = loaded().await;
    press(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
    let scope = scope(&app);
    app.acm_state
        .drive(&scope, "ACM certificates read", std::future::pending())
        .await;
    assert!(app.acm_state.inventory.is_busy());
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(!app.acm_state.inventory.is_busy());
    assert_eq!(status_for(&app, id), ReadStatus::Failed);
    let text = screen(&app);
    assert!(text.contains("Cancelled") && !text.contains("alpha.example"));
}

#[tokio::test]
async fn aws_context_change_drops_rows() {
    let (mut app, _) = loaded().await;
    app.aws.config.region = "eu-west-1".into();
    assert!(poll(&mut app).await);
    assert!(app.acm_state.list.rows.items.is_empty());
}

#[tokio::test]
async fn console_and_cli_follow_the_table_not_the_highlighted_row() {
    let (mut app, _) = loaded().await;
    let list =
        "https://us-east-1.console.aws.amazon.com/acm/home?region=us-east-1#/certificates/list";
    assert_eq!(app.get_console_url(), list);
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    app.acm_state.list.rows.filter = "beta".into();
    assert_eq!(app.get_console_url(), list);
    let command = crate::cli_command::invocation(&app).unwrap().display;
    assert!(
        command.starts_with("aws acm list-certificates "),
        "{command}"
    );
    assert!(!command.contains("cert-b") && !command.contains("get-certificate"));
    assert!(command.contains("--region='us-east-1'") && command.contains("--profile='beta'"));
}

#[tokio::test]
async fn copy_takes_the_selected_filtered_certificate_arn() {
    let (mut app, _) = loaded().await;
    app.acm_state.list.rows.filter = "beta".into();
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    let mut copied = None;
    assert!(app
        .clipboard
        .complete_with(&Buffer::empty(Rect::new(0, 0, 1, 1)), |text| {
            copied = Some(text);
            Ok(())
        }));
    assert_eq!(
        copied.as_deref(),
        Some("arn:aws:acm:us-east-1:123456789012:certificate/cert-b")
    );
}

#[tokio::test]
async fn preferences_expose_every_column_and_hide_one() {
    use crate::preferences::bindings::model_for;
    let (mut app, _) = loaded().await;
    assert_eq!(model_for(&app, Service::AcmCertificates).column_count(), 21);
    app.acm_state
        .list
        .visible
        .retain(|id| *id != "Key algorithm");
    assert!(!screen(&app).contains("Key algorithm"));
}

#[tokio::test]
async fn certificates_are_bookmarkable_targets_of_event_history_and_config() {
    let (app, _) = loaded().await;
    let selected = crate::finder::related::selected(&app).unwrap();
    assert_eq!(
        (
            selected.kind,
            selected.id.as_str(),
            selected.name.as_str(),
            selected.region.as_str()
        ),
        (
            ResourceKind::Certificate,
            "cert-a1",
            "alpha.example",
            "us-east-1"
        )
    );
    assert!(crate::bookmarks::available(&app));
    assert!(!crate::finder::State::related_available(&app));
    let (label, names, region) = crate::cloudtrail::history::target(&app).unwrap();
    assert_eq!(label, "Certificate cert-a1 (alpha.example)");
    assert_eq!(
        names,
        ["arn:aws:acm:us-east-1:123456789012:certificate/cert-a1"],
        "ACM calls take the ARN"
    );
    assert_eq!(region, "us-east-1");
    assert!(
        crate::config_timeline::available(&app),
        "Config records them"
    );
    let text = screen(&app);
    assert!(text.contains("^t/^g history"), "{text}");
}

/// The page read of `cert-a1`: two domains, one resource using it, tags.
fn detail() -> CertificateDetail {
    CertificateDetail {
        certificate: Certificate {
            managed_by: String::new(),
            created_at: "2026-01-02T03:04:05Z".into(),
            not_before: "2026-01-02T00:00:00Z".into(),
            ..cert("cert-a1", "alpha.example")
        },
        serial: "0a:1b:2c".into(),
        issuer: "Amazon".into(),
        signature_algorithm: "SHA256WITHRSA".into(),
        failure_reason: String::new(),
        renewal_status: "PENDING_AUTO_RENEWAL".into(),
        subject: "CN=alpha.example".into(),
        in_use_by: vec![
            "arn:aws:elasticloadbalancing:us-east-1:123456789012:loadbalancer/app/web/1".into(),
        ],
        domains: vec![
            DomainValidation {
                domain: "alpha.example".into(),
                status: "SUCCESS".into(),
                renewal_status: "SUCCESS".into(),
                method: "DNS".into(),
                record_name: "_a1.alpha.example.".into(),
                record_type: "CNAME".into(),
                record_value: "_b1.acm-validations.aws.".into(),
                ..Default::default()
            },
            DomainValidation {
                domain: "www.alpha.example".into(),
                status: "PENDING_VALIDATION".into(),
                method: "EMAIL".into(),
                ..Default::default()
            },
        ],
        tags: Some(Ok(vec![("team".into(), "web".into())])),
        ..CertificateDetail::default()
    }
}

/// The page of `cert-a1`, its read finished with `result`. Boxed: the app
/// is large, and a test future holding several overflows the stack.
async fn entered(result: Result<CertificateDetail, String>) -> Box<App> {
    let (app, _) = Box::pin(loaded()).await;
    let mut app = Box::new(app);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let scope = crate::async_read::ReadScope::from_app(&app, "acm:certificate:cert-a1");
    let view = app.acm_state.view.as_mut().expect("Enter opens the page");
    let (started, _) = view
        .read
        .drive(&scope, "ACM certificate read failed", || async move {
            result.map(Box::new)
        })
        .await;
    assert!(started);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert!(poll(&mut app).await);
    app
}

#[tokio::test]
async fn enter_opens_the_page_with_the_id_until_its_read_is_in() {
    let (mut app, _) = loaded().await;
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.acm_state.view.as_ref().unwrap().source.id, "cert-a1");
    assert_eq!(app.breadcrumbs(), "ACM > Certificates > alpha.example");
    assert!(matches!(
        app.acm_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    let text = screen(&app);
    assert!(text.contains("Identifier: cert-a1"), "{text}");
    assert!(
        text.contains("Serial number: …"),
        "nothing from the row: {text}"
    );
}

#[tokio::test]
async fn the_details_show_the_fresh_read_in_console_order() {
    let app = entered(Ok(detail())).await;
    let source = &app.acm_state.view.as_ref().unwrap().source;
    let ready = ReadStatus::Ready { at: None };
    let names: Vec<&str> = fields(source, Some(&detail()), ready)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        names,
        [
            "Identifier",
            "ARN",
            "Type",
            "Status",
            "Failure reason",
            "Domain name",
            "Number of additional names",
            "In use",
            "Renewal eligibility",
            "Renewal status",
            "Renewal status reason",
            "Renewal last updated",
            "Key algorithm",
            "Signature algorithm",
            "Serial number",
            "Issuer",
            "Subject",
            "Certificate authority ARN",
            "Requested at",
            "Issued at",
            "Imported at",
            "Not before",
            "Not after",
            "Revoked at",
            "Revocation reason",
            "Export option",
            "Key usages",
            "Extended key usages",
            "Certificate usage",
            "Key pair origin",
            "Managed by",
        ]
    );
    let text = screen(&app);
    for field in [
        "Type: Amazon issued",
        "Status: Issued",
        "Failure reason: -",
        "Number of additional names: 1",
        "In use: Yes",
        "Renewal status: Pending auto renewal",
        "Key algorithm: RSA 2048",
        "Serial number: 0a:1b:2c",
        "Requested at: 2026-01-02 03:04:05 (UTC)",
        "Imported at: -",
    ] {
        assert!(text.contains(field), "{field}: {text}");
    }
}

#[tokio::test]
async fn each_tab_shows_its_table() {
    let mut app = entered(Ok(detail())).await;
    let text = screen(&app);
    assert!(text.contains("Domains (2)"), "{text}");
    assert!(text.contains("Success") && text.contains("Pending validation"));
    assert!(text.contains("_b1.acm-validations.aws."));
    assert!(!text.contains("Validation method"), "in Preferences only");
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    let text = screen(&app);
    assert!(text.contains("Associated resources (1)"), "{text}");
    assert!(text.contains("elasticloadbalancing") && text.contains("loadbalancer/app/web/1"));
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    let text = screen(&app);
    assert!(text.contains("Tags (1)") && text.contains("team"), "{text}");
}

#[tokio::test]
async fn failed_tags_leave_the_rest_of_the_page() {
    let mut app = entered(Ok(CertificateDetail {
        tags: Some(Err(
            "ACM ListTagsForCertificate: AccessDeniedException".into()
        )),
        ..detail()
    }))
    .await;
    assert!(screen(&app).contains("Domains (2)"));
    app.acm_state.view.as_mut().unwrap().tab = super::Tab::Tags;
    let text = screen(&app);
    assert!(text.contains("ListTagsForCertificate"), "{text}");
    assert!(text.contains("Serial number: 0a:1b:2c"), "the details stay");
}

#[tokio::test]
async fn a_failed_page_read_shows_its_error_and_no_rows() {
    let app = entered(Err("AccessDeniedException: acm:DescribeCertificate".into())).await;
    let text = screen(&app);
    assert!(text.contains("acm:DescribeCertificate"), "{text}");
    assert!(text.contains("Serial number: unavailable"), "{text}");
    assert!(!text.contains("_b1.acm-validations"));
}

#[tokio::test]
async fn ctrl_r_reads_the_page_again_and_esc_goes_back() {
    let mut app = entered(Ok(detail())).await;
    press(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
    let view = app.acm_state.view.as_ref().unwrap();
    assert!(view.domains.rows.items.is_empty(), "nothing older shows");
    assert!(matches!(
        app.acm_state.load_status(),
        ReadStatus::Loading { .. }
    ));
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.acm_state.view.is_some(), "Esc cancels the read first");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.acm_state.view.is_none());
    assert_eq!(ids(&app), ["cert-a1", "cert-a2", "cert-b", "cert-p"]);
}

#[tokio::test]
async fn ctrl_o_y_and_ctrl_y_point_at_the_certificate_never_its_body() {
    let mut app = entered(Ok(detail())).await;
    assert_eq!(
        app.get_console_url(),
        "https://us-east-1.console.aws.amazon.com/acm/home?region=us-east-1#/certificates/cert-a1"
    );
    assert_eq!(
        selected_arn(&app).as_deref(),
        Some("arn:aws:acm:us-east-1:123456789012:certificate/cert-a1")
    );
    let line = |app: &App| crate::cli_command::invocation(app).unwrap().display;
    let arn = "arn:aws:acm:us-east-1:123456789012:certificate/cert-a1";
    let domains = line(&app);
    assert!(
        domains.starts_with("aws acm describe-certificate") && domains.contains(arn),
        "{domains}"
    );
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    assert!(line(&app).starts_with("aws acm describe-certificate"));
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    let tags = line(&app);
    assert!(
        tags.starts_with("aws acm list-tags-for-certificate") && tags.contains(arn),
        "{tags}"
    );
    for text in [domains, tags] {
        assert!(!text.contains("get-certificate") && !text.contains("export-certificate"));
    }
}

#[tokio::test]
async fn a_certificate_arn_opens_its_page_once_the_list_is_in() {
    let arn = "arn:aws:acm:us-east-1:123456789012:certificate/cert-b";
    let target = Resource::from_arn(arn).unwrap();
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::Certificate, "cert-b")
    );
    let mut app = App::new_without_client("beta".into(), Some("us-east-1".into()));
    app.aws.config.account_id = "123456789012".into();
    let enter = crate::finder::navigation::open_resource(&mut app, target)
        .await
        .unwrap();
    assert!(!enter, "the page opens on its own once the list is in");
    assert_eq!(app.current_service, Service::AcmCertificates);
    assert_eq!(app.acm_state.pending.as_deref(), Some("cert-b"));
    finish(&mut app, Ok(ordered(rows()))).await;
    crate::vpc::page::open_pending::<Tables>(&mut app);
    let view = app.acm_state.view.as_ref().expect("its page");
    assert_eq!(view.source.id, "cert-b");
    assert_eq!(app.acm_state.list.rows.items.len(), 1, "only its row");
}

#[test]
fn mark_loaded_makes_the_rows_fresh() {
    let (mut app, id) = app();
    app.acm_state.list.rows.items = rows().into();
    mark_loaded(&mut app);
    assert!(status_for(&app, id).is_ready());
}

#[tokio::test]
async fn background_tab_finishes_without_stealing_focus() {
    let (app, first) = app();
    let mut app = Box::new(app);
    let (tx, rx) = tokio::sync::oneshot::channel::<Vec<Certificate>>();
    let scope = scope(&app);
    app.acm_state
        .drive(&scope, "ACM certificates read", async move {
            Ok(rx.await.unwrap())
        })
        .await;
    let second = TabId::new();
    app.tabs.push(Tab {
        id: second,
        service: Service::AcmCertificates,
        title: "Second".into(),
        breadcrumb: "Second".into(),
    });
    app.current_tab = 1;
    tab_runtime::sync_active(&mut app);
    assert!(matches!(
        status_for(&app, first),
        ReadStatus::Loading { .. }
    ));
    assert!(matches!(
        status_for(&app, second),
        ReadStatus::Loading { .. }
    ));

    tx.send(ordered(rows())).unwrap();
    tokio::task::yield_now().await;
    assert!(Box::pin(tab_runtime::poll(&mut app)).await);
    assert_eq!(app.current_tab, 1);
    assert!(status_for(&app, first).is_ready());
    assert!(
        app.acm_state.list.rows.items.is_empty(),
        "second tab owns its own rows"
    );
    app.handle_action(Action::PrevTab);
    assert_eq!(app.acm_state.list.rows.items.len(), 4);
}

const CLOUDFRONT: &str = "arn:aws:cloudfront::123456789012:distribution/E2WEB";
const LB: &str = "arn:aws:elasticloadbalancing:us-east-1:123456789012:loadbalancer/app/web/1";
/// A Classic Load Balancer: Rusticity has no view for it.
const CLASSIC: &str = "arn:aws:elasticloadbalancing:us-east-1:123456789012:loadbalancer/classic";

/// The page of `cert-a1`, used by a distribution, a load balancer and a
/// Classic Load Balancer, on its Associated resources tab.
async fn in_use() -> Box<App> {
    let mut app = entered(Ok(CertificateDetail {
        in_use_by: vec![LB.into(), CLASSIC.into(), CLOUDFRONT.into()],
        ..detail()
    }))
    .await;
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(
        app.acm_state.view.as_ref().unwrap().tab,
        super::Tab::Resources
    );
    app
}

#[tokio::test]
async fn each_associated_resource_says_where_it_opens() {
    let app = in_use().await;
    let view = app.acm_state.view.as_ref().unwrap();
    let rows: Vec<String> = view
        .resources
        .filtered()
        .iter()
        .map(|a| a.to_string())
        .collect();
    assert_eq!(rows, [CLOUDFRONT, LB, CLASSIC], "by ARN");
    let (_, opens_in) = RESOURCE_COLUMNS
        .iter()
        .find(|(id, _)| *id == "Opens in")
        .unwrap();
    let cells: Vec<String> = rows.iter().map(opens_in).collect();
    assert_eq!(
        cells,
        ["CloudFront › Distributions", "EC2 › Load balancers", ""],
        "none for a type with no view"
    );
    let text = screen(&app);
    assert!(
        text.contains("Opens in") && text.contains("EC2 › Load balancers"),
        "{text}"
    );
}

#[tokio::test]
async fn enter_on_an_associated_resource_opens_it_in_a_new_tab() {
    let mut app = in_use().await;
    assert!(super::opens(&app, Some(Action::Select)));
    assert!(!super::opens(&app, Some(Action::NextItem)));
    // The event loop asks the shared open path, as for Resource Explorer.
    assert!(crate::finder::navigation::opens(&app, Some(Action::Select)));
    let tabs = app.tabs.len();
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let target = app
        .resource_finder
        .pending_open
        .clone()
        .expect("handed to the event loop");
    assert_eq!(
        (target.kind, target.id.as_str()),
        (ResourceKind::Distribution, "E2WEB")
    );
    assert!(!crate::finder::navigation::open_pending(&mut app).await);
    assert_eq!(app.tabs.len(), tabs + 1, "its own tab");
    assert_eq!(app.current_service, Service::CloudFrontDistributions);
    assert_eq!(app.cloudfront_state.pending.as_deref(), Some("E2WEB"));
}

#[tokio::test]
async fn a_load_balancer_opens_and_a_resource_with_no_view_expands() {
    let mut app = in_use().await;
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let target = app.resource_finder.pending_open.take().unwrap();
    assert_eq!(
        (target.kind, target.id.as_str(), target.region.as_str()),
        (ResourceKind::LoadBalancer, LB, "us-east-1")
    );
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(
        app.resource_finder.pending_open.is_none(),
        "nothing to open"
    );
    let view = app.acm_state.view.as_ref().unwrap();
    assert_eq!(
        view.resources.rows.expanded_item,
        Some(2),
        "it expands instead"
    );
    assert_eq!(app.current_service, Service::AcmCertificates);
}

#[tokio::test]
async fn enter_on_another_tab_keeps_its_table_keys() {
    let mut app = entered(Ok(detail())).await;
    assert!(!super::opens(&app, Some(Action::Select)), "Domains tab");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.resource_finder.pending_open.is_none());
    assert_eq!(app.current_service, Service::AcmCertificates);
}
