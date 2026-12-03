//! App-level tests for the ACM list on the shared spec table: registration,
//! tab-owned loading, fresh-only refresh and failure, cancellation, columns,
//! custom column names, filter, console, CLI, preferences and background
//! tabs. No test makes an AWS request.
use super::*;
use crate::{
    app::{App, Service, Tab},
    async_read::ReadStatus,
    keymap::{handle_key, Action, Mode},
    tab_runtime::{self, status_for, TabId},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, buffer::Buffer, layout::Rect, Terminal};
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
    assert_eq!(status_for(&app, id), ReadStatus::Ready);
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
    use ratatui::style::Color;
    assert_eq!(columns::style(&cell("Status", &c)).fg, Some(Color::Green));
    assert_eq!(columns::style("Pending validation").fg, Some(Color::Yellow));
    assert_eq!(columns::style("Expired").fg, Some(Color::Red));
    assert_eq!(columns::style("alpha.example").fg, None);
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
    assert_eq!(status_for(&app, id), ReadStatus::Ready);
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
    assert_eq!(model_for(&app, Service::AcmCertificates).column_count(), 16);
    app.acm_state
        .list
        .visible
        .retain(|id| *id != "Key algorithm");
    assert!(!screen(&app).contains("Key algorithm"));
}

#[tokio::test]
async fn certificates_are_not_bookmarkable_without_a_detail_view() {
    let (app, _) = loaded().await;
    assert!(crate::finder::related::selected(&app).is_none());
    assert!(!crate::bookmarks::available(&app));
    assert!(!screen(&app).contains("bookmark"));
}

#[tokio::test]
async fn background_tab_finishes_without_stealing_focus() {
    let (mut app, first) = app();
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
    assert!(tab_runtime::poll(&mut app).await);
    assert_eq!(app.current_tab, 1);
    assert_eq!(status_for(&app, first), ReadStatus::Ready);
    assert!(
        app.acm_state.list.rows.items.is_empty(),
        "second tab owns its own rows"
    );
    app.handle_action(Action::PrevTab);
    assert_eq!(app.acm_state.list.rows.items.len(), 4);
}
